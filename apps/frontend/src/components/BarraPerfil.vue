<template>
  <!-- Barra inferior fixa em todas as visões (Lista, Calendário, Kanban, Notas, E-mail): Reload e versão à esquerda; engrenagem
       (Configurações, onde fica a foto do perfil) e Sair à direita. Embaixo, em vez de lateral, para poupar largura no mobile. -->
  <nav
    class="h-10 shrink-0 bg-[var(--bg-side)] border-t border-black/30 flex items-center gap-1 px-2 z-40 pb-[env(safe-area-inset-bottom)] box-content"
    aria-label="Perfil"
  >
    <button v-if="props.notas" class="w-9 h-8 flex items-center justify-center rounded-lg text-[var(--muted)] hover:text-[var(--text)] hover:bg-[var(--bg-hover)] transition-colors" title="Menu das notas" @click="pedirMenuNotas()">
      <Bars3Icon class="w-5 h-5" />
    </button>
    <VersionBadge embutido />
    <span class="flex-1" />
    <button v-if="hermesDisponivel" class="w-9 h-8 flex items-center justify-center rounded-lg text-[var(--muted)] hover:text-[var(--accent)] hover:bg-[var(--bg-hover)] transition-colors" title="Hermes" @click="router.push('/hermes')">
      <SparklesIcon class="w-5 h-5" />
    </button>
    <button class="w-9 h-8 flex items-center justify-center rounded-lg text-[var(--muted)] hover:text-[var(--accent)] hover:bg-[var(--bg-hover)] transition-colors" title="Configurações" @click="emit('settings')">
      <Cog6ToothIcon class="w-5 h-5" />
    </button>
    <button class="w-9 h-8 flex items-center justify-center rounded-lg text-[var(--muted)] hover:text-[#ff3b30] hover:bg-[var(--bg-hover)] transition-colors" title="Sair" @click="emit('logout')">
      <ArrowRightOnRectangleIcon class="w-5 h-5" />
    </button>
  </nav>
</template>

<script setup lang="ts">
import VersionBadge from '@/components/VersionBadge.vue';
import { pedirMenuNotas } from '@/composables/useMenuNotas';
import { Bars3Icon, Cog6ToothIcon, ArrowRightOnRectangleIcon, SparklesIcon } from '@heroicons/vue/24/outline';
import { useRouter } from 'vue-router';
import { hermesDisponivel } from '@/composables/useHermes';

const router = useRouter();

const props = defineProps<{ notas?: boolean }>();
const emit = defineEmits<{ (e: 'settings'): void; (e: 'logout'): void }>();
</script>
