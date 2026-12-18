// Service worker: Web Push + casca do app offline.
//
// O bug histórico de build "presa" (FINK) veio do precache do Workbox, que servia
// o index.html velho para sempre. Aqui o desenho é outro e não repete isso:
//   - navegação (index.html): REDE primeiro; o cache só entra quando a rede falha;
//   - /assets/* (nomes com hash, imutáveis): cache primeiro;
//   - /api, /health e este /sw.js nunca passam pelo cache (a checagem de versão
//     do useVersionCheck e os dados offline são tratados no app, não aqui).
// Dados de leitura offline ficam no IndexedDB (src/lib/cacheOffline.ts).

const CASCA = 'nte-casca-v1';
const ASSETS = 'nte-assets-v1';
const MAX_ASSETS = 120;
const ESPERA_REDE_MS = 4000;

self.addEventListener('install', () => {
  self.skipWaiting();
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches.keys().then((keys) => Promise.all(keys.filter((k) => k !== CASCA && k !== ASSETS).map((k) => caches.delete(k))))
  );
  event.waitUntil(self.clients.claim());
});

async function guardar(nome, req, res) {
  if (!res || !res.ok || res.type !== 'basic') return;
  const cache = await caches.open(nome);
  await cache.put(req, res.clone());
  if (nome === ASSETS) {
    const chaves = await cache.keys();
    // Assets de builds antigos saem pelos mais velhos (keys() vem na ordem de inserção).
    for (const k of chaves.slice(0, Math.max(0, chaves.length - MAX_ASSETS))) await cache.delete(k);
  }
}

async function navegacao(req) {
  const rede = fetch(req).then(async (res) => {
    await guardar(CASCA, '/', res);
    return res;
  });
  const limite = new Promise((resolve) => setTimeout(() => resolve(null), ESPERA_REDE_MS));
  try {
    // Rede lenta com cópia guardada: não deixa o app esperando mais que o limite.
    const cacheada = await caches.match('/');
    const res = cacheada ? await Promise.race([rede, limite]) : await rede;
    if (res) return res;
    return cacheada;
  } catch {
    const cacheada = await caches.match('/');
    if (cacheada) return cacheada;
    throw new Error('sem rede e sem cópia da casca');
  }
}

async function assetComHash(req) {
  const cacheado = await caches.match(req);
  if (cacheado) return cacheado;
  const res = await fetch(req);
  await guardar(ASSETS, req, res);
  return res;
}

async function estatico(req) {
  try {
    const res = await fetch(req);
    await guardar(CASCA, req, res);
    return res;
  } catch (e) {
    const cacheado = await caches.match(req);
    if (cacheado) return cacheado;
    throw e;
  }
}

self.addEventListener('fetch', (event) => {
  const req = event.request;
  if (req.method !== 'GET') return;
  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;
  const p = url.pathname;
  if (p.startsWith('/api/') || p === '/health' || p === '/sw.js') return;

  if (req.mode === 'navigate') {
    event.respondWith(navegacao(req));
  } else if (p.startsWith('/assets/')) {
    event.respondWith(assetComHash(req));
  } else if (/\.(png|svg|ico|webp|jpg|jpeg|woff2?|webmanifest)$/.test(p)) {
    event.respondWith(estatico(req));
  }
});

self.addEventListener('push', (event) => {
  let data = { title: 'Não Te Esquece', body: '', url: '/' };
  try {
    data = { ...data, ...event.data?.json() };
  } catch {
    /* payload não-JSON — usa defaults */
  }

  event.waitUntil(
    (async () => {
      await self.registration.showNotification(data.title, {
        body: data.body,
        icon: '/logo/icon-192.png',
        badge: '/logo/icon-192.png',
        data: { url: data.url },
        tag: `todoapp-${Date.now()}`,
      });
      // Número no ícone do app (Badging API) — funciona mesmo com o app fechado.
      if (typeof data.badge === 'number' && self.navigator.setAppBadge) {
        try {
          if (data.badge > 0) await self.navigator.setAppBadge(data.badge);
          else await self.navigator.clearAppBadge();
        } catch { /* Badging não suportado neste dispositivo */ }
      }
      // Avisa qualquer aba aberta para recarregar a lista na hora
      const windows = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });
      for (const client of windows) client.postMessage({ type: 'new-task', url: data.url });
      // O motor de sincronização da aba puxa o que mudou. O service worker não guarda token (decisão de segurança),
      // então com o PWA fechado nada sincroniza em segundo plano: a notificação chega e a sincronização acontece ao
      // abrir. No iOS é sempre assim (sem Background Sync); no app desktop a janela escondida na bandeja segue viva.
      for (const client of windows) client.postMessage({ tipo: 'sincronizar' });
    })()
  );
});

self.addEventListener('notificationclick', (event) => {
  event.notification.close();
  const url = event.notification.data?.url || '/';

  event.waitUntil(
    (async () => {
      const windows = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });
      for (const client of windows) {
        if ('focus' in client) {
          await client.focus();
          return;
        }
      }
      await self.clients.openWindow(url);
    })()
  );
});
// v3
