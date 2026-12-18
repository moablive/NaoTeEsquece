<script setup lang="ts">
import { onMounted, ref } from 'vue';
import { CloudArrowDownIcon } from '@heroicons/vue/24/outline';
import { listarCache, limparCacheOffline, type RespostaSalva } from '@/lib/cacheOffline';

const ROTULOS: Array<[string, string]> = [
  ['/tasks', 'Tarefas'],
  ['/reminders', 'Lembretes'],
  ['/notes', 'Notas'],
  ['/note-folders', 'Pastas de notas'],
  ['/calendars', 'Calendários'],
];

const registros = ref<RespostaSalva[]>([]);
const limpando = ref(false);
// A casca (abrir o app sem rede) depende do service worker; no app de janela própria do Mac ele pode não existir.
const cascaOffline = ref('serviceWorker' in navigator && !!navigator.serviceWorker.controller);

const tamanho = (b: number): string => (b < 1024 * 1024 ? `${Math.max(1, Math.round(b / 1024))} KB` : `${(b / 1024 / 1024).toFixed(1)} MB`);
const quando = (ms: number): string => new Date(ms).toLocaleString('pt-BR', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' });

const contar = (dados: unknown): number => (Array.isArray(dados) ? dados.length : dados && typeof dados === 'object' ? 1 : 0);

function resumo() {
  return ROTULOS.map(([prefixo, nome]) => {
    const deste = registros.value.filter((r) => r.caminho.split('?')[0] === prefixo);
    return {
      nome,
      itens: deste.reduce((s, r) => s + contar(r.dados), 0),
      salvoEm: deste.length ? Math.max(...deste.map((r) => r.salvoEm)) : null,
    };
  }).filter((l) => l.salvoEm !== null);
}

const total = () => registros.value.reduce((s, r) => s + r.bytes, 0);

async function carregar() {
  registros.value = await listarCache();
}

async function limpar() {
  limpando.value = true;
  await limparCacheOffline(true);
  await carregar();
  limpando.value = false;
}

onMounted(carregar);
</script>

<template>
  <section class="mb-6">
    <h3 class="text-[11px] font-bold text-[var(--muted)] uppercase tracking-wider mb-2 flex items-center gap-1">
      <CloudArrowDownIcon class="w-4 h-4" /> Offline
    </h3>
    <div class="bg-[var(--bg)] rounded-xl divide-y divide-[var(--border)]">
      <div v-if="!resumo().length" class="px-4 py-3 text-[12px] text-[var(--muted)]">
        Nada salvo ainda. Navegue pelo Todo e pelas Notas com internet e os dados ficam guardados neste aparelho.
      </div>
      <div v-for="l in resumo()" :key="l.nome" class="flex items-center justify-between px-4 py-2.5">
        <p class="text-[14px] text-[var(--text)]">{{ l.nome }} <span class="text-[var(--muted)]">· {{ l.itens }}</span></p>
        <p class="text-[12px] text-[var(--muted)]">{{ quando(l.salvoEm!) }}</p>
      </div>
      <div class="px-4 py-2.5 text-[12px] text-[var(--muted)]">
        Abrir o app sem internet: <b :class="cascaOffline ? 'text-emerald-400' : 'text-[#ffd60a]'">{{ cascaOffline ? 'ativo' : 'indisponível neste aparelho/navegador' }}</b>
      </div>
      <div class="flex items-center justify-between gap-3 px-4 py-3">
        <p class="text-[12px] text-[var(--muted)]">
          Ocupa {{ tamanho(total()) }}. O e-mail offline é opcional (veja Sincronização); Money não fica offline. Sair da conta apaga tudo.
        </p>
        <button
          type="button"
          class="shrink-0 px-3 py-1.5 rounded-lg border border-[var(--border)] text-[13px] text-[var(--text)] disabled:opacity-60"
          :disabled="limpando || !registros.length"
          @click="limpar"
        >
          Limpar
        </button>
      </div>
    </div>
  </section>
</template>
