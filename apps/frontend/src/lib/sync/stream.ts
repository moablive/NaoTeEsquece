/**
 * Canal de avisos `/api/sync/stream` (SSE). Usa fetch em vez de EventSource porque precisa do cabeçalho Authorization.
 * O servidor só diz "mudou"; quem recebe puxa o que mudou. Reconecta sozinho com recuo crescente.
 */

/** Separa o texto SSE em eventos; devolve os eventos completos e o resto ainda incompleto. */
export function lerEventos(buffer: string): { eventos: string[]; resto: string } {
  const partes = buffer.replace(/\r\n/g, '\n').split('\n\n');
  const resto = partes.pop() ?? '';
  const eventos: string[] = [];
  for (const p of partes) {
    const linha = p.split('\n').find((l) => l.startsWith('event:'));
    eventos.push(linha ? linha.slice(6).trim() : 'message');
  }
  return { eventos, resto };
}

export interface OpcoesStream {
  url: string;
  token: () => string | null;
  aoEvento: (nome: string) => void;
  aoEstado: (aberto: boolean) => void;
  /** Substituível nos testes. */
  buscar?: typeof fetch;
}

const RECUO_MIN_MS = 2_000;
const RECUO_MAX_MS = 60_000;

export function abrirStream(o: OpcoesStream): () => void {
  const buscar = o.buscar ?? fetch.bind(globalThis);
  let parar = false;
  let ctl: AbortController | null = null;

  const laco = async (): Promise<void> => {
    let recuo = RECUO_MIN_MS;
    while (!parar) {
      ctl = new AbortController();
      try {
        const token = o.token();
        if (!token) throw new Error('sem sessão');
        const r = await buscar(o.url, { headers: { Authorization: `Bearer ${token}`, Accept: 'text/event-stream' }, signal: ctl.signal });
        if (!r.ok || !r.body) throw new Error(`HTTP ${r.status}`);
        o.aoEstado(true);
        recuo = RECUO_MIN_MS;
        const leitor = r.body.getReader();
        const dec = new TextDecoder();
        let buf = '';
        for (;;) {
          const { done, value } = await leitor.read();
          if (done) break;
          buf += dec.decode(value, { stream: true });
          const { eventos, resto } = lerEventos(buf);
          buf = resto;
          for (const e of eventos) o.aoEvento(e);
        }
      } catch {
        /* queda de rede ou abortado: recua e tenta de novo */
      }
      o.aoEstado(false);
      if (parar) return;
      await new Promise((res) => setTimeout(res, recuo));
      recuo = Math.min(recuo * 2, RECUO_MAX_MS);
    }
  };
  void laco();
  return () => {
    parar = true;
    ctl?.abort();
  };
}
