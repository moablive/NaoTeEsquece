/**
 * Mapeia chamadas da API REST para o banco local: quais GETs são servidos de lá e como cada escrita offline se
 * aplica. O formato devolvido é o da API (o mesmo JSON que o servidor mandou no snapshot/pull).
 */
import type { Armazem, Colecao, Doc, FiltroLista } from './tipos';

export interface LeituraLocal {
  colecao: Colecao;
  filtro: FiltroLista;
  /** Mensagens de e-mail: o banco guarda só 30 dias; página incompleta com rede vai ao servidor. */
  paginada: boolean;
}

function separar(caminho: string): { base: string; q: URLSearchParams } {
  const i = caminho.indexOf('?');
  return { base: i === -1 ? caminho : caminho.slice(0, i), q: new URLSearchParams(i === -1 ? '' : caminho.slice(i + 1)) };
}

export function leituraDe(caminho: string): LeituraLocal | null {
  const { base, q } = separar(caminho);
  const ws = q.get('workspaceId');
  switch (base) {
    case '/tasks':
      return { colecao: 'tasks', filtro: {}, paginada: false };
    case '/groups':
      return { colecao: 'task_groups', filtro: {}, paginada: false };
    case '/notes':
      return { colecao: 'notes', filtro: { workspaceId: ws }, paginada: false };
    case '/note-folders':
      return { colecao: 'note_folders', filtro: { workspaceId: ws }, paginada: false };
    case '/note-workspaces':
      return { colecao: 'note_workspaces', filtro: {}, paginada: false };
    case '/mail/accounts':
      return { colecao: 'mail_accounts', filtro: {}, paginada: false };
    case '/mail/messages':
      return {
        colecao: 'mail_messages',
        paginada: true,
        filtro: {
          accountId: q.get('accountId'),
          folder: q.get('folder'),
          category: q.get('category'),
          unread: q.get('unread') === 'true',
          q: q.get('q'),
          before: q.get('before'),
          limit: q.has('limit') ? Number(q.get('limit')) : 50,
        },
      };
    default:
      return null;
  }
}

/** Lê do banco local. `undefined` = sem snapshot (ou e-mail desligado): quem chamou vai para a rede. */
export async function servirLeitura(
  armazem: Armazem,
  caminho: string,
  online: boolean,
  colecaoAtiva: (c: Colecao) => boolean,
): Promise<unknown> {
  const l = leituraDe(caminho);
  if (!l || !colecaoAtiva(l.colecao)) return undefined;
  if ((await armazem.cursorSnapshot(l.colecao)) === null) return undefined;
  const linhas = await armazem.listar(l.colecao, l.filtro);
  if (l.paginada && online && linhas.length < (l.filtro.limit ?? 50)) return undefined;
  return linhas.map((j) => JSON.parse(j) as Doc);
}

// ---------- escritas ----------

export interface RotaEscrita {
  colecao: Colecao;
  id: string | null;
  tipo: 'criar' | 'editar' | 'apagar' | 'reordenar' | 'ler';
}

const RECURSOS: Array<[string, Colecao]> = [
  ['/tasks', 'tasks'],
  ['/groups', 'task_groups'],
  ['/notes', 'notes'],
  ['/note-folders', 'note_folders'],
  ['/note-workspaces', 'note_workspaces'],
];

/** Escritas que vão com X-Op-Id. Criação não entra na fila offline (a API não aceita id do cliente). */
export function rotaDeEscrita(metodo: string, caminho: string): RotaEscrita | null {
  const { base } = separar(caminho);
  const m = metodo.toUpperCase();
  const lida = /^\/mail\/messages\/([^/]+)\/read$/.exec(base);
  if (lida && m === 'POST') return { colecao: 'mail_messages', id: lida[1] ?? null, tipo: 'ler' };
  for (const [prefixo, colecao] of RECURSOS) {
    if (base === prefixo && m === 'POST') return { colecao, id: null, tipo: 'criar' };
    if (base === `${prefixo}/reorder` && m === 'POST') return { colecao, id: null, tipo: 'reordenar' };
    const r = new RegExp(`^${prefixo}/([^/]+)$`).exec(base);
    if (r && r[1] !== 'reorder' && r[1] !== 'trash' && r[1] !== 'links') {
      if (m === 'PATCH') return { colecao, id: r[1] ?? null, tipo: 'editar' };
      if (m === 'DELETE') return { colecao, id: r[1] ?? null, tipo: 'apagar' };
    }
  }
  return null;
}

export const enfileiravel = (r: RotaEscrita): boolean => r.tipo !== 'criar';

const comoDoc = (v: unknown): Doc | null => (v && typeof v === 'object' && !Array.isArray(v) ? (v as Doc) : null);

/** Aplica no banco local o efeito de uma escrita que ainda não chegou ao servidor. Devolve a resposta otimista. */
export async function aplicarOtimista(armazem: Armazem, r: RotaEscrita, corpo: unknown, agora: string): Promise<unknown> {
  const dados = comoDoc(corpo) ?? {};
  if (r.tipo === 'ler' && r.id) {
    await armazem.mesclar(r.colecao, r.id, { isRead: dados['read'] !== false });
    return { ok: true };
  }
  if (r.tipo === 'editar' && r.id) {
    const patch: Doc = r.colecao === 'notes' ? { ...dados, updatedAt: agora } : dados;
    return (await armazem.mesclar(r.colecao, r.id, patch)) ?? dados;
  }
  if (r.tipo === 'apagar' && r.id) {
    // Nota apagada vai para a lixeira (soft delete); o resto some.
    if (r.colecao === 'notes') await armazem.mesclar('notes', r.id, { deletedAt: agora });
    else await armazem.remover(r.colecao, r.id);
    return undefined;
  }
  return { ok: true };
}

/** Reflete no banco local a resposta de uma escrita que o servidor aceitou (evita ler dado velho antes do pull). */
export async function aplicarResposta(armazem: Armazem, metodo: string, caminho: string, corpo: unknown, resposta: unknown): Promise<void> {
  const r = rotaDeEscrita(metodo, caminho);
  if (!r || (await armazem.cursorSnapshot(r.colecao)) === null) return;
  const doc = comoDoc(resposta);
  switch (r.tipo) {
    case 'criar':
    case 'editar': {
      const id = doc && typeof doc['id'] === 'string' ? doc['id'] : null;
      if (doc && id) await armazem.aplicar([{ colecao: r.colecao, id, op: 'upsert', doc }]);
      return;
    }
    case 'apagar':
      if (!r.id) return;
      if (r.colecao === 'notes') await armazem.mesclar('notes', r.id, { deletedAt: new Date().toISOString() });
      else await armazem.remover(r.colecao, r.id);
      return;
    case 'ler':
      if (r.id) await armazem.mesclar(r.colecao, r.id, { isRead: comoDoc(corpo)?.['read'] !== false });
      return;
    default:
      return;
  }
}
