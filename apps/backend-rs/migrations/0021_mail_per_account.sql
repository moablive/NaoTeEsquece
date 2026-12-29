-- Regras de remetente e ajustes (IA, resumo diário) passam a valer por caixa, não por usuário.

CREATE TABLE IF NOT EXISTS mail_account_settings (
	account_id varchar(36) PRIMARY KEY REFERENCES mail_accounts(id) ON DELETE CASCADE,
	llm_enabled boolean NOT NULL DEFAULT true,
	digest_enabled boolean NOT NULL DEFAULT true,
	digest_time text NOT NULL DEFAULT '08:30',
	last_digest_on date
);

-- Cada caixa herda os ajustes que o usuário já tinha.
INSERT INTO mail_account_settings (account_id, llm_enabled, digest_enabled, digest_time, last_digest_on)
SELECT a.id, s.llm_enabled, s.digest_enabled, s.digest_time, s.last_digest_on
  FROM mail_accounts a JOIN mail_settings s ON s.user_id = a.user_id
ON CONFLICT (account_id) DO NOTHING;

ALTER TABLE mail_rules ADD COLUMN IF NOT EXISTS account_id varchar(36) REFERENCES mail_accounts(id) ON DELETE CASCADE;

-- Regra antiga (sem caixa) é copiada para todas as caixas do usuário e a original sai.
INSERT INTO mail_rules (id, user_id, kind, match_type, pattern, created_at, account_id)
SELECT gen_random_uuid()::text, r.user_id, r.kind, r.match_type, r.pattern, r.created_at, a.id
  FROM mail_rules r JOIN mail_accounts a ON a.user_id = r.user_id
 WHERE r.account_id IS NULL;
DELETE FROM mail_rules WHERE account_id IS NULL;

ALTER TABLE mail_rules ALTER COLUMN account_id SET NOT NULL;
ALTER TABLE mail_rules DROP CONSTRAINT IF EXISTS mail_rules_unique;
ALTER TABLE mail_rules ADD CONSTRAINT mail_rules_unique UNIQUE (account_id, kind, match_type, pattern);
CREATE INDEX IF NOT EXISTS mail_rules_account_idx ON mail_rules (account_id);
