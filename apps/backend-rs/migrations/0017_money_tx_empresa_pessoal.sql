-- Lançamento "sem empresa": força o pessoal mesmo numa conta que pertence a uma empresa. Sem a marca, o lançamento sem
-- empresa herda a da conta. Idempotente.
ALTER TABLE money_transactions ADD COLUMN IF NOT EXISTS empresa_pessoal boolean NOT NULL DEFAULT false;
