-- Propostas de lançamento financeiro vindas de e-mail (entrada/saída, meio, valor, contraparte).
-- Nada daqui vira transação sozinho: o dono confirma pelo bot do Telegram. Idempotente (IF NOT EXISTS).

CREATE TABLE IF NOT EXISTS mail_money_suggestions (
	id varchar(36) PRIMARY KEY,
	user_id text NOT NULL,
	-- Fica NULL se o dono apagar o e-mail: a proposta aprovada é a prova de origem de uma transação
	-- e não pode sumir junto (por isso SET NULL, não CASCADE).
	message_id varchar(36) REFERENCES mail_messages(id) ON DELETE SET NULL,
	-- Retrato do e-mail na hora da proposta: sobrevive ao apagar da mensagem.
	from_email text NOT NULL DEFAULT '',
	from_name text,
	subject text NOT NULL DEFAULT '',
	account_label text NOT NULL DEFAULT '',
	received_at timestamp,
	-- 'entrada' (dinheiro que chega) | 'saida' (dinheiro que sai)
	direcao text NOT NULL,
	-- 'pix' | 'boleto' | 'cartao_credito' | 'cartao_debito' | 'transferencia' | 'debito_automatico' | 'outro'
	meio text NOT NULL DEFAULT 'outro',
	valor_centavos bigint NOT NULL,
	contraparte text NOT NULL DEFAULT '',
	-- Vencimento (cobrança futura) ou data da movimentação (o que já aconteceu).
	data date,
	ja_ocorreu boolean NOT NULL DEFAULT false,
	descricao text NOT NULL DEFAULT '',
	confidence real NOT NULL DEFAULT 0,
	-- true quando já existe proposta parecida (mesmo valor e direção em poucos dias): o aviso sai
	-- com alerta em vez de ser engolido. Para dinheiro, silêncio é o pior comportamento.
	possivel_duplicata boolean NOT NULL DEFAULT false,
	status text NOT NULL DEFAULT 'pending',
	transaction_id uuid,
	notified_at timestamp,
	-- Tentativas de aviso no Telegram. Com teto (ver MAX_TENTATIVAS_AVISO no bot) para o dono
	-- que bloqueou o bot não gerar erro de minuto em minuto por 30 dias.
	notify_tries integer NOT NULL DEFAULT 0,
	created_at timestamp NOT NULL DEFAULT now(),
	decided_at timestamp,
	CONSTRAINT mail_money_suggestions_message UNIQUE (message_id),
	CONSTRAINT mail_money_suggestions_direcao CHECK (direcao IN ('entrada', 'saida')),
	CONSTRAINT mail_money_suggestions_status CHECK (status IN ('pending', 'approved', 'dismissed', 'expired')),
	CONSTRAINT mail_money_suggestions_meio CHECK (meio IN ('pix', 'boleto', 'cartao_credito', 'cartao_debito', 'transferencia', 'debito_automatico', 'outro')),
	-- Teto de sanidade (R$ 10.000.000,00): barra valor absurdo mesmo se o parser escorregar.
	CONSTRAINT mail_money_suggestions_valor CHECK (valor_centavos > 0 AND valor_centavos <= 1000000000)
);

CREATE INDEX IF NOT EXISTS mail_money_suggestions_user_status_idx
	ON mail_money_suggestions (user_id, status);

-- Rede de segurança contra o MESMO e-mail virando dois avisos. A deduplicação de verdade
-- (banco e loja avisando o mesmo Pix com nomes diferentes) é feita na aplicação, que marca
-- `possivel_duplicata` em vez de engolir o aviso.
CREATE UNIQUE INDEX IF NOT EXISTS mail_money_suggestions_dedupe_idx
	ON mail_money_suggestions (user_id, direcao, valor_centavos, lower(contraparte), COALESCE(data, DATE '1970-01-01'))
	WHERE status = 'pending';

-- Fila do aviso no Telegram: as pendentes ainda não avisadas.
CREATE INDEX IF NOT EXISTS mail_money_suggestions_notify_idx
	ON mail_money_suggestions (created_at)
	WHERE status = 'pending' AND notified_at IS NULL;

-- Busca de proposta parecida (dedupe na aplicação) e varredura das pendentes velhas.
CREATE INDEX IF NOT EXISTS mail_money_suggestions_gemea_idx
	ON mail_money_suggestions (user_id, direcao, valor_centavos, created_at);
