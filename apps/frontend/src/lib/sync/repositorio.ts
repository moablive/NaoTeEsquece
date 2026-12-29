/**
 * SQL do banco local. Recebe um banco do SQLite WASM (OPFS no Worker, memória nos testes) e implementa `Armazem`.
 * Os documentos são guardados como JSON no formato da API REST; só o e-mail ganha colunas extraídas (ordem e filtros).
 */
import type { Database, BindingSpec, SqlValue } from '@sqlite.org/sqlite-wasm';
import type { Armazem, Colecao, Doc, FiltroLista, Mudanca, OpFila, ResultadoAplicar } from './tipos';
import { ehColecao } from './tipos';

const VERSAO_ESQUEMA = 1;

const MIGRACOES: string[] = [
  `CREATE TABLE docs (
     colecao TEXT NOT NULL, id TEXT NOT NULL, json TEXT NOT NULL, atualizado INTEGER NOT NULL,
     gen INTEGER NOT NULL DEFAULT 0,
     recebido_em TEXT, pasta TEXT, conta_id TEXT, lida INTEGER, categoria TEXT,
     PRIMARY KEY (colecao, id)
   ) WITHOUT ROWID;
   CREATE INDEX docs_email ON docs (recebido_em DESC) WHERE colecao = 'mail_messages';
   CREATE TABLE sync_state (chave TEXT PRIMARY KEY, valor TEXT NOT NULL);
   CREATE TABLE outbox (
     seq INTEGER PRIMARY KEY AUTOINCREMENT, op_id TEXT NOT NULL UNIQUE, metodo TEXT NOT NULL, caminho TEXT NOT NULL,
     corpo TEXT, colecao TEXT, criado_em INTEGER NOT NULL, tentativas INTEGER NOT NULL DEFAULT 0,
     estado TEXT NOT NULL DEFAULT 'pendente', erro TEXT
   );
   CREATE VIRTUAL TABLE busca USING fts5(colecao UNINDEXED, id UNINDEXED, titulo, texto, tokenize = 'unicode61 remove_diacritics 2');`,
];

type Linha = Record<string, SqlValue>;

const texto = (v: unknown): string => (typeof v === 'string' ? v : '');
const semTags = (html: string): string => html.replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ').trim();

/** Pedaços de texto indexados por coleção; `null` = a coleção não entra na busca. */
function paraBusca(colecao: string, doc: Doc): { titulo: string; texto: string } | null {
  if (colecao === 'notes') {
    if (doc['deletedAt']) return null;
    return { titulo: texto(doc['title']), texto: semTags(texto(doc['content'])).slice(0, 20000) };
  }
  if (colecao === 'mail_messages') {
    return { titulo: texto(doc['subject']), texto: `${texto(doc['fromName'])} ${texto(doc['fromEmail'])} ${texto(doc['snippet'])}` };
  }
  return null;
}

function colunasEmail(colecao: string, doc: Doc): [string | null, string | null, string | null, number | null, string | null] {
  if (colecao !== 'mail_messages') return [null, null, null, null, null];
  return [texto(doc['receivedAt']), texto(doc['folder']), texto(doc['accountId']), doc['isRead'] ? 1 : 0, texto(doc['category'])];
}

const escaparLike = (s: string): string => s.replace(/[\\%_]/g, (c) => `\\${c}`);

export class Repositorio implements Armazem {
  constructor(private readonly db: Database) {
    this.migrar();
  }

  private migrar(): void {
    const atual = Number(this.db.selectValue('PRAGMA user_version') ?? 0);
    for (let v = atual; v < VERSAO_ESQUEMA; v++) {
      this.db.transaction(() => {
        this.db.exec(MIGRACOES[v] as string);
        this.db.exec(`PRAGMA user_version = ${v + 1}`);
      });
    }
  }

  private linhas(sql: string, bind?: BindingSpec): Linha[] {
    return this.db.selectObjects(sql, bind) as Linha[];
  }

  private gravarDoc(colecao: string, id: string, doc: Doc, gen: number): void {
    const [recebido, pasta, conta, lida, categoria] = colunasEmail(colecao, doc);
    this.db.exec({
      sql: `INSERT INTO docs (colecao, id, json, atualizado, gen, recebido_em, pasta, conta_id, lida, categoria)
            VALUES (?,?,?,?,?,?,?,?,?,?)
            ON CONFLICT (colecao, id) DO UPDATE SET json = excluded.json, atualizado = excluded.atualizado, gen = excluded.gen,
              recebido_em = excluded.recebido_em, pasta = excluded.pasta, conta_id = excluded.conta_id, lida = excluded.lida, categoria = excluded.categoria`,
      bind: [colecao, id, JSON.stringify(doc), Date.now(), gen, recebido, pasta, conta, lida, categoria],
    });
    this.db.exec({ sql: 'DELETE FROM busca WHERE colecao = ? AND id = ?', bind: [colecao, id] });
    const b = paraBusca(colecao, doc);
    if (b) this.db.exec({ sql: 'INSERT INTO busca (colecao, id, titulo, texto) VALUES (?,?,?,?)', bind: [colecao, id, b.titulo, b.texto] });
  }

  private apagarDoc(colecao: string, id: string): void {
    this.db.exec({ sql: 'DELETE FROM docs WHERE colecao = ? AND id = ?', bind: [colecao, id] });
    this.db.exec({ sql: 'DELETE FROM busca WHERE colecao = ? AND id = ?', bind: [colecao, id] });
  }

  async aplicar(mudancas: Mudanca[], cursor?: number): Promise<ResultadoAplicar> {
    const novos: Doc[] = [];
    const tocados: ResultadoAplicar['tocados'] = {};
    this.db.transaction(() => {
      for (const m of mudancas) {
        if (!ehColecao(m.colecao)) continue;
        (tocados[m.colecao] ??= []).push(m.id);
        if (m.op === 'delete' || !m.doc) {
          this.apagarDoc(m.colecao, m.id);
          continue;
        }
        if (m.colecao === 'mail_messages') {
          const existe = this.db.selectValue('SELECT 1 FROM docs WHERE colecao = ? AND id = ?', [m.colecao, m.id]);
          if (existe === undefined) novos.push(m.doc);
        }
        this.gravarDoc(m.colecao, m.id, m.doc, 0);
      }
      if (cursor !== undefined) this.gravarEstadoSql('cursor', String(cursor));
      this.gravarEstadoSql('ultima_sync', String(Date.now()));
    });
    return { novos, tocados };
  }

  async iniciarSnapshot(): Promise<number> {
    // Monotônico mesmo com dois snapshots no mesmo milissegundo.
    const g = Date.now() * 1000 + Math.floor(Math.random() * 1000);
    return g;
  }

  async aplicarPagina(colecao: Colecao, docs: Doc[], gen: number): Promise<void> {
    this.db.transaction(() => {
      for (const d of docs) {
        const id = texto(d['id']);
        if (id) this.gravarDoc(colecao, id, d, gen);
      }
    });
  }

  async finalizarSnapshot(colecao: Colecao, gen: number, cursor: number): Promise<void> {
    this.db.transaction(() => {
      this.db.exec({ sql: 'DELETE FROM busca WHERE colecao = ? AND id IN (SELECT id FROM docs WHERE colecao = ? AND gen <> ?)', bind: [colecao, colecao, gen] });
      this.db.exec({ sql: 'DELETE FROM docs WHERE colecao = ? AND gen <> ?', bind: [colecao, gen] });
      this.gravarEstadoSql(`snap:${colecao}`, String(cursor));
      this.gravarEstadoSql('ultima_sync', String(Date.now()));
    });
  }

  async descartarColecao(colecao: Colecao): Promise<void> {
    this.db.transaction(() => {
      this.db.exec({ sql: 'DELETE FROM busca WHERE colecao = ?', bind: [colecao] });
      this.db.exec({ sql: 'DELETE FROM docs WHERE colecao = ?', bind: [colecao] });
      this.db.exec({ sql: 'DELETE FROM sync_state WHERE chave = ?', bind: [`snap:${colecao}`] });
    });
  }

  async cursorSnapshot(colecao: Colecao): Promise<number | null> {
    const v = await this.lerEstado(`snap:${colecao}`);
    return v === null ? null : Number(v);
  }

  private gravarEstadoSql(chave: string, valor: string): void {
    this.db.exec({ sql: 'INSERT INTO sync_state (chave, valor) VALUES (?,?) ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor', bind: [chave, valor] });
  }

  async lerEstado(chave: string): Promise<string | null> {
    const v = this.db.selectValue('SELECT valor FROM sync_state WHERE chave = ?', [chave]);
    return typeof v === 'string' ? v : null;
  }

  async gravarEstado(chave: string, valor: string): Promise<void> {
    this.gravarEstadoSql(chave, valor);
  }

  async listar(colecao: Colecao, f: FiltroLista): Promise<string[]> {
    const ws = f.workspaceId || null;
    let sql: string;
    let bind: BindingSpec = [];
    switch (colecao) {
      case 'tasks':
        sql = `SELECT json FROM docs WHERE colecao = 'tasks'
               ORDER BY json_extract(json, '$.order') ASC, json_extract(json, '$.createdAt') DESC`;
        break;
      case 'task_groups':
        sql = `SELECT json FROM docs WHERE colecao = 'task_groups'
               ORDER BY json_extract(json, '$.order') ASC, json_extract(json, '$.createdAt') ASC`;
        break;
      case 'notes':
        sql = `SELECT json FROM docs WHERE colecao = 'notes' AND json_extract(json, '$.deletedAt') IS NULL
                 AND (?1 IS NULL OR json_extract(json, '$.workspaceId') = ?1)
               ORDER BY json_extract(json, '$.order') ASC, json_extract(json, '$.updatedAt') DESC`;
        bind = [ws];
        break;
      case 'note_folders':
        sql = `SELECT json FROM docs WHERE colecao = 'note_folders' AND (?1 IS NULL OR json_extract(json, '$.workspaceId') = ?1)
               ORDER BY json_extract(json, '$.order') ASC, json_extract(json, '$.createdAt') DESC`;
        bind = [ws];
        break;
      case 'note_workspaces':
        sql = `SELECT json FROM docs WHERE colecao = 'note_workspaces'
               ORDER BY json_extract(json, '$.order') ASC, json_extract(json, '$.createdAt') ASC`;
        break;
      case 'mail_accounts':
        sql = `SELECT json FROM docs WHERE colecao = 'mail_accounts' ORDER BY json_extract(json, '$.position') ASC, json_extract(json, '$.createdAt') ASC`;
        break;
      case 'mail_messages': {
        const cond: string[] = [`colecao = 'mail_messages'`];
        const b: SqlValue[] = [];
        if (f.accountId) (cond.push('conta_id = ?'), b.push(f.accountId));
        if (f.folder) (cond.push('pasta = ?'), b.push(f.folder));
        if (f.category) (cond.push('categoria = ?'), b.push(f.category));
        if (f.unread) cond.push('lida = 0');
        if (f.before) (cond.push('recebido_em < ?'), b.push(f.before));
        const q = (f.q ?? '').trim().slice(0, 100);
        if (q) {
          const p = `%${escaparLike(q)}%`;
          cond.push(
            `(json_extract(json,'$.subject') LIKE ? ESCAPE '\\' OR json_extract(json,'$.fromEmail') LIKE ? ESCAPE '\\'
              OR json_extract(json,'$.fromName') LIKE ? ESCAPE '\\' OR json_extract(json,'$.snippet') LIKE ? ESCAPE '\\')`,
          );
          b.push(p, p, p, p);
        }
        const limite = Math.min(Math.max(f.limit ?? 50, 1), 200);
        sql = `SELECT json FROM docs WHERE ${cond.join(' AND ')} ORDER BY recebido_em DESC LIMIT ${limite}`;
        bind = b;
        break;
      }
    }
    return this.linhas(sql, bind).map((l) => l['json'] as string);
  }

  async obter(colecao: Colecao, id: string): Promise<string | null> {
    const v = this.db.selectValue('SELECT json FROM docs WHERE colecao = ? AND id = ?', [colecao, id]);
    return typeof v === 'string' ? v : null;
  }

  async mesclar(colecao: Colecao, id: string, patch: Doc): Promise<Doc | null> {
    const atual = await this.obter(colecao, id);
    if (atual === null) return null;
    const novo = { ...(JSON.parse(atual) as Doc), ...patch };
    this.db.transaction(() => this.gravarDoc(colecao, id, novo, 0));
    return novo;
  }

  async remover(colecao: Colecao, id: string): Promise<void> {
    this.db.transaction(() => this.apagarDoc(colecao, id));
  }

  async naoLidas(): Promise<number> {
    return Number(
      this.db.selectValue(
        `SELECT count(*) FROM docs WHERE colecao = 'mail_messages' AND lida = 0 AND categoria NOT IN ('noise','newsletter','none')`,
      ) ?? 0,
    );
  }

  async buscar(colecao: 'notes' | 'mail_messages', termo: string, limite: number): Promise<string[]> {
    // Cada palavra vira prefixo entre aspas: o texto digitado nunca é lido como sintaxe do FTS5.
    const palavras = termo.split(/\s+/).map((p) => p.replace(/"/g, '')).filter(Boolean);
    if (!palavras.length) return [];
    const consulta = palavras.map((p) => `"${p}"*`).join(' ');
    return this.linhas(
      `SELECT d.json AS json FROM busca b JOIN docs d ON d.colecao = b.colecao AND d.id = b.id
        WHERE busca MATCH ? AND b.colecao = ? ORDER BY rank LIMIT ?`,
      [consulta, colecao, Math.min(Math.max(limite, 1), 200)],
    ).map((l) => l['json'] as string);
  }

  async enfileirar(op: Omit<OpFila, 'tentativas' | 'estado' | 'erro'>): Promise<void> {
    this.db.exec({
      sql: 'INSERT OR IGNORE INTO outbox (op_id, metodo, caminho, corpo, colecao, criado_em) VALUES (?,?,?,?,?,?)',
      bind: [op.opId, op.metodo, op.caminho, op.corpo, op.colecao, op.criadoEm],
    });
  }

  private paraOp(l: Linha): OpFila {
    return {
      opId: l['op_id'] as string,
      metodo: l['metodo'] as string,
      caminho: l['caminho'] as string,
      corpo: (l['corpo'] as string | null) ?? null,
      colecao: (l['colecao'] as string | null) ?? null,
      criadoEm: Number(l['criado_em']),
      tentativas: Number(l['tentativas']),
      estado: l['estado'] as string,
      erro: (l['erro'] as string | null) ?? null,
    };
  }

  async proximaOp(): Promise<OpFila | null> {
    const l = this.linhas(`SELECT * FROM outbox WHERE estado = 'pendente' ORDER BY seq LIMIT 1`)[0];
    return l ? this.paraOp(l) : null;
  }

  async concluirOp(opId: string): Promise<void> {
    this.db.exec({ sql: 'DELETE FROM outbox WHERE op_id = ?', bind: [opId] });
  }

  async falharOp(opId: string, erro: string, definitiva: boolean): Promise<void> {
    if (definitiva) this.db.exec({ sql: 'DELETE FROM outbox WHERE op_id = ?', bind: [opId] });
    else this.db.exec({ sql: 'UPDATE outbox SET tentativas = tentativas + 1, erro = ? WHERE op_id = ?', bind: [erro.slice(0, 300), opId] });
  }

  async listarFila(): Promise<OpFila[]> {
    return this.linhas('SELECT * FROM outbox ORDER BY seq').map((l) => this.paraOp(l));
  }

  async limparFila(): Promise<void> {
    this.db.exec('DELETE FROM outbox');
  }

  async apagarTudo(): Promise<void> {
    this.db.transaction(() => {
      for (const t of ['docs', 'sync_state', 'outbox', 'busca']) this.db.exec(`DELETE FROM ${t}`);
    });
  }
}
