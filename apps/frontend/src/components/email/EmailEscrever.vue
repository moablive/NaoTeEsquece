<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref } from 'vue';
import { PaperAirplaneIcon, XMarkIcon } from '@heroicons/vue/24/outline';
import CampoDestinatarios from '@/components/email/CampoDestinatarios.vue';
import Seletor from '@/components/email/Seletor.vue';
import { useConfirmDialog } from '@/composables/useConfirmDialog';
import { lerDestinatarios } from '@/lib/contatosEmail';
import { mailErrorText, useMailStore } from '@/stores/mail';

/** Escrever um e-mail novo (30/12/2026): sai pela caixa escolhida em "De", com os contatos completando os campos. */
const props = defineProps<{ para?: string }>();
const emit = defineEmits<{ (e: 'fechar'): void; (e: 'enviado', aviso: string): void }>();

const mail = useMailStore();
const dialog = useConfirmDialog();
// Sem os contatos dá para escrever do mesmo jeito: a falha não atrapalha.
mail.fetchContacts().catch(() => {});

const caixas = computed(() =>
  mail.accounts
    .filter((a) => a.enabled)
    .map((a) => ({ valor: a.id, rotulo: a.label.trim().toLowerCase() === a.email.toLowerCase() ? a.email : `${a.label} (${a.email})` })),
);
const f = reactive({
  accountId: (caixas.value.find((c) => c.valor === mail.filters.accountId) ?? caixas.value[0])?.valor ?? '',
  para: props.para ? `${props.para}, ` : '',
  cc: '',
  cco: '',
  assunto: '',
  texto: '',
});
const comCopia = ref(false);
const enviando = ref(false);
const erro = ref('');
const janela = ref<HTMLElement | null>(null);

async function fechar() {
  if (enviando.value || dialog.isOpen.value) return;
  if (f.texto.trim() && !(await dialog.confirm({ title: 'Descartar o e-mail?', message: 'O que você escreveu não fica salvo.', confirmText: 'Descartar', cancelText: 'Voltar', tone: 'aviso' }))) return;
  emit('fechar');
}

async function enviar() {
  if (enviando.value) return;
  erro.value = '';
  const [para, cc, cco] = [lerDestinatarios(f.para), lerDestinatarios(f.cc), lerDestinatarios(f.cco)];
  const ruins = [...para.invalidos, ...cc.invalidos, ...cco.invalidos];
  if (ruins.length) { erro.value = `Confira o endereço: ${ruins.join(', ')}`; return; }
  if (!para.enderecos.length && !cc.enderecos.length && !cco.enderecos.length) { erro.value = 'Diga para quem vai o e-mail.'; return; }
  if (!f.assunto.trim() && !(await dialog.confirm({ title: 'Enviar sem assunto?', message: 'O campo Assunto está vazio.', confirmText: 'Enviar assim', cancelText: 'Voltar' }))) return;
  enviando.value = true;
  try {
    const r = await mail.sendMail({ accountId: f.accountId, to: para.enderecos, cc: cc.enderecos, bcc: cco.enderecos, subject: f.assunto, text: f.texto });
    emit('enviado', r.copied ? 'E-mail enviado.' : 'E-mail enviado, mas não consegui guardar a cópia na pasta Enviados.');
  } catch (e) {
    erro.value = mailErrorText(e, navigator.onLine ? 'Não tive resposta do envio. Confira na pasta Enviados antes de tentar de novo.' : 'Sem conexão: enviar e-mail precisa de internet.');
  } finally {
    enviando.value = false;
  }
}

function aoTeclar(e: KeyboardEvent) {
  if (e.key === 'Escape' && !e.defaultPrevented) void fechar();
}
onMounted(async () => {
  document.addEventListener('keydown', aoTeclar);
  await nextTick();
  janela.value?.querySelector<HTMLElement>(props.para ? '[data-assunto]' : '[role=combobox]')?.focus();
});
onBeforeUnmount(() => document.removeEventListener('keydown', aoTeclar));

const campo = 'w-full bg-[var(--bg-hover)] rounded-lg px-3 py-2 text-[14px] text-[var(--text)] placeholder-[var(--muted)] outline-none border border-transparent focus:border-[var(--accent)]';
const rotulo = 'text-[12px] text-[var(--muted)]';
</script>

<template>
  <Teleport to="body">
    <!-- z abaixo do ConfirmDialog (z-[100]): as perguntas abrem por cima desta janela. -->
    <div class="fixed inset-0 z-[90] flex items-end justify-center bg-black/60 backdrop-blur-sm sm:items-center sm:p-6" @mousedown.self="fechar">
      <form
        ref="janela"
        role="dialog"
        aria-modal="true"
        aria-label="Novo e-mail"
        class="lista-email custom-scrollbar flex max-h-[92dvh] w-full flex-col gap-3 overflow-y-auto rounded-t-3xl border border-[var(--border-soft)] p-5 pb-[max(1.25rem,env(safe-area-inset-bottom))] shadow-2xl sm:max-w-2xl sm:rounded-3xl"
        @submit.prevent="enviar"
      >
        <div class="flex items-center justify-between">
          <h2 class="text-[17px] font-semibold text-[var(--text)]">Novo e-mail</h2>
          <button type="button" class="rounded-full p-1.5 text-[var(--muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text)]" aria-label="Fechar" @click="fechar"><XMarkIcon class="h-5 w-5" /></button>
        </div>
        <div>
          <span :class="rotulo">De</span>
          <Seletor v-model="f.accountId" :opcoes="caixas" rotulo="De" />
        </div>
        <div>
          <span class="flex justify-between" :class="rotulo">
            Para
            <button v-if="!comCopia" type="button" class="text-[var(--accent)] hover:underline" @click="comCopia = true">Cc e Cco</button>
          </span>
          <CampoDestinatarios v-model="f.para" :contatos="mail.contacts" rotulo="Para" placeholder="Nome ou e-mail do contato" />
        </div>
        <div v-if="comCopia" class="grid gap-3 sm:grid-cols-2">
          <div><span :class="rotulo">Cc (cópia)</span><CampoDestinatarios v-model="f.cc" :contatos="mail.contacts" rotulo="Cc (cópia)" /></div>
          <div><span :class="rotulo">Cco (cópia oculta)</span><CampoDestinatarios v-model="f.cco" :contatos="mail.contacts" rotulo="Cco (cópia oculta)" /></div>
        </div>
        <label class="block"><span :class="rotulo">Assunto</span><input v-model="f.assunto" data-assunto type="text" maxlength="300" :class="campo" /></label>
        <label class="block">
          <span :class="rotulo">Mensagem</span>
          <textarea v-model="f.texto" rows="10" maxlength="100000" class="min-h-[140px] resize-y" :class="campo"></textarea>
        </label>
        <p v-if="erro" role="alert" class="text-[13px] text-[#ff3b30]">{{ erro }}</p>
        <button
          type="submit"
          :disabled="enviando || !f.accountId"
          class="ml-auto flex shrink-0 items-center gap-1.5 rounded-xl bg-[var(--accent)] px-4 py-2 text-[13px] font-medium text-white hover:opacity-90 disabled:opacity-50"
        >
          <PaperAirplaneIcon class="h-4 w-4" /> {{ enviando ? 'Enviando…' : 'Enviar' }}
        </button>
      </form>
    </div>
  </Teleport>
</template>

<style>
/* Janela e listas por cima do conteúdo: no tema vidro o --bg-card é translúcido, então entra um fundo opaco atrás. */
.lista-email {
  background: linear-gradient(var(--bg-card), var(--bg-card)), var(--fundo-lista, #1c1c1e);
}
</style>
