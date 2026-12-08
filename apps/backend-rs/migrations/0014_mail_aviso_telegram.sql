-- Aviso de e-mail novo no Telegram: carimba o que já foi avisado. O que já existe agora conta como avisado,
-- para o bot não despejar a caixa inteira de uma vez na primeira rodada.
alter table mail_messages add column if not exists tg_notified_at timestamptz;
update mail_messages set tg_notified_at = now() where tg_notified_at is null;
