import { api, ApiError } from '@/lib/money/api';
import type { Transaction } from '@/lib/money/models';

/** Rotas públicas do link compartilhado: `/api/money/public/shares/{token}/...` (sem login; o segredo é o token + senha). */
const PUBLIC = '/api/money/public/shares';

async function publicFetch(path: string, sessionToken: string): Promise<Response> {
  const res = await fetch(`${PUBLIC}${path}`, { headers: { Authorization: `Bearer ${sessionToken}` } });
  if (!res.ok) throw new ApiError(res.status, null);
  return res;
}

export const sharesClient = {
  /** Gera o link (exige login do TodoApp). */
  createShareLink: (categoryId: string | null, expiresInHours: number) =>
    api.post<{ token: string; password: string; expiresAt: string }>('/shares', { categoryId, expiresInHours }),

  /** Confere a senha do link. Rota pública: não leva Bearer do TodoApp. */
  async verifyShareLink(token: string, password: string): Promise<{ token: string }> {
    const res = await fetch(`${PUBLIC}/${encodeURIComponent(token)}/verify`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ password }),
    });
    if (!res.ok) throw new ApiError(res.status, null);
    return (await res.json()) as { token: string };
  },

  async getSharedTransactions(token: string, sessionToken: string): Promise<Transaction[]> {
    const res = await publicFetch(`/${encodeURIComponent(token)}/transactions`, sessionToken);
    return (await res.json()) as Transaction[];
  },

  async getSharedTransactionReceipt(token: string, transactionId: string, sessionToken: string) {
    const res = await publicFetch(`/${encodeURIComponent(token)}/transactions/${encodeURIComponent(transactionId)}/receipt`, sessionToken);
    const blob = await res.blob();
    return { url: URL.createObjectURL(blob), type: blob.type };
  },
};
