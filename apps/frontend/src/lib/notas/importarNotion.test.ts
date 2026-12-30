import { describe, expect, it } from 'vitest';
import { strToU8, zipSync } from 'fflate';
import { corrigirNome, parseExportNotion, resolverLinks } from './importarNotion';

const H1 = 'a'.repeat(32);
const H2 = 'b'.repeat(32);
const H3 = 'c'.repeat(32);

function zipDeTeste(): Uint8Array {
  return zipSync({
    'Export-x/Raiz aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.md': strToU8(
      `# Raiz\n\n[Filha](Raiz/Filha%20${H2}.md)\n\n[Outra](Raiz/Outra%20${H3}.md)\n`,
    ),
    [`Export-x/Raiz/Outra ${H3}.md`]: strToU8('# Outra\n\ntexto'),
    [`Export-x/Raiz/Filha ${H2}.md`]: strToU8(
      `# Filha\n\n<aside>\n💡\n\ndentro **caixa**\n\n</aside>\n\n<details>\n<summary>Mais</summary>\n\nescondido\n\n</details>\n\n![x](Raiz/foto.png)\n`,
    ),
    'Export-x/Raiz/foto.png': new Uint8Array([1, 2, 3]),
    [`Export-x/Raiz ${H1}_all.csv`]: strToU8('a,b\n1,2\n'),
    'Export-x/doc.pdf': new Uint8Array([9]),
  });
}

describe('parseExportNotion', () => {
  it('monta a árvore, a ordem pelos links do pai, callout, toggle, imagem e CSV', async () => {
    const r = await parseExportNotion(zipDeTeste(), async () => 'data:image/jpeg;base64,AAA');
    const raiz = r.notas.find(n => n.hash === H1)!;
    const filha = r.notas.find(n => n.hash === H2)!;
    const outra = r.notas.find(n => n.hash === H3)!;
    expect(raiz.parentHash).toBeNull();
    expect(filha.parentHash).toBe(H1);
    expect([filha.order, outra.order]).toEqual([0, 1]);
    expect(filha.html).toContain('data-callout');
    expect(filha.html).toContain('data-icon="💡"');
    expect(filha.html).toMatch(/<details data-open="false">\s*<summary>Mais<\/summary><div data-toggle-content>/);
    expect(filha.html).toContain('<img src="data:image/jpeg;base64,AAA">');
    expect(raiz.html).toContain('<table><tbody><tr><th><p>a</p></th><th><p>b</p></th></tr><tr><td><p>1</p></td><td><p>2</p></td></tr></tbody></table>');
    expect(r.ignorados.pdf).toBe(1);
    expect(r.imagensUsadas).toBe(1);
  });

  it('resolve links entre páginas para o bloco de sub-página', async () => {
    const r = await parseExportNotion(zipDeTeste(), async () => null);
    const raiz = r.notas.find(n => n.hash === H1)!;
    const html = resolverLinks(raiz.html, new Map([[H2, 'id-2']]), new Map([[H2, 'Filha']]));
    expect(html).toContain('data-note-id="id-2"');
    expect(html).not.toContain('{{nota:');
  });
});

describe('blocos do Notion', () => {
  const um = (md: string) =>
    zipSync({ [`Export-x/P ${'d'.repeat(32)}.md`]: strToU8(`# P\n\n${md}`) });

  it('emoji composto abre o callout como ícone e checkbox vira lista de tarefas', async () => {
    const r = await parseExportNotion(
      um('<aside>\n🧑‍💻\n\ntexto\n\n</aside>\n\n- [x] feito\n- [ ] falta\n'),
      async () => null,
    );
    const html = r.notas[0]!.html;
    expect(html).toContain('data-icon="🧑‍💻"');
    expect(html).toContain('<ul data-type="taskList">');
    expect(html).toContain('data-type="taskItem" data-checked="true"');
    expect(html).toContain('data-checked="false"');
  });

  it('ícone de imagem (icons8) do callout é mantido como URL', async () => {
    const url = 'https://img.icons8.com/?size=48&id=abc&format=png';
    const r = await parseExportNotion(
      um(`<aside>\n<img src="${url}" alt="x" width="40px" />\n\ntexto\n\n</aside>\n`),
      async () => null,
    );
    const html = r.notas[0]!.html;
    expect(html).toContain('data-icon="https://img.icons8.com/?size=48&amp;id=abc&amp;format=png"');
    expect(html).not.toContain('<img');
  });

  it('páginas conhecidas ganham ícone do icons8 pelo título', async () => {
    const zip = zipSync({ [`Export-x/DRUGS ${'f'.repeat(32)}.md`]: strToU8('# DRUGS\n') });
    const r = await parseExportNotion(zip, async () => null);
    expect(r.notas[0]!.icone).toBe('https://img.icons8.com/?size=96&id=5pOiloZUygM1&format=png');
  });

  it('link para base de dados (.csv) vira link de nota', async () => {
    const r = await parseExportNotion(
      um(`[Tabela](Base%20${'e'.repeat(32)}_all.csv)\n`),
      async () => null,
    );
    expect(r.notas[0]!.html).toContain(`{{nota:${'e'.repeat(32)}}}`);
  });
});

describe('corrigirNome', () => {
  it('desfaz UTF-8 lido como latin1', () => {
    const lidoComoLatin1 = String.fromCharCode(...new TextEncoder().encode('DESCRIÇÃO'));
    expect(corrigirNome(lidoComoLatin1)).toBe('DESCRIÇÃO');
    expect(corrigirNome('simples')).toBe('simples');
  });
});
