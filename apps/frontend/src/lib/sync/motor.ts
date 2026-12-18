/**
 * Motor de sincronização (sem DOM): fila de escritas → snapshot das coleções que faltam → pull incremental.
 * Uma rodada por vez (pedidos durante uma rodada viram uma repetição). Tudo que é externo entra por `DepsMotor`,
 * então o teste usa uma API de mentira e um SQLite em memória.
 */
import { aplicarResposta, rotaDeEscrita } from './local';
import { COLECOES, COLECOES_EMAIL, ehColecao, type Armazem, type Colecao, type Doc, type Mudanca, type OpFila } from './tipos';

const PAGINA = 500;
const DIAS_EMAIL = 30;
/** Depois de tantas falhas transitórias seguidas a escrita é descartada (não trava a fila para sempre). */
const MAX_TENTATIVAS = 12;

export interface RespostaHttp {
  status: number;
  corpo: unknown;
}

export interface Http {
  /** Resolve com o status (inclusive 4xx/5xx); só rejeita sem resposta (rede fora). */
  chamar(metodo: string, caminho: string, corpo: unknown, opId?: string): Promise<RespostaHttp>;
}

export interface EstadoMotor {
  sincronizando: boolean;
  ultimaSync: number | null;
  pendentes: number;
  erro: string | null;
  descartadas: string[];
}

export interface DepsMotor {
  armazem: Armazem;
  http: Http;
  estado: EstadoMotor;
  online(): boolean;
  /** E-mail offline ligado neste aparelho? */
  emailLigado(): boolean;
  aoMudar(tocados: Partial<Record<Colecao, string[]>>): void;
  aoNovosEmails(docs: Doc[]): void;
}

const comoObj = (v: unknown): Record<string, unknown> => (v && typeof v === 'object' ? (v as Record<string, unknown>) : {});
const transitorio = (status: number): boolean => status >= 500 || status === 408 || status === 429 || status === 409;

export class Motor {
  private rodando: Promise<void> | null = null;
  private repetir = false;
  /** Coleções que o plano não libera: não adianta insistir nesta sessão. */
  private readonly bloqueadas = new Set<Colecao>();

  constructor(private readonly d: DepsMotor) {}

  /** Pede uma rodada. Se já há uma em andamento, roda mais uma ao terminar. */
  sincronizar(): Promise<void> {
    if (this.rodando) {
      this.repetir = true;
      return this.rodando;
    }
    this.rodando = (async () => {
      try {
        do {
          this.repetir = false;
          await this.rodada();
        } while (this.repetir);
      } finally {
        this.rodando = null;
        this.d.estado.sincronizando = false;
      }
    })();
    return this.rodando;
  }

  private ativas(): Colecao[] {
    return COLECOES.filter((c) => !this.bloqueadas.has(c) && (!COLECOES_EMAIL.includes(c) || this.d.emailLigado()));
  }

  private async rodada(): Promise<void> {
    const { estado, armazem } = this.d;
    await this.atualizarPendentes();
    if (!this.d.online()) return;
    estado.sincronizando = true;
    try {
      // E-mail desligado depois de ter sido ligado: some do aparelho.
      if (!this.d.emailLigado()) {
        for (const c of COLECOES_EMAIL) if ((await armazem.cursorSnapshot(c)) !== null) await armazem.descartarColecao(c);
      }
      const refazer = await this.enviarFila();
      let cursor = await this.lerCursor();
      const primeira = cursor === null;
      let menor: number | null = null;
      for (const c of this.ativas()) {
        // Sem cursor global (primeira vez ou carga interrompida) todas as coleções são baixadas juntas: o cursor
        // tem de ser anterior ao snapshot de cada uma.
        if (!primeira && (await armazem.cursorSnapshot(c)) !== null && !refazer.has(c)) continue;
        const cs = await this.snapshot(c);
        if (cs !== null) menor = menor === null ? cs : Math.min(menor, cs);
      }
      if (cursor === null) {
        if (menor === null) return;
        cursor = menor;
        await armazem.gravarEstado('cursor', String(cursor));
      }
      await this.puxar(cursor, !primeira);
      estado.erro = null;
      estado.ultimaSync = Date.now();
    } catch (e) {
      estado.erro = e instanceof Error ? e.message : 'Falha ao sincronizar';
    } finally {
      await this.atualizarPendentes();
    }
  }

  private async lerCursor(): Promise<number | null> {
    const v = await this.d.armazem.lerEstado('cursor');
    return v === null ? null : Number(v);
  }

  private async atualizarPendentes(): Promise<void> {
    this.d.estado.pendentes = (await this.d.armazem.listarFila()).length;
  }

  // ---------- fila de escritas ----------

  /** Envia as escritas guardadas, em ordem. Devolve as coleções a baixar de novo (escrita recusada pelo servidor). */
  async enviarFila(): Promise<Set<Colecao>> {
    const refazer = new Set<Colecao>();
    for (;;) {
      const op = await this.d.armazem.proximaOp();
      if (!op) return refazer;
      if (!(await this.enviar(op, refazer))) return refazer;
    }
  }

  /** `true` = seguir para a próxima; `false` = parar (rede, servidor ou sessão). */
  private async enviar(op: OpFila, refazer: Set<Colecao>): Promise<boolean> {
    const { armazem, http, estado } = this.d;
    let resp: RespostaHttp;
    try {
      resp = await http.chamar(op.metodo, op.caminho, op.corpo === null ? null : JSON.parse(op.corpo), op.opId);
    } catch {
      await armazem.falharOp(op.opId, 'sem rede', false);
      return false;
    }
    if (resp.status >= 200 && resp.status < 300) {
      await armazem.concluirOp(op.opId);
      await aplicarResposta(armazem, op.metodo, op.caminho, op.corpo === null ? null : JSON.parse(op.corpo), resp.corpo);
      return true;
    }
    // 401 que sobrou depois da renovação: a sessão cai fora daqui, a fila espera o próximo login.
    if (resp.status === 401) return false;
    if (transitorio(resp.status)) {
      const definitiva = op.tentativas + 1 >= MAX_TENTATIVAS;
      await armazem.falharOp(op.opId, `HTTP ${resp.status}`, definitiva);
      if (!definitiva) return false;
    } else {
      await armazem.falharOp(op.opId, `HTTP ${resp.status}`, true);
    }
    const msg = comoObj(resp.corpo)['message'];
    estado.descartadas.push(`${op.metodo} ${op.caminho}: ${typeof msg === 'string' ? msg : `HTTP ${resp.status}`}`);
    const r = rotaDeEscrita(op.metodo, op.caminho);
    // O otimista local divergiu do servidor: baixa a coleção de novo.
    if (r) refazer.add(r.colecao);
    return true;
  }

  // ---------- snapshot e pull ----------

  /** Baixa a coleção inteira. Devolve o cursor do feed no começo da carga, ou null se o plano não libera. */
  async snapshot(colecao: Colecao): Promise<number | null> {
    const { armazem, http } = this.d;
    const gen = await armazem.iniciarSnapshot(colecao);
    let depois = '';
    let cursor: number | null = null;
    for (;;) {
      const dias = colecao === 'mail_messages' ? `&dias=${DIAS_EMAIL}` : '';
      const r = await http.chamar('GET', `/sync/snapshot?colecao=${colecao}&depois=${encodeURIComponent(depois)}&limite=${PAGINA}${dias}`, null);
      if (r.status === 403) {
        this.bloqueadas.add(colecao);
        return null;
      }
      if (r.status !== 200) throw new Error(`snapshot de ${colecao}: HTTP ${r.status}`);
      const c = comoObj(r.corpo);
      const docs = (Array.isArray(c['docs']) ? c['docs'] : []).map((x) => comoObj(comoObj(x)['doc']));
      cursor ??= Number(c['cursor']);
      await armazem.aplicarPagina(colecao, docs, gen);
      if (c['mais'] !== true || typeof c['proximo'] !== 'string') break;
      depois = c['proximo'];
    }
    await armazem.finalizarSnapshot(colecao, gen, cursor);
    this.d.aoMudar({ [colecao]: [] });
    return cursor;
  }

  private async puxar(inicio: number, notificar: boolean, refeito = false): Promise<void> {
    const { armazem, http } = this.d;
    const ativas = new Set<string>(this.ativas());
    let cursor = inicio;
    const novos: Doc[] = [];
    const tocados: Partial<Record<Colecao, string[]>> = {};
    for (;;) {
      const r = await http.chamar('GET', `/sync/pull?cursor=${cursor}&limite=${PAGINA}`, null);
      if (r.status === 410) {
        // Dois 410 seguidos (mesmo depois de baixar tudo) seria laço infinito: vira erro do ciclo.
        if (refeito) throw new Error('pull: cursor expirado depois do snapshot');
        await this.refazerTudo();
        return;
      }
      if (r.status !== 200) throw new Error(`pull: HTTP ${r.status}`);
      const c = comoObj(r.corpo);
      const lote: Mudanca[] = (Array.isArray(c['mudancas']) ? c['mudancas'] : [])
        .map((x) => comoObj(x))
        .filter((m) => typeof m['colecao'] === 'string' && ehColecao(m['colecao']) && ativas.has(m['colecao']))
        .map((m) => {
          const mud: Mudanca = { colecao: m['colecao'] as string, id: String(m['id']), op: m['op'] === 'delete' ? 'delete' : 'upsert' };
          if (m['doc'] && typeof m['doc'] === 'object') mud.doc = m['doc'] as Doc;
          return mud;
        });
      cursor = Number(c['cursor'] ?? cursor);
      const res = await armazem.aplicar(lote, cursor);
      novos.push(...res.novos);
      for (const [col, ids] of Object.entries(res.tocados)) {
        if (ehColecao(col)) tocados[col] = [...(tocados[col] ?? []), ...ids];
      }
      if (c['mais'] !== true) break;
    }
    if (Object.keys(tocados).length) this.d.aoMudar(tocados);
    if (notificar && novos.length) this.d.aoNovosEmails(novos);
  }

  /** Cursor velho demais (feed podado): baixa tudo de novo e recomeça do cursor mais antigo dos snapshots. */
  private async refazerTudo(): Promise<void> {
    let menor: number | null = null;
    for (const c of this.ativas()) {
      const cs = await this.snapshot(c);
      if (cs !== null) menor = menor === null ? cs : Math.min(menor, cs);
    }
    if (menor === null) return;
    await this.d.armazem.gravarEstado('cursor', String(menor));
    await this.puxar(menor, false, true);
  }
}
