/**
 * Ponte entre o api client e o sincronismo. O client só conhece esta interface (sem importar o SQLite): enquanto
 * `ponte.atual` é null — banco local indisponível ou ainda abrindo — tudo segue como antes, pela rede.
 */
export interface ResultadoFila {
  resultado: unknown;
}

export interface Ponte {
  /** Listagem servida do banco local; `undefined` = não sabe responder (vai para a rede). */
  servirLeitura(caminho: string, online: boolean): Promise<unknown>;
  /** `X-Op-Id` para a escrita, se a rota é uma das sincronizadas. */
  opIdPara(metodo: string, caminho: string): string | null;
  /** Escrita que não saiu (sem rede): guarda na fila, aplica no banco local e devolve a resposta otimista. */
  enfileirar(metodo: string, caminho: string, corpo: unknown, opId: string): Promise<ResultadoFila | null>;
  /** Escrita que o servidor aceitou: reflete a resposta no banco local. */
  aposEscrita(metodo: string, caminho: string, corpo: unknown, resposta: unknown): Promise<void>;
  /** Pede uma rodada de sincronização (com intervalo mínimo entre pedidos). */
  agendarAtualizacao(): void;
}

export const ponte: { atual: Ponte | null } = { atual: null };
