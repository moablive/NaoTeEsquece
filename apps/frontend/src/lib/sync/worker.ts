/// <reference lib="webworker" />
/**
 * Worker do banco local: SQLite WASM com o VFS `opfs-sahpool` (não exige COOP/COEP). Toda a lógica de SQL está em
 * `Repositorio`; aqui só abre o arquivo e atende as chamadas da página (`{ id, metodo, args }` → `{ id, ok, valor }`).
 */
import sqlite3InitModule, { type Database } from '@sqlite.org/sqlite-wasm';
import { Repositorio } from './repositorio';

interface PedidoAbrir {
  id: number;
  metodo: '__abrir';
  args: [string];
}
interface PedidoApagar {
  id: number;
  metodo: '__apagar';
  args: [];
}
interface PedidoChamada {
  id: number;
  metodo: string;
  args: unknown[];
}
type Pedido = PedidoAbrir | PedidoApagar | PedidoChamada;

let repo: Repositorio | null = null;
let banco: Database | null = null;
let apagarArquivos: (() => Promise<unknown>) | null = null;

async function abrir(nome: string): Promise<void> {
  const sqlite3 = await sqlite3InitModule();
  const pool = await sqlite3.installOpfsSAHPoolVfs({ name: 'nte-sync', directory: '/nte-sync', initialCapacity: 6, clearOnInit: false });
  banco = new pool.OpfsSAHPoolDb(`/${nome}.db`);
  banco.exec('PRAGMA journal_mode = TRUNCATE; PRAGMA synchronous = NORMAL;');
  apagarArquivos = () => pool.wipeFiles();
  repo = new Repositorio(banco);
}

self.onmessage = async (e: MessageEvent<Pedido>) => {
  const { id, metodo, args } = e.data;
  try {
    let valor: unknown;
    if (metodo === '__abrir') {
      await abrir(String(args[0]));
    } else if (metodo === '__apagar') {
      banco?.close();
      banco = null;
      repo = null;
      await apagarArquivos?.();
    } else {
      if (!repo) throw new Error('banco local fechado');
      const fn = (repo as unknown as Record<string, (...a: unknown[]) => Promise<unknown>>)[metodo];
      if (typeof fn !== 'function' || metodo.startsWith('_')) throw new Error(`método desconhecido: ${metodo}`);
      valor = await fn.apply(repo, args);
    }
    self.postMessage({ id, ok: true, valor });
  } catch (erro) {
    self.postMessage({ id, ok: false, erro: erro instanceof Error ? erro.message : String(erro) });
  }
};
