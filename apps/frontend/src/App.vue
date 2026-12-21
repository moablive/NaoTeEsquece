<template>
  <router-view />
  <!-- Vive aqui, e nao dentro de um layout: o /login nao compartilha layout
       com o resto do app, e era justamente ele que caia no alert() do
       navegador. -->
  <ConfirmDialog />

  <!-- Fora do router-view de proposito: sobrevivem a troca de rota. -->
  <!-- No dashboard o par Reload/versão mora dentro da barra inferior (BarraPerfil). -->
  <VersionBadge v-if="route.name !== 'dashboard' && !paginaPublica" />
  <!-- Oferta de instalar o PWA — no topo, para não disputar o rodapé com o
       aviso de versão quando os dois caírem na mesma carga. -->
  <OfflineBanner />
  <SyncBanner />
  <InstallBanner v-if="!paginaPublica" />
  <AvisoVersaoNova />
</template>

<script setup lang="ts">
import { computed, watch } from 'vue';
import { useRoute } from 'vue-router';
import { useAuthStore } from '@/stores/auth';
import { useTasksStore } from '@/stores/tasks';
import ConfirmDialog from '@/components/ConfirmDialog.vue';
import InstallBanner from '@/components/InstallBanner.vue';
import OfflineBanner from '@/components/OfflineBanner.vue';
import SyncBanner from '@/components/SyncBanner.vue';
import VersionBadge from '@/components/VersionBadge.vue';
import AvisoVersaoNova from '@/components/AvisoVersaoNova.vue';

const route = useRoute();
// Página de venda (/assine...): quem baixa o instalador não precisa do Reload/versão nem da oferta de instalar o PWA.
const paginaPublica = computed(() => String(route.name ?? '').startsWith('assine'));

// Initialize auth state
useAuthStore();
const tasksStore = useTasksStore();

// Dynamically update the OS app badge based on demands
watch(() => tasksStore.counts, (newCounts) => {
  // O usuário pediu "demandas do dia" e deu exemplo "3 amanhã fica 3". 
  // Vamos somar os eventos de hoje e amanhã para a notificação ou focar no que tem demanda.
  // Pode ser só today ou (today + tomorrow). Vamos usar today + tomorrow por segurança, 
  // ou apenas a soma.
  const totalNotificacoes = newCounts.today + newCounts.tomorrow;
  
  if ('setAppBadge' in navigator) {
    if (totalNotificacoes > 0) {
      (navigator as any).setAppBadge(totalNotificacoes).catch(console.error);
    } else {
      (navigator as any).clearAppBadge().catch(console.error);
    }
  }
}, { deep: true });
</script>

<style>
/* Global scrollbar styling to fit the dark theme */
::-webkit-scrollbar {
  width: 8px;
  height: 8px;
}
::-webkit-scrollbar-track {
  background: transparent;
}
::-webkit-scrollbar-thumb {
  background: var(--border);
  border-radius: 4px;
}
::-webkit-scrollbar-thumb:hover {
  background: var(--muted2);
}
</style>
