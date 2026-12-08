import { defineStore } from 'pinia';
import { api } from '@/api/client';
import type { ModuloId } from '@/lib/planos';

/**
 * Módulos que a conta contratou (`GET /user/modulos`). Tarefas, Agenda e Kanban são um módulo só (`tarefas`).
 * A API recusa as rotas dos módulos que faltam; aqui a tela só esconde o que não vale.
 */
export const useModulosStore = defineStore('modulos', {
  state: () => ({
    lista: [] as ModuloId[],
    carregado: false,
  }),
  getters: {
    tem: (s) => (m: ModuloId) => s.lista.includes(m),
    semPlano: (s) => s.carregado && s.lista.length === 0,
  },
  actions: {
    async carregar() {
      try {
        const r = await api.get<{ modulos: ModuloId[] }>('/user/modulos');
        this.lista = r.modulos ?? [];
      } catch {
        // Sem resposta, não fecha a tela por engano: a API continua recusando o que a conta não tem.
        this.lista = ['tarefas', 'notas', 'email', 'dinheiro'];
      } finally {
        this.carregado = true;
      }
    },
  },
});
