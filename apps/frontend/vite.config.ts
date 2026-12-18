import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';
import { VitePWA } from 'vite-plugin-pwa';
import { fileURLToPath, URL } from 'node:url';

export default defineConfig({
  plugins: [
    vue(),
    VitePWA({
      // O SW cuida de Web Push e da casca offline (src/sw.js). O bug de build
      // velha ("FINK") veio do precache do Workbox; aqui nao ha precache: a
      // navegacao vai a REDE primeiro e o cache so entra quando ela falha,
      // /assets/* tem hash no nome e /api nunca passa pelo cache.
      strategies: 'injectManifest',
      srcDir: 'src',
      filename: 'sw.js',
      injectRegister: false,
      injectManifest: {
        injectionPoint: undefined,
      },
      manifest: {
        name: 'Não Te Esquece',
        short_name: 'Não Te Esquece',
        theme_color: '#0b0f17',
        background_color: '#0b0f17',
        display: 'standalone',
        start_url: '/',
        icons: [
          { src: '/logo/icon-192.png?v=2', sizes: '192x192', type: 'image/png', purpose: 'any' },
          { src: '/logo/icon-512.png?v=2', sizes: '512x512', type: 'image/png', purpose: 'any' },
          { src: '/logo/icon-maskable-512.png?v=2', sizes: '512x512', type: 'image/png', purpose: 'maskable' },
        ],
      },
    }),
  ],
  // O SQLite WASM carrega o .wasm pelo próprio pacote: o pré-empacotamento do Vite quebraria o caminho.
  optimizeDeps: { exclude: ['@sqlite.org/sqlite-wasm'] },
  worker: { format: 'es' },
  build: {
    rollupOptions: {
      output: {
        manualChunks: {
          vendor: ['vue', 'vue-router', 'pinia', '@vueuse/core'],
        }
      }
    }
  },
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
  server: {
    port: 5173,
    // Em container, `--host` sozinho nao basta: o Vite recusa Host que nao seja
    // localhost e responde "Blocked request". O acesso em dev vem da LAN ou do
    // Tailscale, entao os dois precisam estar ligados.
    host: true,
    allowedHosts: true,
    // Em producao o nginx do proprio front encaminha /api ao backend; em dev
    // nao ha nginx. Rodando na maquina o alvo e localhost, rodando em container
    // e o alias do backend na awl_network — dai a variavel, definida no
    // docker-compose.dev.yml.
    proxy: { '/api': process.env.DEV_API_TARGET || 'http://localhost:3000' },
  },
});
