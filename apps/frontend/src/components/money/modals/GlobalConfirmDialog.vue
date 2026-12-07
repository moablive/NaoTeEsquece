<script setup lang="ts">
import { useConfirmDialog } from '@/composables/money/useConfirmDialog';
import Modal from '@/components/money/modals/Modal.vue';

const { isOpen, options, close } = useConfirmDialog();
</script>

<template>
  <Modal :open="isOpen" topo @close="close(false)">
    <div class="p-6 space-y-6">
      <header>
        <h2 class="text-xl font-bold tracking-tight text-m-fg">{{ options.title || (options.isAlert ? 'Atenção' : 'Confirmação') }}</h2>
      </header>
      
      <p class="text-sm text-m-fg/70">
        {{ options.message }}
      </p>

      <div class="pt-2 flex justify-end gap-3">
        <button
          v-if="!options.isAlert"
          @click="close(false)"
          class="px-5 py-2.5 rounded-xl border border-m-surface-border text-m-fg text-sm font-bold hover:bg-m-surface-raised transition-colors"
        >
          {{ options.cancelText || 'Cancelar' }}
        </button>
        <button
          @click="close(true)"
          class="px-5 py-2.5 rounded-xl bg-m-accent text-white text-sm font-bold hover:bg-m-accent/90 transition-colors shadow-lg"
        >
          {{ options.confirmText || 'OK' }}
        </button>
      </div>
    </div>
  </Modal>
</template>
