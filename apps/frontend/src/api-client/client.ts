import { cacheavel, estadoOffline, lerResposta, salvarResposta } from '../lib/cacheOffline';
import { ponte } from '../lib/sync/ponte';

export class ApiError extends Error {
  constructor(public status: number, public body: unknown) {
    super(`HTTP ${status}`);
  }
}

export interface ApiOptions {
  baseUrl: string;
  getToken: () => string | null;
  onUnauthorized: () => void;
  /**
   * Optional. Called on 401 before triggering `onUnauthorized`. Should attempt
   * to refresh the auth token (typically via LoginHub `/auth/refresh`) and
   * return `true` when a new token was acquired — the failed request will be
   * retried transparently. Return `false` to give up and let `onUnauthorized`
   * run.
   *
   * Concurrent 401s are coordinated: only one refresh fires at a time and all
   * waiting requests share its result.
   */
  tryRefresh?: () => Promise<boolean>;
}

export const apiOptions: ApiOptions = {
  baseUrl: '/api',
  getToken: () => null,
  onUnauthorized: () => {},
};

export function setupApi(options: Partial<ApiOptions>) {
  Object.assign(apiOptions, options);
}

// Single-flight coordination: when multiple requests get 401 simultaneously,
// only ONE refresh is triggered — the others wait for its outcome.
let refreshInFlight: Promise<boolean> | null = null;

async function attemptRefresh(): Promise<boolean> {
  if (!apiOptions.tryRefresh) return false;
  if (!refreshInFlight) {
    refreshInFlight = apiOptions.tryRefresh().finally(() => { refreshInFlight = null; });
  }
  return refreshInFlight;
}

async function request<T>(method: string, path: string, body?: unknown, isRetry = false, opIdDaEscrita: string | null = null): Promise<T> {
  const headers: Record<string, string> = {};
  if (body !== undefined) headers['Content-Type'] = 'application/json';

  const token = apiOptions.getToken();
  if (token) headers.Authorization = `Bearer ${token}`;

  // Banco local (SQLite): listagens sincronizadas saem de lá; o motor atualiza em segundo plano.
  if (method === 'GET' && !isRetry && ponte.atual) {
    const local = await ponte.atual.servirLeitura(path, navigator.onLine).catch(() => undefined);
    if (local !== undefined) {
      ponte.atual.agendarAtualizacao();
      return local as T;
    }
  }
  // Escrita das rotas sincronizadas leva um id de operação: reenviar (fila offline, nova tentativa) não duplica.
  const opId = opIdDaEscrita ?? (method === 'GET' ? null : (ponte.atual?.opIdPara(method, path) ?? null));
  if (opId) headers['X-Op-Id'] = opId;

  let res: Response;
  try {
    if (opId && !navigator.onLine) throw new TypeError('sem rede');
    res = await fetch(`${apiOptions.baseUrl}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch (erro) {
    if (opId && ponte.atual) {
      // Sem rede: a escrita vai para a fila (aplicada na hora no banco local) e sai quando a conexão voltar.
      const guardada = await ponte.atual.enfileirar(method, path, body, opId).catch(() => null);
      if (guardada) return guardada.resultado as T;
    }
    // fetch só rejeita sem resposta (rede fora). Leitura volta do cache offline;
    // escrita avisa em vez de parecer que salvou.
    if (method === 'GET' && cacheavel(path)) {
      const salvo = await lerResposta(path);
      if (salvo) {
        estadoOffline.offline = true;
        estadoOffline.dadosDe = estadoOffline.dadosDe ? Math.min(estadoOffline.dadosDe, salvo.salvoEm) : salvo.salvoEm;
        return salvo.dados as T;
      }
    }
    if (method !== 'GET') throw new Error('Sem conexão: esta ação precisa de internet.');
    throw erro;
  }
  if (estadoOffline.offline && navigator.onLine) estadoOffline.offline = false;

  if (res.status === 401 && !isRetry && (await attemptRefresh())) {
    // Token foi renovado — reexecuta a chamada original com o token novo.
    return request<T>(method, path, body, true, opId);
  }

  if (res.status === 401) {
    apiOptions.onUnauthorized();
    throw new ApiError(401, await safeJson(res));
  }
  if (!res.ok) throw new ApiError(res.status, await safeJson(res));
  if (res.status === 204) {
    if (method !== 'GET') void ponte.atual?.aposEscrita(method, path, body, undefined);
    return undefined as T;
  }
  const dados = (await res.json()) as T;
  if (method === 'GET') void salvarResposta(path, dados);
  else void ponte.atual?.aposEscrita(method, path, body, dados);
  return dados;
}

export interface RespostaBruta {
  status: number;
  corpo: unknown;
}

/**
 * Chamada sem tratamento de erro HTTP, para o motor de sincronização: devolve o status (inclusive 4xx/5xx) e só
 * rejeita sem resposta (rede fora). Renova a sessão em 401 como o resto do client. Não passa pelo banco local.
 */
export async function chamarBruto(method: string, path: string, body: unknown, opId?: string, isRetry = false): Promise<RespostaBruta> {
  const headers: Record<string, string> = {};
  if (body !== null && body !== undefined) headers['Content-Type'] = 'application/json';
  const token = apiOptions.getToken();
  if (token) headers.Authorization = `Bearer ${token}`;
  if (opId) headers['X-Op-Id'] = opId;
  const res = await fetch(`${apiOptions.baseUrl}${path}`, {
    method,
    headers,
    body: body === null || body === undefined ? undefined : JSON.stringify(body),
  });
  if (res.status === 401 && !isRetry && (await attemptRefresh())) return chamarBruto(method, path, body, opId, true);
  return { status: res.status, corpo: res.status === 204 ? null : await safeJson(res) };
}

async function requestBlob(path: string, isRetry = false): Promise<Blob> {
  const headers: Record<string, string> = {};
  const token = apiOptions.getToken();
  if (token) headers.Authorization = `Bearer ${token}`;

  const res = await fetch(`${apiOptions.baseUrl}${path}`, { headers });

  if (res.status === 401 && !isRetry && (await attemptRefresh())) {
    return requestBlob(path, true);
  }

  if (res.status === 401) {
    apiOptions.onUnauthorized();
    throw new ApiError(401, await safeJson(res));
  }
  if (!res.ok) throw new ApiError(res.status, await safeJson(res));
  return res.blob();
}

async function safeJson(res: Response): Promise<unknown> {
  try {
    return await res.json();
  } catch {
    return null;
  }
}

export const api = {
  get:    <T>(p: string)                  => request<T>('GET',    p),
  getBlob:      (p: string)               => requestBlob(p),
  post:   <T>(p: string, body?: unknown)  => request<T>('POST',   p, body),
  put:    <T>(p: string, body?: unknown)  => request<T>('PUT',    p, body),
  patch:  <T>(p: string, body?: unknown)  => request<T>('PATCH',  p, body),
  delete: <T>(p: string)                  => request<T>('DELETE', p),
};

/** Reads a File or Blob into the base64 payload our `receiptSchema` expects. */
export function fileToBase64(file: Blob): Promise<{ base64: string; mimeType: string }> {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onerror = () => reject(r.error);
    r.onload = () => {
      const result = String(r.result);
      const comma = result.indexOf(',');
      resolve({ mimeType: file.type, base64: comma >= 0 ? result.slice(comma + 1) : result });
    };
    r.readAsDataURL(file);
  });
}
