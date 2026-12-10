<script setup lang="ts">
import { computed } from 'vue';
import { estadoOffline } from '@/lib/cacheOffline';

const quando = computed(() =>
  estadoOffline.dadosDe
    ? new Date(estadoOffline.dadosDe).toLocaleString('pt-BR', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' })
    : null,
);
</script>

<template>
  <div
    v-if="estadoOffline.offline"
    class="fixed top-0 inset-x-0 z-[60] bg-[#ffd60a] text-[#13203b] text-[13px] font-semibold text-center px-3 py-1.5"
    role="status"
  >
    Sem conexão. Mostrando os dados salvos<template v-if="quando"> em {{ quando }}</template>; alterações precisam de internet.
  </div>
</template>
