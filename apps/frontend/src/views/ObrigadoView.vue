<script setup lang="ts">
// Volta do Mercado Pago: confere no hub se o cartão foi autorizado. A conta e o e-mail para criar a senha saem do hub.
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { useRoute } from 'vue-router';
import { confirmarPedido } from '../lib/venda';

const route = useRoute();
const pedido = typeof route.query.pedido === 'string' ? route.query.pedido.slice(0, 64) : '';
const estado = ref<'conferindo' | 'liberado' | 'aguardando' | 'erro'>('conferindo');
const email = ref('');
let tentativas = 0;
let timer: number | undefined;

async function conferir() {
  if (!pedido) {
    estado.value = 'erro';
    return;
  }
  try {
    const r = await confirmarPedido(pedido);
    email.value = r.email;
    if (r.acesso_liberado) {
      estado.value = 'liberado';
      return;
    }
    estado.value = 'aguardando';
  } catch {
    estado.value = 'erro';
    return;
  }
  // O aviso do Mercado Pago pode levar alguns segundos.
  if (++tentativas < 12) timer = window.setTimeout(conferir, 5000);
}

onMounted(conferir);
onBeforeUnmount(() => timer && clearTimeout(timer));
</script>

<template>
  <main class="obrigado">
    <img src="/logo/icon-192.png" alt="" width="56" height="56" />
    <template v-if="estado === 'liberado'">
      <h1>Pagamento confirmado</h1>
      <p>Enviamos para <b>{{ email }}</b> o link para criar a sua senha. Depois é só entrar e vincular o Telegram em Configurações.</p>
      <router-link to="/login" class="btn">Entrar</router-link>
    </template>
    <template v-else-if="estado === 'erro'">
      <h1>Não encontramos este pedido</h1>
      <p>Se você acabou de pagar, aguarde alguns minutos e abra o e-mail que cadastrou. Qualquer dúvida, fale com o suporte.</p>
      <router-link to="/assine" class="btn">Voltar aos planos</router-link>
    </template>
    <template v-else>
      <h1>Confirmando o pagamento…</h1>
      <p>Isso leva alguns segundos. Pode deixar esta página aberta.</p>
    </template>
  </main>
</template>

<style scoped>
.obrigado { min-height: 100dvh; display: grid; place-content: center; justify-items: center; gap: 12px; text-align: center; padding: 24px 16px; background: var(--bg, #0b0b0f); color: var(--text, #f5f5f7); }
h1 { font-size: 24px; margin: 0; }
p { max-width: 420px; margin: 0; color: var(--muted, #98989f); line-height: 1.5; }
.btn { margin-top: 8px; padding: 10px 22px; border-radius: 999px; background: var(--accent, #0a7aff); color: #fff; text-decoration: none; font-weight: 600; }
</style>
