-- Sincronização incremental com os aparelhos: cada mudança nas tabelas sincronizáveis vira uma linha em
-- sync_log (seq = cursor do aparelho). O aviso "mudou" sai por LISTEN/NOTIFY para o /sync/stream.
-- Idempotente, como as demais.

CREATE TABLE IF NOT EXISTS sync_log (
	seq bigserial PRIMARY KEY,
	user_id varchar(50) NOT NULL,
	tabela text NOT NULL,
	linha_id text NOT NULL,
	op text NOT NULL,
	criado_em timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS sync_log_user_seq_idx ON sync_log (user_id, seq);
CREATE INDEX IF NOT EXISTS sync_log_criado_idx ON sync_log (criado_em);

-- Maior seq já podada: aparelho com cursor abaixo disso perdeu mudanças e refaz a sincronização inteira (410).
CREATE TABLE IF NOT EXISTS sync_meta (
	chave text PRIMARY KEY,
	valor bigint NOT NULL
);
INSERT INTO sync_meta (chave, valor) VALUES ('piso', 0) ON CONFLICT DO NOTHING;

-- Respostas já dadas a escritas reenviadas pelo aparelho (cabeçalho X-Op-Id): reenviar não duplica nada.
CREATE TABLE IF NOT EXISTS sync_ops (
	user_id varchar(50) NOT NULL,
	op_id text NOT NULL,
	status integer NOT NULL,
	corpo text NOT NULL DEFAULT '',
	criado_em timestamptz NOT NULL DEFAULT now(),
	PRIMARY KEY (user_id, op_id)
);
CREATE INDEX IF NOT EXISTS sync_ops_criado_idx ON sync_ops (criado_em);

-- TG_ARGV[0] = coluna do dono, TG_ARGV[1] = coluna do id.
CREATE OR REPLACE FUNCTION sync_log_registrar() RETURNS trigger AS $$
DECLARE
	linha jsonb;
	dono text;
	rid text;
BEGIN
	IF TG_OP = 'DELETE' THEN linha := to_jsonb(OLD); ELSE linha := to_jsonb(NEW); END IF;
	dono := linha ->> TG_ARGV[0];
	rid := linha ->> TG_ARGV[1];
	IF dono IS NULL OR rid IS NULL THEN RETURN NULL; END IF;
	INSERT INTO sync_log (user_id, tabela, linha_id, op)
	VALUES (dono, TG_TABLE_NAME, rid, CASE WHEN TG_OP = 'DELETE' THEN 'delete' ELSE 'upsert' END);
	PERFORM pg_notify('sync', dono);
	RETURN NULL;
END;
$$ LANGUAGE plpgsql;

-- Tabelas inteiras: qualquer mudança conta.
DO $$
DECLARE t text;
BEGIN
	FOREACH t IN ARRAY ARRAY['tasks', 'task_groups', 'notes', 'note_folders', 'note_workspaces'] LOOP
		EXECUTE format('DROP TRIGGER IF EXISTS sync_log_trg ON %I', t);
		EXECUTE format(
			'CREATE TRIGGER sync_log_trg AFTER INSERT OR UPDATE OR DELETE ON %I FOR EACH ROW EXECUTE FUNCTION sync_log_registrar(%L, %L)',
			t, 'user_id', 'id');
	END LOOP;
END $$;

-- Contas de e-mail: o carimbo de última sincronização muda a cada ciclo e não é novidade para o aparelho.
DROP TRIGGER IF EXISTS sync_log_ins_del ON mail_accounts;
CREATE TRIGGER sync_log_ins_del AFTER INSERT OR DELETE ON mail_accounts
	FOR EACH ROW EXECUTE FUNCTION sync_log_registrar('user_id', 'id');
DROP TRIGGER IF EXISTS sync_log_upd ON mail_accounts;
CREATE TRIGGER sync_log_upd AFTER UPDATE ON mail_accounts
	FOR EACH ROW WHEN ((OLD.label, OLD.enabled, OLD.status, OLD.last_error, OLD.sync_days)
		IS DISTINCT FROM (NEW.label, NEW.enabled, NEW.status, NEW.last_error, NEW.sync_days))
	EXECUTE FUNCTION sync_log_registrar('user_id', 'id');

-- Mensagens: só o que aparece na lista (leitura, categoria, pasta); o resto (triagem, aviso) não acorda aparelho.
DROP TRIGGER IF EXISTS sync_log_ins_del ON mail_messages;
CREATE TRIGGER sync_log_ins_del AFTER INSERT OR DELETE ON mail_messages
	FOR EACH ROW EXECUTE FUNCTION sync_log_registrar('user_id', 'id');
DROP TRIGGER IF EXISTS sync_log_upd ON mail_messages;
CREATE TRIGGER sync_log_upd AFTER UPDATE ON mail_messages
	FOR EACH ROW WHEN ((OLD.is_read, OLD.category, OLD.folder, OLD.subject, OLD.snippet)
		IS DISTINCT FROM (NEW.is_read, NEW.category, NEW.folder, NEW.subject, NEW.snippet))
	EXECUTE FUNCTION sync_log_registrar('user_id', 'id');
