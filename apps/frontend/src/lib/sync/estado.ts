import { reactive } from 'vue';

/** O que a interface mostra do sincronismo (faixa e painel das Configurações). */
export const estadoSync = reactive({
  /** 'iniciando' até o banco abrir; 'indisponivel' = sem OPFS/Worker (ou outra aba com o banco): segue só com a rede. */
  banco: 'iniciando' as 'iniciando' | 'ativo' | 'indisponivel',
  sincronizando: false,
  ultimaSync: null as number | null,
  pendentes: 0,
  /** Último erro de rede/servidor do ciclo (some no próximo ciclo bem-sucedido). */
  erro: null as string | null,
  /** Escritas da fila que o servidor recusou (4xx): foram descartadas e a coleção foi baixada de novo. */
  descartadas: [] as string[],
  emailOffline: false,
  streamAberto: false,
});
