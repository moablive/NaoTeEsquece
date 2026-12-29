import { mailErrorText, useMailStore } from '@/stores/mail';
import { useConfirmDialog } from '@/composables/useConfirmDialog';

/**
 * Chamada antes de sair de Ajustes do e-mail (trocar de aba ou de módulo).
 * Com a ordem das caixas mexida e não salva, pergunta se quer salvar.
 * Devolve true se pode sair (salvou, descartou ou não havia nada) e false se a gravação falhou.
 */
export function useSairDaOrdem() {
  const mail = useMailStore();
  const dialog = useConfirmDialog();

  return async function podeSair(): Promise<boolean> {
    if (!mail.ordemPendente) {
      mail.descartarRascunho();
      return true;
    }
    const salvar = await dialog.confirm({
      title: 'Salvar modificações?',
      message: 'Você mudou a ordem das caixas e ainda não salvou.',
      confirmText: 'Salvar',
      cancelText: 'Descartar',
      tone: 'pergunta',
    });
    if (!salvar) {
      mail.descartarRascunho();
      return true;
    }
    try {
      await mail.salvarRascunho();
      return true;
    } catch (e) {
      await dialog.alert({ title: 'Ordem não salva', message: mailErrorText(e, 'Não consegui salvar a ordem das caixas.') });
      return false;
    }
  };
}
