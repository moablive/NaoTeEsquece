import { ref } from 'vue';
import { api } from '@/api-client/client';

/**
 * O Hermes do app é só do dono: o backend responde 200 no ping para ele e 404/401 para todo o resto. O menu é
 * conveniência; a trava de verdade é a do backend (`require_dono`).
 */
export const hermesDisponivel = ref(false);
let consultado = false;

export async function verificarHermes(): Promise<void> {
  if (consultado) return;
  consultado = true;
  try {
    await api.get('/hermes/ping');
    hermesDisponivel.value = true;
  } catch {
    hermesDisponivel.value = false;
  }
}

/** Logout: a próxima conta consulta de novo. */
export function esquecerHermes(): void {
  consultado = false;
  hermesDisponivel.value = false;
}
