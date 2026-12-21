<script setup lang="ts">
import { computed, ref } from 'vue';
import { useVersionCheck } from '@/composables/useVersionCheck';

// `embutido`: dentro da barra inferior do dashboard (junto da engrenagem e do Sair), sem posição fixa.
const props = defineProps<{ embutido?: boolean }>();

// Injetadas pelo docker-compose como build-arg, a partir do APP_VERSION do .env
// (arquivo VERSION + scripts/bump-version.mjs).
const version = import.meta.env.VITE_APP_VERSION || '0.0.0';
const buildDate = import.meta.env.VITE_APP_BUILD_DATE || '';

const title = computed(() => {
  if (!buildDate) return `Não Te Esquece v${version}`;
  const d = new Date(buildDate);
  const stamp = Number.isNaN(d.getTime())
    ? buildDate
    : d.toLocaleString('pt-BR', { timeZone: 'America/Sao_Paulo' });
  return `Não Te Esquece v${version} — build de ${stamp}`;
});
// Recarga forçada (20/11/2026, pedido do dono: todo PWA com o botão de recarregar e a versão à vista). O app instalado
// não tem o botão de recarregar do navegador: o botão ao lado da versão atualiza o service worker, esvazia os caches do app e
// recarrega a página, que volta do servidor na versão que está no ar.
// O mesmo botão vira "Atualizar" quando há deploy novo no ar (padrão da Sul Alimentos): sem aviso flutuante, o botão só
// muda de cara quando existe atualização.
const { versaoNova } = useVersionCheck();
const recarregando = ref(false);
async function recarregar() {
  if (recarregando.value) return;
  recarregando.value = true;
  try {
    const registro = await navigator.serviceWorker?.getRegistration();
    await registro?.update();
  } catch {
    /* sem service worker, ou bloqueado: segue para a recarga */
  }
  try {
    const nomes = await caches.keys();
    await Promise.all(nomes.map((n) => caches.delete(n)));
  } catch {
    /* sem Cache Storage (aba privada, http): segue para a recarga */
  }
  window.location.reload();
}
</script>

<template>
  <!-- O rodapé técnico do app, em toda tela: o botão que força a recarga e, ao lado, a versão que está rodando
       (o mesmo par do app da Sul Alimentos). -->
  <div :class="props.embutido ? 'flex select-none items-center gap-1.5' : 'fixed bottom-2 right-2 z-[9999] flex select-none items-center gap-1.5'">
    <button
      type="button"
      class="pointer-events-auto inline-flex items-center gap-1 rounded-md px-2 py-0.5 font-mono
             text-[11px] leading-none backdrop-blur-sm transition-colors disabled:cursor-wait disabled:opacity-70"
      :class="versaoNova ? 'bg-brand-500 text-white font-semibold hover:bg-brand-600' : 'bg-slate-900/70 text-slate-300 hover:text-white'"
      :title="versaoNova ? `A v${versaoNova} já está no ar. Atualize para carregar a versão mais recente.` : 'Atualiza o service worker, descarta o cache do app e recarrega a página na versão que está no ar'"
      :disabled="recarregando"
      :aria-busy="recarregando"
      @click="recarregar"
    >
      <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" class="h-3 w-3 shrink-0" :class="{ 'animate-spin': recarregando }" aria-hidden="true"><path d="M21 12a9 9 0 1 1-3.5-7.1" /><polyline points="21 3 21 9 15 9" /></svg>
      {{ recarregando ? 'Recarregando…' : versaoNova ? 'Atualizar' : 'Reload' }}
    </button>
    <span
      class="pointer-events-auto cursor-default rounded-md bg-slate-900/70 text-slate-300 px-2 py-0.5 font-mono text-[11px]
             leading-none backdrop-blur-sm"
      :title="title"
    >
      v{{ version }}
    </span>
  </div>
</template>
