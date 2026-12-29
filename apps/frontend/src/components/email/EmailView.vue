<template>
  <div class="flex-1 min-h-0 min-w-0 flex flex-col p-4 sm:p-6 pt-14 md:pt-12">
    <!-- pr-40: deixa livre o seletor de visões, fixo no canto superior direito -->
    <nav class="flex items-center gap-1 mb-4 pr-40 overflow-x-auto" aria-label="E-mail">
      <button
        v-for="t in tabs"
        :key="t.id"
        class="px-3 py-1.5 rounded-lg text-[13px] font-medium transition-colors whitespace-nowrap flex items-center gap-1.5"
        :class="tab === t.id ? 'bg-[var(--accent)] text-white' : 'text-[var(--muted)] hover:text-[var(--text)] hover:bg-[var(--bg-hover)]'"
        @click="irParaAba(t.id)"
      >
        <component :is="t.icon" class="w-4 h-4" />
        {{ t.label }}
        <span
          v-if="t.id === 'propostas' && mail.pendingCount"
          class="min-w-[18px] h-[18px] px-1 rounded-full bg-[#ff9f0a] text-black text-[11px] font-bold flex items-center justify-center"
        >
          {{ mail.pendingCount }}
        </span>
      </button>
    </nav>

    <p v-if="mail.loadError" class="text-[13px] text-[#ff3b30] mb-3">
      {{ mail.loadError }}
      <button class="underline ml-1" @click="mail.init()">Tentar de novo</button>
    </p>

    <EmailCaixa v-if="tab === 'caixa'" @open-config="tab = 'config'" @open-suggestions="tab = 'propostas'" />
    <EmailPropostas v-else-if="tab === 'propostas'" />
    <EmailConfig v-else />
  </div>
</template>

<script setup lang="ts">
import { onMounted, ref, type Component } from 'vue';
import { Cog6ToothIcon, InboxIcon, SparklesIcon } from '@heroicons/vue/24/outline';
import EmailCaixa from '@/components/email/EmailCaixa.vue';
import EmailConfig from '@/components/email/EmailConfig.vue';
import EmailPropostas from '@/components/email/EmailPropostas.vue';
import { useMailStore } from '@/stores/mail';
import { useSairDaOrdem } from '@/composables/useSairDaOrdem';

type Tab = 'caixa' | 'propostas' | 'config';

const mail = useMailStore();
const tab = ref<Tab>('caixa');
const podeSairDaOrdem = useSairDaOrdem();
async function irParaAba(id: Tab) {
  if (tab.value === 'config' && id !== 'config' && !(await podeSairDaOrdem())) return;
  tab.value = id;
}
const tabs: { id: Tab; label: string; icon: Component }[] = [
  { id: 'caixa', label: 'Caixa de entrada', icon: InboxIcon },
  { id: 'propostas', label: 'Propostas de tarefa', icon: SparklesIcon },
  { id: 'config', label: 'Ajustes', icon: Cog6ToothIcon },
];

onMounted(async () => {
  await mail.init();
  // Sem nenhuma caixa conectada, a tela útil é a de conectar.
  if (mail.loaded && !mail.accounts.length) tab.value = 'config';
});
</script>
