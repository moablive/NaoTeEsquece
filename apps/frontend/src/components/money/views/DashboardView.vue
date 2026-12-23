<script setup lang="ts">
import { computed, onMounted, ref, defineAsyncComponent, onUnmounted } from 'vue';
import { api } from '@/lib/money/api';
import DashboardKPIs from '@/components/money/dashboard/DashboardKPIs.vue';
import DashboardAccounts from '@/components/money/dashboard/DashboardAccounts.vue';
import DashboardCreditCards from '@/components/money/dashboard/DashboardCreditCards.vue';
import DashboardCategories from '@/components/money/dashboard/DashboardCategories.vue';
import DashboardUpcoming from '@/components/money/dashboard/DashboardUpcoming.vue';
import DashboardMensalidades from '@/components/money/dashboard/DashboardMensalidades.vue';
import Modal from '@/components/money/modals/Modal.vue';
import { useConfirmDialog } from '@/composables/money/useConfirmDialog';

const { confirm } = useConfirmDialog();
import type { CategoryRankingResponse, DashboardSummaryResponse, SpendingEvolutionResponse } from '@/lib/money/models';

// Lazy-load the modal so it's not in the initial bundle
const NewAccountModal = defineAsyncComponent(() => import('@/components/money/modals/NewAccountModal.vue'));
const TransactionDetailsModal = defineAsyncComponent(() => import('@/components/money/modals/TransactionDetailsModal.vue'));
const LoanModal = defineAsyncComponent(() => import('@/components/money/modals/LoanModal.vue'));
const PayInvoiceModal = defineAsyncComponent(() => import('@/components/money/modals/PayInvoiceModal.vue'));
const SubscriptionModal = defineAsyncComponent(() => import('@/components/money/modals/SubscriptionModal.vue'));
const ConfirmPaymentModal = defineAsyncComponent(() => import('@/components/money/modals/ConfirmPaymentModal.vue'));
const LinkTransactionModal = defineAsyncComponent(() => import('@/components/money/modals/LinkTransactionModal.vue'));


const summary = ref<DashboardSummaryResponse | null>(null);
const evolution = ref<SpendingEvolutionResponse | null>(null);
const ranking = ref<CategoryRankingResponse | null>(null);
const accounts = ref<any[]>([]);
const subscriptionsSummary = ref<any | null>(null);
const upcomingTransactions = ref<any[]>([]);
const mensalidadesList = ref<any[]>([]);
const categories = ref<any[]>([]);

const loadingSummary = ref(true);
const loadingRanking = ref(true);
const loadingAccounts = ref(true);
const loadingUpcoming = ref(true);
const loadingMensalidades = ref(true);

const upcomingList = computed(() => upcomingTransactions.value);

const showEditAccount = ref(false);
const editingAccount = ref<any | null>(null);
const showCreate = ref(false);
const createType = ref<'expense' | 'income'>('expense');
const editingTransaction = ref<any | null>(null);

const showTransactionDetails = ref(false);
const transactionToView = ref<any | null>(null);

const showLoanModal = ref(false);
const loanToEdit = ref<any | null>(null);

const showSubscriptionModal = ref(false);
const subscriptionToEdit = ref<any | null>(null);

const showConfirmPayment = ref(false);
const itemToPay = ref<any | null>(null);

const showConfirmDismiss = ref(false);
const itemToDismiss = ref<any | null>(null);
const dismissedKeys = ref<string[]>(JSON.parse(localStorage.getItem('money:dismissedUpcoming') || '[]'));
const customDatesUpcoming = ref<Record<string, string>>(JSON.parse(localStorage.getItem('money:customDatesUpcoming') || '{}'));

const showPayInvoice = ref(false);
const payingAccount = ref<any | null>(null);

const showCreditCardActionModal = ref(false);
const creditCardActionItem = ref<any | null>(null);

const showUpcomingActionModal = ref(false);
const upcomingActionItem = ref<any | null>(null);

const showChangeDateModal = ref(false);
const changeDateValue = ref('');

const showLinkTransaction = ref(false);
// Set when the link modal is settling a card invoice instead of a subscription.
const linkingCreditCard = ref<any | null>(null);

const brl = (n: number | string) => Number(n).toLocaleString('pt-BR', { style: 'currency', currency: 'BRL' });

function handleActionItem(item: any) {
  upcomingActionItem.value = item;
  showUpcomingActionModal.value = true;
}

function choosePayUpcoming() {
  showUpcomingActionModal.value = false;
  if (upcomingActionItem.value) {
    handlePayUpcoming(upcomingActionItem.value);
  }
}

function chooseLinkUpcoming() {
  showUpcomingActionModal.value = false;
  if (!upcomingActionItem.value) return;
  // A fatura row carries the card in `account` — link against the card itself.
  linkingCreditCard.value = upcomingActionItem.value.isCreditCard
    ? upcomingActionItem.value.account
    : null;
  showLinkTransaction.value = true;
}

function chooseEditUpcoming() {
  showUpcomingActionModal.value = false;
  if (!upcomingActionItem.value) return;
  
  changeDateValue.value = upcomingActionItem.value.occurredAt.slice(0, 10);
  showChangeDateModal.value = true;
}

function requestReceipt() {
  if (!upcomingActionItem.value) return;
  const item = upcomingActionItem.value;
  const amount = brl(Math.abs(Number(item.amount)));
  const text = `Olá! Poderia me enviar o comprovante referente a "${item.description}" no valor de ${amount}?`;
  const url = `https://wa.me/?text=${encodeURIComponent(text)}`;
  window.open(url, '_blank');
  showUpcomingActionModal.value = false;
}

function saveCustomDate() {
  if (!upcomingActionItem.value || !changeDateValue.value) return;
  const item = upcomingActionItem.value;
  
  const newDate = new Date(`${changeDateValue.value}T12:00:00Z`).toISOString();
  customDatesUpcoming.value[item.itemKey] = newDate;
  localStorage.setItem('money:customDatesUpcoming', JSON.stringify(customDatesUpcoming.value));
  
  showChangeDateModal.value = false;
  loadData();
}

function chooseDismissUpcoming() {
  showUpcomingActionModal.value = false;
  if (upcomingActionItem.value) {
    handleDismissUpcoming(upcomingActionItem.value);
  }
}

async function handleDeleteTransactionFromDashboard() {
  if (!transactionToView.value) return;
  if (!(await confirm('Tem certeza que deseja excluir esta transação?'))) return;
  try {
    await api.delete(`/transactions/${transactionToView.value.id}`);
    showTransactionDetails.value = false;
    transactionToView.value = null;
    loadData();
  } catch (err) {
    console.error('Failed to delete transaction', err);
  }
}

function handlePayUpcoming(item: any) {
  if (item.isCreditCard) {
    payingAccount.value = item.account;
    showPayInvoice.value = true;
  } else if (item.isLoan) {
    loanToEdit.value = item.originalItem;
    showLoanModal.value = true;
  } else if (item.isSubscription) {
    itemToPay.value = item;
    showConfirmPayment.value = true;
  } else {
    transactionToView.value = item;
    showTransactionDetails.value = true;
  }
}

function handleDismissUpcoming(item: any) {
  itemToDismiss.value = item;
  showConfirmDismiss.value = true;
}

function confirmDismiss() {
  if (!itemToDismiss.value) return;
  const key = itemToDismiss.value.itemKey;
  if (!dismissedKeys.value.includes(key)) dismissedKeys.value.push(key);
  localStorage.setItem('money:dismissedUpcoming', JSON.stringify(dismissedKeys.value));
  showConfirmDismiss.value = false;
  itemToDismiss.value = null;
  loadData();
}

const categoriesMap = computed(() => {
  return new Map(categories.value.map(c => [c.id, c]));
});

function editAccount(acc: any) {
  editingAccount.value = acc;
  showEditAccount.value = true;
}

function handleCloseAccount() {
  showEditAccount.value = false;
  editingAccount.value = null;
}

function payInvoice(acc: any) {
  payingAccount.value = acc;
  showPayInvoice.value = true;
}

function handleCreditCardAction(acc: any) {
  creditCardActionItem.value = acc;
  showCreditCardActionModal.value = true;
}

function chooseEditCreditCard() {
  showCreditCardActionModal.value = false;
  if (creditCardActionItem.value) {
    editAccount(creditCardActionItem.value);
  }
}

function choosePayCreditCardInvoice() {
  showCreditCardActionModal.value = false;
  if (creditCardActionItem.value) {
    payInvoice(creditCardActionItem.value);
  }
}

function chooseLinkCreditCard() {
  showCreditCardActionModal.value = false;
  if (creditCardActionItem.value) {
    linkingCreditCard.value = creditCardActionItem.value;
    showLinkTransaction.value = true;
  }
}

const loadSummary = async () => {
  loadingSummary.value = true;
  try {
    const [summaryRes, subscriptionsRes, evolutionRes] = await Promise.all([
      api.get<DashboardSummaryResponse>('/dashboard/summary'),
      api.get<any>('/subscriptions/summary'),
      // Evolução acumulada do mês (atual vs. anterior): sparkline e variação
      // do card de Despesas. Falha aqui não derruba os outros KPIs.
      api.get<SpendingEvolutionResponse>('/dashboard/spending-evolution').catch(() => null),
    ]);
    summary.value = summaryRes;
    subscriptionsSummary.value = subscriptionsRes;
    evolution.value = evolutionRes;
  } catch (e) {
    console.error(e);
  } finally {
    loadingSummary.value = false;
  }
};

const loadRanking = async () => {
  loadingRanking.value = true;
  try {
    ranking.value = await api.get<CategoryRankingResponse>('/dashboard/categories/ranking?type=expense&includeZero=true');
  } catch (e) {
    console.error(e);
  } finally {
    loadingRanking.value = false;
  }
};

const loadAccounts = async () => {
  loadingAccounts.value = true;
  try {
    accounts.value = await api.get<any[]>('/accounts');
  } catch (e) {
    console.error(e);
  } finally {
    loadingAccounts.value = false;
  }
};

const loadUpcoming = async (fromParam: string, toParam: string, fromDate: Date, _toDate: Date, upcomingFromDate: Date, upcomingToDate: Date, updateUpcoming = true) => {
  loadingMensalidades.value = true;
  if (updateUpcoming) loadingUpcoming.value = true;
  try {
    const promises: Promise<any>[] = [
      api.get<any[]>(`/transactions?sort=date_desc&limit=200&from=${fromParam}&to=${toParam}`),
      api.get<any[]>('/categories'),
      api.get<any>('/loans/summary'),
      api.get<any>('/subscriptions/summary'),
    ];

    const [transactionsRes, categoriesRes, loansRes, subscriptionsRes] = await Promise.all(promises);
    
    categories.value = categoriesRes;

    const upcomingLoans = loansRes.items.filter((loan: any) => {
      if (loan.status !== 'active') return false;
      const loanDate = new Date(loan.date);
      // Empréstimo em aberto já vencido continua na lista (atrasado), só o limite futuro vale.
      return loanDate <= upcomingToDate;
    }).map((loan: any) => {
      const type = loan.type === 'received' ? 'expense' : 'income';
      const amount = type === 'expense' ? -Math.abs(Number(loan.amount)) : Math.abs(Number(loan.amount));
      const originalDateStr = loan.date;
      const monthStr = originalDateStr.slice(0, 7);
      const itemKey = `${loan.id}_${monthStr}`;
      
      let displayDate = originalDateStr;
      if (customDatesUpcoming.value[itemKey]) {
        displayDate = customDatesUpcoming.value[itemKey];
      }
      
      return {
        id: loan.id,
        description: loan.description,
        amount: amount,
        type: type,
        occurredAt: displayDate,
        originalOccurredAt: originalDateStr,
        itemKey: itemKey,
        categoryId: null,
        isLoan: true,
        loanType: loan.type,
        originalItem: loan
      };
    });

    const today = new Date();
    today.setHours(0, 0, 0, 0);

    const creditCardInvoices = accounts.value
      .filter(a => a.type === 'credit_card' && Number(a.currentBalance) !== 0 && !a.freezeBalance)
      .map(card => {
        let dueDate = new Date(today.getFullYear(), today.getMonth(), card.dueDay || card.closingDay || 1, 12, 0, 0);
        if (dueDate < today) {
           dueDate.setMonth(dueDate.getMonth() + 1);
        }
        
        const originalDateStr = dueDate.toISOString();
        const monthStr = originalDateStr.slice(0, 7);
        const itemKey = `cc-${card.id}_${monthStr}`;
        
        let displayDate = originalDateStr;
        if (customDatesUpcoming.value[itemKey]) {
          displayDate = customDatesUpcoming.value[itemKey];
        }
        
        return {
          id: `cc-${card.id}`,
          description: `Fatura ${card.name}`,
          amount: -Math.abs(Number(card.currentBalance)),
          type: 'expense',
          occurredAt: displayDate,
          originalOccurredAt: originalDateStr,
          itemKey: itemKey,
          categoryId: null,
          isCreditCard: true,
          account: card
        };
      })
      .filter(cc => {
         const d = new Date(cc.originalOccurredAt);
         return d >= upcomingFromDate && d <= upcomingToDate;
      });
    const upcomingSubscriptions = (subscriptionsRes?.items || []).filter((sub: any) => {
      if (sub.status !== 'active') return false;
      return true;
    }).map((sub: any) => {
      let subDate = new Date(fromDate.getFullYear(), fromDate.getMonth(), sub.billingDay || 1, 12, 0, 0);
      
      const originalDateStr = subDate.toISOString();
      const monthStr = originalDateStr.slice(0, 7);
      const itemKey = `sub-${sub.id}-${monthStr}_${monthStr}`;

      const hasPaid = transactionsRes.some((t: any) => {
        return t.subscriptionId === sub.id && t.status === 'paid' && t.occurredAt.slice(0, 7) === monthStr;
      });
      
      const isDismissed = dismissedKeys.value.includes(itemKey);
      const isPaid = hasPaid || isDismissed;
      
      let displayDate = originalDateStr;
      if (customDatesUpcoming.value[itemKey]) {
        displayDate = customDatesUpcoming.value[itemKey];
      }
      
      return {
        id: `sub-${sub.id}-${monthStr}`,
        description: sub.description,
        amount: sub.type === 'expense' ? -Math.abs(Number(sub.amount)) : Math.abs(Number(sub.amount)),
        type: sub.type || 'expense',
        occurredAt: displayDate,
        originalOccurredAt: originalDateStr,
        itemKey: itemKey,
        categoryId: sub.categoryId,
        isSubscription: true,
        customIconUrl: sub.customIconUrl ?? '/banks/generic.svg',
        originalItem: sub,
        statusTag: isPaid ? 'paid' : 'pending'
      };
    }).sort((a: any, b: any) => new Date(a.occurredAt).getTime() - new Date(b.occurredAt).getTime());
    
    mensalidadesList.value = upcomingSubscriptions;

    const pendingTransactions = transactionsRes.filter((t: any) => t.status === 'pending').map((t: any) => {
      const originalDateStr = t.occurredAt;
      const monthStr = originalDateStr.slice(0, 7);
      const itemKey = `${t.id}_${monthStr}`;
      
      let displayDate = originalDateStr;
      if (customDatesUpcoming.value[itemKey]) {
        displayDate = customDatesUpcoming.value[itemKey];
      }
      return {
        ...t,
        occurredAt: displayDate,
        originalOccurredAt: originalDateStr,
        itemKey: itemKey
      };
    });

    if (updateUpcoming) {
      upcomingTransactions.value = [...pendingTransactions, ...upcomingLoans, ...creditCardInvoices]
        .filter((t: any) => {
           const d = new Date(t.originalOccurredAt);
           // Pendência já vencida continua na lista (atrasada), como o empréstimo em aberto:
           // sumir com uma conta a pagar vencida é o pior que esta tela pode fazer.
           const pendenteVencida = t.status === 'pending' && !t.isCreditCard;
           return !dismissedKeys.value.includes(t.itemKey) && (t.isLoan || pendenteVencida || d >= upcomingFromDate) && d <= upcomingToDate;
        })
        .sort((a: any, b: any) => new Date(a.occurredAt).getTime() - new Date(b.occurredAt).getTime());
    }
  } catch (e) {
    console.error(e);
  } finally {
    loadingMensalidades.value = false;
    if (updateUpcoming) loadingUpcoming.value = false;
  }
};

const selectedDate = ref(new Date());
const monthLabel = new Date().toLocaleDateString('pt-BR', { month: 'long', year: 'numeric' });

// O botão de navegar mês pertence apenas às Mensalidades: recarrega só esse painel,
// deixando "Próximos Lançamentos" intacto (visão fixa ancorada em hoje).
function prevMonth() {
  const d = new Date(selectedDate.value);
  d.setMonth(d.getMonth() - 1);
  selectedDate.value = d;
  reloadMonthData(false);
}

function nextMonth() {
  const d = new Date(selectedDate.value);
  d.setMonth(d.getMonth() + 1);
  selectedDate.value = d;
  reloadMonthData(false);
}

function resetMonth() {
  selectedDate.value = new Date();
  reloadMonthData(false);
}

function reloadMonthData(updateUpcoming = true) {
  const year = selectedDate.value.getFullYear();
  const month = selectedDate.value.getMonth();

  const selectedFromDate = new Date(year, month, 1, 0, 0, 0, 0);
  const selectedToDate = new Date(year, month + 1, 0, 23, 59, 59, 999);

  const today = new Date();

  // "Próximos Lançamentos": sempre a partir do dia 01 do mês atual e ~60 dias pra frente,
  // cobrindo o mês atual + os 2 meses seguintes (ex.: hoje 22/07 => meses 07, 08 e 09).
  const upcomingFromDate = new Date(today.getFullYear(), today.getMonth(), 1, 0, 0, 0, 0);
  const upcomingToDate = new Date(today.getFullYear(), today.getMonth() + 3, 0, 23, 59, 59, 999);

  // Make sure we fetch enough data for both the selected month AND the upcoming window
  const fetchFromDate = new Date(Math.min(selectedFromDate.getTime(), upcomingFromDate.getTime()));
  const fetchToDate = new Date(Math.max(selectedToDate.getTime(), upcomingToDate.getTime()));

  const fromParam = fetchFromDate.toISOString();
  const toParam = fetchToDate.toISOString();

  loadUpcoming(fromParam, toParam, selectedFromDate, selectedToDate, upcomingFromDate, upcomingToDate, updateUpcoming);
}

const loadData = () => {
  loadSummary();
  loadRanking();
  loadAccounts().then(() => {
    reloadMonthData();
  });
};

onMounted(() => {
  loadData();
  window.addEventListener('transaction-created', loadData);
});

onUnmounted(() => {
  window.removeEventListener('transaction-created', loadData);
});
</script>

<template>
    <div class="mx-auto w-full max-w-[2000px] px-4 sm:px-6 lg:px-8 py-8 space-y-6 relative z-10">
      
      <header class="flex items-end justify-between gap-4 flex-wrap mb-2">
        <div>
          <p class="text-[11px] font-semibold uppercase tracking-[0.2em] text-m-muted mb-1">Visão geral</p>
          <h1 class="text-3xl font-bold tracking-tight text-m-fg font-display">Dashboard</h1>
        </div>
        <div class="flex items-center gap-2 flex-wrap">
          <span class="mny-btn-ghost !py-1.5 text-xs capitalize cursor-default">
            <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="4" rx="2" ry="2"/><line x1="16" x2="16" y1="2" y2="6"/><line x1="8" x2="8" y1="2" y2="6"/><line x1="3" x2="21" y1="10" y2="10"/></svg>
            {{ monthLabel }}
          </span>
          <button class="mny-btn-primary" @click="editingTransaction = null; createType = 'expense'; showCreate = true">
            <svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/></svg>
            Novo lançamento
          </button>
        </div>
      </header>

      <DashboardKPIs
        :summary="summary"
        :subscriptionsSummary="subscriptionsSummary"
        :evolution="evolution"
        :accounts="accounts"
        :loading="loadingSummary"
      />

      <!-- Bottom row: Accounts, CreditCards, Categories, Upcoming -->
      <section class="grid grid-cols-1 md:grid-cols-2 2xl:grid-cols-5 gap-6">
        <DashboardAccounts 
          :accounts="accounts"
          :loading="loadingAccounts"
          @edit-account="editAccount"
        />
        <DashboardCreditCards 
          :accounts="accounts"
          :loading="loadingAccounts"
          @action="handleCreditCardAction"
        />
        <DashboardCategories 
          :ranking="ranking"
          :loading="loadingRanking"
        />
        <DashboardUpcoming 
          :upcomingTransactions="upcomingList"
          :categoriesMap="categoriesMap"
          :loading="loadingUpcoming"
          @action="handleActionItem"
          @pay="handlePayUpcoming"
          @dismiss="handleDismissUpcoming"
        />
        <DashboardMensalidades
          :mensalidadesList="mensalidadesList"
          :categoriesMap="categoriesMap"
          :loading="loadingMensalidades"
          :selectedDate="selectedDate"
          @action="handleActionItem"
          @pay="handlePayUpcoming"
          @dismiss="handleDismissUpcoming"
          @prev-month="prevMonth"
          @next-month="nextMonth"
          @reset-month="resetMonth"
        />
      </section>
    </div>

    <!-- The modal is only loaded when showEditAccount becomes true -->
    <NewAccountModal
      v-if="showEditAccount"
      v-model:open="showEditAccount"
      :account="editingAccount"
      @update:open="val => { if (!val) handleCloseAccount(); }"
      @created="loadData"
    />

    <NewTransactionModal
      v-model:open="showCreate"
      :transaction="editingTransaction"
      :defaultType="createType"
      @update:open="val => { if (!val) editingTransaction = null; }"
      @created="loadData"
    />

    <TransactionDetailsModal
      v-if="showTransactionDetails"
      v-model:open="showTransactionDetails"
      :transaction="transactionToView"
      :accountName="transactionToView?.accountId ? accounts.find(a => a.id === transactionToView.accountId)?.name : undefined"
      :categoryName="transactionToView?.categoryId ? categoriesMap.get(transactionToView.categoryId)?.name : undefined"
      :categoryColor="transactionToView?.categoryId ? categoriesMap.get(transactionToView.categoryId)?.color : undefined"
      @edit="() => { showTransactionDetails = false; editingTransaction = transactionToView; showCreate = true; }"
      @delete="handleDeleteTransactionFromDashboard"
    />

    <Modal :open="showConfirmDismiss" title="Remover do Mês" @close="showConfirmDismiss = false">
      <div class="space-y-4">
        <p class="text-sm text-m-muted">
          Tem certeza que deseja remover <strong>{{ itemToDismiss?.description }}</strong> do painel neste mês?
        </p>
        <div class="flex justify-end gap-2 pt-2">
          <button @click="showConfirmDismiss = false" class="px-4 py-2 rounded-xl border border-m-surface-border text-m-muted hover:text-m-fg">Cancelar</button>
          <button @click="confirmDismiss" class="px-4 py-2 rounded-xl bg-m-expense text-white font-medium hover:bg-m-expense/80">Remover</button>
        </div>
      </div>
    </Modal>

    <LoanModal
      v-if="showLoanModal"
      v-model:show="showLoanModal"
      :loan-to-edit="loanToEdit"
      @saved="loadData"
      @deleted="loadData"
    />

    <SubscriptionModal
      v-if="showSubscriptionModal"
      v-model:show="showSubscriptionModal"
      :subscription-to-edit="subscriptionToEdit"
      @saved="loadData"
      @deleted="loadData"
    />

    <Modal :open="showCreditCardActionModal" title="Opções do Cartão" @close="showCreditCardActionModal = false">
      <div class="space-y-6">
        <div class="relative p-5 rounded-2xl overflow-hidden shadow-lg border border-m-surface-border/50 bg-gradient-to-br from-m-surface-overlay to-m-surface-raised/80 group">
          <div class="absolute inset-0 bg-gradient-to-br from-m-accent/5 to-transparent opacity-0 group-hover:opacity-100 transition-opacity"></div>
          <p class="text-xs font-semibold text-m-muted uppercase tracking-wider mb-1 flex items-center gap-2">
             Cartão de Crédito
          </p>
          <p class="text-base font-medium text-m-fg truncate relative z-10">{{ creditCardActionItem?.name }}</p>
          <p class="text-3xl font-bold text-m-expense mt-2 font-display tracking-tight relative z-10" v-if="creditCardActionItem">
            {{ brl(Math.abs(Number(creditCardActionItem.currentBalance))) }}
          </p>
        </div>
        
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <button @click="choosePayCreditCardInvoice" 
                  class="col-span-1 sm:col-span-2 flex flex-col items-center justify-center gap-1.5 p-4 rounded-xl transition-all shadow-lg hover:-translate-y-0.5 active:translate-y-0"
                  :disabled="Math.abs(Number(creditCardActionItem?.currentBalance)) === 0"
                  :class="Math.abs(Number(creditCardActionItem?.currentBalance)) === 0 ? 'bg-m-surface-overlay border border-dashed border-m-surface-border text-m-muted shadow-none cursor-not-allowed hover:translate-y-0' : 'bg-gradient-to-b from-m-accent/90 to-m-accent hover:from-m-accent hover:to-m-accent/90 shadow-m-accent/25 text-white'">
            <!-- Fatura zerada: botão desabilitado com texto escuro (o branco sumia no fundo claro, 05/11/2026). -->
            <svg xmlns="http://www.w3.org/2000/svg" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="drop-shadow-sm"><polyline points="20 6 9 17 4 12"></polyline></svg>
            <span class="font-bold tracking-wide">Pagar Fatura</span>
            <span v-if="Math.abs(Number(creditCardActionItem?.currentBalance)) === 0" class="text-xs font-medium">Sem fatura em aberto</span>
          </button>
          
          <button @click="chooseLinkCreditCard"
                  :disabled="Math.abs(Number(creditCardActionItem?.currentBalance)) === 0"
                  class="col-span-1 sm:col-span-2 flex flex-col items-center justify-center gap-2 p-3.5 rounded-xl bg-m-surface-overlay/80 hover:bg-m-surface-raised border border-m-accent/40 hover:border-m-accent text-m-fg transition-all shadow-sm hover:shadow hover:-translate-y-0.5 group disabled:opacity-80 disabled:border-m-surface-border disabled:cursor-not-allowed disabled:hover:translate-y-0">
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-m-accent group-hover:scale-110 transition-transform"><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/></svg>
            <span class="text-sm font-bold text-m-fg">Vincular Lançamento do Livro Caixa</span>
          </button>

          <button @click="chooseEditCreditCard"
                  class="col-span-1 sm:col-span-2 flex flex-col items-center justify-center gap-2 p-3.5 rounded-xl bg-m-surface-overlay/80 hover:bg-m-surface-raised border border-m-surface-border/60 text-m-fg transition-all shadow-sm hover:shadow hover:-translate-y-0.5 group">
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-m-muted group-hover:text-m-fg transition-colors"><path d="M17 3a2.85 2.83 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z"/><path d="m15 5 4 4"/></svg>
            <span class="text-sm font-medium">Editar Cartão</span>
          </button>
        </div>
      </div>
    </Modal>

    <PayInvoiceModal
      v-model:open="showPayInvoice"
      :creditCard="payingAccount"
      @update:open="val => { if (!val) payingAccount = null; }"
      @paid="loadData"
    />

    <ConfirmPaymentModal
      v-if="showConfirmPayment"
      v-model:open="showConfirmPayment"
      :item="itemToPay"
      @paid="loadData"
    />

    <Modal :open="showUpcomingActionModal" :title="upcomingActionItem?.isSubscription ? 'Opções da Assinatura' : 'Opções do Lançamento'" @close="showUpcomingActionModal = false">
      <div class="space-y-6">
        <div class="relative p-5 rounded-2xl overflow-hidden shadow-lg border border-m-surface-border/50 bg-gradient-to-br from-m-surface-overlay to-m-surface-raised/80 group">
          <div class="absolute inset-0 bg-gradient-to-br from-m-accent/5 to-transparent opacity-0 group-hover:opacity-100 transition-opacity"></div>
          <p class="text-xs font-semibold text-m-muted uppercase tracking-wider mb-1 flex items-center gap-2">
             <span v-if="upcomingActionItem?.isSubscription">Assinatura Mensal</span>
             <span v-else-if="upcomingActionItem?.isCreditCard">Fatura de Cartão</span>
             <span v-else>Lançamento Recorrente</span>
          </p>
          <p class="text-base font-medium text-m-fg truncate relative z-10">{{ upcomingActionItem?.description }}</p>
          <p class="text-3xl font-bold mt-2 font-display tracking-tight relative z-10" :class="upcomingActionItem?.type === 'expense' ? 'text-m-expense' : 'text-m-income'" v-if="upcomingActionItem">
            {{ brl(Math.abs(Number(upcomingActionItem.amount))) }}
          </p>
          
           <div class="mt-3 inline-flex items-center gap-1.5 px-2 py-1 rounded-md bg-m-surface-base/50 text-xs text-m-fg/80 border border-m-surface-border/50">
             <svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-m-muted"><rect width="18" height="18" x="3" y="4" rx="2" ry="2"/><line x1="16" x2="16" y1="2" y2="6"/><line x1="8" x2="8" y1="2" y2="6"/><line x1="3" x2="21" y1="10" y2="10"/></svg>
             <span v-if="upcomingActionItem?.occurredAt">
               {{ new Date(upcomingActionItem.occurredAt).toLocaleDateString('pt-BR', { day: '2-digit', month: 'long', timeZone: 'UTC' }) }}
             </span>
           </div>
        </div>
        
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <button @click="choosePayUpcoming" 
                  v-if="!upcomingActionItem?.isSubscription"
                  class="col-span-1 sm:col-span-2 flex flex-col items-center justify-center gap-1.5 p-4 rounded-xl transition-all shadow-lg hover:-translate-y-0.5 active:translate-y-0"
                  :class="upcomingActionItem?.type === 'expense' ? 'bg-gradient-to-b from-m-expense/90 to-m-expense hover:from-m-expense hover:to-m-expense/90 shadow-m-expense/25' : 'bg-gradient-to-b from-m-income/90 to-m-income hover:from-m-income hover:to-m-income/90 shadow-m-income/25'">
            <svg xmlns="http://www.w3.org/2000/svg" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-white drop-shadow-sm"><polyline points="20 6 9 17 4 12"></polyline></svg>
            <span class="text-white font-bold tracking-wide">{{ upcomingActionItem?.type === 'income' ? 'Confirmar Recebimento' : 'Pagar Lançamento' }}</span>
          </button>
          
          <button @click="requestReceipt"
                  v-if="upcomingActionItem?.type === 'income'"
                  class="col-span-1 sm:col-span-2 flex flex-col items-center justify-center gap-2 p-3.5 rounded-xl bg-m-surface-overlay/80 hover:bg-m-surface-raised border border-m-surface-border/60 text-m-fg transition-all shadow-sm hover:shadow hover:-translate-y-0.5 group">
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-m-muted group-hover:text-m-fg transition-colors"><path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/></svg>
            <span class="text-sm font-medium">Pedir Comprovante</span>
          </button>

          <button @click="chooseEditUpcoming" 
                  class="flex flex-col items-center justify-center gap-2 p-3.5 rounded-xl bg-m-surface-overlay/80 hover:bg-m-surface-raised border border-m-surface-border/60 text-m-fg transition-all shadow-sm hover:shadow hover:-translate-y-0.5 group">
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-m-muted group-hover:text-m-fg transition-colors"><rect width="18" height="18" x="3" y="4" rx="2" ry="2"/><line x1="16" x2="16" y1="2" y2="6"/><line x1="8" x2="8" y1="2" y2="6"/><line x1="3" x2="21" y1="10" y2="10"/><path d="m9 16 2 2 4-4"/></svg>
            <span class="text-sm font-medium">Mudar Data</span>
          </button>
          
          <button @click="upcomingActionItem?.isSubscription ? choosePayUpcoming() : chooseDismissUpcoming()" 
                  class="flex flex-col items-center justify-center gap-2 p-3.5 rounded-xl bg-m-surface-overlay/80 hover:bg-m-surface-raised border border-m-surface-border/60 text-m-fg transition-all shadow-sm hover:shadow hover:-translate-y-0.5 group">
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-m-muted group-hover:text-m-fg transition-colors" v-if="!upcomingActionItem?.isSubscription"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-m-income group-hover:text-m-income transition-colors" v-else><polyline points="20 6 9 17 4 12"></polyline></svg>
            <span class="text-sm font-medium" v-if="upcomingActionItem?.isSubscription">Já Paguei</span>
            <span class="text-sm font-medium" v-else>Pular Mês</span>
          </button>

          <button @click="chooseLinkUpcoming"
                  v-if="upcomingActionItem?.isSubscription || (upcomingActionItem?.isCreditCard && upcomingActionItem?.account)"
                  class="col-span-1 sm:col-span-2 flex flex-col items-center justify-center gap-2 p-3.5 rounded-xl bg-m-surface-overlay/80 hover:bg-m-surface-raised border border-m-accent/40 hover:border-m-accent text-m-fg transition-all shadow-sm hover:shadow hover:-translate-y-0.5 group">
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-m-accent group-hover:scale-110 transition-transform"><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/></svg>
            <span class="text-sm font-bold text-m-fg">Vincular Lançamento do Livro Caixa</span>
          </button>
        </div>
      </div>
    </Modal>
    
    <Modal :open="showChangeDateModal" title="Data Auxiliar de Pagamento" @close="showChangeDateModal = false">
      <div class="space-y-4">
        <p class="text-sm text-m-muted">
          Selecione a data em que você planeja pagar este lançamento (apenas para organizar o seu painel este mês):
        </p>
        <input
          v-model="changeDateValue"
          type="date"
          class="w-full bg-m-surface-overlay border border-m-surface-border rounded-xl px-3 py-2 focus:outline-none focus:ring-2 focus:ring-m-accent/60 [color-scheme:dark]"
        />
        <div class="flex justify-end gap-2 pt-2">
          <button @click="showChangeDateModal = false" class="px-4 py-2 rounded-xl border border-m-surface-border text-m-muted hover:text-m-fg">Cancelar</button>
          <button @click="saveCustomDate" class="px-4 py-2 rounded-xl bg-m-accent text-white font-medium">Salvar Data Auxiliar</button>
        </div>
      </div>
    </Modal>

    <LinkTransactionModal
      v-if="showLinkTransaction"
      v-model:open="showLinkTransaction"
      :subscription="linkingCreditCard ? null : upcomingActionItem"
      :creditCard="linkingCreditCard"
      :categoriesMap="categoriesMap"
      @update:open="val => { if (!val) linkingCreditCard = null; }"
      @linked="loadData"
    />
</template>

<script lang="ts">
import NewTransactionModal from '@/components/money/modals/NewTransactionModal.vue';
export default {
  components: { NewTransactionModal }
}
</script>
