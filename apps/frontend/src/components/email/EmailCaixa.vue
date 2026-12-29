<template>
  <div class="flex-1 min-h-0 flex max-md:flex-col" :style="{ '--w-pastas': largPastas + 'px', '--w-lista': largLista + 'px' }">
    <!-- Celular: botão com a pasta atual; abre a mesma árvore recolhível do computador -->
    <button
      v-if="mail.accounts.length"
      class="md:hidden shrink-0 mb-2 flex items-center gap-2 px-3 py-2 rounded-xl bg-[var(--bg-card)] border border-[var(--border-soft)] text-[13px] text-[var(--text)] text-left"
      :class="mail.activeMessage ? 'max-md:hidden' : ''"
      :aria-expanded="pastasMobile"
      aria-label="Pastas"
      @click="pastasMobile = !pastasMobile"
    >
      <InboxIcon class="w-4 h-4 shrink-0 text-[var(--muted)]" />
      <span class="flex-1 min-w-0 truncate font-medium">{{ pastaAtualRotulo }}</span>
      <ChevronRightIcon class="w-4 h-4 shrink-0 text-[var(--muted)] transition-transform" :class="pastasMobile ? 'rotate-90' : ''" />
    </button>

    <!-- Pastas de cada caixa (no celular fica recolhida até abrir o botão acima) -->
    <aside
      class="md:flex flex-col md:w-[var(--w-pastas)] shrink-0 min-h-0 overflow-y-auto custom-scrollbar rounded-xl bg-[var(--bg-card)] border border-[var(--border-soft)] p-2 max-md:w-full max-md:max-h-[50vh] max-md:mb-2"
      :class="pastasMobile && !mail.activeMessage ? 'max-md:flex' : 'max-md:hidden'"
      aria-label="Pastas"
    >
      <div class="flex items-center gap-1">
        <button
          class="flex-1 text-left px-2.5 py-1.5 rounded-lg text-[13px] font-medium transition-colors"
          :class="!mail.filters.accountId ? 'bg-[var(--bg-hover)] text-[var(--text)]' : 'text-[var(--muted)] hover:text-[var(--text)] hover:bg-[var(--bg-hover)]'"
          @click="pick(null, null)"
        >
          Todas as caixas
        </button>
      </div>
      <div class="flex items-center gap-1.5 mt-1.5">
        <button
          class="flex-1 min-w-0 flex items-center justify-center gap-1.5 px-2 py-1.5 rounded-lg text-[12px] font-medium bg-[#ffd60a]/15 text-[#ffd60a] hover:bg-[#ffd60a]/25 transition-colors disabled:opacity-50"
          :disabled="sincronizando || !mail.accounts.length"
          title="Pede a sincronização de todas as caixas ativas"
          @click="sincronizarTodas"
        >
          <ArrowPathIcon class="w-4 h-4 shrink-0" :class="sincronizando ? 'animate-spin' : ''" />
          <span class="truncate">{{ sincronizando ? 'Sincronizando…' : 'Sincronizar' }}</span>
        </button>
        <button
          class="flex-1 min-w-0 flex items-center justify-center gap-1.5 px-2 py-1.5 rounded-lg text-[12px] font-medium bg-[#0a84ff]/15 text-[#0a84ff] hover:bg-[#0a84ff]/25 transition-colors"
          :title="todasFechadas ? 'Expandir todas as caixas' : 'Recolher todas as caixas'"
          @click="alternarTudo"
        >
          <ChevronDoubleDownIcon v-if="todasFechadas" class="w-4 h-4 shrink-0" />
          <ChevronDoubleUpIcon v-else class="w-4 h-4 shrink-0" />
          <span class="truncate">{{ todasFechadas ? 'Expandir' : 'Recolher' }}</span>
        </button>
      </div>
      <div v-for="a in mail.accounts" :key="a.id" class="mt-3">
        <div class="flex items-center">
          <button
            class="p-1 rounded text-[var(--muted)] hover:text-[var(--text)]"
            :title="contasFechadas.has(a.id) ? 'Expandir' : 'Recolher'"
            @click="alternarConta(a.id)"
          >
            <ChevronRightIcon class="w-3.5 h-3.5 transition-transform" :class="contasFechadas.has(a.id) ? '' : 'rotate-90'" />
          </button>
          <ProvedorLogo :conta="a" :tamanho="18" class="mr-1" />
          <input
            v-if="renomeandoId === a.id"
            ref="campoNome"
            v-model="nomeTemp"
            type="text"
            maxlength="60"
            class="flex-1 min-w-0 bg-[var(--bg)] border border-[var(--accent)] rounded px-1.5 py-0.5 text-[12px] text-[var(--text)] outline-none"
            @keydown.enter.prevent="salvarNome(a.id)"
            @keydown.esc.prevent="renomeandoId = null"
            @blur="salvarNome(a.id)"
          />
          <template v-else>
            <button
              class="flex-1 min-w-0 text-left px-1.5 py-1 text-[11px] font-bold uppercase tracking-wider truncate transition-colors"
              :class="mail.filters.accountId === a.id && !mail.filters.folder ? 'text-[var(--accent)]' : 'text-[var(--muted)] hover:text-[var(--text)]'"
              :title="`${a.email} — duplo clique para renomear`"
              @click="pick(a.id, null)"
              @dblclick.prevent="comecarRenomear(a.id, a.label)"
            >
              {{ a.label }}
            </button>
            <button class="p-1 rounded text-[var(--muted)] hover:text-[var(--text)]" title="Renomear caixa" @click="comecarRenomear(a.id, a.label)">
              <PencilSquareIcon class="w-3.5 h-3.5" />
            </button>
            <button class="p-1 rounded text-[var(--muted)] hover:text-[#ff3b30]" title="Remover caixa" @click="removerCaixa(a)">
              <TrashIcon class="w-3.5 h-3.5" />
            </button>
          </template>
          <span v-if="contasFechadas.has(a.id) && naoLidasDaConta(a.id)" class="min-w-[18px] h-[18px] px-1 rounded-full bg-[var(--accent)] text-white text-[10px] font-bold flex items-center justify-center">{{ naoLidasDaConta(a.id) }}</span>
        </div>
        <template v-if="!contasFechadas.has(a.id)">
          <div
            v-for="l in linhas[a.id]"
            :key="l.f.folder"
            class="flex items-center rounded-lg transition-colors"
            :class="[
              mail.filters.accountId === a.id && mail.filters.folder === l.f.folder ? 'bg-[var(--bg-hover)] text-[var(--text)] font-medium' : 'text-[var(--muted)] hover:text-[var(--text)] hover:bg-[var(--bg-hover)]',
              alvoSolto === a.id + '|' + l.f.folder ? 'ring-2 ring-[var(--accent)] bg-[var(--accent)]/15' : '',
            ]"
            @dragover="sobrePasta($event, a.id, l.f)"
            @dragleave="alvoSolto = alvoSolto === a.id + '|' + l.f.folder ? null : alvoSolto"
            @drop.prevent="soltarNaPasta(a.id, l.f)"
          >
            <span class="shrink-0" :style="{ width: l.depth * 14 + 4 + 'px' }"></span>
            <button v-if="l.temFilhas" class="p-1 rounded shrink-0" :title="l.aberta ? 'Recolher' : 'Expandir'" @click="alternarPasta(a.id, l.chave)">
              <ChevronRightIcon class="w-3.5 h-3.5 transition-transform" :class="l.aberta ? 'rotate-90' : ''" />
            </button>
            <span v-else class="w-[22px] shrink-0"></span>
            <button class="flex-1 min-w-0 flex items-center gap-2 text-left py-1.5 pr-2.5 text-[13px]" :title="l.f.label || l.f.folder" @click="pick(a.id, l.f.folder)">
              <span class="truncate flex-1">{{ folderLabel(l.f) }}</span>
              <span v-if="l.naoLidas" class="min-w-[18px] h-[18px] px-1 rounded-full bg-[var(--accent)] text-white text-[10px] font-bold flex items-center justify-center">{{ l.naoLidas }}</span>
              <span v-else-if="l.f.total" class="text-[10px] text-[var(--muted)]">{{ l.f.total }}</span>
            </button>
          </div>
          <p v-if="!linhas[a.id]?.length" class="px-2.5 py-1 text-[11px] text-[var(--muted)]">Aguardando a 1ª sincronização…</p>
        </template>
      </div>
    </aside>

    <!-- Divisória arrastável (estilo Outlook): puxe com o mouse; duplo clique volta ao tamanho padrão -->
    <div
      class="hidden md:flex w-4 shrink-0 justify-center cursor-col-resize group touch-none select-none"
      role="separator"
      aria-orientation="vertical"
      aria-label="Largura das pastas"
      tabindex="0"
      @pointerdown="comecarArrasto('pastas', $event)"
      @dblclick="restaurarLargura('pastas')"
      @keydown.left.prevent="ajustarLargura('pastas', -16)"
      @keydown.right.prevent="ajustarLargura('pastas', 16)"
    >
      <span class="w-0.5 h-full rounded-full bg-transparent group-hover:bg-[var(--accent)] group-focus-visible:bg-[var(--accent)] group-active:bg-[var(--accent)] transition-colors"></span>
    </div>

    <!-- Lista (some no celular quando uma mensagem está aberta) -->
    <section
      class="flex flex-col min-h-0 w-full max-md:flex-1 md:w-[var(--w-lista)] md:shrink-0"
      :class="mail.activeMessage ? 'max-md:hidden' : ''"
    >
      <div class="flex flex-wrap items-center gap-2 mb-3">
        <Teleport to="#busca-slot" defer>
          <BuscaPilula v-model="mail.filters.q" :icone="EnvelopeIcon" placeholder="Buscar e-mails" @update:model-value="onSearch" />
        </Teleport>
      </div>

      <div class="flex flex-wrap items-center gap-1.5 mb-3">
        <button
          v-for="c in chips"
          :key="c.label"
          class="px-2.5 py-1 rounded-full text-[12px] font-medium transition-colors"
          :class="chipAtivo(c) ? 'bg-[var(--accent)] text-white' : 'bg-[var(--bg-hover)] text-[var(--muted)] hover:text-[var(--text)]'"
          @click="setCategory(c.value, c.label)"
        >
          {{ c.label }}
        </button>
        <button
          class="px-2.5 py-1 rounded-full text-[12px] font-medium transition-colors"
          :class="mail.filters.unreadOnly ? 'bg-[var(--accent)] text-white' : 'bg-[var(--bg-hover)] text-[var(--muted)] hover:text-[var(--text)]'"
          @click="toggleUnread"
        >
          Não lidos
        </button>
      </div>

      <div class="flex-1 min-h-0 overflow-y-auto custom-scrollbar rounded-xl bg-[var(--bg-card)] border border-[var(--border-soft)]">
        <p v-if="mail.loadingMessages && !mail.messages.length" class="text-[13px] text-[var(--muted)] p-4">Carregando…</p>
        <div v-else-if="!mail.messages.length" class="text-center text-[var(--muted)] text-[14px] py-14 px-4">
          <InboxIcon class="w-10 h-10 mx-auto mb-3 opacity-50" />
          <template v-if="!mail.accounts.length">
            Nenhuma caixa conectada ainda.
            <p class="mt-2">
              <button class="text-[var(--accent)] hover:underline" @click="emit('open-config')">Conectar uma caixa de e-mail</button>
            </p>
          </template>
          <template v-else-if="hasFilters">Nenhum e-mail com esses filtros.</template>
          <template v-else>Nada por aqui ainda. A primeira sincronização pode levar alguns minutos.</template>
        </div>

        <div
          v-if="selecionadas.size"
          class="sticky top-0 z-10 flex flex-wrap items-center gap-2 px-3 py-2 bg-[var(--bg-card)] border-b border-[var(--border-soft)] text-[12px]"
        >
          <span class="font-medium text-[var(--text)]">{{ selecionadas.size }} selecionado{{ selecionadas.size > 1 ? 's' : '' }}</span>
          <button class="text-[var(--accent)] hover:underline" @click="selecionarTodas">Selecionar todos</button>
          <button class="text-[var(--muted)] hover:text-[var(--text)]" @click="limparSelecao">Limpar</button>
          <button
            class="ml-auto px-3 py-1 rounded-full font-medium flex items-center gap-1.5 bg-[#ff3b30]/15 text-[#ff3b30] hover:bg-[#ff3b30]/25 disabled:opacity-50"
            :disabled="apagando"
            @click="apagarSelecionadas"
          >
            <TrashIcon class="w-4 h-4" /> Apagar
          </button>
        </div>

        <ul v-if="mail.messages.length">
          <li v-for="m in mail.messages" :key="m.id" class="flex items-stretch border-b border-[var(--border-soft)]">
            <label
              class="w-9 shrink-0 flex items-start justify-center pt-4 cursor-pointer"
              title="Selecionar (Shift marca um intervalo)"
              @click.stop
            >
              <input
                type="checkbox"
                class="w-4 h-4 accent-[var(--accent)] cursor-pointer"
                :checked="selecionadas.has(m.id)"
                :aria-label="`Selecionar e-mail de ${senderName(m)}`"
                @click="alternarSelecao(m.id, $event as MouseEvent)"
              />
            </label>
            <button
              class="flex-1 min-w-0 text-left pr-4 py-3 border-[var(--border-soft)] hover:bg-[var(--bg-hover)] transition-colors"
              :class="[mail.activeMessage?.id === m.id ? 'bg-[var(--bg-hover)]' : '', arrastando?.id === m.id ? 'opacity-40' : '']"
              draggable="true"
              title="Arraste para uma pasta da conta para mover"
              @dragstart="comecarArrastoMsg($event, m)"
              @dragend="arrastando = null; alvoSolto = null"
              @click="open(m.id)"
            >
              <div class="flex items-center gap-2">
                <span v-if="!m.isRead" class="w-2 h-2 rounded-full bg-[var(--accent)] shrink-0" title="Não lido"></span>
                <span class="text-[14px] truncate" :class="m.isRead ? 'text-[var(--muted)]' : 'text-[var(--text)] font-semibold'">
                  {{ senderName(m) }}
                </span>
                <span class="ml-auto text-[11px] text-[var(--muted)] shrink-0">{{ shortDate(m.receivedAt) }}</span>
              </div>
              <p class="text-[13px] truncate" :class="m.isRead ? 'text-[var(--muted)]' : 'text-[var(--text)]'">
                {{ m.subject || '(sem assunto)' }}
              </p>
              <p class="text-[12px] text-[var(--muted)] truncate">{{ m.snippet }}</p>
              <div class="flex items-center gap-1.5 mt-1.5">
                <span class="px-1.5 py-0.5 rounded text-[10px] font-medium" :class="CATEGORY_CLASS[m.category]">
                  {{ CATEGORY_LABEL[m.category] }}
                </span>
                <span v-if="m.suggestionId" class="px-1.5 py-0.5 rounded text-[10px] font-medium bg-[#30d158]/20 text-[#30d158]">
                  Proposta de tarefa
                </span>
                <span v-if="mail.accounts.length > 1" class="text-[10px] text-[var(--muted)] truncate">{{ m.accountLabel }}</span>
              </div>
            </button>
          </li>
          <li v-if="mail.hasMore" class="p-3 text-center">
            <button
              class="text-[13px] text-[var(--accent)] hover:underline disabled:opacity-50"
              :disabled="mail.loadingMore"
              @click="mail.fetchMore()"
            >
              {{ mail.loadingMore ? 'Carregando…' : 'Carregar mais' }}
            </button>
          </li>
        </ul>
      </div>
    </section>

    <!-- Divisória arrastável (estilo Outlook): puxe com o mouse; duplo clique volta ao tamanho padrão -->
    <div
      class="hidden md:flex w-4 shrink-0 justify-center cursor-col-resize group touch-none select-none"
      role="separator"
      aria-orientation="vertical"
      aria-label="Largura da lista de e-mails"
      tabindex="0"
      @pointerdown="comecarArrasto('lista', $event)"
      @dblclick="restaurarLargura('lista')"
      @keydown.left.prevent="ajustarLargura('lista', -16)"
      @keydown.right.prevent="ajustarLargura('lista', 16)"
    >
      <span class="w-0.5 h-full rounded-full bg-transparent group-hover:bg-[var(--accent)] group-focus-visible:bg-[var(--accent)] group-active:bg-[var(--accent)] transition-colors"></span>
    </div>

    <!-- Leitura -->
    <section
      class="flex-1 min-w-0 min-h-0 flex flex-col rounded-xl bg-[var(--bg-card)] border border-[var(--border-soft)]"
      :class="mail.activeMessage ? '' : 'max-md:hidden'"
    >
      <div v-if="openError" class="p-4 text-[13px] text-[#ff3b30]">{{ openError }}</div>
      <div v-else-if="!mail.activeMessage" class="flex-1 flex items-center justify-center text-[var(--muted)] text-[14px]">
        Escolha um e-mail para ler.
      </div>
      <template v-else>
        <header class="px-5 pt-4 pb-3 border-b border-[var(--border-soft)]">
          <button class="md:hidden text-[13px] text-[var(--accent)] mb-2" @click="mail.activeMessage = null">← Voltar</button>
          <h2 class="text-[20px] leading-snug font-semibold tracking-tight text-[var(--text)] break-words">
            {{ mail.activeMessage.subject || '(sem assunto)' }}
          </h2>
          <div class="flex items-start gap-3 mt-3">
            <div
              class="w-10 h-10 rounded-full shrink-0 flex items-center justify-center text-[15px] font-semibold text-white select-none"
              :style="{ background: corAvatar(senderName(mail.activeMessage)) }"
            >
              {{ inicialRemetente(senderName(mail.activeMessage)) }}
            </div>
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-baseline gap-x-2">
                <span class="text-[14px] font-semibold text-[var(--text)] break-words">{{ senderName(mail.activeMessage) }}</span>
                <span v-if="mail.activeMessage.fromName" class="text-[12px] text-[var(--muted)] break-all">&lt;{{ mail.activeMessage.fromEmail }}&gt;</span>
              </div>
              <p v-if="mail.activeMessage.toText" class="text-[12px] text-[var(--muted)] truncate" :title="mail.activeMessage.toText">
                para {{ mail.activeMessage.toText }}
              </p>
            </div>
            <div class="text-right shrink-0">
              <p class="text-[12px] text-[var(--text)]">{{ longDate(mail.activeMessage.receivedAt) }}</p>
              <p class="text-[11px] text-[var(--muted)]">{{ mail.activeMessage.accountLabel }}</p>
            </div>
          </div>
          <div class="flex flex-wrap items-center gap-2 mt-3">
            <label class="relative inline-flex items-center" title="Mudar a categoria deste e-mail">
              <select
                :value="mail.activeMessage.category"
                class="appearance-none cursor-pointer rounded-full pl-3 pr-7 py-1 text-[12px] font-medium outline-none border border-transparent focus:border-[var(--accent)]"
                :class="CATEGORY_CLASS[mail.activeMessage.category]"
                @change="reclassify(($event.target as HTMLSelectElement).value as MailCategory)"
              >
                <option v-for="(label, key) in CATEGORY_LABEL" :key="key" :value="key" class="bg-[var(--bg-card)] text-[var(--text)]">{{ label }}</option>
              </select>
              <ChevronDownIcon class="w-3.5 h-3.5 absolute right-2 pointer-events-none opacity-70" />
            </label>
            <button
              v-if="mail.activeMessage.suggestionId"
              class="px-3 py-1 rounded-full text-[12px] font-medium bg-[#30d158]/15 text-[#30d158] hover:bg-[#30d158]/25"
              @click="emit('open-suggestions')"
            >
              Ver proposta de tarefa
            </button>
            <a
              v-if="linkCancelarInscricao"
              :href="linkCancelarInscricao"
              target="_blank"
              rel="noopener noreferrer nofollow"
              class="px-3 py-1 rounded-full text-[12px] font-medium flex items-center gap-1.5 bg-[#ff9f0a]/15 text-[#ff9f0a] hover:bg-[#ff9f0a]/25"
              title="Abre a página do remetente para você sair da lista (o e-mail pode ser um aviso falso: confira o endereço)"
            >
              <NoSymbolIcon class="w-4 h-4" /> Cancelar inscrição
            </a>
            <button
              class="ml-auto px-3 py-1 rounded-full text-[12px] font-medium flex items-center gap-1.5 bg-[#ff3b30]/15 text-[#ff3b30] hover:bg-[#ff3b30]/25 disabled:opacity-50"
              :disabled="apagando"
              :title="naLixeira ? 'Apagar de vez' : 'Mover para a lixeira'"
              @click="apagar"
            >
              <TrashIcon class="w-4 h-4" /> {{ naLixeira ? 'Apagar de vez' : 'Apagar' }}
            </button>
            <div v-if="mail.activeMessage.bodyHtml" class="flex rounded-full bg-[var(--bg-hover)] p-0.5 text-[12px]">
              <button class="px-3 py-1 rounded-full transition-colors" :class="!soTexto ? 'bg-[var(--accent)] text-white' : 'text-[var(--muted)] hover:text-[var(--text)]'" @click="definirModo(false)">Original</button>
              <button class="px-3 py-1 rounded-full transition-colors" :class="soTexto ? 'bg-[var(--accent)] text-white' : 'text-[var(--muted)] hover:text-[var(--text)]'" @click="definirModo(true)">Texto</button>
            </div>
          </div>
        </header>
        <!-- O HTML roda num quadro sem scripts e sem acesso à página (sandbox), com CSP que bloqueia rede; links abrem em outra aba. -->
        <div v-if="mail.activeMessage.bodyHtml && !soTexto" class="flex-1 min-h-0 rounded-b-xl overflow-hidden" :class="quadroNoTema ? '' : 'bg-white'">
          <iframe
            :key="mail.activeMessage.id"
            :srcdoc="documentoHtml"
            sandbox="allow-popups allow-popups-to-escape-sandbox"
            referrerpolicy="no-referrer"
            title="Mensagem"
            class="w-full h-full border-0"
            :class="quadroNoTema ? 'bg-transparent' : 'bg-white'"
          ></iframe>
        </div>
        <!-- Texto puro: {{ }} escapa tudo e whitespace-pre-wrap preserva as quebras (nunca innerHTML). -->
        <div v-else class="flex-1 min-h-0 overflow-y-auto custom-scrollbar p-4">
          <pre class="whitespace-pre-wrap break-words font-sans text-[14px] text-[var(--text)] leading-relaxed">{{ mail.activeMessage.bodyText || '(mensagem sem texto)' }}</pre>
        </div>
      </template>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { ChevronDownIcon, TrashIcon, PencilSquareIcon, ChevronDoubleDownIcon, ChevronDoubleUpIcon, ChevronRightIcon, InboxIcon, EnvelopeIcon, NoSymbolIcon, ArrowPathIcon } from '@heroicons/vue/24/outline';
import BuscaPilula from '../BuscaPilula.vue';
import ProvedorLogo from '@/components/email/ProvedorLogo.vue';
import { mailErrorText, useMailStore } from '@/stores/mail';
import type { MailCategory, MailFolderDto, MailMessageSummaryDto } from '@/types/mail';
import { useConfirmDialog } from '@/composables/useConfirmDialog';
import { CATEGORY_CLASS, CATEGORY_LABEL, folderLabel, folderPath, longDate, senderName, shortDate } from '@/components/email/mailFormat';

const emit = defineEmits<{ (e: 'open-config'): void; (e: 'open-suggestions'): void }>();

const mail = useMailStore();
const openError = ref('');

const chips: { value: MailCategory | null; label: string }[] = [
  { value: null, label: 'Todos' },
  { value: 'action_needed', label: 'Ação' },
  { value: 'fyi', label: 'Informativo' },
  { value: 'newsletter', label: 'Newsletter' },
  { value: 'noise', label: 'Ruído' },
  { value: 'fyi', label: 'Atualizações' },
];

const hasFilters = computed(
  () => !!(mail.filters.q.trim() || mail.filters.category || mail.filters.accountId || mail.filters.unreadOnly),
);

// Só as pastas que sincronizam (as desligadas ficam de fora); a Caixa de entrada sempre.
// Ordem do Gmail oficial: Caixa de entrada, Com estrela, Enviados, Rascunhos, Importante, Todos os e-mails, Spam, Lixeira; as próprias ao fim.
const ORDEM_PAPEL: Record<MailFolderDto['role'], number> = {
  inbox: 0,
  flagged: 1,
  sent: 2,
  drafts: 3,
  important: 4,
  all: 5,
  archive: 6,
  junk: 7,
  trash: 8,
  other: 9,
};
function foldersOf(accountId: string): MailFolderDto[] {
  return mail.folders
    .filter((f) => f.accountId === accountId && (f.enabled || f.role === 'inbox'))
    .sort((a, b) => ORDEM_PAPEL[a.role] - ORDEM_PAPEL[b.role]);
}
// ── Renomear a caixa (só o nome mostrado no app; o endereço e o servidor não mudam).
const renomeandoId = ref<string | null>(null);
const nomeTemp = ref('');
const campoNome = ref<HTMLInputElement[] | HTMLInputElement | null>(null);
async function comecarRenomear(id: string, atual: string) {
  renomeandoId.value = id;
  nomeTemp.value = atual;
  await nextTick();
  const el = Array.isArray(campoNome.value) ? campoNome.value[0] : campoNome.value;
  el?.focus();
  el?.select();
}
async function removerCaixa(a: { id: string; label: string; email: string }) {
  const ok = await dialog.confirm({
    title: 'Remover caixa',
    message: `Remover "${a.label}" (${a.email})? Os e-mails copiados e as propostas dela saem do app. A caixa de verdade não é tocada.`,
    confirmText: 'Remover',
    tone: 'aviso',
  });
  if (!ok) return;
  try {
    if (mail.filters.accountId === a.id) await pick(null, null);
    await mail.removeAccount(a.id);
    await mail.fetchMessages();
  } catch (e) {
    openError.value = mailErrorText(e, 'Não consegui remover a caixa.');
  }
}
async function salvarNome(id: string) {
  if (renomeandoId.value !== id) return;
  renomeandoId.value = null;
  const nome = nomeTemp.value.trim();
  const atual = mail.accounts.find((a) => a.id === id)?.label;
  if (!nome || nome === atual) return;
  try {
    await mail.updateAccount(id, { label: nome });
    // As linhas da lista guardam o nome da caixa: relê para refletir o nome novo.
    await mail.fetchMessages();
  } catch (e) {
    openError.value = mailErrorText(e, 'Não consegui renomear a caixa.');
  }
}

// ── Árvore recolhível (estilo Outlook): contas e pastas com subpastas abrem e fecham; o estado fica no navegador.
function lerSet(chave: string): Set<string> {
  try {
    return new Set(JSON.parse(localStorage.getItem(chave) || '[]') as string[]);
  } catch {
    return new Set();
  }
}
function gravarSet(chave: string, s: Set<string>) {
  try {
    localStorage.setItem(chave, JSON.stringify([...s]));
  } catch {
    /* sem armazenamento: o estado vale só nesta sessão */
  }
}
const contasFechadas = ref<Set<string>>(lerSet('mail.contasFechadas'));
const pastasAbertas = ref<Set<string>>(lerSet('mail.pastasAbertas'));

function alternarConta(id: string) {
  const s = new Set(contasFechadas.value);
  if (!s.delete(id)) s.add(id);
  contasFechadas.value = s;
  gravarSet('mail.contasFechadas', s);
}
function alternarPasta(accountId: string, chave: string) {
  const k = `${accountId}|${chave}`;
  const s = new Set(pastasAbertas.value);
  if (!s.delete(k)) s.add(k);
  pastasAbertas.value = s;
  gravarSet('mail.pastasAbertas', s);
}

interface Linha {
  f: MailFolderDto;
  chave: string;
  depth: number;
  temFilhas: boolean;
  aberta: boolean;
  naoLidas: number;
}

// Pastas com subpastas começam recolhidas; abrir uma guarda a escolha. Escolher uma subpasta abre o caminho até ela.
const linhas = computed<Record<string, Linha[]>>(() => {
  const out: Record<string, Linha[]> = {};
  for (const a of mail.accounts) {
    const todas = foldersOf(a.id);
    const caminhos = new Map(todas.map((f) => [f, folderPath(f)]));
    const existentes = new Set([...caminhos.values()].filter((c) => c.length).map((c) => c.join('/')));
    out[a.id] = todas
      .filter((f) => {
        const c = caminhos.get(f) ?? [];
        for (let i = 1; i < c.length; i++) {
          const pai = c.slice(0, i).join('/');
          if (existentes.has(pai) && !pastasAbertas.value.has(`${a.id}|${pai}`)) return false;
        }
        return true;
      })
      .map((f) => {
        const c = caminhos.get(f) ?? [];
        const chave = c.join('/');
        const filhas = c.length ? todas.filter((g) => g !== f && (caminhos.get(g) ?? []).join('/').startsWith(`${chave}/`)) : [];
        const aberta = pastasAbertas.value.has(`${a.id}|${chave}`);
        const naoLidas = f.unread + (aberta ? 0 : filhas.reduce((n, g) => n + g.unread, 0));
        return { f, chave, depth: c.length ? c.length - 1 : 0, temFilhas: filhas.length > 0, aberta, naoLidas };
      });
  }
  return out;
});

function naoLidasDaConta(accountId: string): number {
  return mail.folders.filter((f) => f.accountId === accountId && f.enabled).reduce((n, f) => n + f.unread, 0);
}
const todasFechadas = computed(() => mail.accounts.length > 0 && mail.accounts.every((a) => contasFechadas.value.has(a.id)));
function alternarTudo() {
  const fechar = !todasFechadas.value;
  contasFechadas.value = new Set(fechar ? mail.accounts.map((a) => a.id) : []);
  gravarSet('mail.contasFechadas', contasFechadas.value);
  if (fechar) return;
  // Expandir tudo: contas abertas e todas as pastas com subpastas abertas.
  const abertas = new Set<string>();
  for (const f of mail.folders) {
    const c = folderPath(f);
    for (let i = 1; i < c.length; i++) abertas.add(`${f.accountId}|${c.slice(0, i).join('/')}`);
  }
  pastasAbertas.value = abertas;
  gravarSet('mail.pastasAbertas', abertas);
}

async function pick(accountId: string | null, folder: string | null) {
  if (accountId && folder) {
    const alvo = mail.folders.find((x) => x.accountId === accountId && x.folder === folder);
    const c = alvo ? folderPath(alvo) : [];
    if (c.length > 1) {
      const s = new Set(pastasAbertas.value);
      for (let i = 1; i < c.length; i++) s.add(`${accountId}|${c.slice(0, i).join('/')}`);
      pastasAbertas.value = s;
      gravarSet('mail.pastasAbertas', s);
    }
  }
  pastasMobile.value = false;
  try {
    await mail.selectFolder(accountId, folder);
  } catch (e) {
    openError.value = mailErrorText(e, 'Não consegui carregar os e-mails.');
  }
}
// Celular: a árvore de pastas abre sob o botão e fecha ao escolher uma pasta.
const pastasMobile = ref(false);
const pastaAtualRotulo = computed(() => {
  const a = mail.accounts.find((x) => x.id === mail.filters.accountId);
  if (!a) return 'Todas as caixas';
  const f = mail.filters.folder ? mail.folders.find((x) => x.accountId === a.id && x.folder === mail.filters.folder) : null;
  return f ? `${a.label} · ${folderLabel(f)}` : a.label;
});

// Avatar do remetente: inicial e cor estável a partir do nome.
function inicialRemetente(nome: string): string {
  const c = nome.replace(/^[^\p{L}\p{N}]+/u, '')[0];
  return (c || '?').toUpperCase();
}
function corAvatar(nome: string): string {
  let h = 0;
  for (const ch of nome) h = (h * 31 + ch.codePointAt(0)!) % 360;
  return `hsl(${h} 45% 42%)`;
}

// ── Corpo da mensagem: original (HTML limpo pelo servidor) num quadro isolado, ou texto puro.
function lerFlag(chave: string, padrao = false): boolean {
  try {
    const v = localStorage.getItem(chave);
    return v === null ? padrao : v === '1';
  } catch {
    return padrao;
  }
}
const soTexto = ref(lerFlag('mail.soTexto'));
function gravarFlag(chave: string, v: boolean) {
  try {
    localStorage.setItem(chave, v ? '1' : '0');
  } catch {
    /* tudo bem */
  }
}
function definirModo(texto: boolean) {
  soTexto.value = texto;
  gravarFlag('mail.soTexto', texto);
}
// Mensagem sem cores próprias (resposta simples, texto) usa as cores do tema do app; a que traz o próprio visual
// (newsletter, marketing) continua no papel branco, senão o texto dela some no fundo escuro.
const TEM_COR_PROPRIA = /(^|[;\s"'{])(color|background(-color|-image)?)\s*:|\b(bgcolor|background)\s*=|<font[^>]*\scolor\s*=/i;
const quadroNoTema = computed(() => !TEM_COR_PROPRIA.test(mail.activeMessage?.bodyHtml ?? ''));

// O tema troca classe e estilo da raiz da página: este contador faz o documento do quadro ser refeito.
const temaVersao = ref(0);
let observadorTema: MutationObserver | null = null;
onMounted(() => {
  observadorTema = new MutationObserver(() => { temaVersao.value += 1; });
  observadorTema.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'style'] });
});
onBeforeUnmount(() => observadorTema?.disconnect());

const COR_SEGURA = /^[#a-zA-Z0-9(),.%\s-]+$/;
function corDoTema(nome: string, padrao: string): string {
  const v = getComputedStyle(document.documentElement).getPropertyValue(nome).trim();
  return v && COR_SEGURA.test(v) ? v : padrao;
}

// CSP do quadro: nada de rede (scripts, fontes, quadros, formulários); imagens remotas sempre liberadas (pedido do dono, 04/12/2026).
const documentoHtml = computed(() => {
  void temaVersao.value;
  const csp = "default-src 'none'; style-src 'unsafe-inline'; img-src https: http: data:";
  const base = "margin:0;padding:16px;font:14px/1.5 -apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif;word-wrap:break-word;overflow-wrap:anywhere";
  const estilo = quadroNoTema.value
    ? (() => {
        const claro = document.documentElement.classList.contains('light');
        const texto = corDoTema('--text', claro ? '#1c1c1e' : '#ffffff');
        const destaque = corDoTema('--accent', '#0a7aff');
        // Sem `color-scheme` no quadro: se ele difere do da página, o navegador pinta o fundo opaco e o tema some.
        return `html,body{background:transparent}body{${base};color:${texto}}a{color:${destaque}}blockquote{margin:0 0 0 .8ex;padding-left:1ex;border-left:2px solid ${corDoTema('--muted', '#8e8e93')}}img{max-width:100%;height:auto}table{max-width:100%}`;
      })()
    : `html{background:#fff}body{${base};background:#fff;color:#1c1c1e}img{max-width:100%;height:auto}table{max-width:100%}a{color:#0a64d6}`;
  return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${csp}"><meta name="referrer" content="no-referrer"><base target="_blank"><style>${estilo}</style></head><body>${mail.activeMessage?.bodyHtml ?? ''}</body></html>`;
});

// ── Colunas redimensionáveis (estilo Outlook): largura das pastas e da lista, guardada no navegador.
type Coluna = 'pastas' | 'lista';
const LARGURAS: Record<Coluna, { padrao: number; min: number; max: number; chave: string }> = {
  pastas: { padrao: 210, min: 140, max: 480, chave: 'mail.largPastas' },
  lista: { padrao: 380, min: 260, max: 800, chave: 'mail.largLista' },
};
function lerLargura(c: Coluna): number {
  try {
    const n = Number(localStorage.getItem(LARGURAS[c].chave));
    if (Number.isFinite(n) && n >= LARGURAS[c].min && n <= LARGURAS[c].max) return n;
  } catch {
    /* sem armazenamento: vale o padrão */
  }
  return LARGURAS[c].padrao;
}
const largPastas = ref(lerLargura('pastas'));
const largLista = ref(lerLargura('lista'));
const largura = (c: Coluna) => (c === 'pastas' ? largPastas : largLista);

function definirLargura(c: Coluna, px: number, gravar: boolean) {
  const { min, max, chave } = LARGURAS[c];
  largura(c).value = Math.round(Math.min(max, Math.max(min, px)));
  if (!gravar) return;
  try {
    localStorage.setItem(chave, String(largura(c).value));
  } catch {
    /* tudo bem */
  }
}
function ajustarLargura(c: Coluna, delta: number) {
  definirLargura(c, largura(c).value + delta, true);
}
function restaurarLargura(c: Coluna) {
  definirLargura(c, LARGURAS[c].padrao, true);
}

let arrastoLimpa: (() => void) | null = null;
function comecarArrasto(c: Coluna, e: PointerEvent) {
  if (e.button !== 0) return;
  e.preventDefault();
  arrastoLimpa?.();
  const x0 = e.clientX;
  const w0 = largura(c).value;
  const mover = (ev: PointerEvent) => definirLargura(c, w0 + ev.clientX - x0, false);
  const soltar = () => {
    definirLargura(c, largura(c).value, true);
    arrastoLimpa?.();
  };
  window.addEventListener('pointermove', mover);
  window.addEventListener('pointerup', soltar);
  window.addEventListener('pointercancel', soltar);
  // Durante o arrasto o cursor e a seleção de texto não podem "vazar" para o resto da tela.
  const antes = { cursor: document.body.style.cursor, select: document.body.style.userSelect };
  document.body.style.cursor = 'col-resize';
  document.body.style.userSelect = 'none';
  arrastoLimpa = () => {
    window.removeEventListener('pointermove', mover);
    window.removeEventListener('pointerup', soltar);
    window.removeEventListener('pointercancel', soltar);
    document.body.style.cursor = antes.cursor;
    document.body.style.userSelect = antes.select;
    arrastoLimpa = null;
  };
}

let debounce: number | undefined;
onBeforeUnmount(() => {
  window.clearTimeout(debounce);
  arrastoLimpa?.();
});

const sincronizando = ref(false);
// Pede o sync de todas as caixas ativas e relê a lista quando o worker já deve ter trazido o que faltava.
async function sincronizarTodas() {
  sincronizando.value = true;
  try {
    const ativas = mail.accounts.filter((a) => a.enabled);
    const res = await Promise.allSettled(ativas.map((a) => mail.syncAccount(a.id)));
    const falhas = res.filter((r) => r.status === 'rejected').length;
    if (falhas) openError.value = `Não consegui pedir a sincronização de ${falhas} caixa${falhas > 1 ? 's' : ''}.`;
    await new Promise((r) => window.setTimeout(r, 10000));
    await reload();
  } finally {
    sincronizando.value = false;
  }
}

async function reload() {
  try {
    await mail.fetchMessages();
  } catch (e) {
    openError.value = mailErrorText(e, 'Não consegui carregar os e-mails.');
  }
}
function onSearch() {
  window.clearTimeout(debounce);
  debounce = window.setTimeout(reload, 300);
}
// "Atualizações" filtra o mesmo que "Informativo"; lembra qual dos dois foi clicado para acender só ele.
const rotuloFyi = ref('Informativo');
function chipAtivo(c: { value: MailCategory | null; label: string }): boolean {
  if (mail.filters.category !== c.value) return false;
  return c.value !== 'fyi' || c.label === rotuloFyi.value;
}
function setCategory(c: MailCategory | null, rotulo: string) {
  if (c === 'fyi') rotuloFyi.value = rotulo;
  mail.filters.category = c;
  reload();
}
function toggleUnread() {
  mail.filters.unreadOnly = !mail.filters.unreadOnly;
  reload();
}

async function open(id: string) {
  openError.value = '';
  try {
    await mail.openMessage(id);
  } catch (e) {
    openError.value = mailErrorText(e, 'Não consegui abrir esse e-mail.');
  }
}

async function reclassify(category: MailCategory) {
  const id = mail.activeMessage?.id;
  if (!id) return;
  try {
    await mail.reclassify(id, category);
  } catch (e) {
    openError.value = mailErrorText(e, 'Não consegui mudar a categoria.');
  }
}

// ── Apagar e mover (arrastar e soltar numa pasta da mesma conta).
const apagando = ref(false);
const arrastando = ref<{ id: string; accountId: string; folder: string } | null>(null);
const alvoSolto = ref<string | null>(null);

const naLixeira = computed(() => {
  const m = mail.activeMessage;
  return !!m && mail.folders.some((f) => f.accountId === m.accountId && f.folder === m.folder && f.role === 'trash');
});

const dialog = useConfirmDialog();

// Só http(s) e mailto: o link vem do cabeçalho do e-mail, que é conteúdo de terceiros.
const linkCancelarInscricao = computed(() => {
  const url = mail.activeMessage?.unsubscribeUrl?.trim();
  return url && /^(https?:|mailto:)/i.test(url) ? url : null;
});

const estaNaLixeira = (m: { accountId: string; folder: string }) =>
  mail.folders.some((f) => f.accountId === m.accountId && f.folder === m.folder && f.role === 'trash');

/** Depois de apagar `ids`: a mensagem seguinte da lista (ou a anterior, se era a última) que continua lá. */
function proximaDepoisDeApagar(ids: Set<string>): string | null {
  const lista = mail.messages;
  const ativa = mail.activeMessage?.id;
  const i = ativa ? lista.findIndex((m) => m.id === ativa) : -1;
  if (i === -1) return null;
  const depois = lista.slice(i + 1).find((m) => !ids.has(m.id));
  return (depois ?? [...lista.slice(0, i)].reverse().find((m) => !ids.has(m.id)))?.id ?? null;
}

async function apagar() {
  const m = mail.activeMessage;
  if (!m || apagando.value) return;
  if (
    naLixeira.value &&
    !(await dialog.confirm({
      title: 'Apagar de vez',
      message: 'Apagar este e-mail de vez? Isso não pode ser desfeito.',
      confirmText: 'Apagar',
      tone: 'aviso',
    }))
  ) return;
  await apagarIds([m.id]);
}

// ── Seleção em lote: caixinha em cada linha (Shift marca um intervalo).
const selecionadas = ref<Set<string>>(new Set());
let ultimaMarcada: string | null = null;

function alternarSelecao(id: string, ev: MouseEvent) {
  const s = new Set(selecionadas.value);
  const marcar = !s.has(id);
  if (ev.shiftKey && ultimaMarcada) {
    const ids = mail.messages.map((m) => m.id);
    const [a, b] = [ids.indexOf(ultimaMarcada), ids.indexOf(id)];
    if (a !== -1 && b !== -1) {
      for (const x of ids.slice(Math.min(a, b), Math.max(a, b) + 1)) marcar ? s.add(x) : s.delete(x);
    }
  } else if (marcar) s.add(id);
  else s.delete(id);
  ultimaMarcada = id;
  selecionadas.value = s;
}
function selecionarTodas() {
  selecionadas.value = new Set(mail.messages.map((m) => m.id));
}
function limparSelecao() {
  selecionadas.value = new Set();
  ultimaMarcada = null;
}
// Some da seleção o que saiu da lista (apagado, trocou de pasta ou de filtro).
watch(
  () => mail.messages,
  (lista) => {
    if (!selecionadas.value.size) return;
    const existentes = new Set(lista.map((m) => m.id));
    const restantes = [...selecionadas.value].filter((id) => existentes.has(id));
    if (restantes.length !== selecionadas.value.size) selecionadas.value = new Set(restantes);
  },
);

async function apagarSelecionadas() {
  const ids = [...selecionadas.value];
  if (!ids.length || apagando.value) return;
  const alguma = mail.messages.some((m) => selecionadas.value.has(m.id) && estaNaLixeira(m));
  const confirmado = await dialog.confirm({
    title: alguma ? 'Apagar de vez' : 'Apagar e-mails',
    message: alguma
      ? `Apagar ${ids.length} e-mail${ids.length > 1 ? 's' : ''}? Os que já estão na lixeira somem de vez e isso não pode ser desfeito.`
      : `Mover ${ids.length} e-mail${ids.length > 1 ? 's' : ''} para a lixeira?`,
    confirmText: 'Apagar',
    tone: 'aviso',
  });
  if (!confirmado) return;
  await apagarIds(ids);
}

/** Apaga e, se a mensagem aberta estava entre elas, passa sozinho para a seguinte. */
async function apagarIds(ids: string[]) {
  apagando.value = true;
  openError.value = '';
  const conjunto = new Set(ids);
  const aberta = mail.activeMessage?.id;
  const proxima = aberta && conjunto.has(aberta) ? proximaDepoisDeApagar(conjunto) : null;
  try {
    const { apagadas, falhas } = await mail.deleteMessages(ids);
    if (falhas) {
      openError.value = `Não consegui apagar ${falhas} de ${apagadas + falhas} e-mails.`;
    }
    if (apagadas) limparSelecao();
    if (proxima && mail.messages.some((m) => m.id === proxima)) await open(proxima);
  } finally {
    apagando.value = false;
  }
}

function comecarArrastoMsg(ev: DragEvent, m: MailMessageSummaryDto) {
  arrastando.value = { id: m.id, accountId: m.accountId, folder: m.folder };
  if (ev.dataTransfer) {
    ev.dataTransfer.effectAllowed = 'move';
    ev.dataTransfer.setData('text/plain', m.subject || m.id);
  }
}

// Só aceita soltar na mesma conta, em pasta diferente e que não seja uma visão do servidor (Com estrela / Importante).
function aceitaSolto(accountId: string, f: MailFolderDto): boolean {
  const a = arrastando.value;
  return !!a && a.accountId === accountId && a.folder !== f.folder && f.role !== 'flagged' && f.role !== 'important';
}

function sobrePasta(ev: DragEvent, accountId: string, f: MailFolderDto) {
  if (!aceitaSolto(accountId, f)) return;
  ev.preventDefault();
  if (ev.dataTransfer) ev.dataTransfer.dropEffect = 'move';
  alvoSolto.value = accountId + '|' + f.folder;
}

async function soltarNaPasta(accountId: string, f: MailFolderDto) {
  const a = arrastando.value;
  const ok = aceitaSolto(accountId, f);
  arrastando.value = null;
  alvoSolto.value = null;
  if (!a || !ok) return;
  openError.value = '';
  try {
    await mail.moveMessage(a.id, f.folder);
  } catch (e) {
    openError.value = mailErrorText(e, 'Não consegui mover esse e-mail.');
  }
}
</script>
