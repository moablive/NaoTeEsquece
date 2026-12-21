<script setup lang="ts">
import MoneyLink from '@/components/money/MoneyLink.vue';
import FotoPerfilCard from '@/components/money/FotoPerfilCard.vue';
import VersionBadge from '@/components/VersionBadge.vue';
import { ref, computed, onMounted } from 'vue';
import { useMoneySettingsStore } from '@/stores/money/settings';
import { api } from '@/lib/money/api';
import type { Account } from '@/lib/money/models';

const auth = useMoneySettingsStore();
const requireReceipts = ref(auth.settings.requireReceipts ?? true);
const displayName = ref<string>(auth.settings.displayName ?? '');
const saving = ref(false);
const message = ref('');



// --- Contas: congelar saldo (conta histórica) ---
const accounts = ref<Account[]>([]);
const loadingAccounts = ref(true);
const savingAccountId = ref<string | null>(null);

const regularAccounts = computed(() => accounts.value.filter(a => a.type !== 'credit_card'));
const creditCardAccounts = computed(() => accounts.value.filter(a => a.type === 'credit_card'));

const brl = (v: string | number) =>
  Number(v).toLocaleString('pt-BR', { style: 'currency', currency: 'BRL' });

onMounted(async () => {
  try {
    accounts.value = await api.get<Account[]>('/accounts');
  } catch {
    // silencioso — a seção apenas não lista contas
  } finally {
    loadingAccounts.value = false;
  }
});

// Switch marcado = "afeta o saldo" (freezeBalance = false).
// Switch desmarcado = não afeta (freezeBalance = true, conta histórica).
async function toggleAffects(a: Account, e: Event) {
  const affects = (e.target as HTMLInputElement).checked;
  a.freezeBalance = !affects; // atualização otimista
  savingAccountId.value = a.id;
  message.value = '';
  try {
    await api.patch(`/accounts/${a.id}`, { freezeBalance: a.freezeBalance });
  } catch {
    a.freezeBalance = !a.freezeBalance; // reverte em caso de erro
    message.value = 'Erro ao salvar conta.';
    setTimeout(() => { message.value = '' }, 3000);
  } finally {
    savingAccountId.value = null;
  }
}

async function save() {
  saving.value = true;
  message.value = '';
  try {
    await auth.updateSettings({ requireReceipts: requireReceipts.value, displayName: displayName.value.trim() });
    message.value = 'Configurações salvas com sucesso!';
    setTimeout(() => { message.value = '' }, 3000);
  } catch (err) {
    message.value = 'Erro ao salvar configurações.';
  } finally {
    saving.value = false;
  }
}

</script>

<template>
  <div class="max-w-4xl mx-auto p-4 sm:p-6 lg:p-8">
    <header class="mb-8">
      <MoneyLink
        to="/"
        class="inline-flex items-center gap-2 mb-4 px-3 py-2 rounded-xl border border-m-surface-border bg-m-surface-raised text-sm font-medium text-m-muted hover:text-m-fg hover:bg-m-surface-overlay transition-colors"
      >
        <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="19" y1="12" x2="5" y2="12"></line><polyline points="12 19 5 12 12 5"></polyline></svg>
        Voltar ao Dashboard
      </MoneyLink>
      <h1 class="text-2xl font-bold text-m-fg flex items-center gap-3">
        <svg xmlns="http://www.w3.org/2000/svg" width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="text-m-accent"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>
        Configurações
      </h1>
      <p class="text-m-muted mt-2">Ajuste as preferências da sua conta.</p>
    </header>

    <div class="bg-m-surface-raised border border-m-surface-border rounded-2xl p-6">
      <h2 class="text-lg font-semibold text-m-fg/90 mb-4 border-b border-m-surface-border pb-2">Preferências</h2>

      <!-- Foto de perfil: salva na hora, sem depender do "Salvar Alterações" lá embaixo. -->
      <FotoPerfilCard />

      <!-- Versão do app: o botão vira "Atualizar" quando há deploy novo no ar. -->
      <div class="mb-6 flex items-center justify-between gap-4">
        <div>
          <p class="text-m-fg font-medium">Versão do app</p>
          <p class="text-sm text-m-muted mt-1">O botão vira "Atualizar" quando há uma versão nova no ar; "Reload" recarrega a atual.</p>
        </div>
        <VersionBadge embutido />
      </div>


      <div class="mb-6">
        <p class="text-m-fg font-medium">Nome de exibição no bot</p>
        <p class="text-sm text-m-muted mt-1 mb-2">Como o bot do Telegram deve te chamar nas notificações de vencimento.</p>
        <input
          v-model="displayName"
          type="text"
          maxlength="60"
          placeholder="Ex.: Patrão Moab"
          class="w-full sm:w-80 bg-m-surface-overlay border border-m-surface-border rounded-xl px-3 py-2 text-m-fg placeholder:text-m-muted/60 focus:outline-none focus:border-m-accent transition-colors"
        />
      </div>

      <div class="flex items-center justify-between gap-4">
        <div>
          <p class="text-m-fg font-medium">Exigir comprovantes em transações pagas</p>
          <p class="text-sm text-m-muted mt-1">Quando ativado, você não poderá marcar uma despesa/receita como "Paga" sem antes anexar um arquivo de comprovante.</p>
        </div>
        <label class="relative inline-flex items-center cursor-pointer">
          <input type="checkbox" v-model="requireReceipts" class="sr-only peer">
          <div class="w-11 h-6 bg-m-surface-overlay peer-focus:outline-none rounded-full peer peer-checked:after:translate-x-full peer-checked:after:border-white after:content-[''] after:absolute after:top-[2px] after:left-[2px] after:bg-white after:border-gray-300 after:border after:rounded-full after:h-5 after:w-5 after:transition-all peer-checked:bg-m-accent border border-m-surface-border"></div>
        </label>
      </div>

      <div class="mt-8 pt-4 border-t border-m-surface-border flex items-center justify-between">
        <span class="text-sm font-medium" :class="message.includes('Erro') ? 'text-red-400' : 'text-emerald-400'">{{ message }}</span>
        <button
          @click="save"
          :disabled="saving"
          class="px-6 py-2 bg-m-accent hover:bg-m-accent/90 text-white rounded-xl font-medium transition-colors disabled:opacity-50 shadow-lg shadow-m-accent/30"
        >
          {{ saving ? 'Salvando...' : 'Salvar Alterações' }}
        </button>
      </div>
    </div>

    <!-- Seção de Contas: congelar saldo -->
    <div class="bg-m-surface-raised border border-m-surface-border rounded-2xl p-6 mt-6">
      <h2 class="text-lg font-semibold text-m-fg/90 mb-1 border-b border-m-surface-border pb-2">Contas</h2>
      <p class="text-sm text-m-muted mt-2 mb-4">
        <strong>Marcado = afeta o saldo:</strong> a conta entra no saldo total e é alterada pelos pagamentos.
        <strong>Desmarcado = não afeta:</strong> conta histórica/encerrada — fica fora do saldo total e o valor
        congela como referência. Alterações são salvas na hora.
      </p>

      <div v-if="loadingAccounts" class="space-y-2">
        <div v-for="i in 3" :key="i" class="h-12 w-full rounded-xl bg-m-surface-overlay/40 animate-pulse"></div>
      </div>
      <p v-else-if="regularAccounts.length === 0" class="text-sm text-m-muted">Nenhuma conta cadastrada.</p>
      <ul v-else class="divide-y divide-m-surface-border/60">
        <li v-for="a in regularAccounts" :key="a.id" class="flex items-center justify-between gap-4 py-3">
          <div class="flex items-center gap-3 min-w-0">
            <img :src="a.customIconUrl || '/banks/generic.svg'" :alt="a.name" class="h-9 w-9 rounded-lg shrink-0 border border-m-surface-border object-contain bg-m-surface-overlay" />
            <div class="min-w-0">
              <p class="text-m-fg font-medium truncate">{{ a.name }}</p>
              <p class="text-xs tabular-nums" :class="Number(a.currentBalance) < 0 ? 'text-m-expense' : 'text-m-muted'">{{ brl(a.currentBalance) }}</p>
            </div>
          </div>
          <div class="flex items-center gap-3 shrink-0">
            <span v-if="a.freezeBalance" class="text-[9px] uppercase font-bold tracking-wider px-1.5 py-0.5 rounded-md bg-amber-500/15 text-amber-400 border border-amber-500/25">Fora do total</span>
            <div v-if="savingAccountId === a.id" class="w-4 h-4 border-2 border-m-accent/30 border-t-m-accent rounded-full animate-spin"></div>
            <label class="relative inline-flex items-center cursor-pointer" :title="a.freezeBalance ? 'Não afeta o saldo' : 'Afeta o saldo'">
              <input type="checkbox" :checked="!a.freezeBalance" @change="toggleAffects(a, $event)" class="sr-only peer">
              <div class="w-11 h-6 bg-m-surface-overlay peer-focus:outline-none rounded-full peer peer-checked:after:translate-x-full peer-checked:after:border-white after:content-[''] after:absolute after:top-[2px] after:left-[2px] after:bg-white after:border-gray-300 after:border after:rounded-full after:h-5 after:w-5 after:transition-all peer-checked:bg-m-accent border border-m-surface-border"></div>
            </label>
          </div>
        </li>
      </ul>
    </div>

    <!-- Seção de Cartões de Crédito: congelar saldo -->
    <div v-if="loadingAccounts || creditCardAccounts.length > 0" class="bg-m-surface-raised border border-m-surface-border rounded-2xl p-6 mt-6">
      <h2 class="text-lg font-semibold text-m-fg/90 mb-1 border-b border-m-surface-border pb-2">Cartões de Crédito</h2>
      <p class="text-sm text-m-muted mt-2 mb-4">
        Defina quais cartões afetam o saldo da sua listagem de faturas e pagamentos.
      </p>

      <div v-if="loadingAccounts" class="space-y-2">
        <div v-for="i in 2" :key="'card-'+i" class="h-12 w-full rounded-xl bg-m-surface-overlay/40 animate-pulse"></div>
      </div>
      <ul v-else class="divide-y divide-m-surface-border/60">
        <li v-for="a in creditCardAccounts" :key="a.id" class="flex items-center justify-between gap-4 py-3">
          <div class="flex items-center gap-3 min-w-0">
            <img :src="a.customIconUrl || '/banks/generic.svg'" :alt="a.name" class="h-9 w-9 rounded-lg shrink-0 border border-m-surface-border object-contain bg-m-surface-overlay" />
            <div class="min-w-0">
              <p class="text-m-fg font-medium truncate">{{ a.name }}</p>
              <p class="text-xs tabular-nums text-m-expense">{{ brl(a.currentBalance) }}</p>
            </div>
          </div>
          <div class="flex items-center gap-3 shrink-0">
            <span v-if="a.freezeBalance" class="text-[9px] uppercase font-bold tracking-wider px-1.5 py-0.5 rounded-md bg-amber-500/15 text-amber-400 border border-amber-500/25">Fora do total</span>
            <div v-if="savingAccountId === a.id" class="w-4 h-4 border-2 border-m-accent/30 border-t-m-accent rounded-full animate-spin"></div>
            <label class="relative inline-flex items-center cursor-pointer" :title="a.freezeBalance ? 'Não afeta o saldo' : 'Afeta o saldo'">
              <input type="checkbox" :checked="!a.freezeBalance" @change="toggleAffects(a, $event)" class="sr-only peer">
              <div class="w-11 h-6 bg-m-surface-overlay peer-focus:outline-none rounded-full peer peer-checked:after:translate-x-full peer-checked:after:border-white after:content-[''] after:absolute after:top-[2px] after:left-[2px] after:bg-white after:border-gray-300 after:border after:rounded-full after:h-5 after:w-5 after:transition-all peer-checked:bg-m-accent border border-m-surface-border"></div>
            </label>
          </div>
        </li>
      </ul>
    </div>

  </div>
</template>
