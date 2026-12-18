<script setup lang="ts">
import { computed } from 'vue';
import { estadoSync } from '@/lib/sync/estado';

const visivel = computed(() => estadoSync.pendentes > 0 || estadoSync.descartadas.length > 0);
const fechar = (): void => {
  estadoSync.descartadas.splice(0);
};
</script>

<template>
  <div
    v-if="visivel"
    class="fixed bottom-3 left-1/2 -translate-x-1/2 z-[60] bg-[#13203b] text-white text-[13px] rounded-full px-4 py-1.5 shadow-lg flex items-center gap-3"
    role="status"
  >
    <span v-if="estadoSync.pendentes">{{ estadoSync.pendentes }} alteraç{{ estadoSync.pendentes > 1 ? 'ões' : 'ão' }} aguardando envio</span>
    <span v-if="estadoSync.descartadas.length" class="text-[#ffd60a]">{{ estadoSync.descartadas.length }} recusada(s) pelo servidor</span>
    <button v-if="estadoSync.descartadas.length" type="button" class="underline" @click="fechar">ok</button>
  </div>
</template>
