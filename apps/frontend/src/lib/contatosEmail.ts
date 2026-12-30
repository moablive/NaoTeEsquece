/** Contatos do e-mail: busca e leitura dos campos Para, Cc e Cco (o mesmo desenho do painel da Sul Alimentos). */
import type { MailContactDto } from '@/types/mail';

const simples = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();

/** Busca por qualquer pedaço do nome ou do endereço; quem começa pelo que foi digitado vem antes. Mantém a ordem de uso. */
export function filtrarContatos<T extends Pick<MailContactDto, 'name' | 'email'>>(contatos: T[], busca: string): T[] {
  const palavras = simples(busca).split(/\s+/).filter(Boolean);
  const primeira = palavras[0];
  if (!primeira) return contatos;
  const inicio: T[] = [];
  const meio: T[] = [];
  for (const c of contatos) {
    const alvo = simples(`${c.name ?? ''} ${c.email}`);
    if (!palavras.every((p) => alvo.includes(p))) continue;
    (alvo.startsWith(primeira) || alvo.includes(` ${primeira}`) ? inicio : meio).push(c);
  }
  return [...inicio, ...meio];
}

/** Endereços dentro de um texto ("Fulano <a@b.com>, c@d.com"), em minúsculas e sem repetir. */
export function enderecosDoTexto(texto: string): string[] {
  return [...new Set(texto.toLowerCase().match(/[^\s<>,;:"'()]+@[^\s<>,;:"'()]+\.[^\s<>,;:"'()]+/g) ?? [])];
}

/** Separa por vírgula, ponto e vírgula ou quebra, e aponta o que não é endereço. */
export function lerDestinatarios(campo: string): { enderecos: string[]; invalidos: string[] } {
  const enderecos: string[] = [];
  const invalidos: string[] = [];
  for (const parte of campo.split(/[,;\n]/).map((x) => x.trim()).filter(Boolean)) {
    const [achado, ...mais] = enderecosDoTexto(parte);
    if (achado && !mais.length) enderecos.push(achado);
    else invalidos.push(parte);
  }
  return { enderecos: [...new Set(enderecos)], invalidos };
}
