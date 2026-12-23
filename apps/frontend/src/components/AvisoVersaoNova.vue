<script setup lang="ts">
import { ref } from 'vue';
import { ArrowPathIcon, XMarkIcon } from '@heroicons/vue/24/outline';
import { useVersionCheck } from '@/composables/useVersionCheck';

// Pop-up de versão nova (21/12/2026, pedido do dono): aparece quando o deploy no ar é diferente do que esta aba
// carregou. Atualizar recarrega na hora; "Depois" some até a próxima carga do app. Não existe mais botão
// Reload (23/12/2026): o aviso é o único caminho de atualização; "Depois" o esconde até a próxima carga do app.
const { versaoNova, atualizar } = useVersionCheck();
const dispensado = ref(false);
const atualizando = ref(false);

async function aplicar() {
  if (atualizando.value) return;
  atualizando.value = true;
  await atualizar();
}
</script>

<template>
  <Transition name="aviso-versao">
    <div
      v-if="versaoNova && !dispensado"
      role="status"
      class="fixed bottom-14 right-3 left-3 sm:left-auto sm:w-80 z-[10000] rounded-2xl border border-white/10 bg-[var(--bg-card,#1c1c1e)] shadow-2xl p-4"
    >
      <button
        type="button"
        class="absolute top-2 right-2 w-7 h-7 flex items-center justify-center rounded-lg text-[var(--muted)] hover:text-[var(--text)]"
        title="Depois"
        aria-label="Fechar aviso"
        @click="dispensado = true"
      >
        <XMarkIcon class="w-4 h-4" />
      </button>
      <div class="flex items-start gap-3 pr-6">
        <div class="w-9 h-9 shrink-0 rounded-full bg-[var(--accent)] text-white flex items-center justify-center">
          <ArrowPathIcon class="w-5 h-5" />
        </div>
        <div class="min-w-0">
          <p class="text-[14px] font-semibold text-[var(--text)]">Nova versão disponível</p>
          <p class="text-[12px] text-[var(--muted)] mt-0.5">A v{{ versaoNova }} já está no ar. Atualize para usar as novidades.</p>
        </div>
      </div>
      <div class="mt-3 flex justify-end gap-2">
        <button type="button" class="px-3 py-1.5 rounded-lg text-[13px] text-[var(--muted)] hover:text-[var(--text)]" @click="dispensado = true">Depois</button>
        <button
          type="button"
          class="px-3 py-1.5 rounded-lg text-[13px] font-semibold bg-[var(--accent)] text-white disabled:opacity-60"
          :disabled="atualizando"
          @click="aplicar"
        >
          {{ atualizando ? 'Atualizando…' : 'Atualizar' }}
        </button>
      </div>
    </div>
  </Transition>
</template>

<style scoped>
.aviso-versao-enter-active,
.aviso-versao-leave-active {
  transition: opacity 0.2s, transform 0.2s;
}
.aviso-versao-enter-from,
.aviso-versao-leave-to {
  opacity: 0;
  transform: translateY(8px);
}
</style>
