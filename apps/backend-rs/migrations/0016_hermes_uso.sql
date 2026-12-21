-- Uso do Hermes pelo app (fase 1 do plano docs/estudos/hermes-no-naoteesquece.md): só contagem de tokens, nunca o
-- conteúdo das conversas, que mora no perfil naoteesquece do Hermes. Idempotente.
CREATE TABLE IF NOT EXISTS hermes_uso (
	id bigserial PRIMARY KEY,
	user_id varchar(50) NOT NULL,
	sessao text,
	prompt_tokens integer NOT NULL DEFAULT 0,
	completion_tokens integer NOT NULL DEFAULT 0,
	criado_em timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS hermes_uso_user_criado_idx ON hermes_uso (user_id, criado_em);
