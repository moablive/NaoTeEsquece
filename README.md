<p align="center">
  <img src="https://img.shields.io/badge/✅_TodoAPP-Gerenciador_de_Tarefas-5b8cff?style=for-the-badge&labelColor=0b0f17" alt="TodoAPP" />
</p>

<p align="center">
  <strong>PWA moderna de gerenciamento de tarefas pessoais</strong><br/>
  Dashboard em dark mode · Grupos · Agendamento · Flags · Urgência
</p>

<p align="center">
  <img src="https://img.shields.io/badge/version-0.1.0-5b8cff?style=flat-square&labelColor=11151f" alt="Version" />
  <img src="https://img.shields.io/badge/node-%3E%3D20.10-22c55e?style=flat-square&logo=nodedotjs&labelColor=11151f" alt="Node" />
  <img src="https://img.shields.io/badge/pnpm-%3E%3D9.0-f69220?style=flat-square&logo=pnpm&labelColor=11151f" alt="pnpm" />
  <img src="https://img.shields.io/badge/license-private-7a8499?style=flat-square&labelColor=11151f" alt="License" />
  <img src="https://img.shields.io/badge/deploy-docker-2496ED?style=flat-square&logo=docker&labelColor=11151f" alt="Docker" />
</p>

---

## 🛠️ Tech Stack

<p align="center">
  <a href="https://skillicons.dev">
    <img src="https://skillicons.dev/icons?i=vue,ts,tailwind,vite,pinia,express,nodejs,postgres,docker,nginx,cloudflare&perline=11&theme=dark" alt="Tech Stack" />
  </a>
</p>

<table align="center">
<tr>
<td align="center"><strong>Frontend</strong></td>
<td align="center"><strong>Backend</strong></td>
<td align="center"><strong>Infra</strong></td>
</tr>
<tr>
<td align="center">
  <img src="https://skillicons.dev/icons?i=vue,ts,tailwind,vite,pinia&perline=5&theme=dark" alt="Frontend" />
</td>
<td align="center">
  <img src="https://skillicons.dev/icons?i=nodejs,express,postgres&perline=3&theme=dark" alt="Backend" />
</td>
<td align="center">
  <img src="https://skillicons.dev/icons?i=docker,nginx,cloudflare&perline=3&theme=dark" alt="Infra" />
</td>
</tr>
</table>

---

## ✨ Funcionalidades

<table>
<tr>
<td width="50%">

### 📋 Tarefas
CRUD completo de tarefas com descrição, agendamento (`scheduledAt`), marcação como **concluída**, **flagged** (destaque) e **urgente**. Filtros inteligentes por: Hoje, Agendadas, Todas, Flagged, Urgentes e Concluídas. Reordenação livre de tarefas via **Drag-and-Drop**.

### 📂 Grupos
Organize suas tarefas em grupos personalizados (ex: Trabalho, Pessoal, Estudos). Cada grupo possui sua própria cor e ícone para fácil identificação, exibe a contagem de tarefas pendentes na sidebar e suporta **exclusão via modal confirmado** (sem uso do `confirm()` nativo do browser).

</td>
<td width="50%">

### 📅 Agendamento & Recorrência
Agende tarefas com data, horário de início e **fim (duração)**, e **recorrência** (diária, **dias úteis seg–sex**, semanal, mensal, anual). No calendário o bloco do evento tem altura proporcional à duração. O filtro **Hoje** mostra apenas o que precisa ser feito no dia atual. **Eventos que cruzam a meia-noite são divididos automaticamente**, renderizando os blocos em seus dias correspondentes.

### 🔐 Autenticação
Autenticação centralizada via **LoginHUB** (IDP, `app_id 4`). JWT Bearer token com auth guard em todas as rotas protegidas. Inclui fluxo inteligente para troca obrigatória de senha no primeiro acesso (`requirePasswordChange`).

</td>
</tr>
<tr>
<td width="50%">

### 🗓️ Views: Lista, Calendário e Kanban
Seletor de visualização no Dashboard (`Ctrl+⇧1` Lista, `Ctrl+⇧2` Calendário, `Ctrl+⇧3` Kanban). O **Calendário** (Dia/Semana/Mês, tela cheia) mostra tarefas, ocorrências de recorrência e — opcionalmente — os **lançamentos do MoneyAPP** (toggle).

O **Kanban** é um **quadro central de demandas**, com três colunas **fixas** — 🔴 Alto · 🟡 Médio · 🟢 Baixo — que não crescem quando você cria uma lista.

A origem das tarefas é a **própria sidebar do app**, que agora **expande**: cada lista tem uma setinha que abre as tarefas pendentes dela ali mesmo, e dali você arrasta para uma coluna (ou, sem arrastar, clica numa das três bolinhas coloridas que aparecem no item). O `✕` do cartão tira do quadro. Nada de uma segunda lista de listas dentro do quadro: ela seria esta sidebar repetida ao lado dela mesma.

**Como saber que a demanda está no quadro**, sem abrir o Kanban — o selo ◫ com a cor do nível aparece em quatro lugares:

| Onde | Indicador |
| --- | --- |
| **Lista** (visão principal) | selo `◫ Alto/Médio/Baixo` ao lado do título, **sempre visível** (não é hover) |
| **Sidebar**, lista expandida | a linha se tinge do nível, com barrinha colorida à esquerda e o selo no fim do texto |
| **Sidebar**, linha da lista | pílula `◫ N` com um ponto por nível presente — quantas daquela lista estão no quadro |
| **Detalhes da tarefa** | linha própria com os três níveis; clicar no nível aceso **tira** do quadro |

**A tarefa nunca muda de lista** — ela continua em Astral Wave ou Sul Alimentos, e leva no cartão um chip com a cor e o nome da lista de origem, que é o que permite misturar demandas de projetos diferentes na mesma coluna. Também tem estrela, chip de data (vermelho quando atrasada), ordenação por coluna (minha ordem/data/destaque), *Esvaziar a coluna* (devolve tudo para as listas, não apaga) e concluídas recolhidas no rodapé.

Quem guarda o vínculo é **`tasks.kanban_column`** (`null` = fora do quadro). É um campo **separado de `priority`** de propósito: `priority` tem default `low` e vale para toda tarefa — usá-lo como coluna jogaria as ~260 tarefas dentro do quadro no primeiro acesso, sem como tirá-las. Quais listas ficam abertas na sidebar é estado local (`localStorage`), por aparelho.

### 🔔 Lembretes & Web Push
Lembretes configuráveis por usuário (`no horário`, `30 min antes`, `7 dias antes`) com canais independentes: **Telegram** (via bot) e **Web Push** (VAPID + Service Worker). Rotinas diárias do bot às 08h/09h/13h. **Nome de exibição** customizável — como o bot te chama nas mensagens (fallback "Patrão").

</td>
<td width="50%">

### 🤖 Bot do Telegram
Wizards de adicionar/concluir/remover tarefas e grupos, transcrição de **voz** (Groq) e login vinculado ao LoginHub (LOGIN_WIZARD grava `user_settings.telegram_id` e migra os dados do namespace provisório).

### 🎤 Reunião por áudio (`/reuniao`)
Botão **🎤 Reunião por Áudio** no menu: você fala "reunião com o contador amanhã às 15 horas, uma hora e meia" e o bot mostra o que entendeu — título, dia da semana, início, fim, duração e lista — **antes** de gravar, com *Agendar · Gravar de novo · Cancelar*. Confirmado, entra no calendário com `duration_minutes` de verdade (reunião tem fim; tarefa não tinha).

O horário vai para o banco **convertido em UTC** (`paredeParaInstante` + `carimboUtc`): a coluna guarda instante, não hora de parede — ver a linha de Timestamps nas Convenções. Gravar 16:00 cru fazia a reunião nascer 13:00 no calendário.

Fala → **Whisper `large-v3-turbo`** (Groq) → **OmniRoute** → compromisso. Desde 07/10/2026 o texto sai do OmniRoute (API compatível com OpenAI, `/chat/completions`, modelo escolhido pelo roteador — `auto/best-fast` por padrão), não mais do Ollama local; `OMNIROUTE_URL` e `OMNIROUTE_API_KEY` vêm do `shared.env`. O arquivo `vendor/ai/ollama.ts` mantém o nome por herança, e tira a cerca ` ```json ` que o OmniRoute às vezes põe em volta do JSON. A IA **não calcula data**: ela só classifica o que ouviu (`hoje`, `amanha`, `dia_da_semana` + `semanaQueVem`, `hora`, `horaFim`) e quem faz a conta do calendário é o `resolverQuando` em `apps/bot-rs/src/tempo.rs`. Pedindo a data pronta, o `qwen2.5vl:7b` (o modelo da época do Ollama) devolvia para "sexta-feira" um 15/09 e um 22/09 em rodadas diferentes — **as duas, terças**. Classificar ele acerta; contar, não. O resolvedor também tolera o que o modelo inventa (rótulo fora da lista, data em `DD/MM/YYYY`).

### 🔗 Financeiro no calendário (ex-MoneyAPP)
Lançamentos financeiros do **MoneyAPP** aparecem no calendário com o **logo do Money** (toggle "MoneyAPP"): clique abre a modal **Detalhes da Transação** (valor, categoria, status e **comprovante** — imagem/PDF via proxy), vários lançamentos no mesmo dia viram um chip **"N lançamentos"** com modal de lista e total do dia. As tarefas do TodoAPP aparecem no dashboard do Money. Ver a seção [Integração com MoneyAPP](#-integração-com-moneyapp).

### 🔗 Integração Astral Wave
A agenda de lançamentos da **Astral Wave Label** aparece no calendário com o **logo do selo** (toggle "Astral Wave"): clique abre modal **Detalhes do Lançamento** (obra, artista, data, formato e status), vários releases no mesmo dia viram um chip **"N lançamentos"** com modal de lista. Data já fechada sai como **Agendado**; pedido de DJ ainda sem aval da label sai como **Solicitado**, em âmbar. Ver a seção [Integração com Astral Wave](#-integração-com-astral-wave).

</td>
</tr>
</table>

### 🎨 Destaques de UX

<p align="center">

🌙 **Dark Mode Premium** &nbsp;·&nbsp;
⚡ **Filtros Inteligentes** &nbsp;·&nbsp;
📱 **PWA Instalável** &nbsp;·&nbsp;
🎯 **Empty States com CTAs** &nbsp;·&nbsp;
✨ **Micro-animações** &nbsp;·&nbsp;
🪟 **Modais Customizados em Vue**

</p>

---

## 🏗️ Arquitetura

```
todoapp/
├── 📂 apps/
│   ├── 📂 bot-rs/                # Telegram Bot em Rust (teloxide)
│   │   ├── 📂 src/
│   │   └── Dockerfile
│   ├── 📂 frontend/              # Vue 3 PWA
│   │   ├── 📂 src/
│   │   │   ├── 📂 api/           # Cliente HTTP (wrapper do api-client)
│   │   │   ├── 📂 components/    # Componentes reutilizáveis
│   │   │   │   ├── AppShell.vue          # Layout principal (sidebar + content)
│   │   │   │   ├── EmptyState.vue        # Estado vazio com CTA
│   │   │   │   └── dashboard/            # KPIs, Upcoming, etc.
│   │   │   ├── 📂 composables/   # Composables (useConfirmDialog, etc.)
│   │   │   ├── 📂 api-client/    # Cliente HTTP da API (era packages/api-client)
│   │   │   ├── 📂 models/        # Zod schemas e tipos TypeScript (era packages/models)
│   │   │   ├── 📂 stores/        # Pinia stores
│   │   │   │   ├── auth.ts               # Autenticação + JWT
│   │   │   │   └── tasks.ts              # CRUD tarefas + filtros
│   │   │   ├── 📂 styles/        # CSS global + design tokens
│   │   │   ├── 📂 views/         # Páginas (1 por rota)
│   │   │   ├── App.vue           # Root + route transitions
│   │   │   ├── main.ts           # Entrypoint
│   │   │   └── router.ts         # Vue Router + auth guard
│   │   └── Dockerfile
│   │
│   └── 📂 backend-rs/            # API em Rust (axum + sqlx)
│       ├── 📂 src/
│       │   ├── 📂 routes/        # Endpoints REST agrupados por domínio
│       │   ├── auth.rs           # JWT do LoginHUB
│       │   └── main.rs           # HTTP server entrypoint
│       ├── 📂 migrations/        # SQL aplicado na subida
│       └── Dockerfile
│
├── .env                          # Variáveis de ambiente consolidadas (Backend, Frontend e Bot)
├── docker-compose.yml            # 3 serviços (backend, frontend e bot)
├── pnpm-workspace.yaml
└── tsconfig.base.json
```

### Topologia Docker

```mermaid
flowchart LR
  subgraph Client
    PWA["🖥️ Vue 3 PWA<br/>Vite + Pinia + Tailwind"]
  end

  subgraph awl_network["🐳 Docker · awl_network"]
    NGINX["nginx<br/>todoapp_frontend:80"]
    API["Rust · axum + sqlx<br/>todoapp_backend:3000"]
    BOT["Telegram Bot<br/>@naoteesquece_bot"]
    PG["PostgreSQL<br/>server_db_postgres:5432<br/>database 'todo_bot'"]
  end

  PWA -- "HTTPS" --> NGINX
  NGINX -- "/api/*" --> API
  API -- "pg" --> PG
  BOT -- "pg" --> PG
```

> [!NOTE]
> O PostgreSQL é um **container externo compartilhado** (`server_db_postgres`). O Não Te Esquece (ex-TodoAPP) usa um **database dedicado** `naoteesquece` (era `todoapp` até 09/12/2026) para isolar de outras aplicações na mesma instância.

---

## 📦 Modelo de Dados

```mermaid
erDiagram
  user_settings {
    int loginhub_id PK
    varchar telegram_id UK
  }
  user_integrations {
    varchar telegram_id PK
    int app_id PK
    int app_user_id
    timestamptz created_at
  }
  user_prefs {
    varchar user_id PK
    jsonb kanban_lists
    boolean show_moneyapp_events
    boolean show_astralwave_events
    timestamptz updated_at
  }
  reminder_settings {
    varchar user_id PK
    boolean remind_at_time
    boolean remind_30min
    boolean remind_7days
    boolean notify_telegram
    boolean notify_push
    varchar display_name
  }
  push_subscriptions {
    varchar user_id
    text endpoint PK
    text keys
  }
  task_groups {
    varchar id PK
    varchar user_id
    varchar name
    varchar color
    varchar icon
    timestamptz created_at
  }
  tasks {
    varchar id PK
    varchar user_id
    text description
    text details
    timestamp scheduled_at
    timestamp created_at
    varchar group_id FK
    timestamp completed_at
    boolean is_flagged
    boolean is_urgent
    varchar priority
    varchar kanban_column
    varchar recurrence
    int duration_minutes
    int order
  }
  task_groups ||--o{ tasks : contains
```

### Convenções

| Convenção | Detalhe |
| --------- | ------- |
| 🔑 PKs | `varchar(36)` (UUID gerado no app; tasks usam UUID curto de 8 chars) |
| 👤 Identidade | `user_id` das tabelas de dados = **`telegramId`** (ou `String(loginhubId)` enquanto o Telegram não é vinculado — o LOGIN_WIZARD do bot migra o namespace) |
| 🕒 Timestamps | **Cuidado, há dois casos.** As tabelas de configuração usam `timestamptz`; mas `tasks.scheduled_at`, `created_at` e `completed_at` são **`timestamp` SEM fuso**, e o que guardam é o **instante em UTC** — o front lê como UTC e desenha em `America/Sao_Paulo`. Medido em 17/09/2026 contra a mesma tela, com três gravadores independentes (web, sync `.ics` e bot): banco `16:00` → calendário `13:00`; `20:00` → `17:00`; `21:00` → `18:00`. Quem escrever hora de parede aí dentro cria um compromisso 3h adiantado. Ver `apps/bot-rs/src/tempo.rs` |
| 🗑️ Soft delete | **Não usado.** Hard deletes com FK cascades/set null |
| 🔁 Recorrência | `tasks.recurrence` (`daily`/`weekdays`/`weekly`/`monthly`/`yearly`/`null`); `scheduled_at` = primeira ocorrência, as demais são expandidas em runtime (frontend e bot). `weekdays` = seg–sex, nunca gera ocorrência em fim de semana |
| ⏱️ Duração | `tasks.duration_minutes` (`null` = 1h visual no calendário); definida na modal pelo horário de fim, cruza a meia-noite se fim < início |

---

## 🔌 API Endpoints

> Todos sob `/api` · Auth via `Authorization: Bearer <jwt>`

| Grupo | Método | Path | Notas |
| ----- | ------ | ---- | ----- |
| 🔐 **Auth** | `POST` | `/api/auth/login` | Proxy para o LoginHUB (`app_id 4`) · retorna `{ token }` |
| 👤 **User** | `GET`/`PATCH` | `/api/user/me` | Dados/ajustes do usuário |
| 📋 **Tasks** | `GET` | `/api/tasks` | Lista tarefas do usuário |
| | `POST` | `/api/tasks` | Cria tarefa (`createTaskSchema`: prioridade, recorrência, detalhes) |
| | `PATCH` | `/api/tasks/:id` | Atualiza (completar, flag, agendar, etc.) |
| | `DELETE` | `/api/tasks/:id` | Remove tarefa |
| | `POST` | `/api/tasks/reorder` | Reordena tarefas (drag-and-drop) |
| 📂 **Groups** | `GET` | `/api/groups` | Lista grupos do usuário |
| | `POST` | `/api/groups` | Cria grupo |
| | `PATCH` | `/api/groups/:id` | Atualiza grupo (nome, cor, ícone) |
| | `DELETE` | `/api/groups/:id` | **Remove grupo** |
| | `POST` | `/api/groups/reorder` | Reordena grupos (drag-and-drop) |
| ⚙️ **Prefs** | `GET`/`PATCH` | `/api/prefs` | `{ kanbanLists, showMoneyAppEvents, showAstralWaveEvents }` (toggles do calendário, com a cor de cada camada; `kanbanLists` está sem uso desde que o Kanban passou a ler as listas da sidebar) |
| 🔔 **Reminders** | `GET`/`PATCH` | `/api/reminders` | Configuração de lembretes (horário/30min/7dias · telegram/push · `displayName` usado pelo bot) |
| 📲 **Push** | `GET` | `/api/push/public-key` | VAPID public key |
| | `POST` | `/api/push/subscribe` | Registra subscription do Service Worker |
| | `POST` | `/api/push/unsubscribe` | Remove subscription |
| 🔗 **Integrations** | `GET` | `/api/integrations/moneyapp/calendar` | Lançamentos do MoneyAPP (`?start&end`) — ver [integração](#-integração-com-moneyapp) |
| | `GET` | `/api/integrations/moneyapp/receipt/:id` | Comprovante de um lançamento (`tx-<uuid>` ou `loan-<uuid>`) — proxy que streama imagem/PDF do Money |
| | `GET` | `/api/integrations/astralwave/status` | A conta tem vínculo com a Astral Wave? Decide se o chip é desenhado |
| | `GET` | `/api/integrations/astralwave/calendar` | Releases da Astral Wave (`?start&end`) ver [integração](#-integração-com-astral-wave) |
| 🤖 **Bot** (interno) | `GET` | `/api/bot/tasks` | `?telegramId&start&end` · requer header `x-api-key: BOT_SERVICE_KEY` (consumido pelo MoneyAPP e pelo bot) |
| ❤️ **Health** | `GET` | `/health` | Healthcheck do container |

---

## 🚀 Quickstart

### Pré-requisitos

<p>
  <img src="https://img.shields.io/badge/Node.js-%3E%3D20.10-339933?style=for-the-badge&logo=nodedotjs&logoColor=white&labelColor=11151f" />
  <img src="https://img.shields.io/badge/pnpm-%3E%3D9.0-F69220?style=for-the-badge&logo=pnpm&logoColor=white&labelColor=11151f" />
  <img src="https://img.shields.io/badge/PostgreSQL-16+-4169E1?style=for-the-badge&logo=postgresql&logoColor=white&labelColor=11151f" />
</p>

### Desenvolvimento Local

```bash
# 1️⃣  Clone o repositório
git clone https://github.com/moablive/TodoAPP.git && cd TodoAPP

# 2️⃣  Configure as variáveis de ambiente
cp .env.example .env
# Edite .env com os dados consolidados:
#   → JWT_SECRET           string aleatória de 32+ chars
#   → DATABASE_URL         connection string do PostgreSQL
#   → LOGINHUB_API_URL     URL da API do LoginHub
#   → TELEGRAM_BOT_TOKEN   Token do bot no Telegram
#   → GROQ_API_KEY         Chave de API do Groq (transcrição de voz)
#   → ALLOWED_USER_IDS     IDs do Telegram autorizados

# 3️⃣  Instale dependências
pnpm install

# 4️⃣  As migrations (apps/backend-rs/migrations) rodam sozinhas na subida do backend
cargo run -p todoapp-backend   # API :3000 (precisa do Rust)

# 5️⃣  Inicie o front
pnpm dev                  # frontend :5173
```

### Scripts Disponíveis

| Script | Descrição |
| ------ | --------- |
| `pnpm dev` | ▶️ Backend + Frontend em paralelo (hot reload) |
| `pnpm build` | 📦 Build de produção de todos os workspaces |
| `pnpm lint` | 🔍 Lint em todos os workspaces |
| `pnpm typecheck` | ✅ Verificação de tipos TypeScript |

---

## 🤖 Telegram Bot — Rotina de Notificações

O bot opera 24/7 como worker e envia mensagens automáticas nos seguintes horários (fuso `America/Sao_Paulo`):

| Horário | Envio | Conteúdo |
| ------- | ----- | -------- |
| **08:00** | ☀️ Bom dia + prioridades | Só tarefas com prioridade **Alta** (urgentes) · saudação usa o **nome de exibição** de `reminder_settings.display_name` (fallback "Patrão") |
| **09:00** | 🌅 Resumo matinal completo | Todas as tarefas agrupadas por prioridade |
| **13:00** | ☀️ Resumo da tarde | Todas as tarefas agrupadas por prioridade |
| **Cada minuto** | ⏰ Lembrete pontual | Tarefas cujo `scheduledAt` (± offsets de lembrete configurados) bate com o minuto atual — respeita `reminder_settings` e envia por Telegram e/ou Web Push |

---

## 🎨 Cores do calendário — cada categoria com a sua

A regra é uma só, e vale para as três camadas:

> **O item pinta com a cor da PRÓPRIA categoria. A cor da camada só entra para
> quem não tem categoria com cor.**

| Camada | Cor da categoria vem de | Onde a pessoa escolhe |
|---|---|---|
| Tarefas | `task_groups.color` | paleta ao criar/editar a lista, na sidebar |
| MoneyAPP | `categories.color`, entregue no `/api/calendar` | paleta do `NewCategoryModal` **no MoneyAPP** |
| Astral Wave | *não tem* — o tipo do release (Single, EP) não é algo que se pinte | cai na cor da camada, em Preferências |
| Feriados | *não tem* | `user_prefs.holiday_color` |

Quem resolve isso é `corDaCategoria(task)` em `CalendarView.vue`, e ela existe
porque **cada camada guarda a cor num formato diferente**:

- o MoneyAPP manda hex pronto (`#eab308`);
- o TodoAPP guarda **classe do Tailwind** (`bg-[#ff9500]`), que não vale como
  valor CSS — daí o recorte do hex;
- a Astral Wave devolve `null` e cai em `corDaCamada(task)`.

**Peso visual, de propósito diferente por camada:** lançamento, release e feriado
pintam o chip inteiro; tarefa recebe só um véu de 16% da cor do grupo. A grade
tem muito mais tarefa que lançamento, e cor cheia em todas deixaria o texto
ilegível e o mês parecendo vitral. A **prioridade** da tarefa continua sendo lida
só na barrinha lateral — é o único lugar onde ela aparece.

> ⚠️ Duas categorias podem ter a mesma cor, e isso é escolha da pessoa, não bug:
> a paleta do MoneyAPP tem 8 cores para 17 categorias em uso.

---

## 💰 Financeiro (ex-MoneyAPP, fundido ao TodoAPP em 04/12/2026)

O MoneyAPP deixou de ser um app separado: ele é a aba **Dinheiro** (atalho ⌥+⇧+6; todos os atalhos de aba são ⌥+⇧+número) do próprio TodoAPP. O MoneyAPP antigo (domínio `money.`) foi desligado.

| Parte | Onde |
| ----- | ---- |
| Back-end | `apps/backend-rs/src/money/**`, rotas em `/api/money/*` (e `/api/bot/money/*` para o bot); migração `0010_money.sql` cria as tabelas `money_*` no banco `naoteesquece` (ex-`todoapp`) |
| Front-end | `apps/frontend/src/components/money/**` (lazy, só baixa ao abrir a aba), stores/lib/composables em `*/money/`; link público `/share/:token` (`MoneySharedView.vue`) |
| Bot do Telegram | `apps/bot-rs/src/money/**`: `/dinheiro`, `/registrar`, voz, relatórios e gráficos dentro do bot do TodoAPP |
| Dados | Copiados do banco `moneyapp` em 04/12/2026 por `apps/backend-rs/scripts/money-migrar-dados.sh` (ensaio por padrão, `--aplicar` grava; conferência de contagem e saldo). Dono pelo LoginHUB do TodoAPP (app 4), casado por e-mail |
| Calendário | A camada "MoneyAPP" do calendário e o comprovante (`/api/integrations/moneyapp/{status,calendar,receipt/:id,foto}`) leem direto as tabelas `money_*`, sem chamada a outro serviço |
| Consumidores de serviço | Conselho Financeiro (MCP `moneyapp_mcp.py`, `/api/money/agente/*`) e OmegaShell (foto de perfil, `/api/money/perfil/foto`) usam `x-api-key` + `x-user-id` (id do TodoAPP); chaves `MONEYAPP_CONSELHO_KEY` e `MONEYAPP_OMEGASHELL_KEY` no `.env` |

**Variáveis do financeiro**: `MONEYAPP_CONSELHO_KEY`, `MONEYAPP_OMEGASHELL_KEY`, `MONEYAPP_CONSUMERS`, `ENFORCE_CONSUMER_CONSENT`, `OLLAMA_MODEL`, `OLLAMA_TEXT_MODEL`; bot: `ALLOW_LEGACY_BOT_DELEGATION=true`, mesma `BOT_SERVICE_KEY`, `GROQ_API_KEY` para voz.

**Ícone do PWA**: o TodoAPP usa os ícones do antigo MoneyAPP (`public/logo/icon-*.png`, `apple-touch-icon-180.png`).

**Fora do escopo**: login/2FA/biometria próprios do MoneyAPP (vale o login do LoginHUB) e a página de venda por assinatura `/assine`.

## 🔗 Integração com Astral Wave

Mesma forma do vínculo com o MoneyAPP — e de propósito: o que muda é o dado que
atravessa, não o mecanismo. Aqui o TodoAPP **lê** a agenda de lançamentos da
**Astral Wave Label** (app 8 no LoginHUB) e desenha junto com as tarefas.

| Fluxo | Como |
| ------- | ----- |
| **Astral Wave → Todo** (calendário) | `CalendarView` → `GET /api/integrations/astralwave/calendar?start&end` → backend resolve o vínculo em `user_integrations` (`app_id 8`) → `GET http://astralwave_api:3000/api/calendar` com header `x-api-key` (valor de `ASTRALWAVE_SERVICE_KEY`) + `x-user-id: <id do usuário NO label>` |
| **Astral Wave → Todo** (chip) | `GET /api/integrations/astralwave/status` responde `{ linked }`. Sem vínculo o chip **não é desenhado** — nada de botão morto oferecendo um app que a pessoa não usa |

**Pontos-chave:**

- ⚠️ **O recorte de quem vê o quê é do PROVEDOR, não daqui.** O TodoAPP manda o id
  e recebe o que aquela conta pode ver. Do lado do label: DJ enxerga os releases
  do artista vinculado a ele (`site_artists.loginhub_user_id`); a agenda do selo
  inteiro é só de quem está em `CALENDAR_LABEL_READERS` (`.env` do
  `astralwavelabel`). Id sem artista recebe **lista vazia**, nunca a agenda dos
  outros.
- `ASTRALWAVE_SERVICE_KEY` deve ser **idêntico** nos `.env` do TodoAPP e do
  `astralwavelabel`, e é **um segredo diferente do `BOT_SERVICE_KEY`** de
  propósito: a Astral Wave é outra stack, e vazar um não deve entregar o outro.
  Sem a chave a camada simplesmente não aparece — nenhuma chamada sai.
- O vínculo em `user_integrations` é **manual** (SQL), como o do MoneyAPP.
- Contrato do `/api/calendar` do label: itens
  `{ id: 'release-<uuid>', title, date: 'YYYY-MM-DD', type, status, artist, artistImageUrl, color }`.
  Release é **data cheia, sem hora** — o front fixa meia-noite LOCAL ao parsear,
  senão o lançamento aparece um dia antes.
- Toggle do usuário: `user_prefs.show_astralwave_events` (via `PATCH /api/prefs`),
  botão "Astral Wave" no header do calendário. Falha do label não quebra o
  calendário — retorna lista vazia.
- **UI no calendário**: releases exibem o logo (`/astralwave-logo.png`); o fundo
  do chip usa a cor da camada (`user_prefs.astralwave_color`, roxo por padrão),
  porque release **não tem cor por categoria** — o tipo (Single, EP) não é algo
  que alguém pinte — e a **barrinha lateral carrega o status** (`statusColor`):
  âmbar para `Solicitado`, roxo para `Agendado`.
- **Origem e cor são campos separados.** `task.layer`
  (`'money'` | `'astralwave'`) diz de ONDE o item veio; `task.categoryColor` diz
  com que COR pintá-lo. Até 07/09/2026 o `categoryColor` acumulava os dois
  papéis — era a bandeira implícita de "veio do MoneyAPP" — e por isso todo item
  de camada externa saía da cor da camada, ignorando a categoria.

## 🐳 Deploy com Docker

O projeto roda como **3 containers** conectados a um PostgreSQL externo na rede `awl_network`.

```bash
# Garanta que a rede Docker existe
docker network inspect awl_network >/dev/null 2>&1 || docker network create awl_network

# Build e deploy
docker compose --env-file .env up -d --build

# Pós-Deploy: Limpar cache do Cloudflare
awldocs-run cleancachecloudflare.sh   # o script vive no awldocs, nao mais em disco
```

| Container | Base | Porta | Função |
| --------- | ---- | ----- | ------ |
| `naoteesquece_backend` | Rust (Axum + SQLx) | `3000` (interno) | API REST + healthcheck + sync de calendários |
| `naoteesquece_frontend` | nginx | `80` (interno) | Static assets + reverse proxy `/api/` → backend |
| `naoteesquece_bot` | Rust (teloxide) | `-` | Telegram Bot Worker |

> [!IMPORTANT]
> **Ingress em produção**: O tráfego chega via **Cloudflare Tunnel** diretamente ao `naoteesquece_frontend:80` dentro da `awl_network`. Nenhuma porta é exposta ao host.

---

## 🗃️ Migrations — regras que o histórico ensinou

O diretório `packages/db/drizzle/` (removido em 03/12/2026) começava em `0000_baseline.sql` (27/08/2026),
gerado do schema e **validado contra a produção**: 85 colunas idênticas. As 29
migrations anteriores estavam em `packages/db/drizzle_arquivo/`, com o
`LEIA-ME.md` explicando por que saíram.

A cadeia antiga **não reconstruía o banco**: num banco vazio falhava com
`relation "user_settings" does not exist` — a tabela existia em produção sem
nunca ter sido criada por migration. O mesmo defeito estava nos três apps da
suite que usam Drizzle.

Aqui a comparação revelou mais do que nos outros dois: o schema TS divergia da
produção em cinco pontos, e **o código foi alinhado ao banco**, não o contrário.

> ⚠️ **Apagar um grupo apaga as tarefas dele** — `ON DELETE CASCADE` no
> `tasks.group_id`. É o comportamento real desde sempre; o schema dizia
> `SET NULL` e ninguém percebeu. Mudar isso é decisão de produto, com migration
> própria.

**As três regras:**

1. **Migration aplicada não se edita.** `pnpm db:generate` cria a próxima.
2. **Limpeza de dados pontual não é migration.** Vai para script avulso.
3. **Schema não se altera à mão no psql.** Foi assim que `user_settings`, o
   índice `tasks_calendar_uid_uidx` e uma constraint UNIQUE duplicada passaram a
   existir sem o repositório saber.

---

## 🦀 Backend em Rust (02/12/2026)

O backend foi reescrito em Rust como teste da stack (pedido do dono): `apps/backend-rs`, Axum + SQLx + PostgreSQL,
mesmo contrato HTTP do antigo — o front Vue e o banco não mudam. O TypeScript antigo (`apps/backend`, `apps/bot`, `packages/db` e `packages/services`) foi removido em 03/12/2026.

- **Banco**: o mesmo PostgreSQL; as migrações (`apps/backend-rs/migrations`, cópia das do Drizzle, todas `IF NOT EXISTS`)
  rodam na subida e não alteram um banco que já veio do Node.
- **Auth**: JWT do LoginHUB (HS256, `JWT_SECRET`, `LOGINHUB_APP_ID`), recusa passes de etapa única (`action`), outro
  tenant e sessão revogada (`/auth/session-floor`, cache de 60 s, falha aberta) — igual ao auth-kit.
- **Calendários .ics**: parser/expansor de RRULE próprio (porte fiel do `ics.ts`), fetch com bloqueio de IP interno e
  conexão fixada no IP validado (anti-SSRF/DNS rebinding).
- **Push**: `web-push-native` (Rust puro, sem OpenSSL), mesmas chaves VAPID.
- **Healthcheck**: `todoapp-backend --healthcheck` (a imagem não tem curl/node).
- **Testes**: `cd apps/backend-rs && cargo test` (28 unitários: JWT, ICS, SSRF, export, datas); `cargo clippy -- -D warnings`.
- Diferença de comportamento: dado inválido responde `400 validation_error` (o Node respondia 500).

## 📝 Notas (ex-NotesAPP, integrado em 02/12/2026)

O NotesAPP virou a 4ª visão do seletor do TodoAPP (Lista, Calendário, Kanban, **Notas**, atalho Ctrl+⇧4). Mesmo login do
LoginHUB (app 4), mesmo banco, mesmo backend e mesmo bot — sem containers novos.

- **Banco**: tabelas `notes`, `note_folders`, `note_workspaces`, `note_labels`, `note_label_map`, `note_links` e
  `note_reminder_settings` (migrações `0004`/`0005`). Os dados vieram do banco `notesapp` por
  `~/sh/notes-migrar-dados.sh`, que remapeia o dono pelo e-mail no LoginHUB (a mesma pessoa é um id por app: 29 no app 11,
  95 no app 4). Idempotente; o banco `notesapp` não é alterado.
- **API** (`/api/...`): `notes` (+ `/links`, `/trash`, `/:id/backlinks`, `/restore`, `/permanent`, `/trash/empty`, `/reorder`),
  `note-folders`, `note-workspaces` e `note-reminders`. Push, Telegram e usuário reaproveitam as rotas do Todo; os avisos das notas (push, Telegram, resumo diário) ficam na seção **Notas** das Configurações gerais do app (engrenagem do cabeçalho), não numa tela à parte.
- **Lembretes de nota**: varredor no backend (push, a cada minuto, janela de 1 h, dedupe por `reminder_sent_at`) e aviso por
  Telegram no cron do bot (dedupe por `telegram_reminder_sent_at`).
- **Bot**: `/nota <texto>`, `/notas`, `/buscar <termo>` e `/workspaces`.
- **Frontend**: `components/notas/` (Tiptap, árvore, workspaces, grafo), carregado sob demanda.
- As rotas `/links` e `/:id/backlinks` do NotesAPP em Node nunca funcionaram (liam um `telegramId` que ninguém definia);
  no Rust funcionam.
- O domínio do NotesAPP foi desligado por decisão do dono; o app antigo não é mais usado.

## 🔥 Hot reload (modo dev)

Em produção o front é build estático servido por nginx e o backend roda o
código compilado — editar arquivo não muda nada até republicar. Para
desenvolver existe o `docker-compose.dev.yml`, que **não** é usado por
`docker compose up -d` sozinho nem pelo `redeploy.sh`:

```bash
pnpm docker:dev     # docker compose -f docker-compose.yml -f docker-compose.dev.yml up
```

Editou no host, o container reage: o
Vite troca o módulo no navegador sem recarregar a página.

| Serviço | Onde responde em dev |
|---|---|
| Frontend (Vite) | `http://<host>:5184` |

### O que o override troca

- **Estágio da imagem**: em vez da imagem final (nginx / runtime enxuto), sobe o
  estágio `deps`, que tem as dependências instaladas e **não** tem o código — o
  código vem do bind mount.
- **Comando**: `pnpm --filter @todoapp/frontend dev` no lugar do `nginx`.
- **Volumes**: a raiz do repositório vai para dentro do container, e cada
  `node_modules` ganha um **volume anônimo** que o protege. Sem isso o
  `node_modules` do host cobriria o do container — e o do host foi resolvido
  para outra plataforma, então o Vite morre no boot. **Workspace novo em
  `apps/` exige linha nova na âncora `x-hot-reload`.**
- **Imagem com nome próprio** (sufixo `-dev`): sem isso o compose reaproveita a
  imagem de produção já tagueada com o mesmo nome, ignora o `target:` e o
  container sobe com o nginx, morrendo em `pnpm: not found`.
- **Proxy `/api`**: em produção quem encaminha é o nginx; em dev ele sai do
  caminho e quem assume é o próprio Vite, via `DEV_API_TARGET`.

### Quando ainda é preciso rebuildar

O hot reload cobre **código**. Mudança em `package.json` (dependências),
`Dockerfile`, `.env` ou no próprio compose exige recriar:

```bash
docker compose ... down -v && docker compose ... up -d --build
```

O `-v` não é opcional: `--build` reconstrói a imagem, mas o **volume anônimo
sobrevive com o `node_modules` antigo** e continua sendo montado por cima.

---

## 🏷️ Versionamento e aviso de nova versão

Toda publicação incrementa a versão e a mostra no app. Serve para duas coisas:
saber de fora qual build está no ar, e avisar quem está com o app aberto que
saiu build novo — quem instala na tela inicial fica semanas sem recarregar de
verdade, rodando código antigo sem saber.

### O fluxo

```
VERSION (0.0.1)                       ← fonte da verdade, versionada no git
   │  node scripts/bump-version.mjs
   ▼
0.0.2 + APP_BUILD_DATE
   │
   └─▶ .env  (APP_VERSION, APP_BUILD_DATE)   ← lido pelo --env-file do deploy
              │
              ├─▶ backend  APP_VERSION       → GET /health
              └─▶ frontend VITE_APP_VERSION  → build-arg, congelado no bundle
                             │
                             ▼
                   useVersionCheck compara os dois
                             │  divergiu?
                             ▼
                   UpdateBanner: "Nova versão disponível"
```

### Comandos

| Comando | Efeito |
|---|---|
| `node scripts/bump-version.mjs` | `0.0.1` → `0.0.2` (patch) |
| `node scripts/bump-version.mjs --minor` | `0.0.9` → `0.1.0` |
| `node scripts/bump-version.mjs --major` | `0.1.4` → `1.0.0` |
| `node scripts/bump-version.mjs --set 2.5.0` | define manualmente |

O `VERSION` é a fonte da verdade e é versionado; o `.env` é espelho gerado —
**não edite `APP_VERSION` à mão.** Depois do bump, republique normalmente
(`redeploy.sh`, que já roda com `--build`): é o rebuild que carrega a versão
nova para dentro do bundle do front.

### Onde aparece

| Onde | O quê |
|---|---|
| `GET /health` | `{ version, buildDate }` — público, é o que o front consulta |
| Canto inferior direito | badge `v0.0.2`; o *tooltip* mostra a data do build |
| Banner, quando diverge | "Nova versão disponível" com **Depois** / **Atualizar agora** |

### Como funciona por dentro

- `apps/frontend/src/composables/useVersionCheck.ts` pergunta ao `/health` a
  cada 5 min (só com a aba visível) e ao voltar o foco para o app — que é o
  momento mais provável de haver deploy esperando. Usa `fetch` puro: o cliente
  HTTP do app derruba a sessão em qualquer 401, e uma checagem de fundo não pode
  ter esse poder.
- **O aviso é uma sugestão, não um reload automático.** Recarregar sozinho
  jogaria fora formulário meio preenchido; quem decide é o usuário.
- O `nginx.conf` do front encaminha `/health` ao backend de propósito. Sem essa
  `location`, o caminho cairia no *SPA fallback* e devolveria o `index.html` —
  JSON esperado, HTML recebido, e o banner nunca apareceria.
- Sem `APP_VERSION` no ambiente (dev local), a checagem se desliga sozinha: sem
  baseline, toda comparação seria falso positivo.

---

## 🔐 Autenticação & Segurança

| Aspecto | Implementação |
| ------- | ------------- |
| **Identidade** | Centralizada no LoginHUB (IDP, `app_id 4`) |
| **Tokens** | JWT Bearer emitido pelo LoginHUB, verificado via `JWT_SECRET` compartilhado |
| **userId** | Extraído **apenas** de `req.user` (payload JWT) — nunca do body/query. O middleware `resolveTelegramId` converte `loginhubId` → `telegramId` (chave real dos dados) |
| **Identidade delegada** | Serviços internos (bot do Telegram, backend do MoneyAPP) autenticam com `x-api-key: BOT_SERVICE_KEY` (+ `x-user-id` quando agem em nome de um usuário) |
| **Segurança HTTP** | Helmet (headers), CORS configurável via env |

---

## 🗺️ Rotas do Frontend

| Rota | View | Descrição |
| ---- | ---- | --------- |
| `/login` | `LoginView` | 🔐 Autenticação (rota pública) |
| `/` | `DashboardView` | 📋 Dashboard com tarefas, grupos e filtros |

---

## ☁️ Configuração Cloudflare Tunnel

Para expor o TodoAPP via Cloudflare Tunnel, adicione a seguinte entrada na configuração do tunnel:

| Campo | Valor |
| ----- | ----- |
| **Subdomain** | `naoteesquece` (ou o desejado) |
| **Domain** | `astralwavelabel.com` |
| **URL completa** | `naoteesquece.astralwavelabel.com` |
| **Service** | `http://naoteesquece_frontend:80` |
| **Type** | `HTTP` |

---

<p align="center">
  <sub>Feito com ☕ por <strong>Moab</strong></sub><br/>
  <sub>Projeto privado — uso pessoal</sub>
</p>

---

## 🔔 Notificações — Web Push próprio

Este app entrega Web Push por conta própria: par VAPID no `.env`, tabela
`push_subscriptions` no próprio banco e rotas de inscrição no backend. O
`usePush` do frontend confere a chave da inscrição existente e a refaz quando
ela é de outro par — sem isso o sintoma seria "ativei e não chega nada", sem
erro nenhum.

> Não existe central de push na suíte: o antigo LBS Notify foi descontinuado
> em 19/09/2026. Cada app envia o próprio Web Push.

## 📧 E-mail (módulo novo, 03/12/2026)

A 5ª visão do seletor (Lista, Calendário, Kanban, Notas, **E-mail**, atalho Ctrl+⇧5) lê as caixas do usuário e **propõe**
tarefas; nada vira tarefa sem o usuário aprovar. Plano e pesquisa: Google Doc "Projeto - TodoAPP ／ Plano do módulo de
e-mail" (pasta 📦 Documentação do servidor do Drive).

| Parte | Onde | Como funciona |
|---|---|---|
| Sincronização | `apps/backend-rs/src/mail/{imap,parse,worker}.rs` | IMAP somente leitura (`async-imap`, EXAMINE + BODY.PEEK: não marca nada como lido no servidor), a cada `MAIL_SYNC_MINUTES` (5). Cursor por UID/UIDVALIDITY gravado só depois do lote. Só os 256 KB iniciais de cada mensagem; `mail-parser` extrai o texto puro (HTML vira texto, sem tags). Retenção de 180 dias |
| Triagem | `mail/triage.rs` | Cascata: regras do usuário (VIP/ignorar por e-mail ou domínio) → cabeçalhos de lista (`List-Unsubscribe`, `Precedence`…) = newsletter → texto com cara de injeção de prompt não vai ao modelo → Ollama local (`MAIL_LLM_MODEL`, padrão `qwen3:8b`, saída JSON por schema, sem ferramentas). Resultado validado e limpo (sem links, tamanhos limitados) |
| Propostas | `routes/mail.rs` | `mail_suggestions`: título, prazo, prioridade, resumo, confiança (≥ 0,5). Aprovar cria a tarefa (com remetente e assunto nos detalhes) numa transação; decidir de novo dá 409 |
| Bot | `apps/bot-rs/src/mail.rs` | Resumo diário no horário escolhido (botões ✅ Criar tarefa / 🚫 Ignorar) e o comando `/emails` |
| Tela | `apps/frontend/src/components/email/` | Caixa de entrada, propostas e "Contas e ajustes" (contas, regras, resumo diário). Corpo sempre em texto puro |

**Pastas (03/12/2026).** Cada caixa tem a lista de pastas do servidor (IMAP `LIST`, renovada a cada 6 h) em `mail_folders`, com o papel de cada uma (Entrada, Enviados, Rascunhos, Spam, Lixeira, Arquivo ou própria) e o nome decodificado (o IMAP manda UTF-7, "&2D3csA-" = 💰). **Todas as pastas sincronizam por padrão**, numa conexão só por conta; ficam desligadas apenas as visões que repetem a caixa inteira no Gmail (Todos os e-mails, Com estrela, Importante). O liga/desliga é por pasta em **Contas e ajustes**. Só a Entrada (e pastas próprias fora do Gmail) passam pela triagem da IA; as demais entram sem categoria ("Sem triagem"), porque no Gmail os marcadores são mensagens que o dono já organizou. A mesma mensagem em duas pastas (mesmo `Message-ID`) é guardada uma vez só, na primeira que a trouxe (a Entrada vem primeiro). Cada pasta traz os últimos `syncDays` dias da conta (90 por padrão). A tela E-mail ganhou a lateral de pastas por conta, com recuo para as subpastas. API: `GET /api/mail/folders`, `PATCH /api/mail/folders` (`{accountId, folder, enabled}`), `GET /api/mail/messages?accountId=&folder=`.

**Leitura, apagar e mover (04/12/2026).** O corpo tem duas visões: **Texto** e **Original** (HTML saneado pelo `ammonia`, em `iframe` isolado; a tag `<title>` do e-mail é descartada). As imagens remotas sempre baixam (CSP `img-src https: http: data:`), sem botão para bloquear. O cabeçalho da mensagem mostra avatar do remetente, chip de categoria, a proposta de tarefa e os botões Apagar e Original/Texto. **Apagar** move a mensagem para a Lixeira da conta no servidor IMAP (`UID MOVE`, com `COPY` + `\Deleted` + `UID EXPUNGE` de reserva); já na Lixeira, **Apagar de vez** pede confirmação e remove sem volta. **Arrastar** uma mensagem da lista para uma pasta da mesma conta move no servidor (mouse apenas; "Com estrela" e "Importante" do Gmail não aceitam). O app confere o `UIDVALIDITY` antes de mexer, apaga a linha local depois do sucesso e enfileira uma sincronização da conta; a mensagem movida reaparece na pasta nova se ela estiver ligada. Contas e pastas podem ser renomeadas. API: `DELETE /api/mail/messages/{id}` (`{permanent}`) e `POST /api/mail/messages/{id}/move` (`{folder}`). Bot: `/novos` (e o botão "📬 Novos E-mails") lista até 10 e-mails não lidos da Entrada.

**Barra inferior (04/12/2026).** Em todas as visões do dashboard, uma barra fixa embaixo reúne: menu das Notas (só em Notas: gaveta no mobile, recolher a lateral no desktop), Reload + versão, engrenagem (Configurações, onde fica a foto do perfil) e Sair. Respeita a área segura do iPhone.

**Segurança.** A senha da caixa fica cifrada (AES-256-GCM) em `mail_accounts.secret_enc`; a chave é `MAIL_SECRET_KEY`
(base64, 32 bytes) no `.env` do app e no cofre SERVIDORES do LoginHUB (`todoapp MAIL_SECRET_KEY`). Sem a chave o módulo
inteiro fica desligado (`503 mail_disabled`). O host IMAP informado pelo usuário só é acessado se resolver para endereço
público e com TLS (mesma regra do feed de calendário). Nenhuma rota devolve a senha.

**Contas.** Gmail: senha de app (exige verificação em duas etapas) em `imap.gmail.com:993`; outro IMAP: host, porta,
usuário e senha. Outlook/Microsoft 365 pessoal exige OAuth (fase seguinte, não implementada).

**Rotas** (`/api/mail/*`, sessão do LoginHUB): `accounts` (+`/:id/sync`), `messages` (+`/:id`, `/:id/triage`),
`suggestions` (+`/:id/approve`, `/:id/dismiss`), `rules`, `settings`. Bot: `/api/bot/mail/suggestions` (+approve/dismiss),
com `telegramId` e a chave de serviço.

**Variáveis**: `MAIL_SECRET_KEY`, `MAIL_SYNC_MINUTES`, `MAIL_MAX_PER_SYNC` (200), `OLLAMA_URL`
(`http://server_ollama:11434`), `MAIL_LLM_MODEL`; `MAIL_TEST_PLAIN_IMAP` só para teste local (aceita IMAP sem TLS).

**Fora do escopo desta entrega**: enviar/responder e-mail, Outlook por Graph, Gmail por API/OAuth, anexos, ponte do buscaia.
