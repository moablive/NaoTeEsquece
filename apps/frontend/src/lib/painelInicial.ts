/**
 * Painel inicial: a tela que o app abre ao entrar. Fica salvo neste navegador (cada aparelho pode ter o seu).
 * Só vale um painel de módulo contratado; se o salvo saiu do plano, o app abre o primeiro disponível.
 */
import type { ModuloId } from './planos';

export type PainelId = 'list' | 'calendar' | 'kanban' | 'notes' | 'mail' | 'money';

export const PAINEIS: { id: PainelId; nome: string; modulo: ModuloId }[] = [
  { id: 'list', nome: 'Tarefas', modulo: 'tarefas' },
  { id: 'calendar', nome: 'Agenda', modulo: 'tarefas' },
  { id: 'kanban', nome: 'Kanban', modulo: 'tarefas' },
  { id: 'notes', nome: 'Notas', modulo: 'notas' },
  { id: 'mail', nome: 'E-mail', modulo: 'email' },
  { id: 'money', nome: 'Dinheiro', modulo: 'dinheiro' },
];

export const PAINEL_PADRAO: PainelId = 'calendar';
const CHAVE = 'nte.painel.inicial';

export function lerPainelInicial(): PainelId {
  try {
    const v = localStorage.getItem(CHAVE);
    return PAINEIS.some((p) => p.id === v) ? (v as PainelId) : PAINEL_PADRAO;
  } catch {
    return PAINEL_PADRAO;
  }
}

export function gravarPainelInicial(id: PainelId): void {
  try {
    localStorage.setItem(CHAVE, id);
  } catch {
    /* sem armazenamento: vale só até recarregar */
  }
}
