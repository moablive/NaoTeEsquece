-- A ordem das caixas (position) passa a ir para os aparelhos: antes o gatilho de sincronização ignorava a coluna,
-- então reordenar em Ajustes não chegava à cópia local e a barra do e-mail seguia a ordem de cadastro. Idempotente.
DROP TRIGGER IF EXISTS sync_log_upd ON mail_accounts;
CREATE TRIGGER sync_log_upd AFTER UPDATE ON mail_accounts
	FOR EACH ROW WHEN ((OLD.label, OLD.enabled, OLD.status, OLD.last_error, OLD.sync_days, OLD.position)
		IS DISTINCT FROM (NEW.label, NEW.enabled, NEW.status, NEW.last_error, NEW.sync_days, NEW.position))
	EXECUTE FUNCTION sync_log_registrar('user_id', 'id');

-- Os aparelhos já têm as caixas sem o campo: reenvia todas uma vez para ele chegar.
INSERT INTO sync_log (user_id, tabela, linha_id, op)
SELECT user_id, 'mail_accounts', id, 'upsert' FROM mail_accounts;
