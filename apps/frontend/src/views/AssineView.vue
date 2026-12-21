<script setup lang="ts">
// Página de venda do Não Te Esquece: pública, sem sessão. Quem já tem conta vai pelo "Entrar".
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { useRoute } from 'vue-router';
import {
  brl,
  COMPLETO_MENSAL,
  cotar,
  MESES_COBRADOS_NO_ANO,
  MODULOS,
  precoCompleto,
  precoModulo,
  type Ciclo,
  type ModuloId,
} from '../lib/planos';
import { useInstalarPwa } from '../composables/useInstalarPwa';
import { DOWNLOAD_MAC, DOWNLOAD_WINDOWS } from '../lib/appDesktop';
import { documentoValido, ErroDeVenda, iniciarCheckout, salvarCliente } from '../lib/venda';

const route = useRoute();
const ciclo = ref<Ciclo>('mensal');
const marcados = ref<ModuloId[]>(['tarefas', 'notas']);
const cotacao = computed(() => cotar(marcados.value, ciclo.value));
const sufixo = computed(() => (ciclo.value === 'mensal' ? '/mês' : '/ano'));
const somaTodos = computed(() => MODULOS.reduce((s, m) => s + m.mensal, 0));
const descontoPct = Math.round((1 - COMPLETO_MENSAL / MODULOS.reduce((s, m) => s + m.mensal, 0)) * 100);
const nomesMarcados = computed(() =>
  cotacao.value.completo ? 'Plano Completo' : MODULOS.filter((m) => marcados.value.includes(m.id)).map((m) => m.nome).join(' + '),
);

const afiliado = typeof route.query.ref === 'string' ? route.query.ref.slice(0, 40) : null;

const form = ref({ nome: '', email: '', telefone: '', documento: '' });
const enviando = ref(false);
const enviado = ref(false);
const erro = ref('');
const formAberto = ref(false);

function abrirForm() {
  if (!marcados.value.length) return;
  formAberto.value = true;
  requestAnimationFrame(() => document.getElementById('cadastro')?.scrollIntoView({ behavior: 'smooth', block: 'center' }));
}

async function enviar() {
  erro.value = '';
  if (!documentoValido(form.value.documento)) {
    erro.value = 'CPF ou CNPJ inválido. Confira os números.';
    return;
  }
  enviando.value = true;
  try {
    await salvarCliente({
      nome: form.value.nome,
      email: form.value.email,
      telefone: form.value.telefone || undefined,
      documento: form.value.documento,
      modulos: marcados.value,
      ciclo: ciclo.value,
      afiliado,
    });
    // O cadastro (com CPF/CNPJ) já ficou guardado; o pagamento abre no Mercado Pago e a conta nasce quando o cartão for autorizado.
    const { url } = await iniciarCheckout({
      nome: form.value.nome,
      email: form.value.email,
      telefone: form.value.telefone || undefined,
      modulos: marcados.value,
      ciclo: ciclo.value,
      afiliado,
    });
    enviado.value = true;
    window.location.href = url;
  } catch (e) {
    erro.value = e instanceof ErroDeVenda ? e.message : 'Não foi possível concluir. Tente de novo.';
  } finally {
    enviando.value = false;
  }
}

// Entrada suave ao rolar: cada bloco marcado com data-rev ganha .visto quando entra na tela.
// Sem JS (ou com "reduzir movimento") nada fica escondido.
const raiz = ref<HTMLElement | null>(null);
const animado = ref(false);
let observador: IntersectionObserver | null = null;

onMounted(() => {
  if (window.matchMedia('(prefers-reduced-motion: reduce)').matches || !('IntersectionObserver' in window)) return;
  animado.value = true;
  observador = new IntersectionObserver(
    (itens) => {
      for (const i of itens) {
        if (!i.isIntersecting) continue;
        i.target.classList.add('visto');
        observador?.unobserve(i.target);
      }
    },
    { threshold: 0.12, rootMargin: '0px 0px -40px 0px' },
  );
  raiz.value?.querySelectorAll('[data-rev]').forEach((el) => observador?.observe(el));
});
onBeforeUnmount(() => observador?.disconnect());

const { modo: modoPwa, instalando: instalandoPwa, instalar: instalarPwa } = useInstalarPwa();

const FAQ = [
  ['Posso trocar de plano depois?', 'Pode. Em Configurações → Meu plano você escolhe os novos módulos, paga no Mercado Pago e o plano anterior é cancelado sozinho.'],
  ['O bot do Telegram vale para todos os módulos?', 'Sim, é o mesmo bot. Cada módulo libera os comandos dele: tarefas, notas, e-mail e dinheiro.'],
  ['Preciso instalar alguma coisa?', 'Não. Abra no navegador. Se quiser, instale o app no Mac, no Windows ou no Android; o do iPhone vem em breve.'],
  ['E se eu cancelar?', 'Você mantém o acesso até o fim do período pago e pode exportar os seus dados.'],
  ['Meus dados ficam seguros?', 'O acesso é pelo LoginHUB, com 2FA opcional. Cada conta só enxerga os próprios dados.'],
] as const;
</script>

<template>
  <div ref="raiz" class="lp" :class="{ anima: animado }">
    <nav class="wrap nav">
      <div class="logo"><img src="/logo/icon-192.png" alt="" width="32" height="32" />Não Te Esquece</div>
      <div class="nav-acoes">
        <a href="#planos" class="btn ghost">Planos</a>
        <router-link to="/login" class="btn">Entrar</router-link>
      </div>
    </nav>

    <header class="wrap hero">
      <div>
        <h1>Tudo que você <mark>não pode esquecer</mark>, num lugar só.</h1>
        <p>
          Tarefas, notas, e-mails e dinheiro, com aviso no Telegram na hora certa. Assine só o módulo que precisa ou leve todos por
          {{ brl(COMPLETO_MENSAL) }} por mês.
        </p>
        <div class="cta">
          <a href="#planos" class="btn grande">Montar meu plano</a>
          <a href="#modulos" class="btn ghost grande">Conhecer os módulos</a>
        </div>
      </div>
      <div class="pilha" aria-hidden="true">
        <div class="cartao"><span class="ponto">✓</span><div><b>Ligar para o contador</b><span>Hoje, 14:00 · lembrete no Telegram</span></div></div>
        <div class="cartao"><span class="ponto">N</span><div><b>Ideia para o novo release</b><span>Nota · pasta Label</span></div></div>
        <div class="cartao"><span class="ponto">@</span><div><b>3 e-mails importantes</b><span>Resumo das 11:30</span></div></div>
        <div class="cartao"><span class="ponto">R$</span><div><b>Cartão vence em 7 dias</b><span>Fatura de R$ 1.260,40</span></div></div>
      </div>
    </header>

    <section id="modulos" class="wrap" data-rev>
      <p class="eyebrow">Quatro módulos, cada um vale sozinho</p>
      <h2>Comece pelo que dói mais.</h2>
      <p class="lead">Os módulos usam a mesma conta e o mesmo bot do Telegram. Assine um agora e some outro depois, sem perder nada.</p>
      <div class="modulos">
        <article v-for="(m, n) in MODULOS" :key="m.id" class="modulo" data-rev :style="{ '--i': n }">
          <span class="tag">{{ m.nome }}</span>
          <h3>{{ m.resumo }}</h3>
          <ul>
            <li v-for="i in m.itens" :key="i">{{ i }}</li>
          </ul>
          <p class="preco-mod">{{ brl(m.mensal) }}<small>/mês</small></p>
        </article>
      </div>
    </section>

    <section id="planos" class="wrap" data-rev>
      <p class="eyebrow">Monte o seu plano</p>
      <h2>Pague só pelo que usa. Leve tudo por menos.</h2>
      <p class="lead">Marque os módulos. Se a soma passar do valor do Completo, a página já cobra o Completo.</p>
      <div class="seg" role="group" aria-label="Cobrança">
        <button type="button" :aria-pressed="ciclo === 'mensal'" @click="ciclo = 'mensal'">Mensal</button>
        <button type="button" :aria-pressed="ciclo === 'anual'" @click="ciclo = 'anual'">Anual ({{ 12 - MESES_COBRADOS_NO_ANO }} meses grátis)</button>
      </div>
      <div class="montador">
        <div class="escolhas">
          <label v-for="m in MODULOS" :key="m.id" class="opcao" :for="`mod-${m.id}`">
            <input :id="`mod-${m.id}`" v-model="marcados" type="checkbox" :value="m.id" />
            <span class="texto"><b>{{ m.nome }}</b><span>{{ m.resumo }}</span></span>
            <span class="valor">{{ brl(precoModulo(m, ciclo)) }}{{ sufixo }}</span>
          </label>
        </div>
        <aside class="resumo" aria-live="polite">
          <div class="linha"><span>Soma dos módulos</span><span>{{ brl(cotacao.soma) }}</span></div>
          <div class="linha"><span>Plano Completo</span><span>{{ brl(precoCompleto(ciclo)) }}</span></div>
          <div :key="cotacao.total" class="grande-preco">{{ brl(cotacao.total) }}</div>
          <div class="por">{{ ciclo === 'mensal' ? 'por mês' : 'por ano' }} · {{ marcados.length ? nomesMarcados : 'nenhum módulo' }}</div>
          <div v-if="cotacao.completo" class="selo">Economia de {{ brl(cotacao.economia) }}{{ sufixo }}</div>
          <p class="nota">
            <template v-if="!marcados.length">Marque ao menos um módulo.</template>
            <template v-else-if="cotacao.completo">Todos os módulos pelo preço do Completo.</template>
            <template v-else>Por mais {{ brl(cotacao.falta) }}{{ sufixo }} você leva todos os módulos.</template>
          </p>
          <button type="button" class="btn amarelo" :disabled="!marcados.length" @click="abrirForm">Quero este plano</button>
        </aside>
      </div>

      <form v-if="formAberto && !enviado" id="cadastro" class="cadastro" @submit.prevent="enviar">
        <h3>Seus dados</h3>
        <p class="lead">Plano escolhido: <b>{{ nomesMarcados }}</b>, {{ brl(cotacao.total) }}{{ sufixo }}.</p>
        <div class="campos">
          <label for="c-nome">Nome<input id="c-nome" v-model="form.nome" required minlength="2" autocomplete="name" /></label>
          <label for="c-email">E-mail<input id="c-email" v-model="form.email" type="email" required autocomplete="email" /></label>
          <label for="c-tel">WhatsApp<input id="c-tel" v-model="form.telefone" inputmode="tel" autocomplete="tel" placeholder="(51) 99999-9999" /></label>
          <label for="c-doc">CPF ou CNPJ<input id="c-doc" v-model="form.documento" required inputmode="numeric" autocomplete="off" /></label>
        </div>
        <p v-if="erro" class="erro" role="alert">{{ erro }}</p>
        <button type="submit" class="btn grande" :disabled="enviando">{{ enviando ? 'Abrindo o pagamento…' : 'Ir para o pagamento' }}</button>
      </form>
      <div v-if="enviado" id="cadastro" class="cadastro ok" role="status">
        <h3>Abrindo o pagamento…</h3>
        <p>{{ form.nome.split(' ')[0] }}, você será levado ao Mercado Pago para cadastrar o cartão do plano {{ nomesMarcados }}. O acesso é liberado assim que o cartão for autorizado, e o link para criar a senha chega em {{ form.email }}.</p>
      </div>
    </section>

    <section id="instalar" class="wrap" data-rev>
      <p class="eyebrow">Instale o app</p>
      <h2>No Mac, no Windows e no Android.</h2>
      <p class="lead">Mesma conta, mesmos dados, com ícone próprio e janela sem a barra do navegador.</p>
      <div class="plataformas">
        <article class="plataforma" data-rev :style="{ '--i': 0 }">
          <svg class="icone" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 7.2c-1-.9-2.4-1.3-3.6-1.1C5.9 6.5 4.2 9 4.2 12c0 3.3 2.2 7.6 4.3 7.6.9 0 1.5-.5 3.5-.5s2.6.5 3.5.5c1.6 0 3.2-2.4 4-4.3-2-.8-3-2.600-2.900-4.400.1-1.500.9-2.600 2-3.300-1-1.300-2.400-1.700-3.700-1.600-1.100.1-2 .6-2.900 1.100Z" fill="currentColor"/><path d="M12.700 5.500c-.1-1.700 1-3.200 2.700-3.500.2 1.700-.9 3.300-2.700 3.500Z" fill="currentColor"/></svg>
          <h3>Mac</h3>
          <p>Instalador .dmg para Intel e Apple Silicon.</p>
          <a :href="DOWNLOAD_MAC" class="btn">Download</a>
        </article>
        <article class="plataforma" data-rev :style="{ '--i': 1 }">
          <svg class="icone" viewBox="0 0 24 24" aria-hidden="true"><path d="M3 5.500 10.500 4.400v7.100H3V5.500Zm8.600-1.300L21 2.800v8.700h-9.400V4.200ZM3 12.500h7.500v7.100L3 18.500v-6Zm8.600 0H21v8.700l-9.400-1.400v-7.300Z" fill="currentColor"/></svg>
          <h3>Windows</h3>
          <p>Instalador .exe para Windows 10 e 11.</p>
          <a :href="DOWNLOAD_WINDOWS" class="btn">Download</a>
        </article>
        <article class="plataforma" data-rev :style="{ '--i': 2 }">
          <svg class="icone" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 10h14v8a1.500 1.500 0 0 1-1.500 1.500H16V22a1.200 1.200 0 0 1-2.400 0v-2.500h-3.200V22A1.200 1.200 0 0 1 8 22v-2.500H6.500A1.500 1.500 0 0 1 5 18v-8Zm-2.700 0a1.200 1.200 0 0 1 2.400 0v5.500a1.200 1.200 0 0 1-2.400 0V10Zm17 0a1.200 1.200 0 0 1 2.400 0v5.500a1.200 1.200 0 0 1-2.400 0V10ZM5.200 8.800C5.500 6.200 7.500 4.300 10 4L8.700 2.200a.5.500 0 1 1 .8-.6L11 3.700a6 6 0 0 1 2 0l1.500-2.100a.5.500 0 1 1 .8.600L14 4c2.500.3 4.500 2.200 4.800 4.800H5.200Zm4.300-2.600a.7.7 0 1 0 0 1.400.7.7 0 0 0 0-1.400Zm5 0a.7.7 0 1 0 0 1.400.7.7 0 0 0 0-1.400Z" fill="currentColor"/></svg>
          <h3>Android</h3>
          <p>Abra esta página no Chrome e toque em Instalar app.</p>
          <button v-if="modoPwa === 'prompt'" type="button" class="btn" :disabled="instalandoPwa" @click="instalarPwa">Download</button>
          <span v-else class="em-breve">Pelo menu do Chrome</span>
        </article>
        <article class="plataforma" data-rev :style="{ '--i': 3 }">
          <svg class="icone" viewBox="0 0 24 24" aria-hidden="true"><rect x="6.500" y="2" width="11" height="20" rx="2.500" fill="none" stroke="currentColor" stroke-width="1.800"/><circle cx="12" cy="18.800" r="1" fill="currentColor"/></svg>
          <h3>iPhone e iPad</h3>
          <p>O app para iOS está a caminho.</p>
          <span class="em-breve">Em breve</span>
        </article>
      </div>
    </section>

    <section class="wrap" data-rev>
      <p class="eyebrow">Como fica</p>
      <h2>Cinco planos, um com {{ descontoPct }}% de desconto.</h2>
      <div class="tabela">
        <table>
          <thead><tr><th>Plano</th><th>Inclui</th><th class="num">Mensal</th><th class="num">Anual</th></tr></thead>
          <tbody>
            <tr v-for="m in MODULOS" :key="m.id"><td>{{ m.nome }}</td><td>{{ m.resumo }}</td><td class="num">{{ brl(m.mensal) }}</td><td class="num">{{ brl(precoModulo(m, 'anual')) }}</td></tr>
            <tr class="completo"><td>Completo</td><td>Os quatro módulos</td><td class="num">{{ brl(COMPLETO_MENSAL) }}</td><td class="num">{{ brl(precoCompleto('anual')) }}</td></tr>
          </tbody>
        </table>
      </div>
      <p class="lead">Separados, os quatro somam {{ brl(somaTodos) }} por mês. No Completo são {{ brl(COMPLETO_MENSAL) }}.</p>
    </section>

    <section class="wrap" data-rev>
      <p class="eyebrow">Perguntas</p>
      <h2>O que as pessoas perguntam antes de assinar.</h2>
      <details v-for="[p, r] in FAQ" :key="p"><summary>{{ p }}</summary><p>{{ r }}</p></details>
    </section>

    <footer class="wrap rodape">Não Te Esquece · uma criação da Astral Wave.</footer>
  </div>
</template>

<style scoped>
.lp {
  --bg: #f3f5f9; --surface: #fff; --ink: #13203b; --muted: #5a6781; --line: #dce2ec;
  --note: #ffd23f; --note-ink: #13203b; --accent: #1f4fe0; --accent-ink: #fff; --danger: #c0392b;
  background: var(--bg); color: var(--ink); min-height: 100vh; overflow-y: auto; height: 100vh;
  font-family: 'Inter', system-ui, sans-serif; line-height: 1.55;
}
@media (prefers-color-scheme: dark) {
  .lp { --bg: #0e1526; --surface: #172038; --ink: #eef1f8; --muted: #9aa8c4; --line: #28334f; --accent: #7aa2ff; --accent-ink: #0e1526; --danger: #ff8a7a; }
}
.wrap { max-width: 1080px; margin: 0 auto; padding-inline: max(16px, env(safe-area-inset-left, 0px)) max(16px, env(safe-area-inset-right, 0px)); }
h1, h2, h3 { font-family: 'Outfit', 'Inter', sans-serif; line-height: 1.05; margin: 0; letter-spacing: -0.02em; text-wrap: balance; }
section { padding-block: 48px; }
.nav { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding-block: 20px; }
.nav-acoes { display: flex; gap: 8px; }
.logo { display: flex; align-items: center; gap: 10px; font: 800 22px 'Outfit', sans-serif; letter-spacing: -0.03em; }
.logo img { border-radius: 8px; }
.btn { display: inline-block; background: var(--accent); color: var(--accent-ink); font: 600 15px 'Inter', sans-serif; padding: 11px 20px; border-radius: 10px; text-decoration: none; border: 1.5px solid transparent; cursor: pointer; }
.btn.ghost { background: transparent; color: var(--ink); border-color: var(--line); }
.btn.grande { padding: 14px 24px; }
.btn.amarelo { background: var(--note); color: var(--note-ink); width: 100%; margin-top: 18px; text-align: center; }
.btn:disabled { opacity: 0.5; cursor: not-allowed; }
.btn:focus-visible, input:focus-visible, summary:focus-visible { outline: 3px solid var(--note); outline-offset: 2px; }
.hero { display: grid; grid-template-columns: 1.2fr 1fr; gap: 40px; align-items: center; padding-block: 36px 56px; }
.hero h1 { font-size: clamp(40px, 7vw, 76px); font-weight: 800; }
.hero mark { background: var(--note); color: var(--note-ink); padding: 0 0.12em; border-radius: 6px; }
.hero p { font-size: 19px; color: var(--muted); max-width: 46ch; margin: 20px 0 28px; }
.cta { display: flex; gap: 12px; flex-wrap: wrap; }
.pilha { display: grid; gap: 10px; min-width: 0; }
.cartao { background: var(--surface); border: 1px solid var(--line); border-radius: 14px; padding: 16px 18px; display: flex; gap: 14px; align-items: center; }
.cartao b { display: block; font: 700 17px 'Outfit', sans-serif; }
.cartao span { color: var(--muted); font-size: 14px; }
.cartao .ponto { flex: none; width: 40px; height: 40px; border-radius: 10px; display: grid; place-items: center; font: 700 17px 'Outfit', sans-serif; background: var(--note); color: var(--note-ink); }
.cartao:nth-child(2) { margin-left: 22px; } .cartao:nth-child(3) { margin-left: 44px; } .cartao:nth-child(4) { margin-left: 66px; }
.eyebrow { font: 600 13px 'Inter', sans-serif; letter-spacing: 0.1em; text-transform: uppercase; color: var(--muted); margin: 0 0 10px; }
section h2 { font-size: clamp(28px, 4.5vw, 44px); font-weight: 800; max-width: 22ch; }
.lead { color: var(--muted); max-width: 60ch; margin: 14px 0 0; }
.modulos { display: grid; grid-template-columns: repeat(2, 1fr); gap: 16px; margin-top: 28px; }
.modulo { background: var(--surface); border: 1px solid var(--line); border-radius: 14px; padding: 22px; min-width: 0; }
.modulo h3 { font-size: 22px; }
.modulo ul { margin: 12px 0 0; padding-left: 18px; color: var(--muted); }
.tag { display: inline-block; font: 600 12px 'Inter', sans-serif; background: var(--bg); border: 1px solid var(--line); border-radius: 99px; padding: 2px 10px; margin-bottom: 12px; }
.preco-mod { font: 700 20px 'Outfit', sans-serif; margin: 16px 0 0; }
.preco-mod small { font: 500 13px 'Inter', sans-serif; color: var(--muted); }
.seg { display: inline-flex; border: 1.5px solid var(--line); border-radius: 10px; overflow: hidden; margin-top: 20px; }
.seg button { font: 600 14px 'Inter', sans-serif; padding: 9px 16px; border: 0; background: transparent; color: var(--ink); cursor: pointer; }
.seg button[aria-pressed='true'] { background: var(--ink); color: var(--bg); }
.montador { display: grid; grid-template-columns: 1.3fr 1fr; gap: 20px; margin-top: 28px; align-items: start; }
.escolhas { display: grid; gap: 10px; min-width: 0; }
.opcao { display: flex; align-items: center; gap: 14px; background: var(--surface); border: 1.5px solid var(--line); border-radius: 14px; padding: 16px 18px; cursor: pointer; }
.opcao:has(input:checked) { border-color: var(--accent); }
.opcao input { width: 20px; height: 20px; accent-color: var(--accent); flex: none; }
.opcao .texto { flex: 1; min-width: 0; }
.opcao .texto b { display: block; font: 700 18px 'Outfit', sans-serif; }
.opcao .texto span { color: var(--muted); font-size: 14px; }
.opcao .valor { font: 700 17px 'Outfit', sans-serif; font-variant-numeric: tabular-nums; white-space: nowrap; }
.resumo { background: var(--ink); color: var(--bg); border-radius: 16px; padding: 26px; position: sticky; top: 16px; }
.resumo .linha { display: flex; justify-content: space-between; gap: 12px; padding: 6px 0; opacity: 0.85; font-variant-numeric: tabular-nums; }
.grande-preco { font: 800 50px 'Outfit', sans-serif; letter-spacing: -0.03em; line-height: 1; margin: 14px 0 4px; font-variant-numeric: tabular-nums; }
.por { opacity: 0.8; font-size: 14px; }
.selo { display: inline-block; background: var(--note); color: var(--note-ink); font: 700 14px 'Inter', sans-serif; border-radius: 8px; padding: 4px 10px; margin-top: 10px; }
.nota { opacity: 0.75; font-size: 14px; margin: 10px 0 0; }
.cadastro { background: var(--surface); border: 1px solid var(--line); border-radius: 16px; padding: 26px; margin-top: 24px; scroll-margin-top: 24px; }
.cadastro h3 { font-size: 26px; }
.campos { display: grid; grid-template-columns: repeat(2, 1fr); gap: 14px; margin: 18px 0; }
.campos label { display: grid; gap: 6px; font: 600 13px 'Inter', sans-serif; color: var(--muted); min-width: 0; }
.campos input { font: 400 16px 'Inter', sans-serif; padding: 11px 12px; border: 1.5px solid var(--line); border-radius: 10px; background: var(--bg); color: var(--ink); min-width: 0; }
.erro { color: var(--danger); margin: 0 0 12px; font-weight: 600; }
.cadastro.ok p { color: var(--muted); max-width: 60ch; margin: 10px 0 0; }
.tabela { overflow-x: auto; margin-top: 26px; border: 1px solid var(--line); border-radius: 14px; background: var(--surface); }
table { border-collapse: collapse; width: 100%; min-width: 560px; font-variant-numeric: tabular-nums; }
th, td { padding: 14px 16px; text-align: left; border-bottom: 1px solid var(--line); }
th { font: 700 14px 'Outfit', sans-serif; } tr:last-child td { border-bottom: 0; }
.num { text-align: right; }
tr.completo td { background: var(--note); color: var(--note-ink); font-weight: 700; }
details { border-bottom: 1px solid var(--line); padding: 16px 0; }
summary { cursor: pointer; font: 700 18px 'Outfit', sans-serif; list-style: none; }
details p { color: var(--muted); margin: 10px 0 0; max-width: 62ch; }
.plataformas { display: grid; grid-template-columns: repeat(4, 1fr); gap: 16px; margin-top: 28px; }
.plataforma { background: var(--surface); border: 1px solid var(--line); border-radius: 14px; padding: 22px; min-width: 0; display: flex; flex-direction: column; gap: 10px; }
.plataforma .icone { width: 34px; height: 34px; color: var(--accent, #7aa2ff); }
.plataforma h3 { font-size: 22px; }
.plataforma p { color: var(--muted); margin: 0; font-size: 14px; flex: 1; }
.plataforma .btn { text-align: center; }
.plataforma .dica { color: var(--muted); font-size: 12px; line-height: 1.4; }
.em-breve { display: inline-block; text-align: center; font: 600 13px 'Inter', sans-serif; color: var(--muted); border: 1.5px dashed var(--line); border-radius: 10px; padding: 10px 14px; }
@media (max-width: 820px) { .plataformas { grid-template-columns: 1fr 1fr; } }
@media (max-width: 480px) { .plataformas { grid-template-columns: 1fr; } }
.rodape { padding-block: 36px 48px; color: var(--muted); font-size: 14px; border-top: 1px solid var(--line); }
@media (max-width: 820px) {
  .hero, .montador { grid-template-columns: 1fr; }
  .modulos, .campos { grid-template-columns: 1fr; }
  .resumo { position: static; }
  .cartao:nth-child(n) { margin-left: 0; }
}
/* ===== Movimento e hover ===== */
.btn, .cartao, .modulo, .opcao, .plataforma, .seg button, .tag, .logo img, .ponto, .icone, details, tbody tr {
  transition: transform .25s cubic-bezier(.2,.8,.2,1), box-shadow .25s ease, border-color .2s ease, background-color .2s ease, color .2s ease, opacity .2s ease, filter .2s ease;
}
.btn { position: relative; overflow: hidden; isolation: isolate; }
.btn::after { content: ''; position: absolute; inset: 0; z-index: -1; background: linear-gradient(110deg, transparent 30%, rgba(255,255,255,.35) 50%, transparent 70%); transform: translateX(-120%); transition: transform .6s ease; }
.btn:hover:not(:disabled) { transform: translateY(-2px); box-shadow: 0 8px 20px -6px color-mix(in srgb, var(--accent) 55%, transparent); filter: brightness(1.06); }
.btn:hover:not(:disabled)::after { transform: translateX(120%); }
.btn:active:not(:disabled) { transform: translateY(0) scale(.97); box-shadow: none; }
.btn.ghost:hover:not(:disabled) { border-color: var(--accent); color: var(--accent); background: color-mix(in srgb, var(--accent) 8%, transparent); box-shadow: none; }
.btn.amarelo:hover:not(:disabled) { box-shadow: 0 8px 22px -6px rgba(255,210,63,.65); }
.logo:hover img { transform: rotate(-8deg) scale(1.12); }

.cartao:hover { transform: translateX(8px) scale(1.02); border-color: var(--accent); box-shadow: 0 12px 28px -12px rgba(19,32,59,.35); }
.cartao:hover .ponto { transform: rotate(-10deg) scale(1.12); }

.modulo:hover { transform: translateY(-6px); border-color: var(--accent); box-shadow: 0 18px 36px -16px rgba(19,32,59,.4); }
.modulo:hover .tag { background: var(--note); color: var(--note-ink); border-color: var(--note); }
.opcao:hover { transform: translateX(4px); border-color: var(--accent); box-shadow: 0 8px 20px -12px rgba(19,32,59,.4); }
.opcao:has(input:checked) { background: color-mix(in srgb, var(--accent) 7%, var(--surface)); }
.opcao input { transition: transform .2s ease; } .opcao input:checked { transform: scale(1.15); }
.seg button:hover:not([aria-pressed='true']) { background: color-mix(in srgb, var(--accent) 10%, transparent); }

/* Cards de download */
.plataforma { position: relative; overflow: hidden; }
.plataforma::before { content: ''; position: absolute; inset: 0 0 auto 0; height: 3px; background: linear-gradient(90deg, var(--accent), var(--note)); transform: scaleX(0); transform-origin: left; transition: transform .35s ease; }
.plataforma:hover { transform: translateY(-8px) scale(1.02); border-color: var(--accent); box-shadow: 0 22px 40px -16px rgba(31,79,224,.45); }
.plataforma:hover::before { transform: scaleX(1); }
.plataforma:hover .icone { transform: scale(1.18) rotate(-6deg); }
.plataforma .btn:hover:not(:disabled) { transform: translateY(-2px) scale(1.05); }
.plataforma:hover .em-breve { border-color: var(--accent); color: var(--accent); }

tbody tr:hover td { background: color-mix(in srgb, var(--accent) 8%, transparent); }
tr.completo:hover td { background: var(--note); filter: brightness(1.05); }
details:hover { border-color: var(--accent); }
details[open] summary { color: var(--accent); }
summary { transition: color .2s ease, padding-left .2s ease; } summary:hover { color: var(--accent); padding-left: 6px; }
details[open] p { animation: desce .3s ease; }
.campos input { transition: border-color .2s ease, box-shadow .2s ease, transform .2s ease; }
.campos input:focus { border-color: var(--accent); box-shadow: 0 0 0 4px color-mix(in srgb, var(--accent) 22%, transparent); outline: 0; }

/* Entrada no carregamento (hero) */
.hero h1, .hero p, .cta { animation: sobe .7s cubic-bezier(.2,.8,.2,1) both; }
.hero p { animation-delay: .12s; } .cta { animation-delay: .24s; }
.nav { animation: desce .5s ease both; }
.hero mark { background-image: linear-gradient(var(--note), var(--note)); background-size: 0% 100%; background-repeat: no-repeat; animation: marca .9s .5s ease forwards; background-color: transparent; }
.cartao { animation: entra .6s cubic-bezier(.2,.8,.2,1) both, flutua 5s ease-in-out infinite; }
.cartao:nth-child(1) { animation-delay: .2s, .8s; } .cartao:nth-child(2) { animation-delay: .35s, 1.4s; }
.cartao:nth-child(3) { animation-delay: .5s, 2s; } .cartao:nth-child(4) { animation-delay: .65s, 2.6s; }
.cartao:hover { animation-play-state: running, paused; }

/* Entrada ao rolar */
.anima [data-rev] { opacity: 0; transform: translateY(28px); transition: opacity .7s ease, transform .7s cubic-bezier(.2,.8,.2,1), box-shadow .25s ease, border-color .2s ease; transition-delay: calc(var(--i, 0) * 90ms); }
.anima [data-rev].visto { opacity: 1; transform: none; }
.anima .modulo.visto:hover, .anima .plataforma.visto:hover { transition-delay: 0s; }
.anima .modulo.visto:hover { transform: translateY(-6px); }
.anima .plataforma.visto:hover { transform: translateY(-8px) scale(1.02); }

.grande-preco { animation: pop .35s ease; display: inline-block; }
.selo { animation: pop .4s ease; }
.cadastro { animation: sobe .5s cubic-bezier(.2,.8,.2,1) both; }
.resumo { transition: box-shadow .3s ease; } .resumo:hover { box-shadow: 0 24px 44px -18px rgba(19,32,59,.55); }

@keyframes sobe { from { opacity: 0; transform: translateY(24px); } to { opacity: 1; transform: none; } }
@keyframes desce { from { opacity: 0; transform: translateY(-10px); } to { opacity: 1; transform: none; } }
@keyframes entra { from { opacity: 0; transform: translateX(40px); } to { opacity: 1; transform: none; } }
@keyframes flutua { 0%, 100% { translate: 0 0; } 50% { translate: 0 -6px; } }
@keyframes pop { 0% { transform: scale(.88); opacity: .4; } 60% { transform: scale(1.06); } 100% { transform: scale(1); opacity: 1; } }
@keyframes marca { to { background-size: 100% 100%; } }
@media (prefers-reduced-motion: reduce) {
  .lp *, .lp *::before, .lp *::after { animation: none !important; transition-duration: .01ms !important; }
  .hero mark { background-size: 100% 100%; }
}
</style>
