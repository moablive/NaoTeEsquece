-- Link de "cancelar inscrição" (cabeçalho List-Unsubscribe) de newsletters e listas.
-- `unsubscribe_checked` = já olhamos o cabeçalho desta mensagem (as antigas são lidas uma vez, ao abrir).
alter table mail_messages add column if not exists unsubscribe_url text;
alter table mail_messages add column if not exists unsubscribe_checked boolean not null default false;
