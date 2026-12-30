<script setup lang="ts">
import { computed, nextTick, ref, useId } from 'vue';
import { enderecosDoTexto, filtrarContatos } from '@/lib/contatosEmail';
import type { MailContactDto } from '@/types/mail';

/**
 * Campo Para, Cc ou Cco que completa com os contatos (30/12/2026, pedido do dono). Continua sendo texto livre,
 * separado por vírgula: a sugestão troca só o trecho em que está o cursor. Setas, Enter ou Tab, e Esc.
 */
const props = defineProps<{ modelValue: string; contatos: MailContactDto[]; rotulo: string; placeholder?: string }>();
const emit = defineEmits<{ (e: 'update:modelValue', v: string): void }>();

const MAXIMO = 8;
const lista = useId();
const campo = ref<HTMLInputElement | null>(null);
const aberto = ref(false);
const destaque = ref(0);
const cursor = ref(0);

/** Trecho entre os separadores em volta do cursor. */
const trecho = computed(() => {
  const t = props.modelValue;
  const antes = t.slice(0, cursor.value);
  const inicio = Math.max(antes.lastIndexOf(','), antes.lastIndexOf(';')) + 1;
  const resto = t.slice(cursor.value).search(/[,;]/);
  const fim = resto < 0 ? t.length : cursor.value + resto;
  return { inicio, fim, texto: t.slice(inicio, fim).trim() };
});
const sugestoes = computed(() => {
  const { inicio, fim, texto } = trecho.value;
  if (!aberto.value || !texto) return [];
  const ja = new Set(enderecosDoTexto(`${props.modelValue.slice(0, inicio)},${props.modelValue.slice(fim)}`));
  const achados = filtrarContatos(props.contatos, texto).filter((c) => !ja.has(c.email)).slice(0, MAXIMO);
  return achados.length === 1 && achados[0]!.email === texto.toLowerCase() ? [] : achados;
});

function aoDigitar(ev: Event) {
  const el = ev.target as HTMLInputElement;
  cursor.value = el.selectionStart ?? el.value.length;
  destaque.value = 0;
  aberto.value = true;
  emit('update:modelValue', el.value);
}
async function escolher(c: MailContactDto) {
  const { inicio, fim } = trecho.value;
  const antes = props.modelValue.slice(0, inicio).trimEnd();
  const depois = props.modelValue.slice(fim).replace(/^[,;\s]+/, '');
  const ate = `${antes}${antes ? ' ' : ''}${c.email}, `;
  aberto.value = false;
  emit('update:modelValue', ate + depois);
  await nextTick();
  campo.value?.focus();
  campo.value?.setSelectionRange(ate.length, ate.length);
  cursor.value = ate.length;
}
function teclado(e: KeyboardEvent) {
  const n = sugestoes.value.length;
  if (!n) return;
  if (e.key === 'ArrowDown') destaque.value = (destaque.value + 1) % n;
  else if (e.key === 'ArrowUp') destaque.value = (destaque.value - 1 + n) % n;
  else if (e.key === 'Enter' || (e.key === 'Tab' && !e.shiftKey)) void escolher(sugestoes.value[destaque.value]!);
  else if (e.key === 'Escape') { aberto.value = false; e.stopPropagation(); }
  else return;
  e.preventDefault();
}
</script>

<template>
  <div class="relative">
    <input
      ref="campo"
      :value="modelValue"
      type="text"
      inputmode="email"
      autocapitalize="off"
      autocomplete="off"
      spellcheck="false"
      role="combobox"
      aria-autocomplete="list"
      :aria-label="rotulo"
      :aria-expanded="sugestoes.length > 0"
      :aria-controls="lista"
      :aria-activedescendant="sugestoes.length ? `${lista}-${destaque}` : undefined"
      :placeholder="placeholder"
      class="w-full bg-[var(--bg-hover)] rounded-lg px-3 py-2 text-[14px] text-[var(--text)] placeholder-[var(--muted)] outline-none border border-transparent focus:border-[var(--accent)]"
      @input="aoDigitar"
      @keydown="teclado"
      @blur="aberto = false"
    />
    <ul
      v-if="sugestoes.length"
      :id="lista"
      role="listbox"
      aria-label="Contatos"
      class="absolute inset-x-0 z-30 mt-1 max-h-72 overflow-y-auto lista-email custom-scrollbar rounded-xl border border-[var(--border-soft)] py-1 shadow-xl"
    >
      <li
        v-for="(c, i) in sugestoes"
        :id="`${lista}-${i}`"
        :key="c.email"
        role="option"
        :aria-selected="i === destaque"
        class="cursor-pointer px-3 py-2"
        :class="i === destaque ? 'bg-[var(--accent-soft)]' : ''"
        @mouseenter="destaque = i"
        @mousedown.prevent
        @click="escolher(c)"
      >
        <span v-if="c.name" class="block truncate text-[14px] text-[var(--text)]">{{ c.name }}</span>
        <span class="block truncate" :class="c.name ? 'text-[12px] text-[var(--muted)]' : 'text-[14px] text-[var(--text)]'">{{ c.email }}</span>
      </li>
    </ul>
  </div>
</template>
