/**
 * App de janela própria (Tauri) do Não Te Esquece para Mac e Windows. Os
 * instaladores moram nos assets do release `desktop-v<versão>` do repositório
 * público; o build está em `desktop/` (Mac: build.sh, Windows: windows.yml).
 */
export const VERSAO_APP_DESKTOP = '0.1.0';

const BASE = `https://github.com/moablive/NaoTeEsquece/releases/download/desktop-v${VERSAO_APP_DESKTOP}`;

export const DOWNLOAD_MAC = `${BASE}/naoteesquece-${VERSAO_APP_DESKTOP}-macos-universal.dmg`;
export const DOWNLOAD_WINDOWS = `${BASE}/naoteesquece-${VERSAO_APP_DESKTOP}-windows-x64-setup.exe`;

export type SistemaDoUsuario = 'mac' | 'windows' | 'android' | 'ios' | 'outro';

export function sistemaDoUsuario(): SistemaDoUsuario {
  if (typeof navigator === 'undefined') return 'outro';
  const ua = navigator.userAgent;
  if (/android/i.test(ua)) return 'android';
  // iPadOS 13+ se anuncia como Mac; o touch desempata.
  if (/iphone|ipad|ipod/i.test(ua) || (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1)) return 'ios';
  if (/mac/i.test(ua)) return 'mac';
  if (/win/i.test(ua)) return 'windows';
  return 'outro';
}

/** Dentro do app Tauri o WebView expõe `__TAURI_INTERNALS__`: lá não se oferece instalar de novo. */
export function dentroDoAppDesktop(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}
