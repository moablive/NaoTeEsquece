<template>
  <div class="flex-1 min-h-0 overflow-y-auto custom-scrollbar pb-8 max-w-6xl">
    <!-- Contas -->
    <section class="mb-8">
      <div class="flex items-center justify-between mb-3">
        <h3 class="text-[16px] font-semibold text-[var(--text)]">Caixas de e-mail</h3>
        <button
          class="px-3 py-1.5 text-[13px] font-medium text-white bg-[var(--accent)] hover:opacity-90 rounded-xl"
          @click="showForm = !showForm"
        >
          {{ showForm ? 'Cancelar' : 'Adicionar caixa' }}
        </button>
      </div>

      <form v-if="showForm" class="rounded-2xl bg-[var(--bg-card)] border border-[var(--border-soft)] p-4 mb-4 space-y-3" @submit.prevent="addAccount">
        <p class="text-[12px] text-[var(--muted)]">Escolha o provedor do seu e-mail</p>
        <div class="grid grid-cols-3 sm:grid-cols-4 gap-2">
          <button
            v-for="p in PROVEDORES"
            :key="p.id"
            type="button"
            class="flex flex-col items-center gap-1.5 px-2 py-2.5 rounded-xl text-[12px] font-medium transition-colors border"
            :class="form.preset === p.id ? 'border-[var(--accent)] bg-[var(--accent)]/10 text-[var(--text)]' : 'border-transparent bg-[var(--bg-hover)] text-[var(--muted)] hover:text-[var(--text)]'"
            :aria-pressed="form.preset === p.id"
            @click="escolherProvedor(p.id, true)"
          >
            <img :src="p.logo" :alt="p.nome" width="32" height="32" class="rounded-[22%]" loading="lazy" />
            <span class="text-center leading-tight">{{ p.nome }}</span>
          </button>
        </div>

        <label class="block">
          <span class="text-[12px] text-[var(--muted)]">Nome da caixa</span>
          <input v-model="form.label" type="text" maxlength="60" placeholder="Pessoal" :class="inputClass" required />
        </label>
        <label class="block">
          <span class="text-[12px] text-[var(--muted)]">Endereço de e-mail</span>
          <input v-model="form.email" type="email" autocomplete="off" :placeholder="form.provider === 'gmail' ? 'voce@gmail.com' : 'voce@seudominio.com.br'" :class="inputClass" required />
        </label>
        <label class="block">
          <span class="text-[12px] text-[var(--muted)]">{{ form.provider === 'gmail' ? 'Senha de app' : 'Senha' }}</span>
          <input v-model="form.password" type="password" autocomplete="new-password" :class="inputClass" required />
        </label>

        <div v-if="provedorEscolhido.dica" class="text-[12px] text-[var(--muted)] rounded-xl bg-[var(--bg)] p-3">
          <p>{{ provedorEscolhido.dica }}</p>
          <a
            v-if="provedorEscolhido.link"
            :href="provedorEscolhido.link.url"
            target="_blank"
            rel="noopener noreferrer"
            class="inline-flex items-center gap-1 mt-2 font-medium text-[var(--accent)] hover:underline"
          >{{ provedorEscolhido.link.texto }} ↗</a>
        </div>
        <template v-if="form.provider !== 'gmail'">
          <div class="grid grid-cols-3 gap-2">
            <label class="block col-span-2">
              <span class="text-[12px] text-[var(--muted)]">Servidor IMAP</span>
              <input v-model="form.imapHost" type="text" placeholder="imap.exemplo.com" :class="inputClass" required />
            </label>
            <label class="block">
              <span class="text-[12px] text-[var(--muted)]">Porta</span>
              <input v-model.number="form.imapPort" type="number" min="1" max="65535" :class="inputClass" required />
            </label>
          </div>
          <label class="block">
            <span class="text-[12px] text-[var(--muted)]">Usuário (se for diferente do e-mail)</span>
            <input v-model="form.imapUser" type="text" autocomplete="off" :class="inputClass" />
          </label>
        </template>

        <label class="block">
          <span class="text-[12px] text-[var(--muted)]">Ler os últimos (dias)</span>
          <input v-model.number="form.syncDays" type="number" min="1" max="365" :class="inputClass" />
        </label>

        <p v-if="formError" class="text-[12px] text-[#ff3b30]">{{ formError }}</p>
        <div class="flex justify-end">
          <button
            type="submit"
            class="px-4 py-2 text-[13px] font-medium text-white bg-[var(--accent)] hover:opacity-90 disabled:opacity-50 rounded-xl"
            :disabled="saving"
          >
            {{ saving ? 'Testando o login…' : 'Conectar' }}
          </button>
        </div>
      </form>

      <p v-if="!mail.accounts.length && !showForm" class="text-[13px] text-[var(--muted)]">
        Nenhuma caixa conectada. Conecte uma para o app ler seus e-mails e propor tarefas.
      </p>

      <p v-if="mail.accounts.length > 1" class="text-[12px] text-[var(--muted)] mb-2">
        Ordem das caixas: use as setas para cima e para baixo e depois clique em Salvar ordem. A lista do e-mail segue esta ordem.
      </p>
      <p v-if="orderError" class="text-[12px] text-[#ff3b30] mb-2">{{ orderError }}</p>
      <div v-if="mail.ordemPendente" class="flex items-center justify-between gap-3 rounded-xl bg-[var(--accent)]/10 border border-[var(--accent)]/40 px-3 py-2 mb-2">
        <span class="text-[13px] text-[var(--text)]">Ordem alterada, ainda não salva.</span>
        <div class="flex gap-2 shrink-0">
          <button type="button" class="btn-sec" :disabled="salvandoOrdem" @click="mail.descartarRascunho()">Desfazer</button>
          <button
            type="button"
            class="px-3 py-1.5 text-[13px] font-medium text-white bg-[var(--accent)] hover:opacity-90 rounded-xl disabled:opacity-60"
            :disabled="salvandoOrdem"
            @click="saveOrder()"
          >{{ salvandoOrdem ? 'Salvando…' : 'Salvar ordem' }}</button>
        </div>
      </div>
      <div class="grid gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,28rem)] items-start">
      <ul class="space-y-2">
        <li
          v-for="(a, i) in mail.contasOrdenadas"
          :key="a.id"
          class="rounded-2xl bg-[var(--bg-card)] border p-4 transition-colors"
          :class="abertaId === a.id ? 'border-[var(--accent)]' : 'border-[var(--border-soft)]'"
        >
          <div class="flex items-center gap-3">
            <div v-if="mail.contasOrdenadas.length > 1" class="flex flex-col shrink-0 -ml-1">
              <button
                type="button"
                class="p-0.5 rounded text-[var(--muted)] hover:text-[var(--text)] hover:bg-[var(--bg-hover)] disabled:opacity-30 disabled:hover:bg-transparent disabled:hover:text-[var(--muted)]"
                :disabled="i === 0"
                title="Subir caixa"
                aria-label="Subir caixa"
                @click="mail.moverRascunho(a.id, -1)"
              >
                <ChevronUpIcon class="w-4 h-4" />
              </button>
              <button
                type="button"
                class="p-0.5 rounded text-[var(--muted)] hover:text-[var(--text)] hover:bg-[var(--bg-hover)] disabled:opacity-30 disabled:hover:bg-transparent disabled:hover:text-[var(--muted)]"
                :disabled="i === mail.contasOrdenadas.length - 1"
                title="Descer caixa"
                aria-label="Descer caixa"
                @click="mail.moverRascunho(a.id, 1)"
              >
                <ChevronDownIcon class="w-4 h-4" />
              </button>
            </div>
            <button
              type="button"
              class="flex items-center gap-3 min-w-0 flex-1 text-left"
              :aria-expanded="abertaId === a.id"
              :title="'Ver regras e ajustes desta caixa'"
              @click="abrir(a.id)"
            >
              <ProvedorLogo :conta="a" :tamanho="36" />
              <div class="min-w-0 flex-1">
                <p class="text-[14px] font-medium text-[var(--text)] truncate">{{ a.label }}</p>
                <p class="text-[12px] text-[var(--muted)] truncate">{{ a.email }} · {{ provedorDaConta(a).nome }}</p>
              </div>
              <span class="text-[12px] shrink-0 max-lg:rotate-90" :class="abertaId === a.id ? 'text-[var(--accent)]' : 'text-[var(--muted)]'" aria-hidden="true">›</span>
            </button>
            <span class="px-2 py-0.5 rounded-full text-[11px] font-medium" :class="statusClass(a)">{{ statusLabel(a) }}</span>
            <ToggleSwitch :model-value="a.enabled" @update:model-value="toggle(a, $event)" />
          </div>
          <p v-if="a.status === 'error' && a.lastError" class="text-[12px] text-[#ff3b30] mt-2 break-words">{{ a.lastError }}</p>
          <p class="text-[11px] text-[var(--muted)] mt-1">
            {{ a.lastSyncAt ? `Última sincronização: ${longDate(a.lastSyncAt)}` : 'Ainda não sincronizou.' }}
          </p>
          <p v-if="accountMsg[a.id]" class="text-[12px] text-[var(--muted)] mt-1">{{ accountMsg[a.id] }}</p>
          <div class="flex flex-wrap gap-2 mt-3">
            <button class="btn-sec" :disabled="syncing[a.id]" @click="sync(a)">
              {{ syncing[a.id] ? 'Pedindo…' : 'Sincronizar agora' }}
            </button>
            <button class="btn-sec" @click="startRename(a)">{{ renameFor === a.id ? 'Cancelar' : 'Renomear' }}</button>
            <button class="btn-sec" @click="changePassword(a)">{{ pwFor === a.id ? 'Cancelar' : 'Trocar senha' }}</button>
            <button class="btn-sec !text-[#ff3b30]" @click="remove(a)">Remover</button>
          </div>
          <form v-if="renameFor === a.id" class="flex gap-2 mt-3" @submit.prevent="saveRename(a)">
            <input v-model="newName" type="text" maxlength="60" placeholder="Nome da caixa" :class="inputClass" required />
            <button type="submit" class="px-3 py-1.5 text-[13px] font-medium text-white bg-[var(--accent)] rounded-xl shrink-0">Salvar</button>
          </form>
          <form v-if="pwFor === a.id" class="flex gap-2 mt-3" @submit.prevent="savePassword(a)">
            <input v-model="newPassword" type="password" autocomplete="new-password" placeholder="Nova senha" :class="inputClass" required />
            <button type="submit" class="px-3 py-1.5 text-[13px] font-medium text-white bg-[var(--accent)] rounded-xl shrink-0">Salvar</button>
          </form>
        </li>
      </ul>
      <aside
        v-if="contaAberta"
        class="rounded-2xl bg-[var(--bg-card)] border border-[var(--border-soft)] p-4 space-y-5 lg:sticky lg:top-0 self-start"
        :aria-label="`Regras e ajustes de ${contaAberta.label}`"
      >
        <div class="flex items-center gap-3 min-w-0">
          <ProvedorLogo :conta="contaAberta" :tamanho="28" />
          <div class="min-w-0">
            <p class="text-[14px] font-semibold text-[var(--text)] truncate">{{ contaAberta.label }}</p>
            <p class="text-[12px] text-[var(--muted)] truncate">Regras e ajustes desta caixa</p>
          </div>
        </div>
        <div>
          <h4 class="text-[13px] font-semibold text-[var(--text)] mb-1">Regras de remetente</h4>
          <p class="text-[11px] text-[var(--muted)] mb-2">VIP: sempre analisado e priorizado. Ignorar: nunca vira proposta de tarefa. Valem só para esta caixa.</p>
          <form class="flex flex-wrap gap-2 mb-2" @submit.prevent="addRule(contaAberta.id)">
            <select v-model="ruleForm.kind" :class="[inputClass, '!w-auto']" aria-label="Tipo da regra">
              <option value="vip">VIP</option>
              <option value="ignore">Ignorar</option>
            </select>
            <select v-model="ruleForm.matchType" :class="[inputClass, '!w-auto']" aria-label="Aplicar a">
              <option value="email">E-mail</option>
              <option value="domain">Domínio</option>
            </select>
            <input
              v-model="ruleForm.pattern"
              type="text"
              :placeholder="ruleForm.matchType === 'email' ? 'chefe@empresa.com' : 'empresa.com'"
              :class="[inputClass, 'flex-1 min-w-[160px]']"
              required
            />
            <button type="submit" class="px-3 py-1.5 text-[13px] font-medium text-white bg-[var(--accent)] rounded-xl">Adicionar</button>
          </form>
          <p v-if="ruleError" class="text-[12px] text-[#ff3b30] mb-2">{{ ruleError }}</p>
          <p v-if="!regrasDe(contaAberta.id).length" class="text-[13px] text-[var(--muted)]">Nenhuma regra ainda.</p>
          <ul v-else class="rounded-xl bg-[var(--bg)] border border-[var(--border-soft)] divide-y divide-[var(--border-soft)]">
            <li v-for="r in regrasDe(contaAberta.id)" :key="r.id" class="flex items-center gap-3 px-4 py-2.5">
              <span class="px-2 py-0.5 rounded-full text-[11px] font-medium" :class="r.kind === 'vip' ? 'bg-[#ff9f0a]/20 text-[#ff9f0a]' : 'bg-white/10 text-[var(--muted)]'">
                {{ r.kind === 'vip' ? 'VIP' : 'Ignorar' }}
              </span>
              <span class="text-[13px] text-[var(--text)] truncate flex-1">{{ r.matchType === 'domain' ? '@' : '' }}{{ r.pattern }}</span>
              <button class="text-[12px] text-[#ff3b30] hover:underline" @click="removeRule(r.id)">Remover</button>
            </li>
          </ul>
        </div>
        <div>
          <h4 class="text-[13px] font-semibold text-[var(--text)] mb-2">Ajustes</h4>
          <p v-if="settingsError" class="text-[13px] text-[#ff3b30] mb-2">{{ settingsError }}</p>
          <div v-if="mail.settingsByAccount[contaAberta.id]" class="rounded-xl bg-[var(--bg)] border border-[var(--border-soft)] divide-y divide-[var(--border-soft)]">
            <label class="flex items-center justify-between gap-4 px-4 py-3">
              <span class="text-[14px] text-[var(--text)]">
                Usar IA para sugerir tarefas
                <span class="block text-[12px] text-[var(--muted)]">Roda no servidor; os e-mails não saem da sua máquina.</span>
              </span>
              <ToggleSwitch :model-value="mail.settingsByAccount[contaAberta.id]!.llmEnabled" @update:model-value="saveSetting(contaAberta.id, { llmEnabled: $event })" />
            </label>
            <label class="flex items-center justify-between gap-4 px-4 py-3">
              <span class="text-[14px] text-[var(--text)]">Resumo diário no Telegram</span>
              <ToggleSwitch :model-value="mail.settingsByAccount[contaAberta.id]!.digestEnabled" @update:model-value="saveSetting(contaAberta.id, { digestEnabled: $event })" />
            </label>
            <div v-if="mail.settingsByAccount[contaAberta.id]!.digestEnabled" class="flex items-center justify-between gap-4 px-4 py-3">
              <span class="text-[14px] text-[var(--text)]">Horário do resumo</span>
              <input
                :value="mail.settingsByAccount[contaAberta.id]!.digestTime"
                type="time"
                :class="[inputClass, '!w-auto']"
                @change="saveSetting(contaAberta.id, { digestTime: ($event.target as HTMLInputElement).value })"
              />
            </div>
          </div>
          <p v-else-if="!settingsError" class="text-[13px] text-[var(--muted)]">Carregando…</p>
        </div>
      </aside>
      <p v-else-if="mail.contasOrdenadas.length" class="hidden lg:block text-[13px] text-[var(--muted)] self-start pt-4">
        Selecione uma caixa para ver as regras e os ajustes dela.
      </p>
      </div>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue';
import { ChevronDownIcon, ChevronUpIcon } from '@heroicons/vue/24/outline';
import ToggleSwitch from '@/components/ToggleSwitch.vue';
import { useConfirmDialog } from '@/composables/useConfirmDialog';
import { mailErrorText, useMailStore } from '@/stores/mail';
import type { MailAccountDto, MailProvider, MailRuleDto, MailSettingsDto } from '@/types/mail';
import ProvedorLogo from '@/components/email/ProvedorLogo.vue';
import { PROVEDORES, provedorDaConta, provedorDoEmail, provedorPorId } from '@/lib/provedores';
import { longDate } from '@/components/email/mailFormat';

const mail = useMailStore();
const dialog = useConfirmDialog();

const inputClass =
  'w-full bg-[var(--bg-hover)] rounded-lg px-3 py-2 text-[14px] text-[var(--text)] placeholder-[var(--muted)] outline-none border border-transparent focus:border-[var(--accent)]';


// ── Contas ───────────────────────────────────────────────────────────
const showForm = ref(false);
const saving = ref(false);
const formError = ref('');
const form = reactive({
  preset: 'gmail',
  provider: 'gmail' as MailProvider,
  label: '',
  email: '',
  password: '',
  imapHost: '',
  imapPort: 993,
  imapUser: '',
  syncDays: 30,
});
// Provedor escolhido no cartão (ou detectado pelo domínio do e-mail enquanto a pessoa não escolheu): define conector, servidor e dica.
const escolhidoPelaPessoa = ref(false);
const provedorEscolhido = computed(() => provedorPorId(form.preset));
function escolherProvedor(id: string, manual: boolean) {
  const p = provedorPorId(id);
  if (manual) escolhidoPelaPessoa.value = true;
  form.preset = p.id;
  form.provider = p.id === 'gmail' ? 'gmail' : 'imap';
  form.imapHost = p.imapHost;
  form.imapPort = p.imapPort;
}
watch(
  () => form.email,
  (email) => {
    if (escolhidoPelaPessoa.value) return;
    const p = provedorDoEmail(email);
    if (p && p.id !== form.preset) escolherProvedor(p.id, false);
  },
);
const syncing = reactive<Record<string, boolean>>({});
const accountMsg = reactive<Record<string, string>>({});
const renameFor = ref<string | null>(null);
const newName = ref('');
function startRename(a: MailAccountDto) {
  renameFor.value = renameFor.value === a.id ? null : a.id;
  newName.value = a.label;
}
async function saveRename(a: MailAccountDto) {
  const nome = newName.value.trim();
  if (!nome) return;
  try {
    await mail.updateAccount(a.id, { label: nome });
    renameFor.value = null;
    accountMsg[a.id] = 'Nome atualizado.';
  } catch (e) {
    accountMsg[a.id] = mailErrorText(e, 'Não consegui renomear.');
  }
}
const pwFor = ref<string | null>(null);
const newPassword = ref('');

function statusLabel(a: MailAccountDto): string {
  if (!a.enabled) return 'Pausada';
  return a.status === 'ok' ? 'Conectada' : a.status === 'error' ? 'Com erro' : 'Aguardando';
}
function statusClass(a: MailAccountDto): string {
  if (!a.enabled) return 'bg-white/10 text-[var(--muted)]';
  return a.status === 'ok'
    ? 'bg-[#30d158]/20 text-[#30d158]'
    : a.status === 'error'
      ? 'bg-[#ff3b30]/20 text-[#ff3b30]'
      : 'bg-[#ff9f0a]/20 text-[#ff9f0a]';
}

async function addAccount() {
  saving.value = true;
  formError.value = '';
  try {
    await mail.addAccount({
      label: form.label.trim(),
      email: form.email.trim(),
      provider: form.provider,
      password: form.password,
      syncDays: form.syncDays || 30,
      ...(form.provider === 'imap'
        ? { imapHost: form.imapHost.trim(), imapPort: form.imapPort, imapUser: form.imapUser.trim() || undefined }
        : {}),
    });
    form.password = '';
    form.label = '';
    form.email = '';
    escolhidoPelaPessoa.value = false;
    showForm.value = false;
    await mail.fetchMessages();
  } catch (e) {
    formError.value = mailErrorText(e, 'Não consegui conectar essa caixa. Confira os dados e a senha.');
  } finally {
    saving.value = false;
  }
}

// ── Ordem das caixas ─────────────────────────────────────────────────
const orderError = ref('');

const salvandoOrdem = ref(false);

async function saveOrder() {
  orderError.value = '';
  salvandoOrdem.value = true;
  try {
    await mail.salvarRascunho();
  } catch (e) {
    orderError.value = mailErrorText(e, 'Não consegui salvar a ordem.');
  } finally {
    salvandoOrdem.value = false;
  }
}

async function toggle(a: MailAccountDto, enabled: boolean) {
  try {
    await mail.updateAccount(a.id, { enabled });
  } catch (e) {
    accountMsg[a.id] = mailErrorText(e, 'Não consegui alterar a caixa.');
  }
}

async function sync(a: MailAccountDto) {
  syncing[a.id] = true;
  accountMsg[a.id] = '';
  try {
    await mail.syncAccount(a.id);
    accountMsg[a.id] = 'Sincronização pedida. Os e-mails novos aparecem em instantes.';
  } catch (e) {
    accountMsg[a.id] = mailErrorText(e, 'Não consegui pedir a sincronização.');
  } finally {
    syncing[a.id] = false;
  }
}

function changePassword(a: MailAccountDto) {
  pwFor.value = pwFor.value === a.id ? null : a.id;
  newPassword.value = '';
}
async function savePassword(a: MailAccountDto) {
  try {
    await mail.updateAccount(a.id, { password: newPassword.value });
    accountMsg[a.id] = 'Senha atualizada.';
    pwFor.value = null;
    newPassword.value = '';
  } catch (e) {
    accountMsg[a.id] = mailErrorText(e, 'Não consegui trocar a senha.');
  }
}

async function remove(a: MailAccountDto) {
  const ok = await dialog.confirm({
    title: 'Remover caixa',
    message: `Remover "${a.label}" (${a.email})? Os e-mails copiados e as propostas dela saem do app. A caixa de verdade não é tocada.`,
    confirmText: 'Remover',
    tone: 'aviso',
  });
  if (!ok) return;
  try {
    await mail.removeAccount(a.id);
  } catch (e) {
    accountMsg[a.id] = mailErrorText(e, 'Não consegui remover a caixa.');
  }
}

// ── Regras ───────────────────────────────────────────────────────────
const ruleForm = reactive<{ kind: MailRuleDto['kind']; matchType: MailRuleDto['matchType']; pattern: string }>({
  kind: 'vip',
  matchType: 'email',
  pattern: '',
});
const ruleError = ref('');

const abertaId = ref<string | null>(null);
const contaAberta = computed(() => mail.contasOrdenadas.find((c) => c.id === abertaId.value) ?? null);
function regrasDe(accountId: string): MailRuleDto[] {
  return mail.rules.filter((r) => r.accountId === accountId);
}
async function abrir(id: string) {
  ruleError.value = '';
  settingsError.value = '';
  if (abertaId.value === id) return;
  abertaId.value = id;
  if (abertaId.value && !mail.settingsByAccount[id]) {
    try {
      await mail.fetchSettings(id);
    } catch (e) {
      settingsError.value = mailErrorText(e, 'Não consegui carregar os ajustes desta caixa.');
    }
  }
}

async function addRule(accountId: string) {
  ruleError.value = '';
  const pattern = ruleForm.pattern.trim().toLowerCase().replace(/^@/, '');
  if (!pattern) return;
  try {
    await mail.addRule(accountId, ruleForm.kind, ruleForm.matchType, pattern);
    ruleForm.pattern = '';
  } catch (e) {
    ruleError.value = mailErrorText(e, 'Não consegui criar a regra (talvez ela já exista).');
  }
}
async function removeRule(id: string) {
  ruleError.value = '';
  try {
    await mail.removeRule(id);
  } catch (e) {
    ruleError.value = mailErrorText(e, 'Não consegui remover a regra.');
  }
}

const settingsError = ref('');
async function saveSetting(accountId: string, patch: Partial<MailSettingsDto>) {
  settingsError.value = '';
  try {
    await mail.saveSettings(accountId, patch);
  } catch (e) {
    settingsError.value = mailErrorText(e, 'Não consegui salvar o ajuste.');
  }
}

onMounted(async () => {
  try {
    await mail.fetchRules();
  } catch (e) {
    settingsError.value = mailErrorText(e, 'Não consegui carregar regras e ajustes.');
  }
  // O painel da direita nasce com a primeira caixa aberta, para não ficar vazio.
  const primeira = mail.contasOrdenadas[0];
  if (primeira && !abertaId.value) await abrir(primeira.id);
});
</script>

<style scoped>
.btn-sec {
  padding: 0.375rem 0.75rem;
  font-size: 13px;
  font-weight: 500;
  color: var(--text);
  background: var(--bg-hover);
  border-radius: 0.75rem;
  transition: opacity 0.15s;
}
.btn-sec:hover:not(:disabled) {
  opacity: 0.8;
}
.btn-sec:disabled {
  opacity: 0.5;
}
</style>
