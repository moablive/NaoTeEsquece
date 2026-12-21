import { createRouter, createWebHistory } from 'vue-router';
import { useAuthStore } from './stores/auth';

const router = createRouter({
  history: createWebHistory(),
  routes: [
    {
      // `/entrar`: para onde o cofre do LoginHUB devolve a pessoa com a assinatura no `#` (lib/cofreEntrada.ts).
      path: '/login',
      alias: '/entrar',
      name: 'login',
      component: () => import('./views/LoginView.vue'),
      meta: { public: true },
    },
    {
      // Destino do Magic Link do LoginHUB (<platform_url>/setup-password).
      // `semSessao` alem de `public`: quem chega aqui pode ate ter um token
      // velho no storage, e mandar essa pessoa para o dashboard mataria o
      // convite — o link e de uso unico e ja nao existe mais depois.
      path: '/setup-password',
      name: 'setup-password',
      component: () => import('./views/SetupPasswordView.vue'),
      meta: { public: true, semSessao: true },
    },
    {
      // Link compartilhado do financeiro (ex-MoneyAPP): quem abre não tem conta. Fala com
      // `/api/money/public/shares/{token}/...` (token do link + senha). `semSessao` para quem
      // está logado também ver o link sem ser mandado para o painel.
      path: '/share/:token',
      name: 'money-share',
      component: () => import('./components/money/MoneySharedView.vue'),
      meta: { public: true, semSessao: true },
    },
    {
      // Página de venda: pública. Quem abre a raiz sem sessão cai aqui (ver `beforeEach`).
      path: '/assine',
      name: 'assine',
      component: () => import('./views/AssineView.vue'),
      meta: { public: true, semSessao: true },
    },
    {
      // Volta do Mercado Pago (back_url do checkout do hub: /assine/obrigado?pedido=<ref>).
      path: '/assine/obrigado',
      name: 'assine-obrigado',
      component: () => import('./views/ObrigadoView.vue'),
      meta: { public: true, semSessao: true },
    },
    {
      path: '/',
      name: 'dashboard',
      component: () => import('./views/DashboardView.vue'),
    },
    {
      // Só o dono entra (o menu só aparece quando /api/hermes/ping responde 200; a trava de verdade é a do backend).
      path: '/hermes',
      name: 'hermes',
      component: () => import('./views/HermesView.vue'),
    },
  ],
});

router.beforeEach(async (to) => {
  const authStore = useAuthStore();
  if (!authStore.isAuthenticated && to.path === '/') {
    return '/assine';
  }
  if (!authStore.isAuthenticated && !to.meta.public) {
    return '/login';
  }
  if (authStore.isAuthenticated && to.meta.public && !to.meta.semSessao) {
    return '/';
  }
});

export default router;
