import { dentroDoAppDesktop } from '@/lib/appDesktop';

const CHAVE_EMAIL = 'nte_email_offline';

/** E-mail offline neste aparelho (só cabeçalhos e prévia). Padrão: ligado no app desktop, desligado no navegador. */
export function emailOfflineLigado(): boolean {
  try {
    const v = localStorage.getItem(CHAVE_EMAIL);
    if (v === '1') return true;
    if (v === '0') return false;
  } catch {
    /* sem localStorage */
  }
  return dentroDoAppDesktop();
}

export function definirEmailOffline(ligado: boolean): void {
  try {
    localStorage.setItem(CHAVE_EMAIL, ligado ? '1' : '0');
  } catch {
    /* sem localStorage */
  }
}
