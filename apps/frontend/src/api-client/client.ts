import { cacheavel, estadoOffline, lerResposta, salvarResposta } from '../lib/cacheOffline';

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

async function request<T>(method: string, path: string, body?: unknown, isRetry = false): Promise<T> {
  const headers: Record<string, string> = {};
  if (body !== undefined) headers['Content-Type'] = 'application/json';

  const token = apiOptions.getToken();
  if (token) headers.Authorization = `Bearer ${token}`;

  let res: Response;
  try {
    res = await fetch(`${apiOptions.baseUrl}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch (erro) {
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
    return request<T>(method, path, body, true);
  }

  if (res.status === 401) {
    apiOptions.onUnauthorized();
    throw new ApiError(401, await safeJson(res));
  }
  if (!res.ok) throw new ApiError(res.status, await safeJson(res));
  if (res.status === 204) return undefined as T;
  const dados = (await res.json()) as T;
  if (method === 'GET') void salvarResposta(path, dados);
  return dados;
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
