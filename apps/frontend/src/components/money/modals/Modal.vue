<script setup lang="ts">
import { onMounted, onUnmounted } from 'vue';

const props = defineProps<{ 
  open: boolean; 
  title?: string;
  disableClickOutside?: boolean;
  hideCloseBtn?: boolean;
  /** Fica acima de qualquer outro modal (ex.: confirmação aberta de dentro dos detalhes, que usam z-index 9999). */
  topo?: boolean;
}>();
const emit = defineEmits<{ (e: 'close'): void }>();

function onKey(e: KeyboardEvent) {
  if (e.key === 'Escape' && props.open && !props.disableClickOutside) emit('close');
}
onMounted(() => window.addEventListener('keydown', onKey));
onUnmounted(() => window.removeEventListener('keydown', onKey));
</script>

<template>
  <Teleport to="body">
    <transition name="mny-modal" appear>
      <div v-if="open" class="mny-modal-shell" :style="props.topo ? { zIndex: 10000 } : undefined" @click.self="!props.disableClickOutside && emit('close')">
        <div
          class="mny-modal-panel"
          role="dialog"
          aria-modal="true"
          :aria-label="title"
        >
          <header v-if="title || $slots.header" class="flex items-center justify-between mb-4">
            <slot name="header">
              <h2 class="text-lg font-semibold tracking-tight">{{ title }}</h2>
            </slot>
            <button
              v-if="!hideCloseBtn"
              type="button"
              class="text-m-muted hover:text-m-fg transition-colors"
              @click="emit('close')"
            >
              <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <line x1="18" y1="6" x2="6" y2="18" />
                <line x1="6" y1="6" x2="18" y2="18" />
              </svg>
            </button>
          </header>
          <slot />
        </div>
      </div>
    </transition>
  </Teleport>
</template>

<style>
.mny-modal-enter-active,
.mny-modal-leave-active {
  transition: opacity 200ms cubic-bezier(0.22, 1, 0.36, 1);
}
.mny-modal-enter-active .mny-modal-panel,
.mny-modal-leave-active .mny-modal-panel {
  transition: transform 220ms cubic-bezier(0.22, 1, 0.36, 1);
}
.mny-modal-enter-from,
.mny-modal-leave-to {
  opacity: 0;
}
.mny-modal-enter-from .mny-modal-panel,
.mny-modal-leave-to .mny-modal-panel {
  transform: translateY(16px) scale(0.98);
}
</style>
