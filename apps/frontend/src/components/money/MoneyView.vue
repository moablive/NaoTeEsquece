<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, ref, type Component } from 'vue';
import '@/styles/money.css';
import { api } from '@/lib/money/api';
import { useRoute } from '@/composables/money/useMoneyNav';
import { useMoneySettingsStore } from '@/stores/money/settings';
import MoneyLink from '@/components/money/MoneyLink.vue';
import NewTransactionModal from '@/components/money/modals/NewTransactionModal.vue';
import GlobalConfirmDialog from '@/components/money/modals/GlobalConfirmDialog.vue';
import CsvImportModal from '@/components/money/modals/CsvImportModal.vue';

/**
 * Aba Dinheiro (ex-MoneyApp) dentro do TodoApp. Navegação interna por estado
 * (composables/money/useMoneyNav), sem vue-router e sem mexer na URL. Cada tela é
 * carregada sob demanda. A sessão é a do TodoApp; antes de qualquer tela o
 * `POST /api/money/auth/bootstrap` provisiona settings e categorias padrão.
 */
const View = (loader: () => Promise<{ default: Component }>) => defineAsyncComponent(loader);
const DashboardView = View(() => import('@/components/money/views/DashboardView.vue'));
const TransactionsView = View(() => import('@/components/money/views/TransactionsView.vue'));
const RecurrentsView = View(() => import('@/components/money/views/RecurrentsView.vue'));
const LoansView = View(() => import('@/components/money/views/LoansView.vue'));
const AccountsView = View(() => import('@/components/money/views/AccountsView.vue'));
const EmpresasView = View(() => import('@/components/money/views/EmpresasView.vue'));
const CreditCardsView = View(() => import('@/components/money/views/CreditCardsView.vue'));
const InvestmentsView = View(() => import('@/components/money/views/InvestmentsView.vue'));
const VoiceEntriesView = View(() => import('@/components/money/views/VoiceEntriesView.vue'));
const CategoriesView = View(() => import('@/components/money/views/CategoriesView.vue'));
const ReportsView = View(() => import('@/components/money/views/ReportsView.vue'));
const SettingsView = View(() => import('@/components/money/views/SettingsView.vue'));

const route = useRoute();
const settings = useMoneySettingsStore();

const current = computed<Component>(() => {
  const p = route.path;
  if (p === '/transacoes') return TransactionsView;
  if (p === '/recorrentes') return RecurrentsView;
  if (p === '/emprestimos' || p.startsWith('/emprestimos/')) return LoansView;
  if (p === '/contas') return AccountsView;
  if (p === '/empresas') return EmpresasView;
  if (p === '/cartoes') return CreditCardsView;
  if (p === '/investimentos') return InvestmentsView;
  if (p === '/registro-voz') return VoiceEntriesView;
  if (p === '/categorias') return CategoriesView;
  if (p === '/relatorios') return ReportsView;
  if (p === '/configuracoes') return SettingsView;
  return DashboardView;
});

type NavChild = { to: string; label: string; icon: string };
type NavItem = { to?: string; label: string; icon: string; children?: NavChild[] };

const nav: NavItem[] = [
  { to: '/',           label: 'Dashboard',   icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="7" height="9" x="3" y="3" rx="1"/><rect width="7" height="5" x="14" y="3" rx="1"/><rect width="7" height="9" x="14" y="12" rx="1"/><rect width="7" height="5" x="3" y="16" rx="1"/></svg>' },
  { to: '/transacoes', label: 'Livro Caixa',  icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m16 3 4 4-4 4"/><path d="M20 7H4"/><path d="m8 21-4-4 4-4"/><path d="M4 17h16"/></svg>' },
  { to: '/recorrentes', label: 'Mensalidades', icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m17 2 4 4-4 4"/><path d="M3 11v-1a4 4 0 0 1 4-4h14"/><path d="m7 22-4-4 4-4"/><path d="M21 13v1a4 4 0 0 1-4 4H3"/></svg>' },
  {
    to: '/emprestimos',
    label: 'Empréstimos',
    icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="12" x="2" y="6" rx="2"/><circle cx="12" cy="12" r="2"/><path d="M6 12h.01M18 12h.01"/></svg>',
    children: [
      { to: '/emprestimos/receber', label: 'A Receber', icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-m-income"><line x1="12" y1="19" x2="12" y2="5"></line><polyline points="5 12 12 5 19 12"></polyline></svg>' },
      { to: '/emprestimos/pagar', label: 'A Pagar', icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-m-expense"><line x1="12" y1="5" x2="12" y2="19"></line><polyline points="19 12 12 19 5 12"></polyline></svg>' },
      { to: '/emprestimos/fgts', label: 'FGTS', icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-blue-400"><rect width="20" height="12" x="2" y="6" rx="2"/><path d="M12 12h.01M17 12h.01M7 12h.01"/></svg>' },
      { to: '/emprestimos/pagos', label: 'Pagos', icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-green-500"><path d="M22 11.08V12a10 10 0 1 1-5.93-9.14"></path><polyline points="22 4 12 14.01 9 11.01"></polyline></svg>' },
    ]
  },
  { to: '/contas',     label: 'Contas',      icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 7V4a1 1 0 0 0-1-1H5a2 2 0 0 0 0 4h15a1 1 0 0 1 1 1v4h-3a2 2 0 0 0 0 4h3a8 8 0 0 1-5.45 7.49 1 1 0 0 1-1.22-1.08L14 16.5a1 1 0 0 0-1-1H7.5a1 1 0 0 0-1 1L5.5 20.41a1 1 0 0 1-1.22 1.08A8 8 0 0 1 2 14v-5"/><path d="M20 12v4M20 16a2 2 0 0 1-2-2v-4a2 2 0 0 1 2-2"/></svg>' },
  { to: '/empresas',   label: 'Empresas',    icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 22V4a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v18Z"/><path d="M6 12H4a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h2"/><path d="M18 9h2a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-2"/><path d="M10 6h4"/><path d="M10 10h4"/><path d="M10 14h4"/><path d="M10 18h4"/></svg>' },
  { to: '/cartoes',    label: 'Cartões',     icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="14" x="2" y="5" rx="2"/><line x1="2" x2="22" y1="10" y2="10"/></svg>' },
  { to: '/investimentos', label: 'Investimentos', icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="22 7 13.5 15.5 8.5 10.5 2 17"/><polyline points="16 7 22 7 22 13"/></svg>' },
  { to: '/registro-voz', label: 'Registro por voz', icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/></svg>' },
  { to: '/categorias', label: 'Categorias',  icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.586 2.586A2 2 0 0 0 11.172 2H4a2 2 0 0 0-2 2v7.172a2 2 0 0 0 .586 1.414l8.704 8.704a2.426 2.426 0 0 0 3.42 0l6.58-6.58a2.426 2.426 0 0 0 0-3.42z"/><circle cx="7.5" cy="7.5" r=".5" fill="currentColor"/></svg>' },
  { to: '/relatorios', label: 'Relatórios',  icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3v18h18"/><path d="m19 9-5 5-4-4-3 3"/></svg>' },
  { to: '/configuracoes', label: 'Configurações', icon: '<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>' },
];

function isActive(item: NavItem): boolean {
  if (item.children) return route.path === item.to || item.children.some((c) => c.to === route.path);
  if (item.to === '/') return route.path === '/';
  return route.path === item.to || (!!item.to && route.path.startsWith(item.to + '/'));
}

// Selo do menu: registros por voz esperando categoria.
const voicePending = ref(0);
async function loadVoicePending(): Promise<void> {
  try {
    voicePending.value = (await api.get<{ pending: number }>('/voice-entries/summary')).pending;
  } catch {
    voicePending.value = 0;
  }
}

const erro = ref('');
async function iniciar(): Promise<void> {
  erro.value = '';
  try {
    await settings.bootstrap();
    void loadVoicePending();
  } catch {
    erro.value = 'Não foi possível abrir o financeiro. Verifique a conexão e tente de novo.';
  }
}
onMounted(iniciar);

const showCreate = ref(false);
const showCsv = ref(false);
const fabAberto = ref(false);

// Lista plana (itens e subitens) para o menu do botão + no celular.
const navMobile = computed(() =>
  nav.flatMap((i) => [
    { to: i.to!, label: i.label, icon: i.icon, filho: false },
    ...(i.children ?? []).map((c) => ({ to: c.to, label: c.label, icon: c.icon, filho: true })),
  ]),
);
</script>

<template>
  <div class="money-root relative flex-1 min-h-0 min-w-0 flex flex-col md:flex-row bg-m-surface-base text-m-fg">
    <!-- Menu lateral (desktop). No celular tudo mora no botão + amarelo -->
    <aside class="max-md:hidden shrink-0 md:w-56 md:border-r border-b md:border-b-0 border-m-surface-border md:overflow-y-auto mny-custom-scrollbar">
      <div class="p-2 md:p-3 flex md:flex-col gap-1 overflow-x-auto md:overflow-visible snap-x mny-custom-scrollbar">
        <button
          class="mny-btn-lime shrink-0 md:w-full md:mb-2 max-md:hidden"
          type="button"
          @click="showCreate = true"
        >+ Novo lançamento</button>
        <template v-for="item in nav" :key="item.label">
          <MoneyLink
            :to="item.to!"
            class="shrink-0 snap-start flex items-center gap-3 px-3 py-2 rounded-xl text-sm font-medium whitespace-nowrap transition-colors max-md:flex-col max-md:gap-1 max-md:min-w-[68px] max-md:px-2 max-md:text-[11px]"
            :class="isActive(item) ? 'bg-m-accent text-white' : 'text-m-muted hover:bg-m-surface-overlay hover:text-m-fg'"
          >
            <span class="shrink-0" v-html="item.icon"></span>
            <span class="md:flex-1">{{ item.label }}</span>
            <span
              v-if="item.label === 'Registro por voz' && voicePending > 0"
              class="text-[10px] font-bold px-1.5 py-0.5 rounded-full bg-m-lime text-m-lime-fg"
            >{{ voicePending }}</span>
          </MoneyLink>
          <template v-if="item.children && isActive(item)">
            <MoneyLink
              v-for="child in item.children"
              :key="child.to"
              :to="child.to"
              class="shrink-0 snap-start flex items-center gap-3 md:pl-9 px-3 py-1.5 rounded-xl text-[13px] font-medium whitespace-nowrap transition-colors max-md:flex-col max-md:gap-1 max-md:min-w-[68px] max-md:px-2 max-md:text-[11px]"
              :class="route.path === child.to ? 'text-m-fg bg-m-surface-overlay' : 'text-m-muted hover:bg-m-surface-overlay hover:text-m-fg'"
            >
              <span class="shrink-0" v-html="child.icon"></span>
              {{ child.label }}
            </MoneyLink>
          </template>
        </template>
        <button
          class="mny-btn-ghost shrink-0 md:w-full md:mt-3 max-md:min-w-[68px]"
          type="button"
          @click="showCsv = true"
        >Importar CSV</button>
      </div>
    </aside>

    <main class="flex-1 min-w-0 min-h-0 overflow-y-auto mny-custom-scrollbar">
      <div v-if="erro" class="p-8 text-center">
        <p class="text-m-expense text-sm mb-4">{{ erro }}</p>
        <button class="mny-btn-ghost" type="button" @click="iniciar">Tentar de novo</button>
      </div>
      <div v-else-if="!settings.pronto" class="p-8 space-y-3">
        <div class="mny-skeleton h-8 w-48"></div>
        <div class="mny-skeleton h-32 w-full"></div>
        <div class="mny-skeleton h-32 w-full"></div>
      </div>
      <component :is="current" v-else :key="route.path.startsWith('/emprestimos') ? 'loans' : route.path" />
    </main>

    <!-- Celular: o botão + amarelo concentra tudo (novo lançamento, telas e importar CSV). O contêiner some a partir de md: o
         display da classe mny-btn-lime anulava o md:hidden do próprio botão e ele aparecia no desktop/PWA. -->
    <div class="md:hidden">
    <template v-if="fabAberto">
      <div class="absolute inset-0 z-20 bg-black/50" @click="fabAberto = false"></div>
      <div
        class="absolute right-4 bottom-20 z-30 w-64 max-h-[70%] overflow-y-auto rounded-2xl border border-m-surface-border bg-m-surface-base shadow-2xl p-2 space-y-1 mny-custom-scrollbar"
      >
        <button
          type="button"
          class="mny-btn-lime w-full"
          @click="fabAberto = false; showCreate = true"
        >+ Novo lançamento</button>
        <template v-for="item in navMobile" :key="item.to">
          <MoneyLink
            :to="item.to"
            class="flex items-center gap-3 px-3 py-2.5 rounded-xl text-sm font-medium transition-colors"
            :class="item.filho ? 'pl-9 text-[13px]' : ''"
            :active-class="'bg-m-accent text-white'"
            :exact-active-class="'bg-m-accent text-white'"
            @click="fabAberto = false"
          >
            <span class="shrink-0" v-html="item.icon"></span>
            <span class="flex-1">{{ item.label }}</span>
            <span
              v-if="item.label === 'Registro por voz' && voicePending > 0"
              class="text-[10px] font-bold px-1.5 py-0.5 rounded-full bg-m-lime text-m-lime-fg"
            >{{ voicePending }}</span>
          </MoneyLink>
        </template>
        <button
          type="button"
          class="mny-btn-ghost w-full"
          @click="fabAberto = false; showCsv = true"
        >Importar CSV</button>
      </div>
    </template>
    <button
      type="button"
      class="absolute right-4 bottom-4 z-30 w-14 h-14 rounded-full mny-btn-lime shadow-xl flex items-center justify-center text-3xl leading-none transition-transform"
      :class="fabAberto ? 'rotate-45' : ''"
      :aria-label="fabAberto ? 'Fechar menu' : 'Menu do financeiro'"
      :aria-expanded="fabAberto"
      @click="fabAberto = !fabAberto"
    >+</button>
    </div>

    <NewTransactionModal v-model:open="showCreate" />
    <GlobalConfirmDialog />
    <CsvImportModal :open="showCsv" @close="showCsv = false" />
  </div>
</template>
