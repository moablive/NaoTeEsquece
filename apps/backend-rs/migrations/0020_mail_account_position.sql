-- Ordem das caixas de e-mail escolhida pela pessoa (Contas e ajustes). Idempotente.
ALTER TABLE mail_accounts ADD COLUMN IF NOT EXISTS position integer NOT NULL DEFAULT 0;
-- Quem ainda não ordenou (tudo em 0) mantém a ordem de cadastro.
UPDATE mail_accounts a SET position = r.n
  FROM (SELECT id, row_number() OVER (PARTITION BY user_id ORDER BY created_at) AS n FROM mail_accounts) r
 WHERE a.id = r.id AND a.position = 0;
