<script setup lang="ts" generic="T extends string | number">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { CheckIcon, ChevronDownIcon } from '@heroicons/vue/24/outline';

/** Lista de escolha no visual do app: o `<select>` nativo abre a lista do sistema operacional. Setas, Enter e Esc. Não pôr dentro de `<label>`. */
const props = defineProps<{
  modelValue: T;
  opcoes: { valor: T; rotulo: string }[];
  rotulo: string;
  desabilitado?: boolean;
}>();
const emit = defineEmits<{ (e: 'update:modelValue', v: T): void }>();

const aberto = ref(false);
const destaque = ref(0);
const raiz = ref<HTMLElement | null>(null);
const atual = computed(() => props.opcoes.find((o) => o.valor === props.modelValue));

function abrir() {
  if (props.desabilitado) return;
  destaque.value = Math.max(0, props.opcoes.findIndex((o) => o.valor === props.modelValue));
  aberto.value = true;
}
function escolher(v: T) {
  aberto.value = false;
  if (v !== props.modelValue) emit('update:modelValue', v);
}
function teclado(e: KeyboardEvent) {
  if (!aberto.value) {
    if (['Enter', ' ', 'ArrowDown', 'ArrowUp'].includes(e.key)) { e.preventDefault(); abrir(); }
    return;
  }
  const ultima = props.opcoes.length - 1;
  if (e.key === 'Tab') aberto.value = false;
  else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); aberto.value = false; }
  else if (e.key === 'ArrowDown') { e.preventDefault(); destaque.value = Math.min(destaque.value + 1, ultima); }
  else if (e.key === 'ArrowUp') { e.preventDefault(); destaque.value = Math.max(destaque.value - 1, 0); }
  else if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); const o = props.opcoes[destaque.value]; if (o) escolher(o.valor); }
}
const foraDoClique = (e: PointerEvent) => { if (!raiz.value?.contains(e.target as Node)) aberto.value = false; };
watch(aberto, (a) => (a ? document.addEventListener('pointerdown', foraDoClique) : document.removeEventListener('pointerdown', foraDoClique)));
onBeforeUnmount(() => document.removeEventListener('pointerdown', foraDoClique));
</script>

<template>
  <div ref="raiz" class="relative" @keydown="teclado">
    <button
      type="button"
      class="flex w-full items-center justify-between gap-2 rounded-lg border bg-[var(--bg-hover)] px-3 py-2 text-left text-[14px] text-[var(--text)] outline-none focus-visible:border-[var(--accent)] disabled:opacity-60"
      :class="aberto ? 'border-[var(--accent)]' : 'border-transparent'"
      :disabled="desabilitado"
      :aria-expanded="aberto"
      aria-haspopup="listbox"
      :aria-label="`${rotulo}: ${atual?.rotulo ?? 'escolha'}`"
      @click="aberto ? (aberto = false) : abrir()"
    >
      <span class="truncate">{{ atual?.rotulo ?? 'Escolha…' }}</span>
      <ChevronDownIcon class="h-4 w-4 shrink-0 text-[var(--muted)] transition-transform" :class="aberto ? 'rotate-180' : ''" />
    </button>
    <ul
      v-if="aberto"
      role="listbox"
      :aria-label="rotulo"
      class="absolute right-0 z-30 mt-1 max-h-64 w-max min-w-full max-w-[85vw] overflow-y-auto lista-email custom-scrollbar rounded-xl border border-[var(--border-soft)] py-1 shadow-xl"
    >
      <li
        v-for="(o, i) in opcoes"
        :key="String(o.valor)"
        role="option"
        :aria-selected="o.valor === modelValue"
        class="flex cursor-pointer items-center justify-between gap-3 px-3 py-2 text-[14px]"
        :class="[i === destaque ? 'bg-[var(--accent-soft)] text-[var(--text)]' : 'text-[var(--text)]', o.valor === modelValue ? 'font-semibold' : '']"
        @mouseenter="destaque = i"
        @click="escolher(o.valor)"
      >
        <span class="truncate">{{ o.rotulo }}</span>
        <CheckIcon class="h-4 w-4 shrink-0" :class="o.valor === modelValue ? '' : 'invisible'" />
      </li>
    </ul>
  </div>
</template>
