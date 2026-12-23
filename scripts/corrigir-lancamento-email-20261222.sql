-- Conserta o primeiro lançamento que nasceu de e-mail (22/12/2026), antes do vínculo automático
-- existir: a fatura do cartão Mercado Pago entrou SEM conta e na categoria "E-mail 📧", o que a
-- faria virar compra no cartão (aumentando a dívida) em vez de pagamento de fatura.
--
-- O que muda: conta = cartão Mercado Pago, categoria = FATURAS 💳, contraparte na descrição.
-- O que NÃO muda: status segue 'pending' (quem decide pagar é o dono) e, por ser pendente, nenhum
-- saldo é tocado. Nada é apagado: só UPDATE em uma linha, com o antes e o depois registrados.
--
-- Como rodar (idempotente — rodar duas vezes não muda nada na segunda):
--   docker exec -i server_db_postgres psql -U admin_root -d naoteesquece \
--     -v ON_ERROR_STOP=1 -f - < scripts/corrigir-lancamento-email-20261222.sql

begin;

-- ── antes ───────────────────────────────────────────────────────────────────
select 'ANTES' as quando, t.id, t.description, t.amount::text, t.status::text,
       t.occurred_at, c.name as categoria, t.account_id, a.name as conta, t.invoice_card_id
  from money_transactions t
  join money_categories c on c.id = t.category_id
  left join money_accounts a on a.id = t.account_id
 where t.id = '43c333e0-1980-4c9e-ac0d-1d46a14f09cf';

-- ── correção ────────────────────────────────────────────────────────────────
-- A conta e a categoria são buscadas por nome/tipo DO PRÓPRIO DONO (loginhub 95): nada de id
-- chumbado de outro ambiente, e nada acontece se a conta/categoria não existir.
update money_transactions t
   set account_id  = (select a.id from money_accounts a
                       where a.loginhub_id = t.loginhub_id and a.type = 'credit_card'
                         and a.name = 'Mercado Pago' order by a.created_at, a.id limit 1),
       category_id = coalesce((select c.id from money_categories c
                                where c.loginhub_id = t.loginhub_id and c.type = 'expense'
                                  and upper(c.name) like '%FATURA%'
                                order by c.created_at, c.id limit 1), t.category_id),
       description = '[E-mail] Fatura de cartão de crédito vencida · Mercado Pago · Cartão de crédito',
       updated_at  = now()
 where t.id = '43c333e0-1980-4c9e-ac0d-1d46a14f09cf'
   and t.loginhub_id = 95
   and t.account_id is null          -- só o estado antigo; rodar de novo não mexe
   and t.status = 'pending'          -- lançamento pago teria saldo a corrigir junto: não é o caso
   and exists (select 1 from money_accounts a
                where a.loginhub_id = t.loginhub_id and a.type = 'credit_card' and a.name = 'Mercado Pago');

-- ── depois ──────────────────────────────────────────────────────────────────
select 'DEPOIS' as quando, t.id, t.description, t.amount::text, t.status::text,
       t.occurred_at, c.name as categoria, t.account_id, a.name as conta, t.invoice_card_id
  from money_transactions t
  join money_categories c on c.id = t.category_id
  left join money_accounts a on a.id = t.account_id
 where t.id = '43c333e0-1980-4c9e-ac0d-1d46a14f09cf';

-- Conferência: o saldo do cartão não pode ter mudado (o lançamento segue pendente).
select 'SALDO DO CARTAO' as quando, a.name, a.current_balance::text
  from money_accounts a
 where a.loginhub_id = 95 and a.type = 'credit_card' and a.name = 'Mercado Pago';

commit;
