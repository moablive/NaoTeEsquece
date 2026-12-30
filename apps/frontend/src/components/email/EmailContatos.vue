<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue';
import { MagnifyingGlassIcon, PencilSquareIcon } from '@heroicons/vue/24/outline';
import { filtrarContatos } from '@/lib/contatosEmail';
import { mailErrorText, useMailStore } from '@/stores/mail';

/** Contatos (30/12/2026, pedido do dono): quem já trocou e-mail com as caixas, os mais usados primeiro. */
const emit = defineEmits<{ (e: 'escrever', para: string): void }>();
const mail = useMailStore();
const LOTE = 100;
const busca = ref('');
const limite = ref(LOTE);
const carregando = ref(true);
const erro = ref('');
const achados = computed(() => filtrarContatos(mail.contacts, busca.value));
const temCaixa = computed(() => mail.accounts.some((a) => a.enabled));
watch(busca, () => (limite.value = LOTE));

async function carregar() {
  carregando.value = !mail.contacts.length;
  erro.value = '';
  try {
    await mail.fetchContacts();
  } catch (e) {
    erro.value = mailErrorText(e, 'Não consegui carregar os contatos.');
  } finally {
    carregando.value = false;
  }
}
onMounted(carregar);
</script>

<template>
  <div class="flex-1 min-h-0 flex flex-col max-w-3xl w-full">
    <label class="flex items-center gap-2 rounded-xl border border-[var(--border-soft)] bg-[var(--bg-card)] px-3 py-2">
      <MagnifyingGlassIcon class="h-4 w-4 shrink-0 text-[var(--muted)]" />
      <input v-model="busca" type="search" placeholder="Buscar por nome ou e-mail" aria-label="Buscar contato" class="min-w-0 flex-1 bg-transparent text-[14px] text-[var(--text)] placeholder-[var(--muted)] outline-none" />
    </label>
    <p v-if="erro" class="mt-3 text-[13px] text-[#ff3b30]">{{ erro }} <button class="underline" @click="carregar">Tentar de novo</button></p>
    <p v-if="carregando" class="mt-3 text-[13px] text-[var(--muted)]">Carregando…</p>
    <template v-else-if="!erro || mail.contacts.length">
      <p class="my-2 text-[12px] text-[var(--muted)]">
        {{ achados.length }} {{ achados.length === 1 ? 'contato' : 'contatos' }}<template v-if="!mail.contacts.length">. Eles aparecem aqui conforme você troca e-mails.</template>
      </p>
      <div v-if="achados.length" class="min-h-0 overflow-y-auto custom-scrollbar rounded-xl border border-[var(--border-soft)] bg-[var(--bg-card)]">
        <ul>
          <li v-for="c in achados.slice(0, limite)" :key="c.email" class="flex items-center gap-3 border-b border-[var(--border-soft)] px-4 py-2.5 last:border-0">
            <div class="min-w-0 flex-1">
              <p class="truncate text-[14px] font-medium text-[var(--text)]">{{ c.name || c.email }}</p>
              <p v-if="c.name" class="truncate text-[12px] text-[var(--muted)]">{{ c.email }}</p>
            </div>
            <button
              v-if="temCaixa"
              type="button"
              class="flex shrink-0 items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-[13px] font-medium text-[var(--accent)] hover:bg-[var(--bg-hover)]"
              :aria-label="`Escrever para ${c.name || c.email}`"
              @click="emit('escrever', c.email)"
            >
              <PencilSquareIcon class="h-4 w-4" /> <span class="max-sm:hidden">Escrever</span>
            </button>
          </li>
        </ul>
        <button v-if="achados.length > limite" type="button" class="w-full py-3 text-[13px] text-[var(--accent)] hover:underline" @click="limite += LOTE">Mostrar mais</button>
      </div>
    </template>
  </div>
</template>
