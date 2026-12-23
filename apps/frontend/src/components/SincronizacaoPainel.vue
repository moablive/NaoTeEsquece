<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import { ArrowPathIcon } from '@heroicons/vue/24/outline';
import { appInstalado, limparCacheOffline, listarCache } from '@/lib/cacheOffline';
import { estadoSync } from '@/lib/sync/estado';
import { alternarEmailOffline, sincronizarAgora } from '@/lib/sync';

const quando = computed(() =>
  estadoSync.ultimaSync
    ? new Date(estadoSync.ultimaSync).toLocaleString('pt-BR', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit' })
    : 'ainda não'
);
// Money (e o resto das telas) guarda a última resposta no aparelho; Todo, Notas e e-mail ficam no banco local.
const bytesGuardados = ref(0);
const limpando = ref(false);
// Abrir o app sem rede depende do service worker; no app de janela própria do Mac ele pode não existir.
const cascaOffline = 'serviceWorker' in navigator && !!navigator.serviceWorker.controller;
const tamanho = (b: number): string => (b < 1024 * 1024 ? `${Math.max(1, Math.round(b / 1024))} KB` : `${(b / 1024 / 1024).toFixed(1)} MB`);
async function carregarGuardado() {
  bytesGuardados.value = (await listarCache()).reduce((s, r) => s + r.bytes, 0);
}
async function limparGuardado() {
  limpando.value = true;
  await limparCacheOffline(true);
  await carregarGuardado();
  limpando.value = false;
}
onMounted(carregarGuardado);

const situacao = computed(() => {
  if (estadoSync.banco === 'indisponivel') return 'Banco local indisponível neste navegador (ou aberto em outra aba). Os dados vêm só da rede.';
  if (estadoSync.banco === 'iniciando') return 'Abrindo o banco local…';
  return estadoSync.streamAberto ? 'Sincronizando em tempo real.' : 'Sincronizando a cada minuto (canal de avisos desconectado).';
});
</script>

<template>
  <section class="mb-6">
    <h3 class="text-[11px] font-bold text-[var(--muted)] uppercase tracking-wider mb-2 flex items-center gap-1">
      <ArrowPathIcon class="w-4 h-4" /> Dados neste aparelho
    </h3>
    <div class="bg-[var(--bg)] rounded-xl divide-y divide-[var(--border)]">
      <div class="px-4 py-2.5 text-[12px] text-[var(--muted)]">{{ situacao }}</div>
      <div class="flex items-center justify-between px-4 py-2.5">
        <p class="text-[14px] text-[var(--text)]">Última sincronização</p>
        <p class="text-[12px] text-[var(--muted)]">{{ quando }}</p>
      </div>
      <div class="flex items-center justify-between px-4 py-2.5">
        <p class="text-[14px] text-[var(--text)]">Alterações aguardando envio</p>
        <p class="text-[12px]" :class="estadoSync.pendentes ? 'text-[#ffd60a]' : 'text-[var(--muted)]'">{{ estadoSync.pendentes }}</p>
      </div>
      <div class="px-4 py-2.5 text-[12px] text-[var(--muted)]">
        Todo e Notas ficam no banco do aparelho, e o Money guarda a última consulta{{ appInstalado() ? '' : ' (só no app instalado)' }}. O app abre e
        mostra tudo sem internet ({{ cascaOffline ? 'ativo' : 'indisponível neste navegador' }}); alterações do Money precisam de internet.
        Ocupa {{ tamanho(bytesGuardados) }} fora o banco local. Sair da conta apaga tudo.
      </div>
      <div v-if="estadoSync.erro" class="px-4 py-2.5 text-[12px] text-red-400">Último erro: {{ estadoSync.erro }}</div>
      <div v-for="(d, i) in estadoSync.descartadas" :key="i" class="px-4 py-2.5 text-[12px] text-red-400">
        Descartada pelo servidor: {{ d }}
      </div>
      <div class="flex items-center justify-between gap-3 px-4 py-3">
        <div>
          <p class="text-[14px] text-[var(--text)]">E-mail offline neste aparelho</p>
          <p class="text-[12px] text-[var(--muted)]">Guarda só remetente, assunto e prévia dos últimos 30 dias. O texto da mensagem sempre vem da internet.</p>
        </div>
        <input
          type="checkbox"
          class="shrink-0 w-5 h-5"
          :checked="estadoSync.emailOffline"
          :disabled="estadoSync.banco !== 'ativo'"
          @change="alternarEmailOffline(($event.target as HTMLInputElement).checked)"
        />
      </div>
      <div class="flex items-center justify-end gap-2 px-4 py-3">
        <button
          type="button"
          class="px-3 py-1.5 rounded-lg border border-[var(--border)] text-[13px] text-[var(--text)] disabled:opacity-60"
          :disabled="limpando || !bytesGuardados"
          @click="limparGuardado"
        >
          Limpar consultas
        </button>
        <button
          type="button"
          class="px-3 py-1.5 rounded-lg border border-[var(--border)] text-[13px] text-[var(--text)] disabled:opacity-60"
          :disabled="estadoSync.sincronizando || estadoSync.banco !== 'ativo'"
          @click="sincronizarAgora()"
        >
          {{ estadoSync.sincronizando ? 'Sincronizando…' : 'Sincronizar agora' }}
        </button>
      </div>
    </div>
  </section>
</template>
