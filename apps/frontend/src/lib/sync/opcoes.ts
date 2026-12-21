const CHAVE_EMAIL = 'nte_email_offline';

/** E-mail offline neste aparelho (só cabeçalhos e prévia). Padrão: ligado em todo aparelho (o servidor já sincroniza as caixas o tempo todo); só o aparelho que desligou fica sem. */
export function emailOfflineLigado(): boolean {
  try {
    const v = localStorage.getItem(CHAVE_EMAIL);
    if (v === '1') return true;
    if (v === '0') return false;
  } catch {
    /* sem localStorage */
  }
  return true;
}

export function definirEmailOffline(ligado: boolean): void {
  try {
    localStorage.setItem(CHAVE_EMAIL, ligado ? '1' : '0');
  } catch {
    /* sem localStorage */
  }
}
