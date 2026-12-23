<script setup lang="ts">
import { computed } from 'vue';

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
// Sem botão de recarregar (23/12/2026, pedido do dono): o app é instalável e o aviso de versão nova
// (AvisoVersaoNova) é quem atualiza. Aqui fica só a versão que está rodando.
</script>

<template>
  <!-- O rodapé técnico do app, em toda tela: a versão que está rodando. -->
  <div :class="props.embutido ? 'flex select-none items-center gap-1.5' : 'fixed bottom-2 right-2 z-[9999] flex select-none items-center gap-1.5'">
    <span
      class="pointer-events-auto cursor-default rounded-md bg-slate-900/70 text-slate-300 px-2 py-0.5 font-mono text-[11px]
             leading-none backdrop-blur-sm"
      :title="title"
    >
      v{{ version }}
    </span>
  </div>
</template>
