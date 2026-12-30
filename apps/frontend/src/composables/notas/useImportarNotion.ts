import { ref } from 'vue';
import { api } from '@/api/client';
import { useNotesStore } from '@/stores/notes';
import type { NoteDto } from '@/types/notes';
import { parseExportNotion, resolverLinks, type NotaImportada } from '@/lib/notas/importarNotion';
import { useToast } from '@/composables/notas/useToast';

/** Requisições simultâneas à API durante a importação. */
const CONCORRENCIA = 6;
/** O backend recusa corpo acima de 10MB; fica margem para o resto do JSON. */
const HTML_MAX = 8_000_000;
const IMAGEM_MAX_DIM = 1200;
/** Data URI maior que isso (em caracteres) tenta de novo menor e, se ainda passar, descarta a imagem. */
const IMAGEM_MAX_URI = 1_200_000;

async function reduzirImagem(bytes: Uint8Array, mime: string): Promise<string | null> {
  const bitmap = await createImageBitmap(new Blob([bytes as BlobPart], { type: mime }));
  try {
    for (const dim of [IMAGEM_MAX_DIM, 800, 500]) {
      const escala = Math.min(1, dim / Math.max(bitmap.width, bitmap.height));
      const canvas = document.createElement('canvas');
      canvas.width = Math.max(1, Math.round(bitmap.width * escala));
      canvas.height = Math.max(1, Math.round(bitmap.height * escala));
      const ctx = canvas.getContext('2d');
      if (!ctx) return null;
      // JPEG não tem transparência: fundo branco em vez de preto nos PNGs vazados.
      ctx.fillStyle = '#fff';
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      const uri = canvas.toDataURL('image/jpeg', 0.8);
      if (uri.length <= IMAGEM_MAX_URI) return uri;
    }
    return null;
  } finally {
    bitmap.close();
  }
}

/** Roda `fn` sobre `itens` com no máximo `CONCORRENCIA` em voo. */
async function emLotes<T>(itens: T[], fn: (item: T) => Promise<void>): Promise<void> {
  let i = 0;
  const trabalhadores = Array.from({ length: Math.min(CONCORRENCIA, itens.length) }, async () => {
    while (i < itens.length) {
      const item = itens[i++];
      if (item !== undefined) await fn(item);
    }
  });
  await Promise.all(trabalhadores);
}

/** Importa um export do Notion (.zip Markdown & CSV) para o workspace Pessoal. */
export function useImportarNotion() {
  const store = useNotesStore();
  const toast = useToast();
  const rodando = ref(false);
  const etapa = ref('');
  const feito = ref(0);
  const total = ref(0);

  async function importar(arquivo: File): Promise<void> {
    if (rodando.value) return;
    rodando.value = true;
    feito.value = 0;
    total.value = 0;
    try {
      etapa.value = 'Lendo o zip…';
      const zip = new Uint8Array(await arquivo.arrayBuffer());
      etapa.value = 'Convertendo páginas e imagens…';
      const parse = await parseExportNotion(zip, reduzirImagem);
      if (!parse.notas.length) {
        toast.show('Não achei páginas do Notion nesse zip (precisa ser Markdown & CSV).');
        return;
      }

      if (!store.workspaces.length) await store.fetchWorkspaces();
      const pessoal = store.workspaces.find(w => /pessoal/i.test(w.name)) ?? store.workspaces[0];
      const workspaceId = pessoal?.id ?? store.activeWorkspaceId;
      if (!workspaceId) throw new Error('nenhum workspace disponível');

      const data = new Date().toLocaleDateString('pt-BR');
      const container = await api.post<NoteDto>('/notes', {
        title: `Notion (importado em ${data})`,
        icon: '📥',
        workspaceId,
        content: '',
      });

      total.value = parse.notas.length;
      etapa.value = 'Criando notas…';
      const idPorHash = new Map<string, string>();
      const tituloPorHash = new Map(parse.notas.map(n => [n.hash, n.title]));
      const filhas = new Map<string | null, NotaImportada[]>();
      for (const n of parse.notas) filhas.set(n.parentHash, [...(filhas.get(n.parentHash) ?? []), n]);

      let falhas = 0;
      // Nível a nível: o pai precisa existir antes de a filha apontar para ele.
      let nivel = filhas.get(null) ?? [];
      const paiDe = new Map<string, string>(nivel.map(n => [n.hash, container.id]));
      while (nivel.length) {
        await emLotes(nivel, async n => {
          try {
            const criada = await api.post<NoteDto>('/notes', {
              title: n.title,
              parentId: paiDe.get(n.hash),
              workspaceId,
              order: n.order,
              content: '',
              icon: n.icone,
            });
            idPorHash.set(n.hash, criada.id);
          } catch {
            falhas++;
          } finally {
            feito.value++;
          }
        });
        const proximo: NotaImportada[] = [];
        for (const n of nivel) {
          const id = idPorHash.get(n.hash);
          if (!id) continue;
          for (const f of filhas.get(n.hash) ?? []) {
            paiDe.set(f.hash, id);
            proximo.push(f);
          }
        }
        nivel = proximo;
      }

      etapa.value = 'Gravando o conteúdo…';
      feito.value = 0;
      const comId = parse.notas.filter(n => idPorHash.has(n.hash));
      total.value = comId.length;
      await emLotes(comId, async n => {
        try {
          let html = resolverLinks(n.html, idPorHash, tituloPorHash);
          if (html.length > HTML_MAX) html = html.replace(/<img src="data:[^"]*">/g, '');
          if (html.trim()) await api.patch(`/notes/${idPorHash.get(n.hash)}`, { content: html });
        } catch {
          falhas++;
        } finally {
          feito.value++;
        }
      });

      if (store.activeWorkspaceId !== workspaceId) await store.setActiveWorkspace(workspaceId);
      else await store.fetchAll();
      const resumo = `${idPorHash.size} notas e ${parse.imagensUsadas} imagens importadas`;
      const ignorados = parse.ignorados.pdf + parse.ignorados.outros;
      toast.show(
        `${resumo}${falhas ? `, ${falhas} falharam` : ''}${ignorados ? `; ${ignorados} arquivos (PDF etc.) ficaram de fora` : ''}.`,
        { duracaoMs: 12000 },
      );
    } catch (e) {
      toast.show(`Importação falhou: ${e instanceof Error ? e.message : 'erro desconhecido'}`, { duracaoMs: 10000 });
    } finally {
      rodando.value = false;
      etapa.value = '';
    }
  }

  return { rodando, etapa, feito, total, importar };
}
