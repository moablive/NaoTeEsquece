/**
 * O que o sincronismo faz fora do banco: manter as stores do Pinia em dia com o que o pull trouxe e avisar de
 * e-mail novo. Atualiza em silêncio (sem `isLoading`) e só o que a tela já carregou.
 */
import { api } from '@/api/client';
import { useMailStore } from '@/stores/mail';
import { useNotesStore } from '@/stores/notes';
import { useTasksStore } from '@/stores/tasks';
import type { MailAccountDto, MailMessageSummaryDto } from '@/types/mail';
import type { FolderDto, NoteDto, WorkspaceDto } from '@/types/notes';
import type { TaskDto, TaskGroupDto } from '@/models';
import type { Colecao, Doc } from './tipos';

const PAGINA_EMAIL = 50;
const MAX_AVISOS = 3;
const SEM_AVISO = new Set(['noise', 'newsletter', 'none']);

type Tocados = Partial<Record<Colecao, string[]>>;

export async function atualizarStores(t: Tocados): Promise<void> {
  try {
    if (t.tasks || t.task_groups) {
      const s = useTasksStore();
      if (s.tasks.length || s.groups.length) {
        const [tasks, groups] = await Promise.all([api.get<TaskDto[]>('/tasks'), api.get<TaskGroupDto[]>('/groups')]);
        s.tasks = tasks;
        s.groups = groups;
      }
    }
    if (t.notes || t.note_folders || t.note_workspaces) {
      const s = useNotesStore();
      if (s.notes.length || s.folders.length) {
        const escopo = s.workspaceQuery();
        const [notes, folders, workspaces] = await Promise.all([
          api.get<NoteDto[]>(`/notes${escopo}`),
          api.get<FolderDto[]>(`/note-folders${escopo}`),
          api.get<WorkspaceDto[]>('/note-workspaces'),
        ]);
        // A nota aberta no editor não é trocada por baixo do usuário.
        const aberta = s.notes.find((n) => n.id === s.activeNoteId);
        s.notes = aberta ? notes.map((n) => (n.id === aberta.id ? aberta : n)) : notes;
        s.folders = folders;
        s.workspaces = workspaces;
      }
    }
    if (t.mail_accounts || t.mail_messages) {
      const s = useMailStore();
      if (s.loaded) {
        if (t.mail_accounts) s.accounts = await api.get<MailAccountDto[]>('/mail/accounts');
        if (t.mail_messages) {
          const recentes = await api.get<MailMessageSummaryDto[]>(`/mail/messages?${s.messageQuery()}`);
          if (s.messages.length <= PAGINA_EMAIL) {
            s.messages = recentes;
          } else {
            // Quem já rolou a lista além da primeira página não perde o lugar: os novos entram no topo
            // e os já carregados ganham o estado atual (lido, pasta, categoria).
            const atuais = new Map(recentes.map((m) => [m.id, m]));
            const conhecidos = new Set(s.messages.map((m) => m.id));
            s.messages = [...recentes.filter((m) => !conhecidos.has(m.id)), ...s.messages.map((m) => atuais.get(m.id) ?? m)];
          }
        }
      }
    }
  } catch {
    /* a tela segue com o que tem; o próximo pull tenta de novo */
  }
}

interface JanelaDesktop {
  __NTE_DESKTOP__?: { notificar?: (titulo: string, corpo: string) => void };
}

/** E-mail novo e não lido, que não é lixo: aviso nativo no app desktop; no navegador só com permissão e aba oculta. */
export function notificarNovos(docs: Doc[]): void {
  const relevantes = docs.filter((d) => d['isRead'] !== true && !SEM_AVISO.has(String(d['category'] ?? '')));
  if (!relevantes.length) return;
  const desktop = (window as unknown as JanelaDesktop).__NTE_DESKTOP__?.notificar;
  const navegador = typeof Notification !== 'undefined' && Notification.permission === 'granted' && document.hidden;
  if (!desktop && !navegador) return;
  const enviar = (titulo: string, corpo: string): void => {
    if (desktop) desktop(titulo, corpo);
    else new Notification(titulo, { body: corpo, icon: '/logo/icon-192.png', tag: 'nte-email' });
  };
  for (const d of relevantes.slice(0, MAX_AVISOS)) {
    enviar(String(d['fromName'] || d['fromEmail'] || 'Novo e-mail'), String(d['subject'] || '(sem assunto)'));
  }
  const resto = relevantes.length - MAX_AVISOS;
  if (resto > 0) enviar('Não Te Esquece', `e mais ${resto} e-mail${resto > 1 ? 's' : ''} novo${resto > 1 ? 's' : ''}`);
}
