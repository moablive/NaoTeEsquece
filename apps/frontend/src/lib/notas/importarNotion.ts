/**
 * Importação de um export do Notion (Markdown & CSV, .zip) para o módulo de notas.
 *
 * Este módulo é só parsing: recebe os bytes do zip e devolve a árvore de notas já
 * com o conteúdo em HTML (o formato que o editor Tiptap grava). Quem fala com a
 * API é `useImportarNotion`. Fica sem dependência de DOM/Vue para ser testado no Node;
 * a redução de imagem (que precisa de canvas) entra por callback.
 */
import { strFromU8, strToU8, unzipSync } from 'fflate';
import { marked } from 'marked';
import { subPageBlockHtml } from '@/components/notas/editor/subPageHtml';

/** Nota do export, antes de existir no servidor. */
export interface NotaImportada {
  /** Hash de 32 hex do Notion; é a chave dos links entre páginas. */
  hash: string;
  title: string;
  /** HTML do editor. Links internos usam o marcador `{{nota:<hash>}}` até haver ids. */
  html: string;
  parentHash: string | null;
  order: number;
  /** Ícone (URL do icons8) quando o título é de uma página conhecida; o export não traz ícones. */
  icone?: string;
}

export interface ResultadoParse {
  notas: NotaImportada[];
  /** Arquivos que não têm onde morar nas notas (PDF, .py, planilhas): só contados. */
  ignorados: { pdf: number; outros: number };
  imagensUsadas: number;
  imagensFalhas: number;
}

export type ReduzirImagem = (bytes: Uint8Array, mime: string) => Promise<string | null>;

const HASH_RE = /([0-9a-f]{32})/i;
const IMG_EXT = /\.(png|jpe?g|gif|webp)$/i;
const MIME: Record<string, string> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  gif: 'image/gif',
  webp: 'image/webp',
};
/** Imagem maior que isso no zip nem é lida (vira lixo no payload da nota de qualquer jeito). */
const IMAGEM_MAX_BYTES = 12 * 1024 * 1024;

const icons8 = (id: string) => `https://img.icons8.com/?size=96&id=${id}&format=png`;

/**
 * O export do Notion não traz o ícone das páginas. Estes são os mais parecidos que o icons8
 * tem (o Notion do dono usa icons8), escolhidos a olho comparando com o print do Notion.
 */
const ICONES_POR_TITULO: [RegExp, string][] = [
  [/^<?\s*MY Os/i, icons8('51974')],
  [/^<?\s*Project os/i, icons8('3pKFQN9sPxow')],
  [/^<?\s*TI Os/i, icons8('19294')],
  [/^OpenCode$/i, icons8('19293')],
  [/^<?\s*Agente\/CLI/i, icons8('WbRVMGxHh74X')],
  [/^<?\s*Music Os/i, icons8('12992')],
  [/^MONEY Os$/i, icons8('CPpEk1LXJJim')],
  [/^D ?A ?D ?O ?S$/i, icons8('30464')],
  [/^ASTRAL WAVE Label$/i, icons8('DEIVLSkSE1ez')],
  [/^DRUGS$/i, icons8('5pOiloZUygM1')],
];

const escapeHtml = (s: string) =>
  s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

/**
 * O Notion grava nomes em UTF-8 sem ligar o flag do zip; o fflate então lê como latin1
 * e "ção" vira "Ã§Ã£o". Reinterpreta os bytes quando isso aconteceu.
 */
export function corrigirNome(nome: string): string {
  if (!/[Â-ô]/.test(nome)) return nome;
  try {
    const bytes = Uint8Array.from(nome, c => c.charCodeAt(0));
    if (bytes.some((_, i) => nome.charCodeAt(i) > 255)) return nome;
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    return nome;
  }
}

function semHash(nome: string): string {
  return nome.replace(/\s+[0-9a-f]{32}(?=_all|\.[a-z]+$|$)/i, '').replace(/\.(md|csv)$/i, '').replace(/_all$/i, '');
}

/** Junta segmentos resolvendo `.` e `..` (o Notion linka anexos como `../attachments/…`). */
function normalizarCaminho(segmentos: string[]): string {
  const saida: string[] = [];
  for (const parte of segmentos.join('/').split('/')) {
    if (parte === '..') saida.pop();
    else if (parte && parte !== '.') saida.push(parte);
  }
  return saida.join('/');
}

function decodeUri(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}

const CALLOUT_ABRE = '§CALLOUT_ABRE§';
const CALLOUT_FECHA = '§CALLOUT_FECHA§';
const TOGGLE_ABRE = '§TOGGLE_ABRE§';
const TOGGLE_FECHA = '§TOGGLE_FECHA§';

/** Marca `<aside>` e `<details>` para o marked não engolir o markdown de dentro deles. */
function marcarBlocos(md: string): string {
  return md
    .split('\n')
    .map(linha => {
      if (/^\s*<aside>\s*$/.test(linha)) return `\n${CALLOUT_ABRE}\n`;
      if (/^\s*<\/aside>\s*$/.test(linha)) return `\n${CALLOUT_FECHA}\n`;
      if (/^\s*<details[^>]*>\s*$/.test(linha)) return `\n${TOGGLE_ABRE}\n`;
      if (/^\s*<\/details>\s*$/.test(linha)) return `\n${TOGGLE_FECHA}\n`;
      const sum = linha.match(/^\s*<summary>(.*)<\/summary>\s*$/);
      if (sum) return `\n§TOGGLE_TITULO:${escapeHtml((sum[1] ?? '').replace(/<[^>]+>/g, ''))}§\n`;
      return linha;
    })
    .join('\n');
}

const P = (m: string) => new RegExp(`<p>\\s*${m}\\s*</p>|${m}`, 'g');

function emojiInicial(html: string): { icone: string; html: string } {
  const m = html.match(/^\s*<p>\s*([\p{Extended_Pictographic}\uFE0F\u200D\u{1F3FB}-\u{1F3FF}]+)\s*<\/p>/u);
  if (!m) return { icone: '💡', html };
  return { icone: m[1] ?? '💡', html: html.slice(m[0].length) };
}

function blocosParaHtml(html: string): string {
  let saida = html
    .replace(P(TOGGLE_ABRE), '<details data-open="false">')
    .replace(/(?:<p>\s*)?§TOGGLE_TITULO:(.*?)§(?:\s*<\/p>)?/g, '<summary>$1</summary><div data-toggle-content>')
    .replace(P(TOGGLE_FECHA), '</div></details>');
  // Callout: o ícone do Notion é a 1ª linha (emoji ou <img> do icons8, que cai fora).
  const partes = saida.split(P(CALLOUT_ABRE));
  saida = partes[0] ?? '';
  for (const resto of partes.slice(1)) {
    // Ícone de imagem do Notion (icons8): o callout aceita URL como ícone, então guarda a URL.
    const img = resto.match(/^\s*(?:<p>\s*)?<img[^>]*?\bsrc="(https:\/\/img\.icons8\.com\/[^"]+)"[^>]*>\s*(?:<\/p>)?/i);
    const limpo = img ? resto.slice(img[0].length) : resto;
    const { icone: emoji, html: corpo } = emojiInicial(limpo);
    const icone = img?.[1] ? escapeHtml(img[1]) : emoji;
    saida += `<div data-callout class="callout" data-icon="${icone}" data-color="gray" data-open="true">${corpo}`;
  }
  return saida.replace(P(CALLOUT_FECHA), '</div>');
}

/** CSV simples com aspas ("a,b" e "" escapado), no formato que o Notion exporta. */
function lerCsv(texto: string): string[][] {
  const linhas: string[][] = [];
  let linha: string[] = [];
  let campo = '';
  let aspas = false;
  for (let i = 0; i < texto.length; i++) {
    const c = texto[i];
    if (aspas) {
      if (c === '"' && texto[i + 1] === '"') {
        campo += '"';
        i++;
      } else if (c === '"') aspas = false;
      else campo += c;
    } else if (c === '"') aspas = true;
    else if (c === ',') {
      linha.push(campo);
      campo = '';
    } else if (c === '\n' || c === '\r') {
      if (c === '\r' && texto[i + 1] === '\n') i++;
      linha.push(campo);
      linhas.push(linha);
      linha = [];
      campo = '';
    } else campo += c;
  }
  if (campo || linha.length) {
    linha.push(campo);
    linhas.push(linha);
  }
  return linhas.filter(l => l.some(c => c.trim()));
}

/** `- [x] item` (que o marked entrega como <input type=checkbox>) vira taskList/taskItem do Tiptap. */
function tarefasParaHtml(html: string): string {
  if (!html.includes('<input')) return html;
  return html
    .replace(/<li>\s*(?:<p>\s*)?<input\b([^>]*)>\s*/g, (_, attrs: string) =>
      `<li data-type="taskItem" data-checked="${/\bchecked\b/.test(attrs) ? 'true' : 'false'}">`)
    .replace(/<ul>(\s*<li data-type="taskItem")/g, '<ul data-type="taskList">$1');
}

function csvParaHtml(csv: string): string {
  const linhas = lerCsv(csv.replace(/^\uFEFF/, ''));
  const [cabecalho, ...corpo] = linhas;
  if (!cabecalho) return '';
  const colunas = cabecalho.length;
  const celula = (tag: string, v: string | undefined) => `<${tag}><p>${escapeHtml((v ?? '').trim())}</p></${tag}>`;
  const th = `<tr>${cabecalho.map(v => celula('th', v)).join('')}</tr>`;
  const trs = corpo
    .map(l => `<tr>${Array.from({ length: colunas }, (_, i) => celula('td', l[i])).join('')}</tr>`)
    .join('');
  return `<table><tbody>${th}${trs}</tbody></table>`;
}

interface Arquivo {
  caminho: string;
  dados: Uint8Array;
}

const hashDe = (caminho: string): string => (caminho.match(HASH_RE)?.[1] ?? '').toLowerCase();

/** Descompacta só o que importa: md, csv e imagens. PDF/.py nem são lidos. */
function lerZip(zip: Uint8Array): { arquivos: Arquivo[]; ignorados: { pdf: number; outros: number } } {
  const ignorados = { pdf: 0, outros: 0 };
  const lidos = unzipSync(zip, {
    filter: f => {
      const nome = f.name;
      if (nome.endsWith('/')) return false;
      if (/\.(md|csv)$/i.test(nome)) return true;
      if (IMG_EXT.test(nome)) return f.originalSize <= IMAGEM_MAX_BYTES;
      if (/\.pdf$/i.test(nome)) ignorados.pdf++;
      else ignorados.outros++;
      return false;
    },
  });
  const arquivos = Object.entries(lidos).map(([nome, dados]) => ({
    caminho: corrigirNome(nome).replace(/^[^/]+\//, ''),
    dados,
  }));
  return { arquivos, ignorados };
}

/**
 * Converte o zip numa lista de notas com pai e ordem.
 * Pai/filho: `Pasta/X <hash>.md` é filha de `Pasta.md` (a pasta tem o nome da página sem hash).
 */
export async function parseExportNotion(
  zip: Uint8Array,
  reduzirImagem: ReduzirImagem,
): Promise<ResultadoParse> {
  const { arquivos, ignorados } = lerZip(zip);
  const csvs = arquivos.filter(a => /\.csv$/i.test(a.caminho) && HASH_RE.test(a.caminho));
  const mds = arquivos.filter(a => /\.md$/i.test(a.caminho) && HASH_RE.test(a.caminho));
  const hashesMd = new Set(mds.map(a => hashDe(a.caminho)));
  // Base de dados do Notion sem .md próprio (só o CSV + a pasta das linhas): vira uma nota
  // com o título do CSV, para as linhas terem onde morar.
  const csvsSemPagina = csvs
    .filter(c => !hashesMd.has(hashDe(c.caminho)))
    .map(c => ({ caminho: c.caminho, dados: strToU8(`# ${semHash(c.caminho.split('/').pop()!)}\n`) }));
  const paginas = [...mds, ...csvsSemPagina];
  const imagens = new Map(arquivos.filter(a => IMG_EXT.test(a.caminho)).map(a => [a.caminho, a.dados]));

  // Pasta de filhas -> hash da página dona dela.
  const donoDaPasta = new Map<string, string>();
  for (const p of paginas) {
    const h = hashDe(p.caminho);
    donoDaPasta.set(semHash(p.caminho), h);
    // Nomes repetidos: o Notion nomeia a pasta "<nome> <4 primeiros>-<4 últimos>" do hash.
    donoDaPasta.set(`${semHash(p.caminho)} ${h.slice(0, 4)}-${h.slice(-4)}`, h);
  }

  const imagensCache = new Map<string, string | null>();
  const contagem = { usadas: 0, falhas: 0 };
  const dataUri = async (caminhoPagina: string, src: string): Promise<string | null> => {
    const dir = caminhoPagina.split('/').slice(0, -1);
    const achado = [normalizarCaminho([...dir, decodeUri(src)]), normalizarCaminho([decodeUri(src)])].find(c =>
      imagens.has(c),
    );
    if (!achado) return null;
    if (!imagensCache.has(achado)) {
      const ext = achado.split('.').pop()!.toLowerCase();
      let uri: string | null = null;
      try {
        uri = await reduzirImagem(imagens.get(achado)!, MIME[ext] ?? 'image/png');
      } catch {
        uri = null;
      }
      imagensCache.set(achado, uri);
      if (uri) contagem.usadas++;
      else contagem.falhas++;
    }
    return imagensCache.get(achado) ?? null;
  };

  const notas: NotaImportada[] = [];
  for (const pag of paginas) {
    const hash = hashDe(pag.caminho);
    const bruto = strFromU8(pag.dados);
    const h1 = bruto.match(/^\s*#\s+(.+)$/m);
    const titulo = (h1?.[1] ?? semHash(pag.caminho.split('/').pop()!)).trim().slice(0, 255) || 'Sem título';
    const corpo = bruto.replace(/^\s*#\s+.+\n?/, '');

    const dirPai = pag.caminho.split('/').slice(0, -1).join('/');
    const parentHash = dirPai ? (donoDaPasta.get(dirPai) ?? null) : null;

    // Ordem = posição do link da filha no markdown do pai (o Notion lista na ordem da árvore).
    const order = 0;
    let html = await marked.parse(marcarBlocos(corpo), { gfm: true, async: true });
    html = blocosParaHtml(html);
    html = tarefasParaHtml(html);

    // Imagens locais viram data URI; ícones/externos do icons8 caem fora.
    const imgs = [...html.matchAll(/<img\b[^>]*?\bsrc="([^"]+)"[^>]*>/gi)];
    for (const m of imgs) {
      const src = m[1] ?? '';
      let novo = '';
      if (!/^https?:|^data:/i.test(src)) {
        const uri = await dataUri(pag.caminho, src);
        if (uri) novo = `<img src="${uri}">`;
      } else if (!/icons8/i.test(src)) {
        novo = `<img src="${escapeHtml(src)}">`;
      }
      html = html.replace(m[0], novo);
    }

    // Links entre páginas -> marcador resolvido depois que as notas ganharem id.
    html = html.replace(/<a\b[^>]*?\bhref="([^"]+)"[^>]*>(.*?)<\/a>/gis, (todo, href: string, texto: string) => {
      const alvo = decodeUri(href);
      if (/^https?:|^mailto:/i.test(alvo)) return todo;
      const h = alvo.match(HASH_RE);
      if (h && /\.(md|csv)$/i.test(alvo)) return `{{nota:${(h[1] ?? '').toLowerCase()}}}`;
      return texto;
    });

    // CSV da base de dados desta página (mesmo hash, sufixo _all).
    for (const c of csvs) {
      if (hashDe(c.caminho) === hash && c.caminho.split('/').slice(0, -1).join('/') === dirPai) {
        html += `<h2>Tabela</h2>${csvParaHtml(strFromU8(c.dados))}`;
      }
    }

    const icone = ICONES_POR_TITULO.find(([re]) => re.test(titulo))?.[1];
    notas.push({ hash, title: titulo, html, parentHash, order, ...(icone ? { icone } : {}) });
  }

  // Ordem entre irmãs pela posição do link no pai; sem link, depois, em ordem alfabética.
  const porHash = new Map(notas.map(n => [n.hash, n]));
  const filhas = new Map<string | null, NotaImportada[]>();
  for (const n of notas) {
    const pai = n.parentHash && porHash.has(n.parentHash) ? n.parentHash : null;
    n.parentHash = pai;
    filhas.set(pai, [...(filhas.get(pai) ?? []), n]);
  }
  const ORDEM_RAIZ = [/^<?\s*MY Os/i, /^<?\s*Project/i, /^<?\s*TI Os/i, /^<?\s*Music/i, /^People$/i, /^Home views$/i];
  const posRaiz = (n: NotaImportada) => {
    const i = ORDEM_RAIZ.findIndex(re => re.test(n.title));
    return i === -1 ? ORDEM_RAIZ.length : i;
  };
  for (const [pai, lista] of filhas) {
    const htmlPai = pai ? porHash.get(pai)!.html : '';
    const pos = (n: NotaImportada) => {
      if (pai === null) return posRaiz(n);
      const i = htmlPai.indexOf(`{{nota:${n.hash}}}`);
      return i === -1 ? Number.MAX_SAFE_INTEGER : i;
    };
    lista.sort((a, b) => pos(a) - pos(b) || a.title.localeCompare(b.title, 'pt-BR'));
    lista.forEach((n, i) => {
      n.order = i;
    });
  }

  return { notas, ignorados, imagensUsadas: contagem.usadas, imagensFalhas: contagem.falhas };
}

/** Troca `{{nota:<hash>}}` pelo bloco de link de nota (mesmo formato do editor) usando os ids reais. */
export function resolverLinks(
  html: string,
  idPorHash: ReadonlyMap<string, string>,
  tituloPorHash: ReadonlyMap<string, string>,
): string {
  return html.replace(/\{\{nota:([0-9a-f]{32})\}\}/g, (_, h: string) => {
    const id = idPorHash.get(h);
    return id ? subPageBlockHtml(id, tituloPorHash.get(h)) : '';
  });
}
