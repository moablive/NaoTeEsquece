import { defineStore } from 'pinia';
import { api, ApiError } from '@/api/client';
import { useTasksStore } from '@/stores/tasks';
import type {
  ApproveSuggestionDto,
  CreateMailAccountDto,
  MailAccountDto,
  MailCategory,
  MailContactDto,
  MailFolderDto,
  MailMessageDto,
  MailMessageFilters,
  MailMessageSummaryDto,
  MailRuleDto,
  MailSettingsDto,
  MailSuggestionDto,
  SendMailDto,
  UpdateMailAccountDto,
} from '@/types/mail';

const PAGE = 50;

/** Mensagem legível de um erro da API (corpo { error, message }) ou genérico. */
export function mailErrorText(e: unknown, fallback: string): string {
  if (e instanceof ApiError && e.body && typeof e.body === 'object') {
    const b = e.body as { error?: unknown; message?: unknown };
    if (b.error === 'mail_disabled') return 'O e-mail não está habilitado no servidor (falta a chave de cifra).';
    if (typeof b.message === 'string' && b.message) return b.message;
  }
  return fallback;
}

export const useMailStore = defineStore('mail', {
  state: () => ({
    accounts: [] as MailAccountDto[],
    folders: [] as MailFolderDto[],
    contacts: [] as MailContactDto[],
    messages: [] as MailMessageSummaryDto[],
    suggestions: [] as MailSuggestionDto[],
    rules: [] as MailRuleDto[],
    /** Ajustes de cada caixa, carregados quando a caixa é aberta em Ajustes. */
    settingsByAccount: {} as Record<string, MailSettingsDto>,
    activeMessage: null as MailMessageDto | null,
    filters: { accountId: null, folder: null, category: null, unreadOnly: false, q: '' } as MailMessageFilters,
    loadingMessages: false,
    loadingMore: false,
    hasMore: false,
    loadingSuggestions: false,
    loadError: '',
    loaded: false,
    /** Ordem das caixas editada em Ajustes e ainda não salva (null = sem edição). */
    ordemRascunho: null as string[] | null,
  }),
  getters: {
    pendingCount: (s) => s.suggestions.filter((x) => x.status === 'pending').length,
    /** Caixas na ordem do rascunho; caixa nova entra no fim e caixa removida sai. */
    contasOrdenadas(s): MailAccountDto[] {
      if (!s.ordemRascunho) return s.accounts;
      const porId = new Map(s.accounts.map((a) => [a.id, a]));
      const doRascunho = s.ordemRascunho.map((id) => porId.get(id)).filter((a): a is MailAccountDto => !!a);
      const fora = s.accounts.filter((a) => !s.ordemRascunho!.includes(a.id));
      return [...doRascunho, ...fora];
    },
    ordemPendente(): boolean {
      if (!this.ordemRascunho) return false;
      return this.contasOrdenadas.some((a, i) => a.id !== this.accounts[i]?.id);
    },
  },
  actions: {
    messageQuery(before?: string): string {
      const p = new URLSearchParams();
      const f = this.filters;
      if (f.accountId) p.set('accountId', f.accountId);
      if (f.accountId && f.folder) p.set('folder', f.folder);
      if (f.category) p.set('category', f.category);
      if (f.unreadOnly) p.set('unread', 'true');
      if (f.q.trim()) p.set('q', f.q.trim());
      p.set('limit', String(PAGE));
      if (before) p.set('before', before);
      return p.toString();
    },
    async init() {
      this.loadError = '';
      try {
        const [accounts, suggestions, folders] = await Promise.all([
          api.get<MailAccountDto[]>('/mail/accounts'),
          api.get<MailSuggestionDto[]>('/mail/suggestions?status=pending'),
          api.get<MailFolderDto[]>('/mail/folders'),
        ]);
        this.accounts = accounts;
        this.folders = folders;
        this.suggestions = suggestions;
        await this.fetchMessages();
        this.loaded = true;
      } catch (e) {
        this.loadError = mailErrorText(e, 'Não consegui carregar o e-mail. Tente de novo.');
      }
    },
    async fetchContacts() {
      this.contacts = await api.get<MailContactDto[]>('/mail/contacts');
    },
    /** `copied` falso: saiu, mas a cópia não ficou em Enviados. */
    async sendMail(body: SendMailDto) {
      return api.post<{ ok: boolean; copied: boolean }>('/mail/send', body);
    },
    async fetchFolders() {
      this.folders = await api.get<MailFolderDto[]>('/mail/folders');
    },
    /** null = todas as caixas; só a conta = todas as pastas dela; conta + pasta = aquela pasta. */
    async selectFolder(accountId: string | null, folder: string | null) {
      this.filters.accountId = accountId;
      this.filters.folder = accountId ? folder : null;
      this.activeMessage = null;
      await this.fetchMessages();
    },
    async fetchMessages() {
      this.loadingMessages = true;
      try {
        const rows = await api.get<MailMessageSummaryDto[]>(`/mail/messages?${this.messageQuery()}`);
        this.messages = rows;
        this.hasMore = rows.length >= PAGE;
      } finally {
        this.loadingMessages = false;
      }
    },
    async fetchMore() {
      const last = this.messages[this.messages.length - 1];
      if (!last || this.loadingMore || !this.hasMore) return;
      this.loadingMore = true;
      try {
        const rows = await api.get<MailMessageSummaryDto[]>(`/mail/messages?${this.messageQuery(last.receivedAt)}`);
        this.messages.push(...rows);
        this.hasMore = rows.length >= PAGE;
      } finally {
        this.loadingMore = false;
      }
    },
    async openMessage(id: string) {
      const msg = await api.get<MailMessageDto>(`/mail/messages/${id}`);
      this.activeMessage = msg;
      const row = this.messages.find((m) => m.id === id);
      if (row) row.isRead = true;
    },
    async reclassify(id: string, category: MailCategory) {
      const updated = await api.post<MailMessageSummaryDto>(`/mail/messages/${id}/triage`, { category });
      const idx = this.messages.findIndex((m) => m.id === id);
      if (idx !== -1) this.messages[idx] = updated;
      if (this.activeMessage?.id === id) this.activeMessage = { ...this.activeMessage, ...updated };
    },
    /** Tira a mensagem da lista e da leitura depois que o servidor a apagou/moveu. */
    soltarMensagem(id: string) {
      this.messages = this.messages.filter((m) => m.id !== id);
      if (this.activeMessage?.id === id) this.activeMessage = null;
    },
    /** Apaga: vai para a lixeira da conta; o que já está na lixeira some de vez. */
    async deleteMessage(id: string): Promise<{ permanent: boolean }> {
      const r = await api.delete<{ ok: boolean; permanent: boolean }>(`/mail/messages/${id}`);
      this.soltarMensagem(id);
      void this.fetchFolders();
      return { permanent: r.permanent };
    },
    /** Apaga várias de uma vez (uma busca de pastas no fim). Devolve quantas apagou e quantas falharam. */
    async deleteMessages(ids: string[]): Promise<{ apagadas: number; falhas: number }> {
      let apagadas = 0;
      let falhas = 0;
      for (const id of ids) {
        try {
          await api.delete(`/mail/messages/${id}`);
          this.soltarMensagem(id);
          apagadas++;
        } catch {
          falhas++;
        }
      }
      void this.fetchFolders();
      return { apagadas, falhas };
    },
    async moveMessage(id: string, folder: string) {
      await api.post(`/mail/messages/${id}/move`, { folder });
      this.soltarMensagem(id);
      void this.fetchFolders();
    },
    async fetchSuggestions() {
      this.loadingSuggestions = true;
      try {
        this.suggestions = await api.get<MailSuggestionDto[]>('/mail/suggestions?status=pending');
      } finally {
        this.loadingSuggestions = false;
      }
    },
    /** Cria a tarefa da proposta; recarrega as tarefas para ela aparecer nas outras visões. */
    async approve(id: string, body: ApproveSuggestionDto) {
      await api.post(`/mail/suggestions/${id}/approve`, body);
      this.suggestions = this.suggestions.filter((s) => s.id !== id);
      for (const m of this.messages) if (m.suggestionId === id) m.suggestionId = null;
      await useTasksStore().fetchAll();
    },
    async dismiss(id: string) {
      await api.post(`/mail/suggestions/${id}/dismiss`);
      this.suggestions = this.suggestions.filter((s) => s.id !== id);
    },
    // ── Contas ─────────────────────────────────────────────────────────
    async fetchAccounts() {
      this.accounts = await api.get<MailAccountDto[]>('/mail/accounts');
    },
    async addAccount(body: CreateMailAccountDto) {
      const acc = await api.post<MailAccountDto>('/mail/accounts', body);
      this.accounts.push(acc);
      return acc;
    },
    async updateAccount(id: string, body: UpdateMailAccountDto) {
      const acc = await api.patch<MailAccountDto>(`/mail/accounts/${id}`, body);
      const idx = this.accounts.findIndex((a) => a.id === id);
      if (idx !== -1) this.accounts[idx] = acc;
      return acc;
    },
    /** Grava a ordem das caixas (lista completa de ids). Atualiza na hora e desfaz se o servidor recusar. */
    moverRascunho(id: string, delta: -1 | 1) {
      const ids = this.contasOrdenadas.map((a) => a.id);
      const i = ids.indexOf(id);
      const j = i + delta;
      if (i < 0 || j < 0 || j >= ids.length) return;
      ids.splice(i, 1);
      ids.splice(j, 0, id);
      this.ordemRascunho = ids;
    },
    descartarRascunho() {
      this.ordemRascunho = null;
    },
    async salvarRascunho() {
      if (!this.ordemRascunho) return;
      await this.reorderAccounts(this.contasOrdenadas.map((a) => a.id));
      this.ordemRascunho = null;
    },
    async reorderAccounts(ids: string[]) {
      const antes = this.accounts;
      const porId = new Map(antes.map((a) => [a.id, a]));
      this.accounts = ids.map((id) => porId.get(id)).filter((a): a is MailAccountDto => !!a);
      try {
        await api.put('/mail/accounts/order', { ids });
      } catch (e) {
        this.accounts = antes;
        throw e;
      }
    },
    async removeAccount(id: string) {
      await api.delete(`/mail/accounts/${id}`);
      this.accounts = this.accounts.filter((a) => a.id !== id);
      this.messages = this.messages.filter((m) => m.accountId !== id);
      this.folders = this.folders.filter((f) => f.accountId !== id);
      if (this.filters.accountId === id) { this.filters.accountId = null; this.filters.folder = null; }
      await this.fetchSuggestions();
    },
    async syncAccount(id: string) {
      await api.post(`/mail/accounts/${id}/sync`);
      // As pastas novas só aparecem depois da sincronização; relê um pouco depois.
      window.setTimeout(() => { this.fetchFolders().catch(() => {}); }, 8000);
    },
    // ── Regras e ajustes ───────────────────────────────────────────────
    async fetchRules() {
      this.rules = await api.get<MailRuleDto[]>('/mail/rules');
    },
    async addRule(accountId: string, kind: MailRuleDto['kind'], matchType: MailRuleDto['matchType'], pattern: string) {
      const rule = await api.post<MailRuleDto>('/mail/rules', { accountId, kind, matchType, pattern });
      this.rules = [rule, ...this.rules.filter((r) => r.id !== rule.id)];
    },
    async removeRule(id: string) {
      await api.delete(`/mail/rules/${id}`);
      this.rules = this.rules.filter((r) => r.id !== id);
    },
    async fetchSettings(accountId: string) {
      this.settingsByAccount[accountId] = await api.get<MailSettingsDto>(`/mail/accounts/${accountId}/settings`);
    },
    async saveSettings(accountId: string, patch: Partial<MailSettingsDto>) {
      this.settingsByAccount[accountId] = await api.patch<MailSettingsDto>(`/mail/accounts/${accountId}/settings`, patch);
    },
  },
});
