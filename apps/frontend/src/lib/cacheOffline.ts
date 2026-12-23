import { reactive } from 'vue';

/**
 * Cache offline dos dados de leitura (IndexedDB), por conta.
 *
 * Entram Todo e Notas (tarefas, lembretes, notas, calendário e preferências) em
 * qualquer lugar e, no app instalado (desktop, Android ou PWA), também o Money
 * (23/12/2026, pedido do dono: o app guarda os dados no aparelho como o da Sul
 * Alimentos). Dado financeiro nunca fica numa aba comum do navegador. E-mail
 * tem banco próprio (lib/sync). O cache vale para GET: com a rede
 * fora, `request()` devolve a última resposta salva; escrita offline falha com
 * mensagem clara (a fila de edição offline é só das rotas do lib/sync).
 *
 * O escopo é o e-mail do JWT: outra conta no mesmo aparelho nunca lê o cache
 * da anterior, e o logout apaga tudo.
 */

const BANCO = 'nte-offline';
const TABELA = 'respostas';

/** Prefixos de rota (sem querystring) que podem ficar no aparelho. */
const PREFIXOS_OFFLINE = [
  '/tasks',
  '/reminders',
  '/notes',
  '/note-folders',
  '/note-workspaces',
  '/note-reminders',
  '/calendars',
  '/groups',
  '/prefs',
  '/user/plano',
  '/user/modulos',
  '/users/me/settings',
];

/** Money: só no app instalado. Cada prefixo é uma rota GET que a tela do Dinheiro usa. */
const PREFIXOS_MONEY = [
  '/accounts',
  '/categories',
  '/dashboard',
  '/empresas',
  '/investments',
  '/loans',
  '/subscriptions',
  '/transactions',
  '/voice-entries',
  '/integrations/moneyapp',
];

/** O sistema está instalado aqui (app do computador ou PWA na tela de início), e não numa aba do navegador? */
export function appInstalado(): boolean {
  if (typeof window === 'undefined') return false;
  return (
    '__TAURI_INTERNALS__' in window ||
    window.matchMedia?.('(display-mode: standalone)').matches === true ||
    (navigator as Navigator & { standalone?: boolean }).standalone === true
  );
}

export interface RespostaSalva {
  chave: string;
  escopo: string;
  caminho: string;
  dados: unknown;
  salvoEm: number;
  bytes: number;
}

/** Estado lido pela interface: faixa "offline" e o painel das Configurações. */
export const estadoOffline = reactive({
  /** Última chamada falhou por falta de rede e foi atendida (ou não) pelo cache. */
  offline: typeof navigator !== 'undefined' ? !navigator.onLine : false,
  /** Quando os dados mostrados foram salvos, se vieram do cache. */
  dadosDe: null as number | null,
});

export const cacheavel = (caminho: string): boolean => {
  const base = caminho.split('?')[0] ?? '';
  const casa = (p: string): boolean => base === p || base.startsWith(`${p}/`);
  return PREFIXOS_OFFLINE.some(casa) || (appInstalado() && PREFIXOS_MONEY.some(casa));
};

let escopoAtual: () => string | null = () => null;
export const definirEscopoDoCache = (fn: () => string | null): void => {
  escopoAtual = fn;
};

let abertura: Promise<IDBDatabase> | null = null;
function abrir(): Promise<IDBDatabase> {
  abertura ??= new Promise((resolve, reject) => {
    const req = indexedDB.open(BANCO, 1);
    req.onupgradeneeded = () => {
      const store = req.result.createObjectStore(TABELA, { keyPath: 'chave' });
      store.createIndex('escopo', 'escopo');
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
  return abertura;
}

async function tx<T>(modo: IDBTransactionMode, fn: (s: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await abrir();
  return new Promise((resolve, reject) => {
    const req = fn(db.transaction(TABELA, modo).objectStore(TABELA));
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

const chaveDe = (escopo: string, caminho: string): string => `${escopo}|${caminho}`;

/** Guarda a resposta de um GET. Falha de storage nunca derruba a chamada. */
export async function salvarResposta(caminho: string, dados: unknown): Promise<void> {
  const escopo = escopoAtual();
  if (!escopo || !cacheavel(caminho)) return;
  try {
    const texto = JSON.stringify(dados) ?? '';
    const registro: RespostaSalva = {
      chave: chaveDe(escopo, caminho),
      escopo,
      caminho,
      dados,
      salvoEm: Date.now(),
      bytes: texto.length,
    };
    await tx('readwrite', (s) => s.put(registro));
  } catch {
    /* sem IndexedDB (aba privada) ou cota cheia: segue só com a rede */
  }
}

export async function lerResposta(caminho: string): Promise<RespostaSalva | null> {
  const escopo = escopoAtual();
  if (!escopo || !cacheavel(caminho)) return null;
  try {
    return ((await tx('readonly', (s) => s.get(chaveDe(escopo, caminho)))) as RespostaSalva | undefined) ?? null;
  } catch {
    return null;
  }
}

/** Tudo o que está guardado para a conta atual (painel das Configurações). */
export async function listarCache(): Promise<RespostaSalva[]> {
  const escopo = escopoAtual();
  if (!escopo) return [];
  try {
    return (await tx('readonly', (s) => s.index('escopo').getAll(escopo))) as RespostaSalva[];
  } catch {
    return [];
  }
}

/** Apaga o cache. Sem `soDaConta`, apaga o de todas as contas (logout). */
export async function limparCacheOffline(soDaConta = false): Promise<void> {
  try {
    const db = await abrir();
    const escopo = escopoAtual();
    await new Promise<void>((resolve, reject) => {
      const store = db.transaction(TABELA, 'readwrite').objectStore(TABELA);
      if (soDaConta && escopo) {
        const cur = store.index('escopo').openCursor(IDBKeyRange.only(escopo));
        cur.onsuccess = () => {
          const c = cur.result;
          if (c) {
            c.delete();
            c.continue();
          } else resolve();
        };
        cur.onerror = () => reject(cur.error);
      } else {
        const r = store.clear();
        r.onsuccess = () => resolve();
        r.onerror = () => reject(r.error);
      }
    });
  } catch {
    /* nada a apagar */
  }
  estadoOffline.dadosDe = null;
}

if (typeof window !== 'undefined') {
  window.addEventListener('online', () => {
    estadoOffline.offline = false;
    estadoOffline.dadosDe = null;
  });
  window.addEventListener('offline', () => {
    estadoOffline.offline = true;
  });
}
