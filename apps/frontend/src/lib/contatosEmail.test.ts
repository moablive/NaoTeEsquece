import { describe, expect, it } from 'vitest';
import { filtrarContatos, lerDestinatarios } from './contatosEmail';

describe('contatos do e-mail', () => {
  it('busca sem acento, por nome ou endereço, com o começo antes do meio', () => {
    const lista = [{ name: 'Casa Maria', email: 'c@a.com' }, { name: 'Amaria', email: 'x@a.com' }, { name: 'Márcia', email: 'm@b.com' }, { name: null, email: 'maria@c.com' }];
    expect(filtrarContatos(lista, 'mar').map((c) => c.email)).toEqual(['c@a.com', 'm@b.com', 'maria@c.com', 'x@a.com']);
    expect(filtrarContatos(lista, 'marcia b.com').map((c) => c.email)).toEqual(['m@b.com']);
    expect(filtrarContatos(lista, ' ')).toHaveLength(4);
  });
  it('lê os destinatários e aponta o que não é endereço', () => {
    expect(lerDestinatarios('Ana <Ana@x.com>, ana@x.com; bia@y.com, torto,')).toEqual({ enderecos: ['ana@x.com', 'bia@y.com'], invalidos: ['torto'] });
  });
});
