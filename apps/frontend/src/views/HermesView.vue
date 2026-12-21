<template>
  <div class="h-[100dvh] flex flex-col bg-[var(--bg-main)] text-[var(--text)]">
    <header class="h-12 shrink-0 flex items-center gap-2 px-3 border-b border-[var(--border)] bg-[var(--bg-side)]">
      <button type="button" class="w-9 h-9 flex items-center justify-center rounded-lg hover:bg-[var(--bg-hover)]" title="Voltar" @click="router.push('/')">
        <ArrowLeftIcon class="w-5 h-5" />
      </button>
      <h1 class="font-semibold text-[15px] flex-1">Hermes</h1>
      <button type="button" class="px-3 h-8 rounded-lg text-[13px] hover:bg-[var(--bg-hover)]" @click="novaConversa">Nova conversa</button>
      <button type="button" class="px-3 h-8 rounded-lg text-[13px] hover:bg-[var(--bg-hover)]" @click="alternarSessoes">Conversas</button>
    </header>

    <div class="flex-1 min-h-0 flex">
      <aside v-if="mostrarSessoes" class="w-64 max-md:absolute max-md:inset-x-0 max-md:top-12 max-md:bottom-0 max-md:w-auto max-md:z-10 shrink-0 border-r border-[var(--border)] bg-[var(--bg-side)] overflow-y-auto p-2 space-y-1">
        <p v-if="carregandoSessoes" class="text-[13px] text-[var(--muted)] p-2">Carregando…</p>
        <p v-else-if="sessoes.length === 0" class="text-[13px] text-[var(--muted)] p-2">Nenhuma conversa guardada.</p>
        <div v-for="s in sessoes" :key="s.id" class="group flex items-center gap-1 rounded-lg hover:bg-[var(--bg-hover)]" :class="{ 'bg-[var(--bg-hover)]': s.id === sessao }">
          <button type="button" class="flex-1 min-w-0 text-left px-2 py-2 text-[13px] truncate" @click="abrirSessao(s.id)">{{ s.titulo }}</button>
          <button type="button" class="w-8 h-8 shrink-0 flex items-center justify-center text-[var(--muted)] hover:text-[#ff3b30]" title="Apagar conversa" @click="apagarSessao(s.id)">
            <TrashIcon class="w-4 h-4" />
          </button>
        </div>
      </aside>

      <main class="flex-1 min-w-0 flex flex-col">
        <div ref="rolagem" class="flex-1 overflow-y-auto px-3 py-4 space-y-3">
          <p v-if="mensagens.length === 0" class="text-center text-[14px] text-[var(--muted)] mt-10">
            Pergunte ou peça algo. O Hermes do app guarda a conversa; use "Conversas" para voltar a uma anterior.
          </p>
          <div v-for="(m, i) in mensagens" :key="i" class="flex" :class="m.papel === 'usuario' ? 'justify-end' : 'justify-start'">
            <div
              class="max-w-[88%] md:max-w-[70%] whitespace-pre-wrap break-words rounded-2xl px-3.5 py-2 text-[14px] leading-relaxed"
              :class="m.papel === 'usuario' ? 'bg-[var(--accent)] text-white' : m.erro ? 'bg-[#ff3b30]/15 text-[#ff6b61]' : 'bg-[var(--bg-card)] border border-[var(--border)]'"
            >{{ m.texto }}</div>
          </div>
          <div v-if="enviando" class="flex justify-start">
            <div class="rounded-2xl px-3.5 py-2 text-[14px] bg-[var(--bg-card)] border border-[var(--border)] text-[var(--muted)] animate-pulse">Pensando…</div>
          </div>
        </div>

        <form class="shrink-0 border-t border-[var(--border)] p-2 pb-[max(0.5rem,env(safe-area-inset-bottom))] flex items-end gap-2" @submit.prevent="enviar">
          <textarea
            v-model="texto"
            rows="1"
            maxlength="8000"
            class="flex-1 resize-none max-h-40 rounded-xl bg-[var(--bg-card)] border border-[var(--border)] px-3 py-2 text-[14px] outline-none focus:border-[var(--accent)]"
            placeholder="Mensagem para o Hermes"
            :disabled="enviando"
            @keydown.enter.exact.prevent="enviar"
          />
          <button type="submit" class="h-10 px-4 rounded-xl bg-[var(--accent)] text-white text-[14px] font-medium disabled:opacity-50" :disabled="enviando || !texto.trim()">Enviar</button>
        </form>
      </main>
    </div>
  </div>
</template>

<script setup lang="ts">
import { nextTick, onMounted, ref } from 'vue';
import { useRouter } from 'vue-router';
import { ArrowLeftIcon, TrashIcon } from '@heroicons/vue/24/outline';
import { api, ApiError } from '@/api-client/client';
import { hermesDisponivel, verificarHermes } from '@/composables/useHermes';

interface Mensagem { papel: 'usuario' | 'hermes'; texto: string; erro?: boolean }
interface Sessao { id: string; titulo: string }

const router = useRouter();
const mensagens = ref<Mensagem[]>([]);
const texto = ref('');
const sessao = ref<string | null>(null);
const enviando = ref(false);
const rolagem = ref<HTMLElement | null>(null);
const mostrarSessoes = ref(false);
const carregandoSessoes = ref(false);
const sessoes = ref<Sessao[]>([]);

async function descer() {
  await nextTick();
  rolagem.value?.scrollTo({ top: rolagem.value.scrollHeight });
}

async function enviar() {
  const t = texto.value.trim();
  if (!t || enviando.value) return;
  mensagens.value.push({ papel: 'usuario', texto: t });
  texto.value = '';
  enviando.value = true;
  void descer();
  try {
    const r = await api.post<{ sessao: string | null; resposta: string }>('/hermes/conversa', { mensagem: t, ...(sessao.value ? { sessao: sessao.value } : {}) });
    sessao.value = r.sessao ?? sessao.value;
    mensagens.value.push({ papel: 'hermes', texto: r.resposta || '(sem resposta)' });
  } catch (e) {
    const msg = e instanceof ApiError ? e.message : 'Não foi possível falar com o Hermes.';
    mensagens.value.push({ papel: 'hermes', texto: msg, erro: true });
  } finally {
    enviando.value = false;
    void descer();
  }
}

function novaConversa() {
  mensagens.value = [];
  sessao.value = null;
  mostrarSessoes.value = false;
}

// A resposta de /sessoes vem do Hermes: aceita lista direta ou embrulhada, e id/título em nomes comuns.
function lerSessoes(corpo: unknown): Sessao[] {
  const bruto = Array.isArray(corpo) ? corpo : ((corpo as { sessions?: unknown; data?: unknown } | null)?.sessions ?? (corpo as { data?: unknown } | null)?.data ?? []);
  if (!Array.isArray(bruto)) return [];
  return bruto
    .map((s: Record<string, unknown>) => {
      const id = String(s.id ?? s.session_id ?? '');
      const titulo = String(s.title ?? s.titulo ?? s.preview ?? id);
      return { id, titulo: titulo || id };
    })
    .filter((s) => s.id);
}

async function carregarSessoes() {
  carregandoSessoes.value = true;
  try {
    sessoes.value = lerSessoes(await api.get('/hermes/sessoes'));
  } catch {
    sessoes.value = [];
  } finally {
    carregandoSessoes.value = false;
  }
}

function alternarSessoes() {
  mostrarSessoes.value = !mostrarSessoes.value;
  if (mostrarSessoes.value) void carregarSessoes();
}

function abrirSessao(id: string) {
  // O histórico mora no Hermes; aqui a conversa continua nessa sessão (a tela começa limpa).
  sessao.value = id;
  mensagens.value = [{ papel: 'hermes', texto: 'Conversa retomada. O Hermes lembra do que foi dito; continue de onde parou.' }];
  mostrarSessoes.value = false;
}

async function apagarSessao(id: string) {
  try {
    await api.delete(`/hermes/sessoes/${encodeURIComponent(id)}`);
    sessoes.value = sessoes.value.filter((s) => s.id !== id);
    if (sessao.value === id) novaConversa();
  } catch {
    /* continua listada; tenta de novo */
  }
}

onMounted(async () => {
  await verificarHermes();
  if (!hermesDisponivel.value) router.replace('/');
});
</script>
