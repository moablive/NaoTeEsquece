<script setup lang="ts">
// "Meu plano": módulos da conta, próxima cobrança, troca de módulos (checkout novo) e cancelamento.
import { computed, onMounted, ref } from 'vue';
import { api, ApiError } from '../api-client';
import { useConfirmDialog } from '@/composables/useConfirmDialog';
import { brl, cotar, MODULOS, type Ciclo, type ModuloId } from '../lib/planos';

interface Plano {
  modulos: ModuloId[];
  ate: string | null;
  origem: string;
  assinatura: { status: string; ciclo: string; valor: number; proxima_cobranca: string | null } | null;
}

const { confirm } = useConfirmDialog();
const plano = ref<Plano | null>(null);
const editando = ref(false);
const marcados = ref<ModuloId[]>([]);
const ciclo = ref<Ciclo>('mensal');
const ocupado = ref(false);
const erro = ref('');

const cotacao = computed(() => cotar(marcados.value, ciclo.value));
const nomes = computed(() => MODULOS.filter((m) => plano.value?.modulos.includes(m.id)).map((m) => m.nome));
const data = (iso: string | null) => (iso ? new Date(iso).toLocaleDateString('pt-BR') : '');
const ativaNoHub = computed(() => plano.value?.assinatura?.status === 'ativa');
const cancelada = computed(() => plano.value?.assinatura?.status === 'cancelada');

async function carregar() {
  try {
    plano.value = await api.get<Plano>('/user/plano');
    marcados.value = [...plano.value.modulos];
  } catch {
    plano.value = null;
  }
}

function alternar(id: ModuloId) {
  marcados.value = marcados.value.includes(id) ? marcados.value.filter((m) => m !== id) : [...marcados.value, id];
}

function mensagem(e: unknown): string {
  const corpo = e instanceof ApiError ? (e.body as { message?: string } | null) : null;
  return corpo?.message || 'Não foi possível concluir. Tente de novo.';
}

async function trocar() {
  if (!marcados.value.length) return;
  ocupado.value = true;
  erro.value = '';
  try {
    const r = await api.post<{ url: string }>('/user/plano/trocar', { modulos: marcados.value, ciclo: ciclo.value });
    window.location.href = r.url;
  } catch (e) {
    erro.value = mensagem(e);
    ocupado.value = false;
  }
}

async function cancelar() {
  const ok = await confirm({
    title: 'Cancelar assinatura?',
    message: 'Você deixa de ser cobrado e mantém os módulos até o fim do período já pago.',
    confirmText: 'Cancelar assinatura',
  });
  if (!ok) return;
  ocupado.value = true;
  erro.value = '';
  try {
    await api.post('/user/plano/cancelar', {});
    await carregar();
  } catch (e) {
    erro.value = mensagem(e);
  } finally {
    ocupado.value = false;
  }
}

onMounted(carregar);
</script>

<template>
  <section v-if="plano" class="mb-8">
    <h2 class="text-lg font-bold text-[var(--text)] mb-4">Meu plano</h2>
    <div class="bg-[var(--bg)] rounded-xl p-4 space-y-3">
      <p class="text-[14px] text-[var(--text)]">
        <template v-if="nomes.length">{{ nomes.join(' + ') }}</template>
        <template v-else>Sem plano ativo</template>
      </p>
      <p v-if="plano.assinatura" class="text-[12px] text-[var(--muted)]">
        {{ brl(plano.assinatura.valor) }}{{ plano.assinatura.ciclo === 'anual' ? '/ano' : '/mês' }}
        <template v-if="ativaNoHub && plano.assinatura.proxima_cobranca"> · próxima cobrança em {{ data(plano.assinatura.proxima_cobranca) }}</template>
        <template v-else-if="cancelada && plano.ate"> · cancelada, vale até {{ data(plano.ate) }}</template>
      </p>
      <p v-else-if="plano.origem === 'legado'" class="text-[12px] text-[var(--muted)]">Conta antiga, com todos os módulos liberados.</p>

      <div v-if="editando" class="space-y-2">
        <label v-for="m in MODULOS" :key="m.id" class="flex items-center justify-between text-[13px] text-[var(--text)]">
          <span class="flex items-center gap-2"><input type="checkbox" :checked="marcados.includes(m.id)" @change="alternar(m.id)" /> {{ m.nome }}</span>
          <span class="text-[var(--muted)]">{{ brl(m.mensal) }}/mês</span>
        </label>
        <div class="flex gap-2 text-[12px]">
          <button type="button" class="px-3 py-1 rounded-full" :class="ciclo === 'mensal' ? 'bg-[var(--accent)] text-white' : 'bg-white/5 text-[var(--muted)]'" @click="ciclo = 'mensal'">Mensal</button>
          <button type="button" class="px-3 py-1 rounded-full" :class="ciclo === 'anual' ? 'bg-[var(--accent)] text-white' : 'bg-white/5 text-[var(--muted)]'" @click="ciclo = 'anual'">Anual (2 meses grátis)</button>
        </div>
        <p class="text-[13px] text-[var(--text)]">Total: <b>{{ brl(cotacao.total) }}{{ ciclo === 'anual' ? '/ano' : '/mês' }}</b><span v-if="cotacao.completo" class="text-[var(--muted)]"> (Plano Completo)</span></p>
        <p class="text-[12px] text-[var(--muted)]">Você paga no Mercado Pago. Quando o novo plano for autorizado, o anterior é cancelado sozinho.</p>
        <div class="flex gap-2">
          <button type="button" class="px-4 py-2 rounded-full bg-[var(--accent)] text-white text-[13px] font-medium disabled:opacity-50" :disabled="ocupado || !marcados.length" @click="trocar">Ir para o pagamento</button>
          <button type="button" class="px-4 py-2 rounded-full bg-white/5 text-[var(--muted)] text-[13px]" @click="editando = false">Voltar</button>
        </div>
      </div>
      <div v-else class="flex flex-wrap gap-2">
        <button type="button" class="px-4 py-2 rounded-full bg-[var(--accent)] text-white text-[13px] font-medium" @click="editando = true">{{ nomes.length ? 'Alterar módulos' : 'Escolher plano' }}</button>
        <button v-if="ativaNoHub" type="button" class="px-4 py-2 rounded-full bg-white/5 text-[#ff453a] text-[13px]" :disabled="ocupado" @click="cancelar">Cancelar assinatura</button>
      </div>
      <p v-if="erro" class="text-[12px] text-[#ff453a]" role="alert">{{ erro }}</p>
    </div>
  </section>
</template>
