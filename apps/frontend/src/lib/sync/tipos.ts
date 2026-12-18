/** Coleções sincronizadas (o nome é o da tabela no servidor). */
export const COLECOES = [
  'tasks',
  'task_groups',
  'notes',
  'note_folders',
  'note_workspaces',
  'mail_accounts',
  'mail_messages',
] as const;
export type Colecao = (typeof COLECOES)[number];

export const COLECOES_EMAIL: readonly Colecao[] = ['mail_accounts', 'mail_messages'];

export const ehColecao = (v: string): v is Colecao => (COLECOES as readonly string[]).includes(v);

export type Doc = Record<string, unknown>;

export interface Mudanca {
  colecao: string;
  id: string;
  op: 'upsert' | 'delete';
  doc?: Doc;
}

export interface FiltroLista {
  /** Notas e pastas: espaço de trabalho ativo. */
  workspaceId?: string | null;
  accountId?: string | null;
  folder?: string | null;
  category?: string | null;
  unread?: boolean;
  q?: string | null;
  before?: string | null;
  limit?: number | null;
}

export interface OpFila {
  opId: string;
  metodo: string;
  caminho: string;
  corpo: string | null;
  colecao: string | null;
  criadoEm: number;
  tentativas: number;
  estado: string;
  erro: string | null;
}

export interface ResultadoAplicar {
  /** Mensagens de e-mail que ainda não existiam no banco local. */
  novos: Doc[];
  /** Ids alterados por coleção (upsert ou delete). */
  tocados: Partial<Record<Colecao, string[]>>;
}

/** Banco local, sempre assíncrono: o Worker e o teste (SQLite em memória) implementam o mesmo contrato. */
export interface Armazem {
  aplicar(mudancas: Mudanca[], cursor?: number): Promise<ResultadoAplicar>;
  iniciarSnapshot(colecao: Colecao): Promise<number>;
  aplicarPagina(colecao: Colecao, docs: Doc[], gen: number): Promise<void>;
  finalizarSnapshot(colecao: Colecao, gen: number, cursor: number): Promise<void>;
  descartarColecao(colecao: Colecao): Promise<void>;
  /** Cursor em que o snapshot da coleção foi tirado (null = ainda sem snapshot). */
  cursorSnapshot(colecao: Colecao): Promise<number | null>;
  lerEstado(chave: string): Promise<string | null>;
  gravarEstado(chave: string, valor: string): Promise<void>;
  listar(colecao: Colecao, filtro: FiltroLista): Promise<string[]>;
  obter(colecao: Colecao, id: string): Promise<string | null>;
  mesclar(colecao: Colecao, id: string, patch: Doc): Promise<Doc | null>;
  remover(colecao: Colecao, id: string): Promise<void>;
  naoLidas(): Promise<number>;
  buscar(colecao: 'notes' | 'mail_messages', termo: string, limite: number): Promise<string[]>;
  enfileirar(op: Omit<OpFila, 'tentativas' | 'estado' | 'erro'>): Promise<void>;
  proximaOp(): Promise<OpFila | null>;
  concluirOp(opId: string): Promise<void>;
  /** Definitiva remove da fila; senão conta a tentativa e mantém. */
  falharOp(opId: string, erro: string, definitiva: boolean): Promise<void>;
  listarFila(): Promise<OpFila[]>;
  limparFila(): Promise<void>;
  apagarTudo(): Promise<void>;
}
