/**
 * Provedores de e-mail conhecidos: logo (em /provedores), servidor IMAP e a dica de acesso de cada um.
 * O cadastro da caixa lista estes cartões; a lista de caixas usa o mesmo catálogo para mostrar a logo.
 * Gmail usa o conector próprio (`provider: 'gmail'`); os demais entram como IMAP com o servidor já preenchido.
 */
import type { MailAccountDto } from '@/types/mail';

export interface Provedor {
  id: string;
  nome: string;
  /** Logo em /public/provedores. */
  logo: string;
  /** Domínios do e-mail que identificam o provedor (quem usa domínio próprio escolhe o cartão à mão). */
  dominios: string[];
  /** Servidor IMAP padrão; vazio em "Outro". */
  imapHost: string;
  imapPort: number;
  /** Aviso mostrado ao escolher o provedor. */
  dica?: string;
  /** Onde o cliente gera a senha de app (ou o acesso) no próprio provedor. */
  link?: { texto: string; url: string };
}

const logo = (id: string) => `/provedores/${id}.svg`;

export const PROVEDORES: Provedor[] = [
  {
    id: 'gmail',
    nome: 'Gmail',
    logo: '/provedores/gmail.png',
    dominios: ['gmail.com', 'googlemail.com'],
    imapHost: 'imap.gmail.com',
    imapPort: 993,
    dica: 'O Gmail não aceita a senha normal aqui. Ative a verificação em duas etapas na sua conta Google, depois crie uma senha de app (16 letras) e cole abaixo. Ela só dá acesso ao e-mail e pode ser revogada ali a qualquer hora.',
    link: { texto: 'Criar senha de app no Google', url: 'https://myaccount.google.com/apppasswords' },
  },
  {
    id: 'outlook',
    nome: 'Outlook / Hotmail',
    logo: logo('outlook'),
    dominios: ['outlook.com', 'outlook.com.br', 'hotmail.com', 'hotmail.com.br', 'live.com', 'msn.com'],
    imapHost: 'outlook.office365.com',
    imapPort: 993,
    dica: 'Com a verificação em duas etapas ligada, use uma senha de app no lugar da senha normal. Algumas contas pessoais da Microsoft bloqueiam o acesso por senha; se não conectar, o erro aparece aqui.',
    link: { texto: 'Criar senha de app na Microsoft', url: 'https://account.live.com/proofs/AppPassword' },
  },
  {
    id: 'yahoo',
    nome: 'Yahoo',
    logo: logo('yahoo'),
    dominios: ['yahoo.com', 'yahoo.com.br', 'ymail.com'],
    imapHost: 'imap.mail.yahoo.com',
    imapPort: 993,
    dica: 'O Yahoo não aceita a senha normal aqui. Em Segurança da conta, na parte "Conexões externas", crie uma senha de app e use no lugar da senha normal. Ela não aparece de novo: copie na hora.',
    link: { texto: 'Criar senha de app no Yahoo', url: 'https://login.yahoo.com/account/security' },
  },
  {
    id: 'icloud',
    nome: 'iCloud',
    logo: logo('icloud'),
    dominios: ['icloud.com', 'me.com', 'mac.com'],
    imapHost: 'imap.mail.me.com',
    imapPort: 993,
    dica: 'A Apple não aceita a senha do Apple ID aqui. A conta precisa ter a verificação em duas etapas; em Login e segurança, crie uma senha específica de app e use no lugar da senha normal. Trocar a senha do Apple ID cancela todas elas.',
    link: { texto: 'Criar senha de app na Apple', url: 'https://account.apple.com/account/manage' },
  },
  {
    id: 'hostinger',
    nome: 'Hostinger',
    logo: logo('hostinger'),
    dominios: [],
    imapHost: 'imap.hostinger.com',
    imapPort: 993,
    dica: 'Use o e-mail completo e a senha da caixa criada no hPanel (E-mails). Serve para qualquer domínio hospedado na Hostinger.',
  },
  {
    id: 'titan',
    nome: 'Titan (GoDaddy)',
    logo: logo('titan'),
    dominios: [],
    imapHost: 'imap.titan.email',
    imapPort: 993,
    dica: 'Use o e-mail completo e a senha da caixa Titan. Se a caixa tiver verificação em duas etapas, crie uma senha de aplicativo no webmail da Titan (Configurações → Preferências → Conta e segurança → Segurança e acesso); se a sua não oferecer, é preciso desligar a verificação em duas etapas dessa caixa.',
  },
  {
    id: 'zoho',
    nome: 'Zoho Mail',
    logo: logo('zoho'),
    dominios: ['zoho.com', 'zohomail.com'],
    imapHost: 'imap.zoho.com',
    imapPort: 993,
    dica: 'Ative o acesso IMAP nas configurações do Zoho Mail. Se a conta usa verificação em duas etapas, a senha normal não funciona: crie uma senha de aplicativo e use no lugar. Contas de outra região usam outro servidor (ex.: imap.zoho.eu): ajuste abaixo.',
    link: { texto: 'Criar senha de aplicativo no Zoho', url: 'https://accounts.zoho.com/home#security/app_password' },
  },
  {
    id: 'uol',
    nome: 'UOL',
    logo: logo('uol'),
    dominios: ['uol.com.br'],
    imapHost: 'imap.uol.com.br',
    imapPort: 993,
    dica: 'Ative o acesso por IMAP nas configurações do UOL Mail.',
  },
  {
    id: 'bol',
    nome: 'BOL',
    logo: logo('bol'),
    dominios: ['bol.com.br'],
    imapHost: 'imap.bol.com.br',
    imapPort: 993,
    dica: 'Ative o acesso por IMAP nas configurações do BOL Mail.',
  },
  {
    id: 'terra',
    nome: 'Terra',
    logo: logo('terra'),
    dominios: ['terra.com.br'],
    imapHost: 'imap.terra.com.br',
    imapPort: 993,
  },
  {
    id: 'locaweb',
    nome: 'Locaweb',
    logo: logo('locaweb'),
    dominios: [],
    imapHost: 'imap.email-ssl.com.br',
    imapPort: 993,
    dica: 'Confira o servidor IMAP no painel da Locaweb; ele pode variar conforme o plano.',
  },
  {
    id: 'kinghost',
    nome: 'KingHost',
    logo: logo('kinghost'),
    dominios: [],
    imapHost: 'imap.kinghost.net',
    imapPort: 993,
  },
  {
    id: 'outro',
    nome: 'Outro (IMAP)',
    logo: logo('outro'),
    dominios: [],
    imapHost: '',
    imapPort: 993,
    dica: 'Informe o servidor IMAP que o seu provedor ou a sua hospedagem indica (geralmente imap.seudominio.com.br, porta 993).',
  },
];

const OUTRO = PROVEDORES[PROVEDORES.length - 1] as Provedor;

export const provedorPorId = (id: string): Provedor => PROVEDORES.find((p) => p.id === id) ?? OUTRO;

/** Provedor pelo domínio do e-mail (ex.: voce@hotmail.com). Domínio próprio não é identificável: `null`. */
export function provedorDoEmail(email: string): Provedor | null {
  const dominio = email.trim().toLowerCase().split('@')[1];
  if (!dominio) return null;
  return PROVEDORES.find((p) => p.dominios.includes(dominio)) ?? null;
}

/** Provedor de uma caixa já cadastrada: Gmail pelo conector, os demais pelo servidor IMAP ou pelo domínio. */
export function provedorDaConta(a: Pick<MailAccountDto, 'provider' | 'imapHost' | 'email'>): Provedor {
  if (a.provider === 'gmail') return provedorPorId('gmail');
  const host = (a.imapHost || '').trim().toLowerCase();
  const porHost = PROVEDORES.find((p) => p.imapHost && p.imapHost === host);
  return porHost ?? provedorDoEmail(a.email) ?? OUTRO;
}
