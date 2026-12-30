<template>
  <div class="tiptap-editor-wrapper">
    <!-- Celular: sem mouse nem "/" fácil, a formatação vem desta barra (colada no topo da área que rola).
         mousedown.prevent mantém o foco (e o teclado) no texto ao tocar. -->
    <div v-if="editor" class="md:hidden sticky top-0 z-20 -mx-2 mb-3 px-2 py-1.5 flex gap-1 overflow-x-auto bg-[var(--bg)] border-b border-[var(--border-soft)]" role="toolbar" aria-label="Formatação">
      <button
        v-for="b in barra"
        :key="b.id"
        type="button"
        class="shrink-0 min-w-9 h-9 px-2 rounded-lg text-[14px] font-semibold grid place-items-center transition-colors"
        :class="b.ativo?.() ? 'bg-[var(--accent)] text-white' : 'bg-[var(--bg-hover)] text-[var(--text)]'"
        :aria-label="b.rotulo"
        :title="b.rotulo"
        @mousedown.prevent
        @click="b.acao()"
      >{{ b.texto }}</button>
    </div>
    <editor-content :editor="editor" class="prose max-w-none focus:outline-none" />
  </div>
</template>

<script setup lang="ts">
import { onBeforeUnmount, watch, type Component } from 'vue';
import type { Editor, Range } from '@tiptap/core';
import type { SuggestionKeyDownProps, SuggestionProps } from '@tiptap/suggestion';
import type { Instance as TippyInstance } from 'tippy.js';
import type { MenuRef, NoteLinkItem, SlashCommandItem, SlashContext } from './menuTypes';
import { useEditor, EditorContent, VueRenderer, VueNodeViewRenderer } from '@tiptap/vue-3';
import StarterKit from '@tiptap/starter-kit';
import Placeholder from '@tiptap/extension-placeholder';
import CodeBlockLowlight from '@tiptap/extension-code-block-lowlight';
import Image from '@tiptap/extension-image';
import Table from '@tiptap/extension-table';
import TableRow from '@tiptap/extension-table-row';
import TableHeader from '@tiptap/extension-table-header';
import TableCell from '@tiptap/extension-table-cell';
import TaskList from '@tiptap/extension-task-list';
import TaskItem from '@tiptap/extension-task-item';
import SlashCommands from './slashExtension';
import { SubPageLink } from './subPageNode';
import { ToggleContent, ToggleList, ToggleSummary } from './toggleNode';
import { Callout } from './calloutNode';
import { TrailingNode } from './trailingNode';
import { BlockHandle } from './blockHandle';
import { DEFAULT_CODE_LANGUAGE, lowlight } from './codeLanguages';
import CodeBlockView from './CodeBlockView.vue';
import tippy from 'tippy.js';
import CommandList from './CommandList.vue';
import NoteLinkExtension from './NoteLinkExtension';
import NoteLinkList from './NoteLinkList.vue';
import { useNotesStore } from '@/stores/notes';

const props = defineProps({
  modelValue: {
    type: String,
    default: '',
  },
  placeholder: {
    type: String,
    default: 'Start writing your thoughts here...',
  }
});

const emit = defineEmits(['update:modelValue', 'blur', 'create-note']);

/**
 * Fábrica dos menus flutuantes do editor (o "/" e o "[[nota]]").
 *
 * Os dois eram cópias literais uma da outra e carregavam o MESMO defeito: o
 * `tippy` só era criado quando `props.clientRect` existia, mas `onUpdate`,
 * `onKeyDown` e `onExit` usavam `popup[0]` sem conferir. No celular o
 * `clientRect` vem nulo (o teclado virtual recompõe a viewport no instante em
 * que a sugestão abre), então `popup` ficava `undefined` e o primeiro
 * `popup[0]` lançava TypeError de dentro de um plugin do ProseMirror — que é o
 * que travava o aplicativo ao digitar "/".
 *
 * Unificado num lugar só porque corrigir uma cópia e esquecer a outra foi
 * exatamente o risco aqui.
 */
function criarMenuFlutuante<TItem>(Componente: Component) {
  let instancia: TippyInstance | null = null;
  let renderer: VueRenderer | null = null;

  const destruir = () => {
    instancia?.destroy();
    instancia = null;
    renderer?.destroy();
    renderer = null;
  };

  return () => ({
    onStart: (props: SuggestionProps<TItem, TItem>) => {
      // Sobra de uma sugestão anterior que não fechou direito.
      destruir();

      renderer = new VueRenderer(Componente, {
        props: { items: props.items, command: props.command },
        editor: props.editor,
      });

      const rect = props.clientRect?.();
      if (!rect) return; // sem âncora não há o que posicionar; nada de popup órfão

      // Sem `[0]`: com um Element (e não um seletor como o antigo `'body'`) o
      // tippy devolve UMA instância, não um array.
      instancia = tippy(document.body, {
        getReferenceClientRect: () => props.clientRect?.() ?? rect,
        appendTo: () => document.body,
        content: renderer.element ?? undefined,
        showOnCreate: true,
        interactive: true,
        trigger: 'manual',
        placement: 'bottom-start',
      });
    },

    onUpdate(props: SuggestionProps<TItem, TItem>) {
      renderer?.updateProps({ items: props.items, command: props.command });
      const clientRect = props.clientRect;
      if (!clientRect) return;
      instancia?.setProps({ getReferenceClientRect: () => clientRect() ?? new DOMRect() });
    },

    onKeyDown(props: SuggestionKeyDownProps) {
      if (props.event.key === 'Escape') {
        instancia?.hide();
        return true;
      }
      const menu: MenuRef | null = renderer?.ref ?? null;
      return menu?.onKeyDown(props.event) ?? false;
    },

    onExit() {
      destruir();
    },
  });
}

const renderCommandList = criarMenuFlutuante<SlashCommandItem>(CommandList);
const renderLinkList = criarMenuFlutuante<NoteLinkItem>(NoteLinkList);

const editor = useEditor({
  content: props.modelValue,
  extensions: [
    StarterKit.configure({ codeBlock: false }),
    NoteLinkExtension.configure({
      suggestion: {
        char: '[[',
        items: ({ query }: { query: string }) => {
          const store = useNotesStore();
          return store.notes
            .filter(n => n.title.toLowerCase().includes(query.toLowerCase()))
            .slice(0, 10);
        },
        render: renderLinkList,
        command: ({ editor, range, props }: { editor: Editor; range: Range; props: NoteLinkItem }) => {
          editor
            .chain()
            .focus()
            .deleteRange(range)
            .insertContent([
              {
                // Título vai em `attrs`, não em `content`: noteLink é atômico e
                // o ProseMirror descarta filhos de nó atômico — era por isso que
                // o link de `[[nota]]` saía sem texto.
                type: 'noteLink',
                attrs: { 'data-note-id': props.id, title: props.title || 'Sem título' },
              },
              { type: 'text', text: ' ' },
            ])
            .run();
        },
      },
    }),
    // codeBlock desligado: quem cuida dele é o CodeBlockLowlight abaixo, que
    // adiciona destaque de sintaxe ao mesmo nó (`codeBlock`).
    CodeBlockLowlight.extend({
      addNodeView() {
        return VueNodeViewRenderer(CodeBlockView);
      },
      addKeyboardShortcuts() {
        return {
          ...this.parent?.(),
          // Tab dentro do código indenta em vez de tirar o foco do editor.
          Tab: () => {
            if (!this.editor.isActive(this.name)) return false;
            return this.editor.commands.insertContent('  ');
          },
        };
      },
    }).configure({ lowlight, defaultLanguage: DEFAULT_CODE_LANGUAGE }),
    // Imagens vêm da importação do Notion (data URI reduzida); sem a extensão o <img> some ao abrir.
    Image.configure({ allowBase64: true }),
    // Tabelas vêm dos CSVs e das tabelas do Notion na importação.
    Table,
    TableRow,
    TableHeader,
    TableCell,
    TaskList,
    // nested: sub-tarefa com Tab, como no Notion.
    TaskItem.configure({ nested: true }),
    ToggleList,
    ToggleSummary,
    ToggleContent,
    Callout,
    SubPageLink,
    TrailingNode,
    BlockHandle,
    Placeholder.configure({
      placeholder: props.placeholder,
    }),
    SlashCommands.configure({
      suggestion: {
        items: ({ query }: { query: string }): SlashCommandItem[] => {
          return [
            {
              title: 'Heading 1',
              description: 'Big section heading.',
              icon: '<svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 12h8M4 18V6M12 18V6M17 12h3M17 18v-6M20 18v-6"/></svg>',
              command: ({ editor, range }: SlashContext) => {
                editor.chain().focus().deleteRange(range).setNode('heading', { level: 1 }).run();
              },
            },
            {
              title: 'Heading 2',
              description: 'Medium section heading.',
              icon: '<svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 12h8M4 18V6M12 18V6M17 12h4M17 18v-6M21 18v-6"/></svg>',
              command: ({ editor, range }: SlashContext) => {
                editor.chain().focus().deleteRange(range).setNode('heading', { level: 2 }).run();
              },
            },
            {
              title: 'Heading 3',
              description: 'Small section heading.',
              icon: '<svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 12h8M4 18V6M12 18V6M17 12h5M17 18v-6M22 18v-6"/></svg>',
              command: ({ editor, range }: SlashContext) => {
                editor.chain().focus().deleteRange(range).setNode('heading', { level: 3 }).run();
              },
            },
            {
              title: 'Bullet List',
              description: 'Create a simple bulleted list.',
              icon: '<svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="8" y1="6" x2="21" y2="6"></line><line x1="8" y1="12" x2="21" y2="12"></line><line x1="8" y1="18" x2="21" y2="18"></line><line x1="3" y1="6" x2="3.01" y2="6"></line><line x1="3" y1="12" x2="3.01" y2="12"></line><line x1="3" y1="18" x2="3.01" y2="18"></line></svg>',
              command: ({ editor, range }: SlashContext) => {
                editor.chain().focus().deleteRange(range).toggleBulletList().run();
              },
            },
            {
              title: 'To-do list',
              description: 'Lista de tarefas com caixa de marcar.',
              icon: '<svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 11 12 14 22 4"/><path d="M21 12v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11"/></svg>',
              command: ({ editor, range }: SlashContext) => {
                editor.chain().focus().deleteRange(range).toggleTaskList().run();
              },
            },
            {
              title: 'Numbered list',
              description: 'Lista numerada.',
              icon: '<svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="10" y1="6" x2="21" y2="6"/><line x1="10" y1="12" x2="21" y2="12"/><line x1="10" y1="18" x2="21" y2="18"/><path d="M4 6h1v4"/><path d="M4 10h2"/><path d="M6 18H4c0-1 2-2 2-3s-1-1.5-2-1"/></svg>',
              command: ({ editor, range }: SlashContext) => {
                editor.chain().focus().deleteRange(range).toggleOrderedList().run();
              },
            },
            {
              title: 'Quote',
              description: 'Citação recuada.',
              icon: '<svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 21c3 0 7-1 7-8V5a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h3"/><path d="M14 21c3 0 7-1 7-8V5a2 2 0 0 0-2-2h-4a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2h3"/></svg>',
              command: ({ editor, range }: SlashContext) => {
                editor.chain().focus().deleteRange(range).toggleBlockquote().run();
              },
            },
            {
              title: 'Divider',
              description: 'Linha horizontal para separar seções.',
              icon: '<svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="3" y1="12" x2="21" y2="12"/></svg>',
              command: ({ editor, range }: SlashContext) => {
                editor.chain().focus().deleteRange(range).setHorizontalRule().run();
              },
            },
            {
              title: 'Code',
              description: 'Bloco de código com destaque de sintaxe.',
              icon: '<svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/></svg>',
              command: ({ editor, range }: SlashContext) => {
                editor.chain().focus().deleteRange(range).setCodeBlock().run();
              },
            },
            {
              title: 'Toggle list',
              description: 'Lista recolhível, estilo Notion.',
              icon: '<svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 6 13 10 9 14"/><line x1="17" y1="10" x2="21" y2="10"/><line x1="9" y1="19" x2="21" y2="19"/></svg>',
              command: ({ editor, range }: SlashContext) => {
                editor.chain().focus().deleteRange(range).setToggleList().run();
              },
            },
            {
              title: 'Callout',
              description: 'Caixa de destaque com ícone e cor.',
              icon: '<svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><line x1="8" y1="9" x2="8" y2="9.01"/><line x1="12" y1="9" x2="17" y2="9"/><line x1="8" y1="14" x2="17" y2="14"/></svg>',
              command: ({ editor, range }: SlashContext) => {
                editor.chain().focus().deleteRange(range).setCallout().run();
              },
            },
            {
              title: 'Page',
              description: 'Cria uma página dentro desta.',
              icon: '<svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M13 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z"></path><polyline points="13 2 13 9 20 9"></polyline></svg>',
              command: ({ editor, range }: SlashContext) => {
                editor.chain().focus().deleteRange(range).run();
                // O DashboardView cria a nota filha e chama de volta com o id
                // dela para o link entrar aqui, no conteúdo da nota PAI.
                emit('create-note', (id: string, title: string) => {
                  editor
                    .chain()
                    .focus()
                    .insertContent([
                      { type: 'subPageLink', attrs: { noteId: id, title } },
                      // subPageLink é bloco atômico: sem o parágrafo seguinte o
                      // cursor ficaria preso e não haveria onde continuar escrevendo.
                      { type: 'paragraph' },
                    ])
                    .run();
                });
              },
            },
          ].filter(item => item.title.toLowerCase().includes(query.toLowerCase()));
        },
        render: renderCommandList,
      },
    }),
  ],
  onUpdate: () => {
    emit('update:modelValue', editor.value?.getHTML() || '');
  },
  onBlur: () => {
    emit('blur');
  },
});

// Barra de formatação do celular (o desktop usa "/" e o menu de blocos).
type BotaoBarra = { id: string; texto: string; rotulo: string; acao: () => void; ativo?: () => boolean };
const barra: BotaoBarra[] = [
  { id: 'bold', texto: 'B', rotulo: 'Negrito', acao: () => editor.value?.chain().focus().toggleBold().run(), ativo: () => !!editor.value?.isActive('bold') },
  { id: 'italic', texto: 'I', rotulo: 'Itálico', acao: () => editor.value?.chain().focus().toggleItalic().run(), ativo: () => !!editor.value?.isActive('italic') },
  { id: 'h1', texto: 'H1', rotulo: 'Título 1', acao: () => editor.value?.chain().focus().toggleHeading({ level: 1 }).run(), ativo: () => !!editor.value?.isActive('heading', { level: 1 }) },
  { id: 'h2', texto: 'H2', rotulo: 'Título 2', acao: () => editor.value?.chain().focus().toggleHeading({ level: 2 }).run(), ativo: () => !!editor.value?.isActive('heading', { level: 2 }) },
  { id: 'ul', texto: '•', rotulo: 'Lista', acao: () => editor.value?.chain().focus().toggleBulletList().run(), ativo: () => !!editor.value?.isActive('bulletList') },
  { id: 'ol', texto: '1.', rotulo: 'Lista numerada', acao: () => editor.value?.chain().focus().toggleOrderedList().run(), ativo: () => !!editor.value?.isActive('orderedList') },
  { id: 'task', texto: '☑', rotulo: 'Lista de tarefas', acao: () => editor.value?.chain().focus().toggleTaskList().run(), ativo: () => !!editor.value?.isActive('taskList') },
  { id: 'quote', texto: '❝', rotulo: 'Citação', acao: () => editor.value?.chain().focus().toggleBlockquote().run(), ativo: () => !!editor.value?.isActive('blockquote') },
  { id: 'code', texto: '</>', rotulo: 'Bloco de código', acao: () => editor.value?.chain().focus().toggleCodeBlock().run(), ativo: () => !!editor.value?.isActive('codeBlock') },
  { id: 'slash', texto: '/', rotulo: 'Mais blocos', acao: () => editor.value?.chain().focus().insertContent('/').run() },
  { id: 'undo', texto: '↶', rotulo: 'Desfazer', acao: () => editor.value?.chain().focus().undo().run() },
  { id: 'redo', texto: '↷', rotulo: 'Refazer', acao: () => editor.value?.chain().focus().redo().run() },
];

watch(() => props.modelValue, (value) => {
  const isSame = editor.value?.getHTML() === value;
  if (!isSame && editor.value) {
    editor.value.commands.setContent(value, false);
  }
});

onBeforeUnmount(() => {
  if (editor.value) {
    editor.value.destroy();
  }
});
</script>

<style>
/* Tiptap styles */
.tiptap-editor-wrapper .ProseMirror {
  outline: none;
  /* Era 500px: empurrava a lista de sub-páginas (renderizada depois do editor)
     para fora da viewport, e a página filha parecia não existir. */
  min-height: 180px;
}
/* ══ Lista de tarefas (TaskList/TaskItem) ═══════════════════════════════════
   Sem isto o `ul[data-type="taskList"]` herda o marcador de bala do `prose` do
   Tailwind e cada item sai com uma bolinha ANTES da caixa de marcar. */
.tiptap-editor-wrapper .ProseMirror ul[data-type='taskList'] {
  list-style: none;
  padding-left: 0;
}
.tiptap-editor-wrapper .ProseMirror ul[data-type='taskList'] li {
  display: flex;
  align-items: flex-start;
  gap: 0.5rem;
}
/* O <label> carrega o checkbox; sem `contain` o clique de marcar às vezes cai
   no parágrafo ao lado e só move o cursor. */
.tiptap-editor-wrapper .ProseMirror ul[data-type='taskList'] li > label {
  flex: 0 0 auto;
  margin-top: 0.25rem;
  user-select: none;
}
.tiptap-editor-wrapper .ProseMirror ul[data-type='taskList'] li > div {
  flex: 1 1 auto;
  min-width: 0;
}
.tiptap-editor-wrapper .ProseMirror ul[data-type='taskList'] input[type='checkbox'] {
  cursor: pointer;
  width: 1rem;
  height: 1rem;
  accent-color: var(--accent);
}
/* Tarefa concluída fica apagada, para a lista mostrar o que falta. */
.tiptap-editor-wrapper .ProseMirror ul[data-type='taskList'] li[data-checked='true'] > div {
  opacity: 0.55;
  text-decoration: line-through;
}

/* Bloco de sub-página (nó subPageLink, renderizado por SubPageBlock.vue) */
.tiptap-editor-wrapper .ProseMirror .sub-page-block.ProseMirror-selectednode {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
  border-radius: 8px;
}

/* ══ Chrome dos blocos ══════════════════════════════════════════════════════
   Cores da paleta Dracula (as variáveis vêm de styles/dracula.css). Só os
   blocos usam essa paleta; sidebar, modais e o resto do app seguem o tema do
   app (--bg, --accent…), senão a interface ficaria com dois temas brigando.

   Transições: 180ms com easing suave e nada de movimento — o que aparece no
   hover só faz fade. Versões anteriores usavam 120-150ms lineares com fundo de
   alto contraste, o que dava aquele efeito "seco". ────────────────────────── */
.tiptap-editor-wrapper {
  --block-ui: var(--dracula-comment);
  --block-ui-strong: var(--dracula-fg);
  --block-ui-bg: rgba(53, 55, 70, 0.55);
  --block-ease: cubic-bezier(0.25, 0.8, 0.35, 1);
}

/* ── Alça de bloco (+ e ⠿), montada no body pelo blockHandle ───────────── */
.block-handle {
  position: fixed;
  z-index: 60;
  display: flex;
  align-items: center;
  gap: 1px;
  opacity: 0;
  pointer-events: none;
  transition: opacity 0.18s cubic-bezier(0.25, 0.8, 0.35, 1);
}
.block-handle.is-visible {
  opacity: 1;
  pointer-events: auto;
}
.block-handle.is-dragging {
  opacity: 0.55;
}
.block-handle__btn {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 1.35rem;
  height: 1.5rem;
  border-radius: 5px;
  color: var(--dracula-comment);
  transition:
    background 0.18s cubic-bezier(0.25, 0.8, 0.35, 1),
    color 0.18s cubic-bezier(0.25, 0.8, 0.35, 1);
}
.block-handle__btn svg {
  width: 1rem;
  height: 1rem;
}
.block-handle__btn:hover {
  background: rgba(53, 55, 70, 0.55);
  color: var(--dracula-fg);
}
.block-handle__btn--drag {
  cursor: grab;
}
.block-handle__btn--drag:active {
  cursor: grabbing;
}

/* ══ Toque ══════════════════════════════════════════════════════════════════
   No celular a alca e fixada tocando na linha (ver blockHandle.ts) e fica
   parada ali, entao precisa de alvo de dedo e de fundo proprio: sem hover para
   revelar, e sem calha a esquerda, ela pousa sobre a margem do texto. */
@media (pointer: coarse) {
  .block-handle {
    gap: 4px;
    background: var(--bg-card);
    border: 1px solid var(--border-soft);
    border-radius: 9px;
    padding: 3px;
    box-shadow: 0 6px 18px rgb(0 0 0 / 35%);
  }
  .block-handle__btn {
    width: 2.25rem;
    height: 2.25rem;
    color: var(--text);
  }
  .block-handle__btn svg {
    width: 1.15rem;
    height: 1.15rem;
  }
}

/* Linha que mostra onde o bloco vai cair. É nossa, não o dropcursor do
   ProseMirror: ele depende de eventos de drag que o tiptap não deixa passar
   quando o ponteiro está sobre um node view. */
.block-drop-indicator {
  position: fixed;
  z-index: 61;
  height: 2px;
  border-radius: 2px;
  background: var(--dracula-purple);
  opacity: 0;
  pointer-events: none;
  transition: opacity 0.14s cubic-bezier(0.25, 0.8, 0.35, 1);
}
.block-drop-indicator.is-visible {
  opacity: 0.9;
}

/* ── Toggle (lista recolhível) ─────────────────────────────────────────── */
.tiptap-editor-wrapper .toggle-block {
  position: relative;
  display: grid;
  grid-template-columns: auto 1fr;
  gap: 0.3rem;
  margin: 0.15rem 0;
}
.tiptap-editor-wrapper .toggle-block__gutter {
  display: flex;
  align-items: center;
  gap: 1px;
  height: 1.7rem;
}
.tiptap-editor-wrapper .toggle-block__chevron,
.tiptap-editor-wrapper .toggle-block__icon,
.tiptap-editor-wrapper .toggle-block__delete {
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 5px;
  color: var(--block-ui);
  transition:
    background 0.18s var(--block-ease),
    color 0.18s var(--block-ease),
    opacity 0.18s var(--block-ease);
}
.tiptap-editor-wrapper .toggle-block__chevron {
  width: 1.15rem;
  height: 1.4rem;
}
.tiptap-editor-wrapper .toggle-block__chevron:hover,
.tiptap-editor-wrapper .toggle-block__icon:hover {
  background: var(--block-ui-bg);
  color: var(--block-ui-strong);
}
.tiptap-editor-wrapper .toggle-block__chevron svg {
  transition: transform 0.18s var(--block-ease);
}
.tiptap-editor-wrapper .toggle-block[data-open='true'] .toggle-block__chevron svg {
  transform: rotate(90deg);
}
/* Ícone: só ocupa presença visual quando existe; vazio aparece no hover. */
.tiptap-editor-wrapper .toggle-block__icon {
  width: 1.5rem;
  height: 1.5rem;
  font-size: 0.95rem;
  line-height: 1;
  opacity: 0;
}
.tiptap-editor-wrapper .toggle-block__icon.is-set,
.tiptap-editor-wrapper .toggle-block:hover .toggle-block__icon {
  opacity: 1;
}
.tiptap-editor-wrapper .toggle-block__icon img {
  width: 1.25rem;
  height: 1.25rem;
  border-radius: 4px;
  object-fit: cover;
}
.tiptap-editor-wrapper .toggle-block__delete {
  position: absolute;
  top: 0.2rem;
  right: 0;
  width: 1.1rem;
  height: 1.3rem;
  opacity: 0;
}
.tiptap-editor-wrapper .toggle-block:hover .toggle-block__delete {
  opacity: 0.75;
}
.tiptap-editor-wrapper .toggle-block__delete:hover {
  opacity: 1;
  background: var(--block-ui-bg);
  color: var(--dracula-red);
}
/* `<summary>` fora de `<details>` viria com marcador de lista do navegador. */
.tiptap-editor-wrapper .toggle-summary {
  display: block;
  list-style: none;
}
.tiptap-editor-wrapper .toggle-summary::marker,
.tiptap-editor-wrapper .toggle-summary::-webkit-details-marker {
  display: none;
  content: none;
}
.tiptap-editor-wrapper .toggle-content {
  padding-left: 0.15rem;
}
/* Recolher é só visual: o conteúdo continua no documento (e na busca). */
.tiptap-editor-wrapper .toggle-block[data-open='false'] .toggle-content {
  display: none;
}

/* ── Callout (caixa de destaque) ───────────────────────────────────────── */
.tiptap-editor-wrapper .callout {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: 0.6rem;
  margin: 0.6rem 0;
  padding: 0.75rem 0.9rem;
  border-radius: 10px;
  border: 1px solid var(--callout-border, var(--dracula-guide));
  background: var(--callout-bg, rgba(53, 55, 70, 0.5));
}
.tiptap-editor-wrapper .callout__gutter {
  display: flex;
  align-items: center;
  gap: 0.15rem;
  height: 1.6rem;
}
.tiptap-editor-wrapper .callout__chevron,
.tiptap-editor-wrapper .callout__color,
.tiptap-editor-wrapper .callout__icon {
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 5px;
  color: var(--block-ui);
  transition:
    background 0.18s var(--block-ease),
    color 0.18s var(--block-ease),
    opacity 0.18s var(--block-ease);
}
.tiptap-editor-wrapper .callout__chevron,
.tiptap-editor-wrapper .callout__color {
  width: 1.15rem;
  height: 1.15rem;
}
.tiptap-editor-wrapper .callout__chevron svg {
  transition: transform 0.18s var(--block-ease);
}
.tiptap-editor-wrapper .callout[data-open='true'] .callout__chevron svg {
  transform: rotate(90deg);
}
.tiptap-editor-wrapper .callout__icon {
  width: 1.6rem;
  height: 1.6rem;
  font-size: 1.05rem;
  line-height: 1;
}
.tiptap-editor-wrapper .callout__icon img {
  width: 1.35rem;
  height: 1.35rem;
  border-radius: 4px;
  object-fit: cover;
}
.tiptap-editor-wrapper .callout__icon:hover,
.tiptap-editor-wrapper .callout__chevron:hover {
  background: var(--block-ui-bg);
  color: var(--block-ui-strong);
}
/* Cor e excluir só aparecem no hover, para a caixa ficar limpa ao ler. */
.tiptap-editor-wrapper .callout__color {
  opacity: 0;
}
.tiptap-editor-wrapper .callout:hover .callout__color {
  opacity: 0.75;
}
.tiptap-editor-wrapper .callout__color:hover {
  opacity: 1;
  background: var(--block-ui-bg);
  color: var(--block-ui-strong);
}
.tiptap-editor-wrapper .callout__color-wrap {
  position: relative;
}
.tiptap-editor-wrapper .callout__color-menu {
  position: absolute;
  top: calc(100% + 6px);
  left: 0;
  z-index: 30;
  display: flex;
  gap: 0.25rem;
  padding: 0.35rem;
  border-radius: 8px;
  background: var(--dracula-bg);
  border: 1px solid var(--dracula-guide);
  box-shadow: 0 10px 26px rgba(0, 0, 0, 0.4);
}
.tiptap-editor-wrapper .callout__color-option {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 1.15rem;
  height: 1.15rem;
  border-radius: 50%;
  color: var(--dracula-fg);
  border: 1px solid var(--callout-border);
  background: var(--callout-bg);
  transition: transform 0.18s var(--block-ease);
}
.tiptap-editor-wrapper .callout__color-option:hover {
  transform: scale(1.12);
}
.tiptap-editor-wrapper .callout__body > *:first-child {
  margin-top: 0;
}
.tiptap-editor-wrapper .callout__body > *:last-child {
  margin-bottom: 0;
}
/* Recolhido: sobra o primeiro bloco, que faz papel de título da caixa. */
.tiptap-editor-wrapper .callout[data-open='false'] .callout__body > *:not(:first-child) {
  display: none;
}

/* Paleta do callout — tons do Dracula (fundo 13%, borda 32%). */
.tiptap-editor-wrapper [data-color='gray'] {
  --callout-bg: rgba(98, 114, 164, 0.13);
  --callout-border: rgba(98, 114, 164, 0.32);
}
.tiptap-editor-wrapper [data-color='blue'] {
  --callout-bg: rgba(139, 233, 253, 0.13);
  --callout-border: rgba(139, 233, 253, 0.32);
}
.tiptap-editor-wrapper [data-color='green'] {
  --callout-bg: rgba(80, 250, 123, 0.13);
  --callout-border: rgba(80, 250, 123, 0.32);
}
.tiptap-editor-wrapper [data-color='yellow'] {
  --callout-bg: rgba(241, 250, 140, 0.13);
  --callout-border: rgba(241, 250, 140, 0.32);
}
.tiptap-editor-wrapper [data-color='orange'] {
  --callout-bg: rgba(255, 184, 108, 0.13);
  --callout-border: rgba(255, 184, 108, 0.32);
}
.tiptap-editor-wrapper [data-color='red'] {
  --callout-bg: rgba(255, 85, 85, 0.13);
  --callout-border: rgba(255, 85, 85, 0.32);
}
.tiptap-editor-wrapper [data-color='purple'] {
  --callout-bg: rgba(189, 147, 249, 0.13);
  --callout-border: rgba(189, 147, 249, 0.32);
}
</style>
