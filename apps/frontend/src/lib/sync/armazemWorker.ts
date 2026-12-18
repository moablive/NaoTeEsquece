import type { Armazem } from './tipos';

interface Resposta {
  id: number;
  ok: boolean;
  valor?: unknown;
  erro?: string;
}

export interface ArmazemRemoto {
  armazem: Armazem;
  /** Apaga o arquivo do banco (logout) e encerra o Worker. */
  apagar(): Promise<void>;
  encerrar(): void;
}

/** Abre o Worker e o banco `nome`. Rejeita se o navegador não oferece OPFS ou se outra aba já tem o banco aberto. */
export async function abrirArmazemWorker(nome: string): Promise<ArmazemRemoto> {
  if (typeof Worker === 'undefined' || !navigator.storage?.getDirectory) throw new Error('OPFS indisponível');
  const worker = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' });
  const pendentes = new Map<number, { ok: (v: unknown) => void; falha: (e: Error) => void }>();
  let seq = 0;
  worker.onmessage = (e: MessageEvent<Resposta>) => {
    const p = pendentes.get(e.data.id);
    if (!p) return;
    pendentes.delete(e.data.id);
    if (e.data.ok) p.ok(e.data.valor);
    else p.falha(new Error(e.data.erro ?? 'erro no banco local'));
  };
  worker.onerror = (e) => {
    for (const p of pendentes.values()) p.falha(new Error(e.message || 'Worker do banco falhou'));
    pendentes.clear();
  };
  const chamar = (metodo: string, args: unknown[]): Promise<unknown> =>
    new Promise((ok, falha) => {
      const id = ++seq;
      pendentes.set(id, { ok, falha });
      worker.postMessage({ id, metodo, args });
    });

  try {
    await chamar('__abrir', [nome]);
  } catch (e) {
    worker.terminate();
    throw e;
  }
  // `then` precisa ser undefined: senão `await` no Proxy trataria o objeto como Promise.
  const armazem = new Proxy({} as Armazem, {
    get: (_, prop) => (prop === 'then' || typeof prop !== 'string' ? undefined : (...args: unknown[]) => chamar(prop, args)),
  });
  return {
    armazem,
    apagar: async () => {
      await chamar('__apagar', []).catch(() => undefined);
      worker.terminate();
    },
    encerrar: () => worker.terminate(),
  };
}

/** Logout sem banco aberto (ex.: página recarregada antes de iniciar): remove os arquivos do OPFS direto. */
export async function apagarArquivosOpfs(): Promise<void> {
  try {
    const raiz = await navigator.storage.getDirectory();
    await raiz.removeEntry('nte-sync', { recursive: true });
  } catch {
    /* nada a apagar, ou em uso por outra aba */
  }
}
