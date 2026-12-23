import { createApp, watch } from 'vue';
import { createPinia } from 'pinia';
import App from './App.vue';
import router from './router';
import './styles/main.css';
// Modo de tema "Vidro": CSS puro escopado em html.glass, depois do main.css de propósito
// (entra após as utilities do Tailwind e não depende de ordem de @layer).
import './styles/glass.css';

import { setupApi } from './api-client';
import { useAuthStore } from './stores/auth';
import { definirEscopoDoCache } from './lib/cacheOffline';
import { emailDoToken } from './composables/useFotoPerfil';
import { iniciarSync, pararSync } from './lib/sync';

const pinia = createPinia();
const app = createApp(App);

app.use(pinia);

setupApi({
  baseUrl: (import.meta.env.VITE_API_BASE_URL as string) || '/api',
  getToken: () => useAuthStore().token,
  // Em 401, tenta renovar o JWT via LoginHub /auth/refresh (grace de 7 dias)
  // antes de derrubar a sessão. Se renovar com sucesso, a request original
  // é retried transparentemente.
  tryRefresh: () => useAuthStore().refreshToken(),
  // Sem token não há sessão a derrubar (ex.: 401 de credencial errada no
  // login) — deixa o erro propagar para a tela em vez de redirecionar.
  onUnauthorized: () => {
    if (useAuthStore().token) useAuthStore().logout();
  },
});

// O cache offline é por conta: o escopo é o e-mail do JWT.
definirEscopoDoCache(() => emailDoToken() || null);

// Banco local + sincronização em segundo plano: sobem com a sessão e caem com ela.
watch(
  () => useAuthStore().token,
  (token) => {
    if (token) void iniciarSync();
    else pararSync();
  },
  { immediate: true },
);

app.use(router).mount('#app');


if ('serviceWorker' in navigator) {
  // Reload when a NEW sw version takes over (skipWaiting + clients.claim), but
  // not on the very first registration — that would reload every fresh visit.
  const hadController = Boolean(navigator.serviceWorker.controller);
  let reloading = false;
  navigator.serviceWorker.addEventListener('controllerchange', () => {
    if (!hadController || reloading) return;
    reloading = true;
    window.location.reload();
  });

  if (import.meta.env.PROD) {
    window.addEventListener('load', () => {
      navigator.serviceWorker.register('/sw.js').catch((err) => {
        console.error('Falha ao registrar service worker:', err);
      });
    });
  }
}
