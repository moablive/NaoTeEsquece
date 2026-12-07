<script setup lang="ts">
import { nomeDaConta } from '@/lib/money/utils/conta';
import { ref, watch, computed } from 'vue';
import { api, fileToBase64, ApiError } from '@/lib/money/api';
import type { LoanItem, Account, Category } from '@/lib/money/models';
import { useConfirmDialog } from '@/composables/money/useConfirmDialog';
import { onKeyStroke } from '@vueuse/core';
import { getLocalYMD } from '@/lib/money/utils/date';
import { ArrowDownTrayIcon as Download } from '@heroicons/vue/24/outline';

onKeyStroke('Escape', (e) => {
  if (!show.value) return;
  e.preventDefault();
  // Esc fecha primeiro o anexo ampliado; só depois o modal.
  if (anexoAberto.value) anexoAberto.value = null;
  else show.value = false;
});

/** Anexo ampliado em tela cheia (clique na prévia). */
const anexoAberto = ref<{ url: string; pdf: boolean; nome: string } | null>(null);

const { confirm, alert } = useConfirmDialog();

const show = defineModel<boolean>('show', { default: false });
const props = defineProps<{
  loanToEdit: LoanItem | null;
}>();

const emit = defineEmits<{
  (e: 'saved', status?: string): void;
  (e: 'deleted'): void;
}>();

const loading = ref(false);

const form = ref({
  description: '',
  amount: '',
  expectedAmount: '',
  accountId: null as string | null,
  installments: 1,
  date: getLocalYMD() as string,
  // null = ainda não escolheu: o modal pergunta primeiro se vai emprestar (verde) ou pedir emprestado (vermelho)
  type: null as 'given' | 'received' | 'fgts' | null,
  status: 'active' as 'active' | 'paid',
  categoryId: null as string | null,
});

const TIPOS = {
  given: { rotulo: 'Vou emprestar', sub: 'Alguém fica me devendo', cor: 'income' },
  received: { rotulo: 'Vou pedir emprestado', sub: 'Eu fico devendo', cor: 'expense' },
  fgts: { rotulo: 'Vou antecipar o FGTS', sub: 'O próprio FGTS quita', cor: 'blue' },
} as const;
const tipo = computed(() => (form.value.type ? TIPOS[form.value.type] : null));

/** Termos de cada tipo, na ordem em que as coisas acontecem: o dinheiro sai/entra, depois volta. */
const TERMOS = {
  given: {
    valor: 'Valor que emprestei', conta: 'Conta de onde saiu o Pix',
    comp1: 'Comprovante do Pix que enviei', comp1Dica: 'O Pix de saída, quando você emprestou.',
    etapa2: 'Devolução', aberto: 'Ainda não devolveu', pago: 'Já me devolveu',
    comp2: 'Comprovante da devolução', comp2Dica: 'O Pix que entrou quando ele te pagou de volta.',
  },
  received: {
    valor: 'Valor que vou devolver', conta: 'Conta onde entrou o Pix',
    comp1: 'Comprovante do Pix que recebi', comp1Dica: 'O Pix de entrada, quando ele te emprestou.',
    etapa2: 'Pagamento', aberto: 'Ainda devo', pago: 'Já paguei',
    comp2: 'Comprovante do meu pagamento', comp2Dica: 'O Pix que você enviou para devolver.',
  },
  fgts: {
    valor: 'Valor antecipado', conta: 'Conta onde entrou',
    comp1: 'Comprovante da antecipação', comp1Dica: 'O crédito da antecipação na conta.',
    etapa2: 'Quitação', aberto: 'Em aberto', pago: 'Quitado',
    comp2: 'Comprovante da quitação', comp2Dica: 'O extrato do FGTS mostrando a quitação.',
  },
} as const;
const termos = computed(() => TERMOS[form.value.type ?? 'given']);
const corBorda = computed(() =>
  form.value.type === 'given' ? 'border-t-4 border-t-m-income'
  : form.value.type === 'received' ? 'border-t-4 border-t-m-expense'
  : form.value.type === 'fgts' ? 'border-t-4 border-t-blue-400' : '');
const corSalvar = computed(() =>
  form.value.type === 'given' ? 'bg-m-income hover:bg-m-income/90'
  : form.value.type === 'received' ? 'bg-m-expense hover:bg-m-expense/90'
  : 'bg-m-accent hover:bg-m-accent/90');

const accounts = ref<Account[]>([]);
const categories = ref<Category[]>([]);

const normalAccounts = computed(() => accounts.value.filter(a => a.type !== 'credit_card'));
const creditCardAccounts = computed(() => accounts.value.filter(a => a.type === 'credit_card'));

const receiptFile = ref<File | null>(null);
const receiptBlobUrl = ref<string | null>(null);
const loadingReceipt = ref(false);
const isPdf = ref(false);
const receiptName = ref('comprovante');

/** Nome do arquivo baixado: o tipo vem do próprio anexo (a API devolve o mime original). */
const EXTENSOES: Record<string, string> = { 'application/pdf': 'pdf', 'image/png': 'png', 'image/jpeg': 'jpg', 'image/webp': 'webp' };
function nomeDoAnexo(prefixo: string, mime: string) {
  const base = (props.loanToEdit?.description || 'emprestimo').normalize('NFD').replace(/[\u0300-\u036f]/g, '')
    .replace(/[^A-Za-z0-9]+/g, '-').replace(/^-+|-+$/g, '').toLowerCase().slice(0, 40) || 'emprestimo';
  return `${prefixo}-${base}.${EXTENSOES[mime] ?? 'bin'}`;
}

function onFileChange(e: Event) {
  const input = e.target as HTMLInputElement;
  receiptFile.value = input.files?.[0] ?? null;
  if (receiptBlobUrl.value) {
    URL.revokeObjectURL(receiptBlobUrl.value);
    receiptBlobUrl.value = null;
  }
}

const paymentReceiptFile = ref<File | null>(null);
const paymentReceiptBlobUrl = ref<string | null>(null);
const loadingPaymentReceipt = ref(false);
const isPaymentPdf = ref(false);
const paymentReceiptName = ref('comprovante-pagamento');

function onPaymentFileChange(e: Event) {
  const input = e.target as HTMLInputElement;
  paymentReceiptFile.value = input.files?.[0] ?? null;
  if (paymentReceiptFile.value) {
    form.value.status = 'paid';
  }
  if (paymentReceiptBlobUrl.value) {
    URL.revokeObjectURL(paymentReceiptBlobUrl.value);
    paymentReceiptBlobUrl.value = null;
  }
}

function resetForm() {
  if (props.loanToEdit) {
    let uiAmount = String(props.loanToEdit.amount);
    let uiExpected = '';
    
    const dbAmount = Number(props.loanToEdit.amount);
    const rawExpected = (props.loanToEdit as any).expectedAmount;
    const dbExpected = rawExpected !== undefined && rawExpected !== null ? Number(rawExpected) : null;

    if (props.loanToEdit.type === 'received') {
      if (dbExpected !== null && dbExpected !== dbAmount) {
        uiAmount = String(dbExpected);
        uiExpected = String(dbAmount);
      } else {
        uiAmount = String(dbAmount);
        uiExpected = '';
      }
    } else {
      if (dbExpected !== null && dbExpected !== dbAmount) {
        uiExpected = String(dbExpected);
      } else {
        uiExpected = '';
      }
    }

    form.value = {
      description: props.loanToEdit.description,
      amount: uiAmount,
      expectedAmount: uiExpected,
      accountId: props.loanToEdit.accountId || null,
      installments: 1,
      date: props.loanToEdit.date.split('T')[0] as string,
      type: props.loanToEdit.type,
      status: props.loanToEdit.status,
      categoryId: (props.loanToEdit as any).categoryId || null,
    };
  } else {
    form.value = {
      description: '',
      amount: '',
      expectedAmount: '',
      accountId: null,
      installments: 1,
      date: getLocalYMD() as string,
      type: null, // sempre começa pela pergunta "O que você vai fazer?"
      status: 'active',
      categoryId: null,
    };
  }
}

watch(show, async (val) => {
  if (val) {
    if (accounts.value.length === 0 || categories.value.length === 0) {
      try {
        const [accs, cats] = await Promise.all([
          api.get<Account[]>('/accounts'),
          api.get<Category[]>('/categories')
        ]);
        accounts.value = accs;
        categories.value = cats;
      } catch (e) {
        console.error('Failed to load accounts or categories', e);
      }
    }
    anexoAberto.value = null;
    if (receiptBlobUrl.value) {
      URL.revokeObjectURL(receiptBlobUrl.value);
    }
    if (paymentReceiptBlobUrl.value) {
      URL.revokeObjectURL(paymentReceiptBlobUrl.value);
    }
    resetForm();
    receiptFile.value = null;
    receiptBlobUrl.value = null;
    isPdf.value = false;
    paymentReceiptFile.value = null;
    paymentReceiptBlobUrl.value = null;
    isPaymentPdf.value = false;

    if (props.loanToEdit?.hasReceipt) {
      loadingReceipt.value = true;
      try {
        const blob = await api.getBlob(`/loans/${props.loanToEdit.id}/receipt`);
        isPdf.value = blob.type === 'application/pdf';
        receiptName.value = nomeDoAnexo('comprovante', blob.type);
        receiptBlobUrl.value = URL.createObjectURL(blob);
      } catch (e) {
        console.error('Failed to load receipt:', e);
      } finally {
        loadingReceipt.value = false;
      }
    }

    if (props.loanToEdit?.hasPaymentReceipt) {
      loadingPaymentReceipt.value = true;
      try {
        const blob = await api.getBlob(`/loans/${props.loanToEdit.id}/payment-receipt`);
        isPaymentPdf.value = blob.type === 'application/pdf';
        paymentReceiptName.value = nomeDoAnexo('comprovante-pagamento', blob.type);
        paymentReceiptBlobUrl.value = URL.createObjectURL(blob);
      } catch (e) {
        console.error('Failed to load payment receipt:', e);
      } finally {
        loadingPaymentReceipt.value = false;
      }
    }
  }
}, { immediate: true });

/** Motivo legível do erro: status e mensagem da API, ou o texto do erro do navegador. */
function motivoDoErro(e: unknown): string {
  if (e instanceof ApiError) {
    const corpo = e.body as { message?: string; error?: string } | string | null;
    const detalhe = typeof corpo === 'string' ? corpo.slice(0, 120) : corpo?.message || corpo?.error || '';
    return `(${e.status}${detalhe ? `: ${detalhe}` : ''})`;
  }
  return e instanceof Error ? `(${e.message})` : '';
}

async function save() {
  if (!form.value.type) return;
  if (form.value.status === 'paid') {
    const hasExistingPaymentReceipt = !!props.loanToEdit?.hasPaymentReceipt;
    if (!paymentReceiptFile.value && !hasExistingPaymentReceipt) {
      await alert(`Anexe o ${termos.value.comp2.toLowerCase()} para marcar como "${termos.value.pago}".`);
      return;
    }
  }

  let apiAmount = Number(String(form.value.amount).replace(',', '.'));
  let apiExpected: number | null | undefined = form.value.expectedAmount ? Number(String(form.value.expectedAmount).replace(',', '.')) : undefined;

  if (apiExpected !== undefined && apiExpected === apiAmount) {
    apiExpected = undefined;
  }

  if (form.value.type === 'received') {
    if (apiExpected !== null && apiExpected !== undefined) {
      const temp = apiAmount;
      apiAmount = apiExpected;
      apiExpected = temp;
    } else {
      apiAmount = Number(String(form.value.amount).replace(',', '.'));
      apiExpected = undefined;
    }
  }

  try {
    loading.value = true;
  const payload = {
    description: form.value.description,
    amount: apiAmount,
    expectedAmount: apiExpected,
    accountId: form.value.accountId || undefined,
    date: new Date(form.value.date as string).toISOString(),
    type: form.value.type,
    status: form.value.status,
    categoryId: form.value.categoryId || undefined,
    installments: form.value.installments,
    receipt: receiptFile.value
      ? ((await fileToBase64(receiptFile.value)) as { mimeType: string, base64: string })
      : undefined,
    paymentReceipt: paymentReceiptFile.value
      ? ((await fileToBase64(paymentReceiptFile.value)) as { mimeType: string, base64: string })
      : undefined,
  };

    if (props.loanToEdit) {
      await api.put(`/loans/${props.loanToEdit.id}`, payload);
    } else {
      await api.post('/loans', payload);
    }
    emit('saved', form.value.status);
    show.value = false;
  } catch (error) {
    await alert(`Erro ao salvar empréstimo. ${motivoDoErro(error)}`);
    console.error(error);
  } finally {
    loading.value = false;
  }
}

async function handlePagoClick() {
  const hasExistingPaymentReceipt = !!props.loanToEdit?.hasPaymentReceipt;
  if (!paymentReceiptFile.value && !hasExistingPaymentReceipt && !paymentReceiptBlobUrl.value) {
    await alert(`Anexe o ${termos.value.comp2.toLowerCase()} antes de marcar como "${termos.value.pago}".`);
    return;
  }
  form.value.status = 'paid';
}

async function destroy() {
  if (!props.loanToEdit) return;
  if (!(await confirm('Tem certeza que deseja apagar este empréstimo?'))) return;

  try {
    loading.value = true;
    await api.delete(`/loans/${props.loanToEdit.id}`);
    emit('deleted');
    show.value = false;
  } catch (error) {
    await alert('Erro ao apagar empréstimo.');
    console.error(error);
  } finally {
    loading.value = false;
  }
}
</script>

<template>
  <div v-if="show" class="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-4">
    <div class="bg-m-surface-base border border-m-surface-border rounded-2xl w-full max-w-md shadow-2xl overflow-hidden flex flex-col max-h-[90vh]" :class="corBorda">
      <header class="px-6 py-4 border-b border-m-surface-border flex justify-end items-center gap-3 bg-m-surface-raised">
        <h2 v-if="props.loanToEdit?.status === 'paid'" class="flex-1 text-sm font-semibold text-m-expense">Empréstimo Finalizado</h2>
        <h2 v-else-if="!tipo" class="flex-1 text-sm font-semibold">Novo empréstimo</h2>
        <div v-else class="flex-1 flex items-center gap-2 min-w-0">
          <span
            class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-xs font-semibold border"
            :class="form.type === 'given' ? 'bg-m-income/15 text-m-income border-m-income/40'
              : form.type === 'received' ? 'bg-m-expense/15 text-m-expense border-m-expense/40'
              : 'bg-blue-500/15 text-blue-400 border-blue-500/40'"
          >
            <span class="h-2 w-2 rounded-full" :class="form.type === 'given' ? 'bg-m-income' : form.type === 'received' ? 'bg-m-expense' : 'bg-blue-400'"></span>
            {{ tipo.rotulo }}
          </span>
          <button v-if="!loanToEdit" @click="form.type = null" class="text-xs text-m-muted hover:text-m-fg">trocar</button>
        </div>
        <button @click="show = false" class="text-m-muted hover:text-m-fg transition-colors">
          <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="18" y1="6" x2="6" y2="18"></line><line x1="6" y1="6" x2="18" y2="18"></line></svg>
        </button>
      </header>

      <!-- Passo 1: o que você vai fazer? -->
      <div v-if="!form.type" class="p-6 space-y-3">
        <p class="text-sm text-m-muted">O que você vai fazer?</p>
        <button
          @click="form.type = 'given'"
          class="w-full flex items-center gap-4 p-4 rounded-2xl border-2 border-m-income/40 bg-m-income/10 hover:bg-m-income/20 text-left transition-colors"
        >
          <span class="h-11 w-11 rounded-xl bg-m-income text-white flex items-center justify-center shrink-0">
            <svg xmlns="http://www.w3.org/2000/svg" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="12" y1="19" x2="12" y2="5"></line><polyline points="5 12 12 5 19 12"></polyline></svg>
          </span>
          <span>
            <span class="block font-semibold text-m-income">{{ TIPOS.given.rotulo }}</span>
            <span class="block text-xs text-m-muted">{{ TIPOS.given.sub }} · entra em "A Receber"</span>
          </span>
        </button>
        <button
          @click="form.type = 'received'"
          class="w-full flex items-center gap-4 p-4 rounded-2xl border-2 border-m-expense/40 bg-m-expense/10 hover:bg-m-expense/20 text-left transition-colors"
        >
          <span class="h-11 w-11 rounded-xl bg-m-expense text-white flex items-center justify-center shrink-0">
            <svg xmlns="http://www.w3.org/2000/svg" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="12" y1="5" x2="12" y2="19"></line><polyline points="19 12 12 19 5 12"></polyline></svg>
          </span>
          <span>
            <span class="block font-semibold text-m-expense">{{ TIPOS.received.rotulo }}</span>
            <span class="block text-xs text-m-muted">{{ TIPOS.received.sub }} · entra em "A Pagar"</span>
          </span>
        </button>
        <button
          @click="form.type = 'fgts'"
          class="w-full flex items-center gap-4 p-4 rounded-2xl border-2 border-blue-500/40 bg-blue-500/10 hover:bg-blue-500/20 text-left transition-colors"
        >
          <span class="h-11 w-11 rounded-xl bg-blue-500 text-white flex items-center justify-center shrink-0">
            <svg xmlns="http://www.w3.org/2000/svg" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="12" x="2" y="6" rx="2"/><path d="M12 12h.01M17 12h.01M7 12h.01"/></svg>
          </span>
          <span>
            <span class="block font-semibold text-blue-500">{{ TIPOS.fgts.rotulo }}</span>
            <span class="block text-xs text-m-muted">{{ TIPOS.fgts.sub }} · entra em "FGTS"</span>
          </span>
        </button>
      </div>

      <div v-else class="p-6 overflow-y-auto space-y-4">
        <div>
          <label class="block text-xs font-medium text-m-muted uppercase tracking-wider mb-1">Descrição</label>
          <input
            v-model="form.description"
            class="w-full bg-m-surface-overlay border border-m-surface-border rounded-xl px-4 py-2.5 focus:outline-none focus:ring-2 focus:ring-m-accent/60"
            :placeholder="form.type === 'received' ? 'Ex: Peguei com o João' : form.type === 'fgts' ? 'Ex: Saque-aniversário FGTS' : 'Ex: Emprestei para o João'"
          />
        </div>

        <div class="grid grid-cols-2 gap-4">
          <div :class="loanToEdit && form.type !== 'given' ? 'col-span-2' : ''">
            <label class="block text-xs font-medium text-m-muted uppercase tracking-wider mb-1">{{ termos.valor }}</label>
            <div class="relative">
              <span class="absolute left-3 top-1/2 -translate-y-1/2 text-m-muted font-medium">R$</span>
              <input
                v-model="form.amount"
                type="number"
                step="0.01"
                class="w-full bg-m-surface-overlay border border-m-surface-border rounded-xl pl-10 pr-4 py-2.5 focus:outline-none focus:ring-2 focus:ring-m-accent/60"
                placeholder="0,00"
              />
            </div>
          </div>

          <div v-if="form.type === 'given'">
            <label class="block text-xs font-medium text-m-muted uppercase tracking-wider mb-1">Valor a Receber</label>
            <div class="relative">
              <span class="absolute left-3 top-1/2 -translate-y-1/2 text-m-muted font-medium">R$</span>
              <input
                v-model="form.expectedAmount"
                type="number"
                step="0.01"
                class="w-full bg-m-surface-overlay border border-m-surface-border rounded-xl pl-10 pr-4 py-2.5 focus:outline-none focus:ring-2 focus:ring-m-accent/60"
                placeholder="0,00 (Opcional)"
              />
            </div>
          </div>

          <div v-if="!loanToEdit">
            <label class="block text-xs font-medium text-m-muted uppercase tracking-wider mb-1">Parcelas</label>
            <input
              v-model="form.installments"
              type="number"
              min="1"
              step="1"
              class="w-full bg-m-surface-overlay border border-m-surface-border rounded-xl px-4 py-2.5 focus:outline-none focus:ring-2 focus:ring-m-accent/60"
            />
          </div>
        </div>

        <div>
          <label class="block text-xs font-medium text-m-muted uppercase tracking-wider mb-1">Data</label>
          <input
            v-model="form.date"
            type="date"
            class="w-full bg-m-surface-overlay border border-m-surface-border rounded-xl px-4 py-2.5 focus:outline-none focus:ring-2 focus:ring-m-accent/60 [color-scheme:dark]"
          />
        </div>

        <div>
          <label class="block text-xs font-medium text-m-muted uppercase tracking-wider mb-1">
            {{ termos.conta }}{{ form.type === 'given' ? '' : ' (opcional)' }}
          </label>
          <select
            v-model="form.accountId"
            class="w-full bg-m-surface-overlay border border-m-surface-border rounded-xl px-4 py-2.5 focus:outline-none focus:ring-2 focus:ring-m-accent/60 cursor-pointer"
          >
            <option :value="null">Selecionar conta...</option>
            <optgroup label="Contas" v-if="normalAccounts.length > 0">
              <option v-for="acc in normalAccounts" :key="acc.id" :value="acc.id">{{ nomeDaConta(acc) }}</option>
            </optgroup>
            <optgroup label="Cartões de Crédito" v-if="creditCardAccounts.length > 0">
              <option v-for="acc in creditCardAccounts" :key="acc.id" :value="acc.id">{{ nomeDaConta(acc) }}</option>
            </optgroup>
          </select>
        </div>

        <div>
          <label class="block text-xs font-medium text-m-muted uppercase tracking-wider">
            <span class="inline-flex items-center justify-center h-4 w-4 mr-1 rounded-full bg-m-surface-overlay text-[10px]">1</span>{{ termos.comp1 }}
          </label>
          <p class="text-[11px] text-m-muted mb-1.5">{{ termos.comp1Dica }}</p>
          
          <!-- View Existing Receipt -->
          <div v-if="loadingReceipt" class="animate-pulse bg-m-surface-border h-32 w-full rounded-xl mb-3"></div>
          <div
            v-else-if="receiptBlobUrl"
            class="relative mb-3 flex justify-center bg-m-surface-base border border-m-surface-border rounded-xl p-2 overflow-hidden max-h-64 cursor-zoom-in"
            :class="{ 'h-64': isPdf }"
            title="Clique para ampliar"
            @click="anexoAberto = { url: receiptBlobUrl, pdf: isPdf, nome: receiptName }"
          >
            <img v-if="!isPdf" :src="receiptBlobUrl" class="max-w-full max-h-full object-contain rounded" />
            <template v-else>
              <iframe :src="receiptBlobUrl" class="w-full h-full rounded" title="Comprovante PDF"></iframe>
              <!-- O iframe engole o clique: a capa por cima abre o anexo ampliado. -->
              <div class="absolute inset-0"></div>
            </template>
          </div>

          <a
            v-if="!loadingReceipt && receiptBlobUrl"
            :href="receiptBlobUrl"
            :download="receiptName"
            class="mb-3 inline-flex items-center gap-1.5 px-3 py-2 rounded-xl border border-m-surface-border bg-m-surface-raised text-sm font-medium text-m-fg hover:bg-m-surface-overlay transition-colors"
          >
            <Download class="w-4 h-4" /> Baixar anexo
          </a>

          <!-- Upload New Receipt -->
          <input
            type="file"
            accept="image/png,image/jpeg,image/webp,application/pdf"
            class="w-full text-sm text-m-muted file:mr-3 file:px-3 file:py-2 file:rounded-xl file:border-0 file:bg-m-surface-raised file:text-m-fg mb-2"
            @change="onFileChange"
          />
        </div>

        <!-- Payment Receipt -->
        <div v-if="loanToEdit || form.status === 'paid'" class="border-t border-m-surface-border/50 pt-4 space-y-3">
          <label class="block text-xs font-medium text-m-muted uppercase tracking-wider">
            <span class="inline-flex items-center justify-center h-4 w-4 mr-1 rounded-full bg-m-surface-overlay text-[10px]">2</span>{{ termos.etapa2 }}
          </label>
          <div>
            <div class="text-xs font-medium text-m-muted uppercase tracking-wider">{{ termos.comp2 }}</div>
            <p class="text-[11px] text-m-muted mb-1.5">{{ termos.comp2Dica }}</p>
          
          <!-- View Existing Payment Receipt -->
          <div v-if="loadingPaymentReceipt" class="animate-pulse bg-m-surface-border h-32 w-full rounded-xl mb-3"></div>
          <div
            v-else-if="paymentReceiptBlobUrl"
            class="relative mb-3 flex justify-center bg-m-surface-base border border-m-surface-border rounded-xl p-2 overflow-hidden max-h-64 cursor-zoom-in"
            :class="{ 'h-64': isPaymentPdf }"
            title="Clique para ampliar"
            @click="anexoAberto = { url: paymentReceiptBlobUrl, pdf: isPaymentPdf, nome: paymentReceiptName }"
          >
            <img v-if="!isPaymentPdf" :src="paymentReceiptBlobUrl" class="max-w-full max-h-full object-contain rounded" />
            <template v-else>
              <iframe :src="paymentReceiptBlobUrl" class="w-full h-full rounded" title="Comprovante de Pagamento PDF"></iframe>
              <!-- O iframe engole o clique: a capa por cima abre o anexo ampliado. -->
              <div class="absolute inset-0"></div>
            </template>
          </div>

          <a
            v-if="!loadingPaymentReceipt && paymentReceiptBlobUrl"
            :href="paymentReceiptBlobUrl"
            :download="paymentReceiptName"
            class="mb-3 inline-flex items-center gap-1.5 px-3 py-2 rounded-xl border border-m-surface-border bg-m-surface-raised text-sm font-medium text-m-fg hover:bg-m-surface-overlay transition-colors"
          >
            <Download class="w-4 h-4" /> Baixar anexo
          </a>

          <!-- Upload New Payment Receipt -->
          <input
            type="file"
            accept="image/png,image/jpeg,image/webp,application/pdf"
            class="w-full text-sm text-m-muted file:mr-3 file:px-3 file:py-2 file:rounded-xl file:border-0 file:bg-m-surface-raised file:text-m-fg"
            @change="onPaymentFileChange"
          />
          </div>
          <div v-if="loanToEdit" class="grid grid-cols-2 gap-2">
            <button
              @click="form.status = 'active'"
              class="px-4 py-2.5 rounded-xl border border-m-surface-border font-medium transition-colors"
              :class="form.status === 'active' ? 'bg-orange-500/15 text-orange-500 border-orange-500/50' : 'bg-m-surface-overlay text-m-muted'"
            >
              {{ termos.aberto }}
            </button>
            <button
              @click="handlePagoClick"
              class="px-4 py-2.5 rounded-xl border border-m-surface-border font-medium transition-colors"
              :class="form.status === 'paid' ? 'bg-emerald-500/20 text-emerald-500 border-emerald-500/50' : 'bg-m-surface-overlay text-m-muted'"
            >
              {{ termos.pago }}
            </button>
          </div>
        </div>
      </div>

      <footer class="p-6 border-t border-m-surface-border bg-m-surface-raised/30 flex justify-between gap-3">
        <button
          v-if="loanToEdit"
          @click="destroy"
          :disabled="loading"
          class="px-4 py-2 rounded-xl text-red-400 hover:bg-red-400/10 transition-colors font-medium text-sm disabled:opacity-50"
        >
          Apagar
        </button>
        <div v-else class="flex-1"></div>

        <div class="flex gap-3">
          <button
            @click="show = false"
            :disabled="loading"
            class="px-4 py-2 rounded-xl text-m-muted hover:bg-m-surface-overlay transition-colors font-medium text-sm disabled:opacity-50"
          >
            Cancelar
          </button>
          <button
            @click="save"
            v-if="form.type"
            :disabled="loading || !form.description || !form.amount"
            class="px-6 py-2 rounded-xl text-white font-medium text-sm transition-colors disabled:opacity-50 flex items-center gap-2"
            :class="corSalvar"
          >
            <div v-if="loading" class="w-4 h-4 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
            Salvar
          </button>
        </div>
      </footer>
    </div>
  </div>

  <Teleport to="body">
    <div
      v-if="show && anexoAberto"
      class="fixed inset-0 flex items-center justify-center bg-black/95 p-4 cursor-zoom-out"
      style="z-index: 9999;"
      @click="anexoAberto = null"
    >
      <img v-if="!anexoAberto.pdf" :src="anexoAberto.url" class="max-w-full max-h-full object-contain rounded-xl shadow-2xl" />
      <iframe
        v-else
        :src="anexoAberto.url"
        class="w-full h-full max-w-4xl max-h-[90vh] rounded-xl shadow-2xl bg-white"
        title="Comprovante PDF"
      ></iframe>
      <div class="absolute top-4 right-4 flex items-center gap-2">
        <a
          :href="anexoAberto.url"
          :download="anexoAberto.nome"
          @click.stop
          class="inline-flex items-center gap-1.5 px-3 py-2 rounded-full bg-black/50 hover:bg-black/80 text-white text-sm font-medium transition-colors"
        >
          <Download class="w-4 h-4" /> Baixar anexo
        </a>
        <button
          @click.stop="anexoAberto = null"
          class="text-white hover:text-gray-300 bg-black/50 hover:bg-black/80 p-2 rounded-full transition-colors"
          aria-label="Fechar anexo"
        >
          <svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="18" y1="6" x2="6" y2="18"></line><line x1="6" y1="6" x2="18" y2="18"></line></svg>
        </button>
      </div>
    </div>
  </Teleport>
</template>
