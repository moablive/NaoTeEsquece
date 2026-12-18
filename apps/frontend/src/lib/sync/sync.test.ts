import sqlite3InitModule from '@sqlite.org/sqlite-wasm';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { aplicarOtimista, rotaDeEscrita, servirLeitura } from './local';
import { Motor, type DepsMotor, type EstadoMotor, type Http, type RespostaHttp } from './motor';
import { Repositorio } from './repositorio';
import { lerEventos } from './stream';
import type { Colecao, Doc } from './tipos';

let sqlite3: Awaited<ReturnType<typeof sqlite3InitModule>>;
beforeAll(async () => {
  sqlite3 = await sqlite3InitModule();
});

const tarefa = (id: string, extra: Doc = {}): Doc => ({ id, description: id, order: 0, createdAt: '2026-01-01T00:00:00.000Z', completedAt: null, ...extra });
const email = (id: string, extra: Doc = {}): Doc => ({
  id, accountId: 'a1', accountLabel: 'L', fromName: 'Ana', fromEmail: 'ana@x.com', subject: `assunto ${id}`, snippet: 'prévia',
  receivedAt: `2026-12-${id.padStart(2, '0')}T10:00:00.000Z`, isRead: false, category: 'fyi', suggestionId: null, folder: 'INBOX', ...extra,
});

interface Mud { seq: number; colecao: string; id: string; op: 'upsert' | 'delete' }

/** API de mentira com o mesmo contrato do servidor: snapshot, pull, 410 e escritas idempotentes por X-Op-Id. */
class Servidor implements Http {
  docs = new Map<string, Map<string, Doc>>();
  log: Mud[] = [];
  seq = 0;
  piso = 0;
  bloqueadas = new Set<string>();
  chamadas: string[] = [];
  escritas: Array<{ metodo: string; caminho: string; opId?: string }> = [];
  respostasPorOp = new Map<string, RespostaHttp>();
  proximaEscrita: RespostaHttp[] = [];
  rede = true;

  col(c: string): Map<string, Doc> {
    let m = this.docs.get(c);
    if (!m) this.docs.set(c, (m = new Map()));
    return m;
  }
  upsert(c: string, doc: Doc): void {
    this.col(c).set(String(doc['id']), doc);
    this.log.push({ seq: ++this.seq, colecao: c, id: String(doc['id']), op: 'upsert' });
  }
  apagar(c: string, id: string): void {
    this.col(c).delete(id);
    this.log.push({ seq: ++this.seq, colecao: c, id, op: 'delete' });
  }

  async chamar(metodo: string, caminho: string, _corpo: unknown, opId?: string): Promise<RespostaHttp> {
    if (!this.rede) throw new TypeError('sem rede');
    this.chamadas.push(`${metodo} ${caminho}`);
    const url = new URL(caminho, 'http://x');
    if (url.pathname === '/sync/snapshot') {
      const c = url.searchParams.get('colecao') ?? '';
      if (this.bloqueadas.has(c)) return { status: 403, corpo: { error: 'MODULO_NAO_CONTRATADO' } };
      const depois = url.searchParams.get('depois') ?? '';
      const limite = Number(url.searchParams.get('limite'));
      const todos = [...this.col(c).values()].filter((d) => String(d['id']) > depois).sort((a, b) => String(a['id']).localeCompare(String(b['id'])));
      const pag = todos.slice(0, limite);
      return { status: 200, corpo: { cursor: this.seq, docs: pag.map((d) => ({ id: d['id'], doc: d })), mais: pag.length === limite, proximo: pag.at(-1)?.['id'] ?? null } };
    }
    if (url.pathname === '/sync/pull') {
      const cursor = Number(url.searchParams.get('cursor'));
      if (cursor < this.piso) return { status: 410, corpo: { error: 'cursor_expirado' } };
      const novos = this.log.filter((m) => m.seq > cursor);
      const mudancas = novos.map((m) => ({ colecao: m.colecao, id: m.id, op: m.op, ...(m.op === 'upsert' && this.col(m.colecao).has(m.id) ? { doc: this.col(m.colecao).get(m.id) } : {}) }));
      return { status: 200, corpo: { cursor: novos.at(-1)?.seq ?? cursor, mudancas, mais: false } };
    }
    // Escritas
    this.escritas.push({ metodo, caminho, ...(opId ? { opId } : {}) });
    if (opId && this.respostasPorOp.has(opId)) return this.respostasPorOp.get(opId) as RespostaHttp;
    const falha = this.proximaEscrita.shift();
    if (falha) return falha;
    const r: RespostaHttp = { status: 200, corpo: { ok: true } };
    if (opId) this.respostasPorOp.set(opId, r);
    return r;
  }
}

function montar(emailLigado = true) {
  const db = new sqlite3.oo1.DB(':memory:', 'c');
  const repo = new Repositorio(db);
  const srv = new Servidor();
  const estado: EstadoMotor = { sincronizando: false, ultimaSync: null, pendentes: 0, erro: null, descartadas: [] };
  const mudou: Array<Partial<Record<Colecao, string[]>>> = [];
  const avisos: Doc[][] = [];
  const deps: DepsMotor = {
    armazem: repo,
    http: srv,
    estado,
    online: () => srv.rede,
    emailLigado: () => emailLigado,
    aoMudar: (t) => mudou.push(t),
    aoNovosEmails: (d) => avisos.push(d),
  };
  return { repo, srv, estado, motor: new Motor(deps), mudou, avisos };
}

describe('snapshot e pull', () => {
  let t: ReturnType<typeof montar>;
  beforeEach(() => {
    t = montar();
    t.srv.upsert('tasks', tarefa('t2', { order: 2 }));
    t.srv.upsert('tasks', tarefa('t1', { order: 1 }));
    t.srv.upsert('task_groups', { id: 'g1', name: 'G', order: 0, createdAt: '2026-01-01T00:00:00.000Z' });
  });

  it('o primeiro ciclo baixa as coleções e serve na ordem da API', async () => {
    await t.motor.sincronizar();
    const tarefas = (await t.repo.listar('tasks', {})).map((j) => (JSON.parse(j) as Doc)['id']);
    expect(tarefas).toEqual(['t1', 't2']);
    expect(await t.repo.lerEstado('cursor')).toBe(String(t.srv.seq));
    expect(t.estado.ultimaSync).not.toBeNull();
    expect(t.estado.erro).toBeNull();
  });

  it('o pull aplica upsert e delete e avisa só do que mudou', async () => {
    await t.motor.sincronizar();
    t.mudou.length = 0;
    t.srv.upsert('tasks', tarefa('t1', { description: 'editada', order: 1 }));
    t.srv.apagar('tasks', 't2');
    t.srv.upsert('tasks', tarefa('t3', { order: 3 }));
    await t.motor.sincronizar();
    const docs = (await t.repo.listar('tasks', {})).map((j) => JSON.parse(j) as Doc);
    expect(docs.map((d) => d['id'])).toEqual(['t1', 't3']);
    expect(docs[0]?.['description']).toBe('editada');
    expect(t.mudou.at(-1)?.tasks?.sort()).toEqual(['t1', 't2', 't3']);
  });

  it('410 refaz o snapshot e remove o que sumiu do servidor', async () => {
    await t.motor.sincronizar();
    t.srv.apagar('tasks', 't2');
    t.srv.upsert('tasks', tarefa('t9', { order: 9 }));
    t.srv.piso = t.srv.seq; // feed podado: o cursor local ficou para trás
    await t.motor.sincronizar();
    const ids = (await t.repo.listar('tasks', {})).map((j) => (JSON.parse(j) as Doc)['id']);
    expect(ids).toEqual(['t1', 't9']);
  });

  it('410 que se repete depois do snapshot vira erro (sem laço infinito)', async () => {
    await t.motor.sincronizar();
    t.srv.piso = t.srv.seq + 100;
    await t.motor.sincronizar();
    expect(t.estado.erro).toContain('cursor expirado');
  });

  it('módulo não contratado (403) é ignorado sem erro', async () => {
    t.srv.bloqueadas.add('task_groups');
    await t.motor.sincronizar();
    expect(t.estado.erro).toBeNull();
    expect(await t.repo.cursorSnapshot('task_groups')).toBeNull();
    expect(await t.repo.cursorSnapshot('tasks')).not.toBeNull();
  });

  it('rede fora: não faz nada e não dá erro', async () => {
    t.srv.rede = false;
    await t.motor.sincronizar();
    expect(t.srv.chamadas).toEqual([]);
    expect(t.estado.erro).toBeNull();
  });
});

describe('e-mail', () => {
  it('só baixa e-mail com a opção ligada e avisa só dos novos depois do primeiro ciclo', async () => {
    const off = montar(false);
    off.srv.upsert('mail_messages', email('1'));
    await off.motor.sincronizar();
    expect(off.srv.chamadas.some((c) => c.includes('mail_'))).toBe(false);

    const on = montar(true);
    on.srv.upsert('mail_accounts', { id: 'a1', label: 'L', createdAt: '2026-01-01T00:00:00.000Z' });
    on.srv.upsert('mail_messages', email('1'));
    await on.motor.sincronizar();
    expect(on.avisos).toEqual([]); // primeira carga não notifica
    expect(on.srv.chamadas.some((c) => c.includes('colecao=mail_messages') && c.includes('dias=30'))).toBe(true);
    on.srv.upsert('mail_messages', email('2'));
    on.srv.upsert('mail_messages', email('1', { isRead: true })); // mudança em mensagem que já existia
    await on.motor.sincronizar();
    expect(on.avisos).toHaveLength(1);
    expect(on.avisos[0]?.map((d) => d['id'])).toEqual(['2']);
  });

  it('desligar a opção apaga o e-mail do aparelho', async () => {
    let ligado = true;
    const t = montar();
    t.srv.upsert('mail_messages', email('1'));
    const motor = new Motor({
      armazem: t.repo, http: t.srv, estado: t.estado, online: () => true, emailLigado: () => ligado, aoMudar: () => {}, aoNovosEmails: () => {},
    });
    await motor.sincronizar();
    expect(await t.repo.listar('mail_messages', {})).toHaveLength(1);
    ligado = false;
    await motor.sincronizar();
    expect(await t.repo.cursorSnapshot('mail_messages')).toBeNull();
    expect(await t.repo.listar('mail_messages', {})).toHaveLength(0);
  });

  it('filtros de /mail/messages do banco local', async () => {
    const t = montar();
    t.srv.upsert('mail_messages', email('10'));
    t.srv.upsert('mail_messages', email('11', { isRead: true, folder: 'Sent', accountId: 'a2' }));
    t.srv.upsert('mail_messages', email('12', { category: 'noise', subject: '100% promoção_', fromName: null, fromEmail: 'loja@y.com' }));
    t.srv.upsert('mail_messages', email('13'));
    await t.motor.sincronizar();
    const ler = async (qs: string) => ((await servirLeitura(t.repo, `/mail/messages?${qs}`, false, () => true)) as Doc[]).map((d) => d['id']);
    expect(await ler('limit=50')).toEqual(['13', '12', '11', '10']); // mais recente primeiro
    expect(await ler('unread=true')).toEqual(['13', '12', '10']);
    expect(await ler('accountId=a2')).toEqual(['11']);
    expect(await ler('accountId=a1&folder=INBOX&category=noise')).toEqual(['12']);
    expect(await ler('q=100%25')).toEqual(['12']); // % literal, não coringa
    expect(await ler('q=ANA')).toEqual(['13', '11', '10']);
    expect(await ler('limit=2')).toEqual(['13', '12']);
    expect(await ler(`limit=2&before=${encodeURIComponent('2026-12-12T10:00:00.000Z')}`)).toEqual(['11', '10']);
    // Com rede e página incompleta o servidor responde (o banco guarda só 30 dias).
    expect(await servirLeitura(t.repo, '/mail/messages?limit=50', true, () => true)).toBeUndefined();
    expect(await servirLeitura(t.repo, '/mail/messages?limit=2', true, () => true)).toHaveLength(2);
    // Opção desligada: nunca serve e-mail localmente.
    expect(await servirLeitura(t.repo, '/mail/messages?limit=2', false, (c) => !c.startsWith('mail_'))).toBeUndefined();
  });
});

describe('fila de escritas', () => {
  let t: ReturnType<typeof montar>;
  beforeEach(async () => {
    t = montar();
    t.srv.upsert('tasks', tarefa('t1'));
    t.srv.upsert('notes', { id: 'n1', title: 'Nota', content: '<p>conteúdo <b>importante</b></p>', order: 0, updatedAt: '2026-01-01T00:00:00.000Z', deletedAt: null, workspaceId: null });
    await t.motor.sincronizar();
  });

  const guardar = async (metodo: string, caminho: string, corpo: unknown, opId: string) => {
    const rota = rotaDeEscrita(metodo, caminho);
    if (!rota) throw new Error('rota não sincronizada');
    await t.repo.enfileirar({ opId, metodo, caminho, corpo: JSON.stringify(corpo), colecao: rota.colecao, criadoEm: Date.now() });
    return aplicarOtimista(t.repo, rota, corpo, '2026-12-18T00:00:00.000Z');
  };

  it('offline aplica na hora no banco local e a fila sai em ordem, com o mesmo X-Op-Id', async () => {
    t.srv.rede = false;
    const r1 = await guardar('PATCH', '/tasks/t1', { description: 'nova' }, 'op-1');
    await guardar('PATCH', '/tasks/t1', { completedAt: '2026-12-18T00:00:00.000Z' }, 'op-2');
    await guardar('DELETE', '/notes/n1', null, 'op-3');
    expect((r1 as Doc)['description']).toBe('nova');
    expect(JSON.parse((await t.repo.obter('tasks', 't1')) as string)).toMatchObject({ description: 'nova', completedAt: '2026-12-18T00:00:00.000Z' });
    expect(await servirLeitura(t.repo, '/notes', false, () => true)).toEqual([]); // foi para a lixeira

    t.srv.rede = true;
    await t.motor.sincronizar();
    expect(t.srv.escritas.map((e) => e.opId)).toEqual(['op-1', 'op-2', 'op-3']);
    expect(await t.repo.listarFila()).toHaveLength(0);
    expect(t.estado.pendentes).toBe(0);
  });

  it('falha de servidor mantém a fila e reenvia a MESMA operação; o servidor aplica uma vez', async () => {
    await guardar('PATCH', '/tasks/t1', { description: 'x' }, 'op-9');
    t.srv.proximaEscrita.push({ status: 503, corpo: null });
    await t.motor.sincronizar();
    expect(await t.repo.listarFila()).toHaveLength(1);
    expect(t.estado.pendentes).toBe(1);
    await t.motor.sincronizar();
    expect(await t.repo.listarFila()).toHaveLength(0);
    expect(t.srv.escritas.map((e) => e.opId)).toEqual(['op-9', 'op-9']);
    // Um terceiro envio da mesma operação devolve a resposta guardada (idempotência do servidor).
    const r = await t.srv.chamar('PATCH', '/tasks/t1', { description: 'x' }, 'op-9');
    expect(r.status).toBe(200);
  });

  it('4xx descarta a escrita, avisa e baixa a coleção de novo', async () => {
    await guardar('PATCH', '/tasks/t1', { description: 'otimista' }, 'op-4');
    t.srv.proximaEscrita.push({ status: 404, corpo: { message: 'tarefa não existe' } });
    t.srv.apagar('tasks', 't1');
    await t.motor.sincronizar();
    expect(await t.repo.listarFila()).toHaveLength(0);
    expect(t.estado.descartadas[0]).toContain('tarefa não existe');
    expect(await t.repo.obter('tasks', 't1')).toBeNull();
  });

  it('marcar e-mail como lido offline', async () => {
    const m = montar();
    m.srv.upsert('mail_messages', email('5'));
    await m.motor.sincronizar();
    const rota = rotaDeEscrita('POST', '/mail/messages/5/read');
    expect(rota).toMatchObject({ colecao: 'mail_messages', id: '5', tipo: 'ler' });
    await aplicarOtimista(m.repo, rota!, { read: true }, 'agora');
    expect(await m.repo.naoLidas()).toBe(0);
  });

  it('criação não entra na fila offline e reordenar entra sem alterar o banco', async () => {
    expect(rotaDeEscrita('POST', '/tasks')?.tipo).toBe('criar');
    expect(rotaDeEscrita('POST', '/tasks/reorder')?.tipo).toBe('reordenar');
    expect(rotaDeEscrita('GET', '/tasks')).toBeNull();
    expect(rotaDeEscrita('DELETE', '/notes/n1/permanent')).toBeNull();
  });

  it('busca de notas por texto (FTS5), sem acento e por prefixo', async () => {
    const res = await t.repo.buscar('notes', 'CONTEUDO import', 10);
    expect(res).toHaveLength(1);
    expect(await t.repo.buscar('notes', '"; DROP', 10)).toEqual([]);
  });
});

describe('stream', () => {
  it('separa eventos SSE e guarda o resto incompleto', () => {
    const r = lerEventos('event: ola\ndata: 1\n\nevent: mudou\ndata: 1\n\nevent: mu');
    expect(r.eventos).toEqual(['ola', 'mudou']);
    expect(r.resto).toBe('event: mu');
    expect(lerEventos(': keep-alive\n\n').eventos).toEqual(['message']);
  });
});
