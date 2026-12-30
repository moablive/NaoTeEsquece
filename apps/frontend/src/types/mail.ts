// Tipos do módulo de e-mail (contrato: /api/mail/*). Datas em ISO UTC.

export type MailProvider = 'gmail' | 'imap';
export type MailAccountStatus = 'pending' | 'ok' | 'error';
export type MailCategory = 'pending' | 'action_needed' | 'fyi' | 'newsletter' | 'noise' | 'none';
export type MailPriority = 'low' | 'medium' | 'high';
export type MailSuggestionStatus = 'pending' | 'approved' | 'dismissed';

export interface MailAccountDto {
  id: string;
  label: string;
  email: string;
  provider: MailProvider;
  imapHost: string;
  imapPort: number;
  imapUser: string;
  syncDays: number;
  /** Ordem escolhida em Ajustes (1, 2, 3…). */
  position: number;
  enabled: boolean;
  status: MailAccountStatus;
  lastError: string | null;
  lastSyncAt: string | null;
  createdAt: string;
}

export interface MailMessageSummaryDto {
  id: string;
  accountId: string;
  accountLabel: string;
  fromName: string | null;
  fromEmail: string;
  subject: string;
  snippet: string;
  receivedAt: string;
  isRead: boolean;
  category: MailCategory;
  suggestionId: string | null;
  folder: string;
}

export interface MailMessageDto extends MailMessageSummaryDto {
  toText: string | null;
  bodyText: string;
  /** HTML limpo no servidor; vazio ou ausente = mostrar só o texto. */
  bodyHtml: string | null;
  /** Link para cancelar a inscrição (newsletters e listas); ausente na maioria dos e-mails. */
  unsubscribeUrl?: string | null;
}

export interface MailSuggestionDto {
  id: string;
  messageId: string;
  title: string;
  dueAt: string | null;
  priority: MailPriority;
  summary: string;
  confidence: number;
  status: MailSuggestionStatus;
  taskId: string | null;
  createdAt: string;
  decidedAt: string | null;
  message: {
    fromName: string | null;
    fromEmail: string;
    subject: string;
    receivedAt: string;
    accountLabel: string;
  };
}

export interface MailRuleDto {
  id: string;
  accountId: string;
  kind: 'vip' | 'ignore';
  matchType: 'email' | 'domain';
  pattern: string;
  createdAt: string;
}

export interface MailSettingsDto {
  llmEnabled: boolean;
  digestEnabled: boolean;
  digestTime: string;
}

export interface CreateMailAccountDto {
  label: string;
  email: string;
  provider: MailProvider;
  password: string;
  imapHost?: string;
  imapPort?: number;
  imapUser?: string;
  syncDays?: number;
}

export interface UpdateMailAccountDto {
  label?: string;
  enabled?: boolean;
  password?: string;
  syncDays?: number;
}

export interface ApproveSuggestionDto {
  title?: string;
  dueAt?: string | null;
  priority?: MailPriority;
  groupId?: string;
}

export type MailFolderRole = 'inbox' | 'sent' | 'drafts' | 'junk' | 'trash' | 'archive' | 'all' | 'flagged' | 'important' | 'other';

export interface MailFolderDto {
  accountId: string;
  folder: string;
  role: MailFolderRole;
  enabled: boolean;
  total: number;
  unread: number;
  /** Nome decodificado, com o caminho inteiro (Finanças/Bancos antigos). */
  label: string;
}

export interface MailMessageFilters {
  accountId: string | null;
  folder: string | null;
  category: MailCategory | null;
  unreadOnly: boolean;
  q: string;
}

/** Contato do `GET /mail/contacts`: quem já trocou e-mail com as caixas. */
export interface MailContactDto {
  name: string | null;
  email: string;
  sent: number;
  received: number;
}

/** Corpo do `POST /mail/send`. */
export interface SendMailDto {
  accountId: string;
  to: string[];
  cc: string[];
  bcc: string[];
  subject: string;
  text: string;
}
