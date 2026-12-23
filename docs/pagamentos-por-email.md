# 💸 Pagamento por e-mail vira lançamento (22/12/2026)

E-mail de movimentação financeira (Pix, boleto, fatura, cartão, TED, débito automático) vira
**proposta** de lançamento e o dono confirma pelo bot do Telegram. **Nada vira transação sozinho.**

| Peça | Onde |
|---|---|
| Extração (regex + 2ª chamada ao Ollama, validação) | `apps/backend-rs/src/mail/money.rs` |
| Gatilho na triagem (janela de 24 h, exige módulo `dinheiro`) | `apps/backend-rs/src/mail/worker.rs` → `propor_dinheiro` |
| Tabela `mail_money_suggestions` | `apps/backend-rs/migrations/0018_mail_money.sql` |
| Rotas do app e do bot | `apps/backend-rs/src/routes/mail.rs` (`/api/mail/money-suggestions*`, `/api/bot/mail/money-suggestions*`) |
| Aviso e botões no Telegram | `apps/bot-rs/src/mail_money.rs` (callback `mm:p|e|d:<id>`, conta `mm:a:<id>:<conta>`) |
| Vínculo conservador de conta/cartão | `apps/backend-rs/src/money/services/vinculo.rs` |
| Categoria de fatura | `apps/backend-rs/src/money/services/categories.rs` → `garantir_categoria_fatura` |

- **Botões**: já aconteceu → `✅ Lançar (pago)` `⏳ Lançar pendente` `🚫 Ignorar`; ainda vai acontecer
  → `✅ Lançar pendente` `💸 Já paguei` `🚫 Ignorar`. Um aviso por proposta, na hora (cron de minuto),
  no máximo 5 por rodada.
- **O lançamento** nasce em `money_transactions` com `receita/despesa` pela direção e categoria
  **`E-mail 📧`** (criada sob demanda). Quem grava é o `inserir()` das rotas de transação (saldo/fatura
  seguem uma regra só).
- **Conta/cartão automático, só quando é inequívoco** (`apps/backend-rs/src/money/services/vinculo.rs`):
  o nome da instituição do e-mail (contraparte, remetente, assunto) é normalizado e comparado **em
  memória** contra as contas do próprio dono. Vincula apenas quando **exatamente uma** conta do tipo
  esperado casa (`cartao_credito` → `credit_card`; Pix/TED/débito → `checking`/`savings`/`cash`;
  boleto é ambíguo de propósito — quem cobra não é quem paga). 0 ou 2+ candidatas → **sem conta**:
  saldo errado é pior do que saldo em branco.
- **Fatura de cartão é pagamento de fatura, não compra**: o financeiro reconhece esse par
  (`ledger::is_fatura_payment_tx` = conta `credit_card` + categoria com `FATURA` no nome), então a
  proposta de fatura entra na categoria **`FATURAS 💳`** (`garantir_categoria_fatura`, reaproveitando
  a categoria de fatura que o dono já usa) e na conta do cartão. Pendente **não mexe em saldo**; ao
  marcar pago, a dívida do cartão **cai** — era o contrário quando a fatura caía em `E-mail 📧` (virava
  compra e aumentava a dívida).
  - *Decisão documentada*: a fatura que chega **já paga** (`✅ Lançar (pago)`) entra **sem conta**. O
    módulo exige comprovante para pagamento de fatura (`receipt_required_for_fatura_payment`) e um
    clique no Telegram não tem como anexar um; a baixa de verdade (com os dois lados — saída da conta
    e receita no cartão) é feita na aba **Dinheiro** (`pay-invoice` / `link-invoice-payment`).
  - *Limite conhecido*: com conta = cartão, este lançamento é o lado do cartão. De qual conta saiu o
    dinheiro só fica registrado se o dono usar o fluxo de pagamento de fatura da aba Dinheiro — por
    isso a tela **Cartões** recusa vincular este lançamento a uma fatura (`transaction_belongs_to_the_card`).
- **Contraparte na descrição**: `[E-mail] <descrição> · <contraparte> · <meio>` (o nome da conta
  casada tem preferência, e nada é repetido se a descrição já disser o nome).
- **Sem conta não é lançamento órfão**: depois de lançar, o bot oferece **as contas do dono em
  botões** (`mm:a:<proposta>:<8 do id da conta>`, 46 bytes — cabe nos 64 do Telegram; o backend
  resolve o prefixo entre as contas **daquele** dono e exige que case com uma só). O lançamento
  aparece no calendário, nas listas e nos vencimentos de qualquer jeito, com selo **🏦 sem conta** na
  aba Dinheiro. A rota `POST /api/bot/mail/money-suggestions/{id}/account` só vincula lançamento que
  **ainda está sem conta** (409 `ja_tem_conta` no segundo clique) e nunca troca conta já escolhida.
- **Anti-injeção**: o e-mail continua sendo dado não confiável — SYSTEM anti-injeção, `clean_label`,
  enum fechado, valor > 0 e ≤ R$ 10.000.000, data plausível e **o valor tem de aparecer no texto do
  e-mail** (`valor_confere`), senão a proposta é descartada.
- **Sem enxurrada**: só e-mail recebido nas últimas **24 h** (`DINHEIRO_JANELA_HORAS`) vira proposta,
  então o histórico antigo não dispara avisos no deploy. As sugestões de tarefa antigas não migram.
- **Dedupe em duas camadas**: o índice único parcial
  `(user_id, direcao, valor_centavos, lower(contraparte), data) WHERE status='pending'` pega o mesmo
  e-mail chegando duas vezes. Banco e loja avisando o mesmo Pix com nomes diferentes é pego na
  aplicação (mesmo valor + direção, pendente ou aprovada nos últimos 3 dias, data com ±3 dias de
  folga, contraparte ignorada) — e **não some**: a proposta sai marcada `possivelDuplicata` e o aviso
  no Telegram diz “⚠️ Parece repetida”. Para dinheiro, silêncio é o pior comportamento.
- **Auditoria**: a proposta guarda o retrato do e-mail (remetente, assunto, caixa, data) e
  `message_id` é `ON DELETE SET NULL` — apagar o e-mail não leva junto a prova de origem do lançamento.
- **Pendente esquecida vira `expired`** em 30 dias (`DINHEIRO_EXPIRA_DIAS`): nada é lançado, só para
  de segurar a mensagem contra a retenção e de ocupar a chave de dedupe.
- **Aviso não se perde**: o `notified_at` é reivindicado antes de enviar (um aviso só), e devolvido
  para a fila se o Telegram falhar.
- **Autorização**: o bot só repassa o clique. A rota `/api/bot/mail/money-suggestions/{id}/{approve,dismiss}`
  usa `BotKey` (`x-api-key`) + `telegramId` → dono resolvido no banco; sem `x-user-id` legado. A aprovação
  exige os módulos `email` **e** `dinheiro`, e só age sobre proposta `pending` (409 no segundo clique).
- **Revisado em 22/12/2026** (🧭 Tech Lead + 🛡️ SEC + `awlsec-guardrail`), com as correções já aplicadas:
  - a **marca de fatura vale desde a aprovação**, mesmo sem cartão casado e mesmo já paga — se a
    categoria ficasse em `E-mail 📧`, escolher o cartão depois faria a baixa virar **compra** e somar
    a dívida em vez de abatê-la (erro de duas vezes o valor);
  - conta/saldo/fatura do “escolher a conta” passam por `services::transacoes::definir_conta`, o
    mesmo caminho das rotas de transação — nada de regra de saldo duplicada; e a checagem de fatura
    roda **dentro da transação aberta** (`eh_pagamento_fatura`), sem pegar outra conexão do pool com
    locks na mão;
  - casamento de nome é **igualdade ou começo de palavra**, nunca “um contém o outro” (antes `Pago`
    casava `mercadopago`, e `C6`/`BB`/`XP` nunca casavam);
  - Pix/TED/débito aceita o conjunto `checking`+`savings`+`cash` (carteira digital costuma estar como
    `cash`), ainda exigindo **uma só** conta em todo o conjunto;
  - `prefixo_de_conta` só aceita hexadecimal (8..32): `%`, `_`, aspas e texto são recusados antes do
    banco, e o `LIKE` é parametrizado e preso ao `loginhub_id` do dono;
  - o vínculo feito pelo bot fica no log (`proposta`, `transacao`, `conta`) — dinheiro do dono merece
    rastro.
- **Pendente**: não há tela no app (a lista `/api/mail/money-suggestions` existe, sem UI) nem botão
  `✏️` para corrigir valor/data no Telegram — o ajuste fino é na aba **Dinheiro**.

## 📅 Onde o lançamento aparece (queixa de 22/12/2026)

> “não está mostrando no calendário no dia do lançamento”

**Causa**: o dado estava certo no banco e a rota também — o **front** buscava a camada Dinheiro do
calendário **uma única vez**, no `onMounted`. Com a PWA aberta, confirmar o lançamento pelo Telegram
não mudava nada na tela até recarregar o app.

**Correção** (`apps/frontend/src/components/CalendarView.vue`): a camada é refeita ao voltar o
foco/visibilidade (`visibilitychange` + `focus`), em intervalo leve de 60 s enquanto a aba está
visível, e quando o próprio app lança algo (`transaction-created`).

**Qual data vai no calendário** (decidido e fixado):

| Caso | Data usada |
|---|---|
| Cobrança futura (fatura, boleto, assinatura) | **o vencimento** que o e-mail informa |
| Movimento que já aconteceu (Pix, débito, compra) | **a data do movimento** |

O dia em que o dono clicou no botão **não** entra: conta a pagar se procura pelo vencimento. A hora
é meio-dia UTC (09:00 em São Paulo) só para a data não escorregar um dia na tela.

Onde mais o lançamento tem de aparecer — tudo conferido, nenhum filtro de conta/empresa/categoria
escondendo nada:

| Lugar | Situação |
|---|---|
| `/integrations/moneyapp/calendar` (`money/routes/calendar.rs → itens_periodo`) | já incluía; sem filtro de conta/empresa |
| Calendário da PWA | **corrigido** (refetch; antes só no `onMounted`) |
| Aba Dinheiro → lista de lançamentos | aparece; ganhou selo **🏦 sem conta** e **📧 e-mail** |
| Aba Dinheiro → “Próximos vencimentos” | **corrigido**: pendência **vencida** continua na lista (antes a janela começava no dia 1º do mês e escondia atraso de mês passado) |
| Bot, aviso das 08:00 (`apps/bot-rs/src/money/cron.rs`) | **novo bloco 🔴 Vencidos** (pendente com data passada, até 60 dias, 10 itens) — antes só olhava de hoje para a frente |
| Feed `.ics` exportado (`apps/backend-rs/src/calendar/export.rs`) | **novo**, mas **opt-in**: a camada Dinheiro entra como evento de **dia inteiro** (`DTSTART;VALUE=DATE`), inclusive lançamento sem conta |

> **Por que o feed `.ics` é opt-in** (revisão 🧭 Tech Lead + 🛡️ SEC): `/api/feed/<token>.ics` é
> **público por token** e nasceu só com tarefas. Exportar valor, descrição, categoria e conta para
> Google/Apple sem o dono pedir seria entregar o extrato a terceiros. Então: migration
> `0019_ics_export_money.sql` cria `user_prefs.ics_export_money` **default `false`** (ninguém é
> ligado na migração) e a camada ainda exige o módulo `dinheiro`. A resposta vai com
> `Cache-Control: private, no-store` e `Referrer-Policy: no-referrer`. Teto de **1000** lançamentos
> por feed (trunca em silêncio — se um dia encostar, paginar).

## 🩹 Conserto do primeiro lançamento (feito em 22/12/2026)

`scripts/corrigir-lancamento-email-20261222.sql` — a fatura do Mercado Pago aprovada antes do vínculo
existir. Só `UPDATE` em uma linha (nada apagado), idempotente, com antes/depois impressos:

| | antes | depois |
|---|---|---|
| descrição | `[E-mail] Fatura de cartão de crédito vencida · Cartão de crédito` | `[E-mail] Fatura de cartão de crédito vencida · Mercado Pago · Cartão de crédito` |
| categoria | `E-mail 📧` | `FATURAS 💳` |
| conta | *(nenhuma)* | `Mercado Pago` (cartão `ec51ea3e…`) |
| status | `pending` | `pending` *(não mexido: quem decide pagar é o dono)* |
| saldo do cartão | `500.00` | `500.00` *(pendente não mexe em saldo)* |

```bash
# testes (inclui os que precisam de Postgres)
# Postgres descartável para os testes marcados #[ignore]:
docker run -d --rm --name ntepg_test -e POSTGRES_PASSWORD=test -e POSTGRES_USER=test \
  -e POSTGRES_DB=test -p 55432:5432 postgres:16-alpine
cd apps/backend-rs && DATABASE_URL='postgres://test:test@127.0.0.1:55432/test' \
  cargo test -- --include-ignored --test-threads=1   # 1 thread: sqlx::test cria/derruba bases
cd apps/bot-rs && cargo test
cd apps/frontend && pnpm run build
```
