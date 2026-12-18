/**
 * Liga o sincronismo ao app: abre o banco local, cria o motor, conecta o canal de avisos e os gatilhos (rede, foco,
 * relógio, push). Qualquer falha ao abrir o banco deixa o app como era antes (rede + cacheOffline).
 *
 * Fora do app aberto: o servidor sincroniza o e-mail o tempo todo; o aparelho só alcança quando alguma aba/janela
 * está viva. No app desktop a janela fica escondida na bandeja (o webview segue vivo); no PWA fechado vale o Web
 * Push (o service worker avisa as abas abertas); no iOS não há execução em segundo plano — sincroniza ao abrir.
 */
import { chamarBruto, apiOptions } from '@/api-client/client';
import { emailDoToken } from '@/composables/useFotoPerfil';
import { abrirArmazemWorker, apagarArquivosOpfs, type ArmazemRemoto } from './armazemWorker';
import { estadoSync } from './estado';
import { atualizarStores, notificarNovos } from './ligacoes';
import { aplicarOtimista, enfileiravel, rotaDeEscrita, servirLeitura, aplicarResposta } from './local';
import { Motor } from './motor';
import { emailOfflineLigado, definirEmailOffline } from './opcoes';
import { ponte, type Ponte } from './ponte';
import { abrirStream } from './stream';
import { COLECOES_EMAIL } from './tipos';

const TICK_MS = 60_000;
const OCULTA_MS = 30 * 60_000;
const INTERVALO_MIN_PEDIDO_MS = 5_000;

let remoto: ArmazemRemoto | null = null;
let motor: Motor | null = null;
let limpezas: Array<() => void> = [];
let iniciando: Promise<void> | null = null;

async function nomeDoBanco(email: string): Promise<string> {
  const bytes = new TextEncoder().encode(email.toLowerCase());
  const hash = await crypto.subtle.digest('SHA-256', bytes);
  return `nte-${[...new Uint8Array(hash)].slice(0, 8).map((b) => b.toString(16).padStart(2, '0')).join('')}`;
}

function criarPonte(r: ArmazemRemoto, m: Motor): Ponte {
  let ultimoPedido = 0;
  const { armazem } = r;
  return {
    servirLeitura: (caminho, online) =>
      servirLeitura(armazem, caminho, online, (c) => !COLECOES_EMAIL.includes(c) || emailOfflineLigado()),
    opIdPara: (metodo, caminho) => (rotaDeEscrita(metodo, caminho) ? crypto.randomUUID() : null),
    enfileirar: async (metodo, caminho, corpo, opId) => {
      const rota = rotaDeEscrita(metodo, caminho);
      if (!rota || !enfileiravel(rota) || (await armazem.cursorSnapshot(rota.colecao)) === null) return null;
      await armazem.enfileirar({
        opId,
        metodo,
        caminho,
        corpo: corpo === undefined ? null : JSON.stringify(corpo),
        colecao: rota.colecao,
        criadoEm: Date.now(),
      });
      estadoSync.pendentes = (await armazem.listarFila()).length;
      return { resultado: await aplicarOtimista(armazem, rota, corpo, new Date().toISOString()) };
    },
    aposEscrita: (metodo, caminho, corpo, resposta) => aplicarResposta(armazem, metodo, caminho, corpo, resposta),
    agendarAtualizacao: () => {
      if (Date.now() - ultimoPedido < INTERVALO_MIN_PEDIDO_MS) return;
      ultimoPedido = Date.now();
      void m.sincronizar();
    },
  };
}

export function sincronizarAgora(): Promise<void> {
  return motor ? motor.sincronizar() : Promise.resolve();
}

export function alternarEmailOffline(ligado: boolean): void {
  definirEmailOffline(ligado);
  estadoSync.emailOffline = ligado;
  void sincronizarAgora();
}

async function iniciar(): Promise<void> {
  const email = emailDoToken();
  if (!email || motor) return;
  estadoSync.emailOffline = emailOfflineLigado();
  estadoSync.banco = 'iniciando';
  try {
    remoto = await abrirArmazemWorker(await nomeDoBanco(email));
  } catch {
    // Sem OPFS/Worker, ou outra aba com o banco: este continua só pela rede (e pelo cacheOffline).
    estadoSync.banco = 'indisponivel';
    return;
  }
  estadoSync.banco = 'ativo';
  const m = new Motor({
    armazem: remoto.armazem,
    http: { chamar: chamarBruto },
    estado: estadoSync,
    online: () => navigator.onLine,
    emailLigado: emailOfflineLigado,
    aoMudar: (t) => void atualizarStores(t),
    aoNovosEmails: notificarNovos,
  });
  motor = m;
  ponte.atual = criarPonte(remoto, m);

  const pedir = (): void => void m.sincronizar();
  const aoVoltar = (): void => {
    if (!document.hidden) pedir();
  };
  window.addEventListener('online', pedir);
  window.addEventListener('focus', pedir);
  // "Sincronizar agora" da bandeja do app desktop.
  window.addEventListener('nte-sincronizar', pedir);
  document.addEventListener('visibilitychange', aoVoltar);
  const aoMensagemSw = (e: MessageEvent): void => {
    const tipo = (e.data as { tipo?: string; type?: string } | null)?.tipo ?? (e.data as { type?: string } | null)?.type;
    if (tipo === 'sincronizar' || tipo === 'new-task') pedir();
  };
  navigator.serviceWorker?.addEventListener('message', aoMensagemSw);
  let ultimoTick = Date.now();
  const relogio = setInterval(() => {
    const espera = document.hidden ? OCULTA_MS : TICK_MS;
    if (Date.now() - ultimoTick < espera - 1000) return;
    ultimoTick = Date.now();
    pedir();
  }, TICK_MS);
  const fecharStream = abrirStream({
    url: `${apiOptions.baseUrl}/sync/stream`,
    token: () => apiOptions.getToken(),
    aoEvento: (nome) => {
      if (nome === 'mudou' || nome === 'ola') pedir();
    },
    aoEstado: (aberto) => {
      estadoSync.streamAberto = aberto;
    },
  });
  limpezas = [
    () => window.removeEventListener('online', pedir),
    () => window.removeEventListener('focus', pedir),
    () => window.removeEventListener('nte-sincronizar', pedir),
    () => document.removeEventListener('visibilitychange', aoVoltar),
    () => navigator.serviceWorker?.removeEventListener('message', aoMensagemSw),
    () => clearInterval(relogio),
    fecharStream,
  ];
  pedir();
}

export function iniciarSync(): Promise<void> {
  iniciando ??= iniciar().finally(() => {
    iniciando = null;
  });
  return iniciando;
}

export function pararSync(): void {
  for (const l of limpezas) l();
  limpezas = [];
  ponte.atual = null;
  motor = null;
  remoto?.encerrar();
  remoto = null;
  estadoSync.streamAberto = false;
}

/** Logout: apaga o banco local desta e de todas as contas do aparelho. */
export async function apagarBancoLocal(): Promise<void> {
  const aberto = remoto;
  ponte.atual = null;
  for (const l of limpezas) l();
  limpezas = [];
  motor = null;
  remoto = null;
  if (aberto) await aberto.apagar();
  await apagarArquivosOpfs();
}
