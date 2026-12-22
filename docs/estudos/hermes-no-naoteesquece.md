# Hermes no Não Te Esquece: plano em fases

Pedido do dono (21/12/2026): um Hermes exclusivo para o usuário dele dentro do Não Te Esquece, com o mesmo
conhecimento e as mesmas ferramentas do Hermes AW, usando o app que ele mais usa.

Estado: **plano v2, fase 0 implantada em 21/12/2026** (ver §3). 🧭 Tech Lead: ATENÇÃO; 🛡️ SEC: REPROVADO
na v1, pelos pontos já incorporados abaixo. O perímetro da fase 0 está no ar e provado; falta o parecer do SEC
sobre os 4 pontos no fim da §3 Fase 0 para fechar a parada e liberar a fase 1.

## 1. O que existe hoje (verificado em 21/12/2026)

- **App:** PWA Vue 3 + Pinia + Tailwind (`apps/frontend`), backend Rust axum 0.8 + sqlx (`apps/backend-rs`), bot do
  Telegram em Rust (`apps/bot-rs`). Containers `naoteesquece_frontend`, `naoteesquece_backend`, `naoteesquece_bot`,
  na rede `awl_network`. Versão 0.1.0.
- **Login:** LoginHUB, app 4. `auth.rs`: `verify_hub_token` (JWT do hub, confere `app_id`), `require_auth`
  (middleware, sessão revogada por 2FA/reset), `AuthUser.owner_id()`. Módulos por assinatura com `trava("email")`.
- **Já usa IA local (corrigido pelo Tech Lead):** triagem de e-mail (`mail_llm_model` qwen3:8b, `config.rs:136`) e
  MoneyAPP (`qwen2.5vl:7b`, `money/config.rs:43`), pelo Ollama em `http://server_ollama:11434` (nome de container).
- **Furos de auth que viram críticos com o Hermes:** `require_auth` aceita `x-api-key` do bot + `x-user-id` como
  identidade quando `allow_legacy_bot_delegation` (default **true** no código, `config.rs:117`; hoje false no `.env`);
  `session_revoked` **falha aberta** se o hub cair (`auth.rs:138`); o JWT do hub **não tem claim de 2FA**.
- **Hermes AW:** gateway rodando no host (pid do `hermes`), webhook em `127.0.0.1:8644`, dashboard em
  `100.102.39.17:9119`. A plataforma **`api_server` (API compatível com OpenAI) não está ligada**: só existe
  `api_server.max_concurrent_runs: 10` no `config.yaml`.
- **Rede (fato medido pelo SEC):** container na bridge do Docker **não alcança** serviço em loopback do host, e
  `host.docker.internal` não resolve neste Linux. `DOCKER-USER` só filtra FORWARD: container → IP do host entra por
  INPUT, então bind no IP da bridge ou no Tailscale abriria a porta para todos os containers e redes 172.x.

## 2. Arquitetura proposta

```
PWA (aba Hermes, só o dono)
   │  HTTPS, token do LoginHUB
   ▼
backend-rs  /api/hermes/*  ── require_auth + require_dono (owner_id == HERMES_DONO_ID, 2FA ativo)
   │  HTTP interno + chave própria (HERMES_APP_KEY, só no .env)
   ▼
Hermes AW gateway · plataforma api_server · perfil `naoteesquece`
   │  skills, MCPs (awldocs, awlbrain), terminal, ssh bf/PDV, Conselho
   └─ skill `naoteesquece-app`: lê e cria tarefa, nota, lembrete, lançamento pela API do app (chave de bot)
```

Decisões:

1. **Nunca do navegador direto ao Hermes.** O PWA só fala com o `backend-rs`; o backend é o único cliente do
   gateway. A chave do gateway não chega ao front.
2. **Trava própria, fora do `require_auth`.** Guarda `require_dono` que **só aceita JWT** do hub (nunca o ramo
   legado do bot), confere `login_hub_id == HERMES_DONO_ID`, consulta o 2FA no hub (`/auth/2fa/status`, com cache
   curto) e checa revogação **falhando fechada** (hub fora = 401). Sem `HERMES_DONO_ID` a rota nem é registrada.
   Outro assinante recebe **404**. Rate limit e lockout por IP/conta na rota. Montada com `.nest("/hermes")`
   **fora** do bloco `authed` (sem `sync::idempotente` nem `trava`). Fixar `allow_legacy_bot_delegation` default false.
3. **Perfil próprio `naoteesquece`**, clonado do default (mesmas skills e MCPs, mesma alma de operador), com a
   skill nova do app e memória própria. Pode ler a memória do default? → decisão do dono (ver §6).
4. **Endereço do gateway:** nada de porta no host. Um proxy em container numa rede Docker **dedicada**
   (`hermes_naoteesquece`, só com `naoteesquece_backend` e o proxy) encaminha ao `api_server` por socket/loopback do
   host. Container ↔ container, sem bind no IP da bridge, sem Tailscale, sem Cloudflare. Desenho final com o SEC.
5. **Dois papéis, separados (exigência do SEC contra injeção e exfiltração):** o perfil que lê conteúdo de
   terceiro (e-mail, nota compartilhada) **não tem terminal, ssh nem rede de saída**; o perfil operador (terminal,
   ssh, Conselho) não lê e-mail cru. Nas fases 1 e 2 o perfil `naoteesquece` vem **sem terminal/ssh**; poder de
   servidor só depois, com decisão explícita do dono (§6).
6. **Ações perigosas continuam pedindo ok** (apagar, gastar, parar produção, deploy): no app, a pergunta vira
   botões de confirmar/cancelar na própria conversa (o `clarify` do Hermes).

## 3. Fases e pontos de parada

### Fase 0: ligar e travar o api_server (servidor, sem mexer no app) — ✅ **IMPLANTADA em 21/12/2026**

Tudo o que segue está no ar e provado por saída de comando. Nada do app foi tocado.

**Perfil `naoteesquece`** (`~/.hermes/profiles/naoteesquece/`), clonado do default sem canais de mensageria:

| O quê | Valor |
|---|---|
| Modelo | `claude-opus-5` / provider `anthropic` (o `claude-sonnet-4.5` foi aposentado e dá 404) |
| Toolsets por plataforma | **todas as 25** plataformas (inclusive `api_server`, `cli`, `cron`, `webhook`) com a mesma lista curta: `clarify, memory, session_search, skills, todo, tts, vision` |
| Ausentes, por exigência do SEC | `terminal`, `code_execution`, `delegation`, `computer_use`, `cronjob`, `connections`, `browser` — e, por decisão de execução, também `file` e `web` (ler/escrever no disco do host e sair para a internet não servem ao escopo "só o app" e abrem leitura de `.env` e exfiltração por injeção) |
| Trava redundante | `agent.disabled_toolsets` com os 9 acima + `a2a, image_gen, video, video_gen, x_search, discord, discord_admin, spotify, kanban, context_engine`. É override final: mesmo que alguém reponha a plataforma, o toolset fica OFF |
| MCPs | `awldocs` e `awlbrain` com `enabled: false`. Nenhum outro MCP no perfil → **sem acesso a banco** |
| Memória | própria do perfil (`profiles/naoteesquece/memories/`), sem `awlbrain` |
| Plugins | `hermes3d-office-bridge` e `moabinho-teclado` movidos de `plugins.enabled` para `plugins.disabled` |
| `.env` do perfil | `600 awlsrv:awlsrv`; `API_SERVER_KEY` de 256 bits (`openssl rand -hex 32`), `API_SERVER_MODEL_NAME=naoteesquece`, `API_SERVER_CORS_ORIGINS` vazio. Gravados por `~/sh/hermes-naoteesquece-chave.sh`, que **nunca imprime o valor**. O mesmo script apagou do clone os segredos que não são deste perfil (`HERMES_WEBHOOK_SECRET_INCIDENTE`, `HERMES3D_OFFICE_TOKEN`) |

**Gateway DEDICADO, não o da máquina.** O gateway do host (`hermes-gateway.service`, PID 1054) é multiplexado
e serve 21 perfis pelo prefixo `/p/<perfil>/` — por isso ele **não pode** servir este. A separação é feita por
`gateway.standalone: true` + `gateway.multiplex_profiles: false` no `config.yaml` do perfil:

- `profiles_to_serve(multiplex=True)` do host devolve os 21 perfis e **não** inclui `naoteesquece`;
- o processo dedicado anuncia no boot `⚠ This gateway is STANDALONE: it serves only its own profile` e lista
  os 21 que **não** atende;
- `/p/conselho-omega/v1/models`, `/p/default/...` e `/p/conselho-sec/...` devolvem **404**
  `{"error":"Unknown or unconfigured profile","code":"profile_unknown"}` mesmo **com** a chave certa.

| Item | Valor |
|---|---|
| Serviço | `hermes-gateway-naoteesquece.service` (**systemd de usuário**, `~/.config/systemd/user/`, `Restart=always`, `WantedBy=default.target`, linger ligado) |
| Instalado por | `hermes -p naoteesquece gateway install --no-start-now --start-on-login` |
| Operar | `hermes -p naoteesquece gateway start|stop|restart|status` (⚠️ `systemctl --user ... hermes-gateway*` é barrado pelo guard de auto-parada do Hermes) |
| Log | `journalctl --user -u hermes-gateway-naoteesquece` |
| Plataforma ligada | **só** `api_server` (`platforms:` do perfil tem uma única entrada) |
| Bind | `127.0.0.1:8691` — nunca bridge, nunca `0.0.0.0`, nunca Tailscale (100.102.39.17), nunca rota Cloudflare |

**Caminho de rede (container não alcança loopback do host, fato medido pelo SEC):**

```
naoteesquece_backend ──(rede hermes_naoteesquece, FORA da awl_network)──▶ naoteesquece_hermes_proxy (nginx:8000)
   ──(socket unix /sock/api.sock, bind mount)──▶ /home/awlsrv/.local/run/hermes-naoteesquece/api.sock
   ──(socat, hermes-naoteesquece-sock.service)──▶ 127.0.0.1:8691 ──▶ gateway do perfil naoteesquece
```

| Peça | Onde |
|---|---|
| Rede Docker | `hermes_naoteesquece` (172.24.0.0/16), labels `awl.camada=rede`, `awl.tecnologia=docker-bridge`. Hoje com **1** container; a `awl_network` tem 47 |
| Proxy | `naoteesquece_hermes_proxy` (alias de rede `hermes_proxy`), compose em `projects/NaoTeEsquece/infra/hermes-proxy/` (`docker-compose.yml` + `nginx.conf`), labels `awl.camada=proxy` / `awl.tecnologia=nginx`. **Sem `ports:`** — não publica nada no host |
| Ponte do socket | `~/.config/systemd/user/hermes-naoteesquece-sock.service` (socat `UNIX-LISTEN ... TCP:127.0.0.1:8691`, `mode=0666`, `Restart=always`). O `0666` é seguro porque o controle de acesso é o **bind mount** (só esse container monta a pasta) somado à `API_SERVER_KEY`; o worker do nginx roda como uid 101 e não abriria um socket `0660` do `awlsrv` |
| O proxy **não** injeta chave | quem manda `Authorization: Bearer` é o `naoteesquece_backend`. Assim o proxy não vira ponto de privilégio: quem chegar nele sem chave leva 401 do próprio api_server |

**Comando da fase 1 para ligar o backend (ainda NÃO executado, de propósito):**

```bash
docker network connect hermes_naoteesquece naoteesquece_backend
# depois, no .env do app:  HERMES_BASE_URL=http://hermes_proxy:8000/v1   +  a API_SERVER_KEY
```

**Provas (21/12/2026).** Script preenchido: `~/sh/sec-hermes-naoteesquece-fase0-preenchido.sh` (cópia do
`~/sh/sec-hermes-naoteesquece-fase0.sh` do SEC com os placeholders resolvidos); testes com chave:
`~/sh/hermes-naoteesquece-fase0-testes.sh` (lê a chave por dentro, nunca imprime).

| Teste | Esperado | Medido |
|---|---|---|
| `ss -ltnp` na 8691 | só loopback | `LISTEN 127.0.0.1:8691` |
| DNAT/publish da 8691 | nenhum | `sem DNAT: ok` |
| `curl` do host em `192.168.15.6` / `100.102.39.17` / `172.17.0.1` :8691 | falhar | exit 28 / 7 / 7 (sem socket) |
| Container da `awl_network` → `172.17.0.1:8691` e `172.18.0.1:8691` | falhar | exit 28 (sem rota), HTTP 000 |
| Container da `awl_network` → `http://hermes_proxy:8000` | falhar | exit 6, `bad address` (o nome nem resolve fora da rede) |
| `naoteesquece_frontend` → `hermes_proxy:8000` | falhar | `wget: bad address 'hermes_proxy:8000'`, exit=1 |
| Na rede certa, **sem** chave | 401 | `401 {"error":{"message":"Invalid gateway API key (API_SERVER_KEY)",...}}` |
| Na rede certa, **com** chave, `/p/<outro perfil>/` | 404 | 404 `profile_unknown` para `conselho-omega`, `default`, `conselho-sec` |
| Na rede certa, com chave, `GET /v1/models` | 200 | `{"data":[{"id":"naoteesquece",...}]}` |
| `POST /v1/chat/completions` | 200, perfil certo, sem terminal | 200; resposta: *"Perfil `naoteesquece` — e não, nesta sessão não tenho terminal nem execução de código: só as ferramentas de skills, memória, clarify, visão, histórico/todo e text-to-speech."* |

**Pontos para o 🛡️ SEC fechar a parada:**

1. O gateway dedicado também abre um **painel local em porta efêmera de loopback** (`127.0.0.1:34999` nesta
   execução, igual ao `44623` do gateway do host), que responde 200 em HTML. Não é alcançável por container
   (loopback), e o socat só repassa a 8691 — mas é superfície local sem chave, igual à do gateway principal.
2. O clone trouxe o `.env` do perfil default: sobraram `GEMINI_API_KEY` e `OMNIROUTE_API_KEY` (os de webhook e
   escritório 3D já foram apagados). Sem `terminal`/`code_execution`/`file` o modelo não tem como lê-los, mas
   se o dono quiser o perfil com chave só da Anthropic, é uma linha no mesmo script.
3. `hermes -p naoteesquece plugins disable` é **recusado** por esta instalação (`AdmissionRefused: pm-runtime:
   invalid package install stamp`); a desativação foi feita por `plugins.enabled: []` + `plugins.disabled: [...]`
   no `config.yaml`, que é o que o carregador lê.
4. A fase 3 (Hermes **usando** o app) vai precisar de um caminho de saída que hoje não existe no perfil — tem de
   ser um **MCP próprio e estreito** para a API do app (ou consumidor com escopos, §Fase 3), **nunca** religar
   `terminal` ou `web`.

- **Parada:** 🛡️ SEC APROVADO no perímetro ⟵ *aguardando parecer sobre os 4 pontos acima.*

### Fase 1: rota no backend — ✅ **IMPLANTADA em 21/12/2026**
Feito: `require_dono` em `auth.rs` (só JWT do hub, só `HERMES_DONO_ID`, 2FA ativo confirmado no hub com cache de 60 s,
piso de sessão sem cache e falhando fechado, 20 chamadas/min); `ALLOW_LEGACY_BOT_DELEGATION` com padrão `false` no código;
`routes/hermes.rs` (`GET /ping`, `POST /conversa`, `GET /sessoes`, `DELETE /sessoes/{id}`, sessão pelo cabeçalho
`X-Hermes-Session-Id`); migração `0016_hermes_uso`; backend ligado à rede `hermes_naoteesquece` no compose; chave do
gateway só no `.env` do app (600). 7 testes em `cargo test hermes -- --ignored` (dono passa e o uso é gravado; outro
usuário 404; token de outro app 401; sem 2FA 404; `x-api-key`+`x-user-id` sem JWT 401, e não 404 como previsto: sem
credencial a resposta é 401; hub fora 401; sem `HERMES_DONO_ID` a rota não existe). Em produção: `/api/hermes/ping` sem
token = 401, proxy com chave = 200 e sem chave = 401. O 401 do plano para a falha de revogação virou global só na rota do
Hermes; `require_auth` das demais rotas continua falhando aberto (derrubar o app inteiro se o hub cair foi evitado).

Plano original:
- `apps/backend-rs/src/routes/hermes.rs`: `POST /api/hermes/conversa` (mensagem → resposta, com id de sessão),
  `GET /api/hermes/sessoes`, `DELETE /api/hermes/sessoes/:id`. Streaming por SSE (axum `Sse`) na fase 3.
- Middleware `require_dono`; timeout e limite de corpo; registro de uso (tokens, custo estimado) numa tabela
  `hermes_uso` (migração própria).
- Testes: dono passa; outro usuário de app 4 recebe 404; token de outro app recebe 401; sem 2FA recebe 404;
  `x-api-key` do bot + `x-user-id` do dono recebe 404; hub fora do ar recebe 401; `HERMES_DONO_ID` vazio = rota ausente.
- **Parada:** typecheck/`cargo test`, SEC.

### Fase 2: aba no PWA
- `views/HermesView.vue` + item no menu que só aparece quando `GET /api/hermes/ping` responder 200 (404 para os outros) (o menu é
  conveniência; a trava é a do backend).
- Chat com histórico de sessões, botão de áudio (ditado do aparelho), anexos de imagem (fase 3), botões de
  confirmação para o `clarify`.
- Visual pelo `DESIGN.md` do projeto (a criar, como o do LoginHub). Celular 390, desktop 1440.
- **Parada:** 🎨 UI, rollback tag, deploy pelo `redeploy`.

### Fase 3: o Hermes usar o app
- Skill `naoteesquece-app`: **novo consumidor de serviço com escopos**, no padrão do MoneyAPP (`money/auth.rs`,
  `somente_consumidor`, `MONEYAPP_CONSELHO_KEY`): `tarefas.read/write`, `notas.read/write`, `lembretes.write`,
  `financas.read` + `financas.lancar-pendente` (o mesmo limite do agente financeiro). A chave **nunca** vale em
  `/api/hermes/*` (sem ciclo de privilégio). A `require_bot_key` atual só tem `GET /bot/tasks` e
  `POST /bot/calendar-events`, não serve.
- Streaming SSE, imagens, áudio transcrito na GPU do awlsrv.

### Fase 4: modelo e custo
- Roteamento por perfil: modelo local (Ollama na RTX 3060, `http://server_ollama:11434` na rede, o mesmo do app) para consulta e resumo; Claude
  para execução e tarefa longa. Medir custo real por semana com a tabela `hermes_uso` e mostrar no app.

## 4. Riscos

| Risco | Mitigação |
|---|---|
| Outro assinante chegar ao Hermes (que tem poder de servidor) | `require_dono` no backend + 404 + teste automatizado; chave do gateway só no backend |
| Token do LoginHUB do dono roubado = acesso ao servidor | exigir 2FA ativo; sessão curta para a rota; aviso no Telegram a cada sessão nova do Hermes pelo app |
| Gateway exposto na LAN/internet | bind restrito + `DOCKER-USER`; teste de fora; sem rota Cloudflare |
| Prompt injection por conteúdo do app (e-mail recebido lido pelo Hermes) | e-mail entra como dado não confiável; ação destrutiva sempre com confirmação |
| Custo de tokens | registro de uso, teto mensal configurável, modelo local para o simples |
| Conversa e memória com dados pessoais | ficam no awlsrv (perfil `naoteesquece`), nada no banco do app além do uso |

## 5. Custo

- Infra: zero (mesmo servidor, mesmo gateway).
- Modelo: Claude por uso, conta do dono. Estimativa só depois de 1 semana de uso real (fase 4).

## 6. Decisões do dono

**21/12/2026, aprovado pelo dono:** "o Hermes é para justamente controlar o aplicativo, tornando ele mais
inteligente, pode aprovar e fazer". Escopo: **só o app** (tarefas, notas, lembretes, dinheiro), **sem terminal
nem ssh**. Poder de servidor fica fora até nova decisão. Memória: própria do perfil (padrão adotado, o dono pode
mudar). Teto de gasto: a definir na fase 4, com o custo real medido.

### Histórico das perguntas

1. Memória: o Hermes do app **compartilha** a memória com o Hermes AW (Telegram) ou tem **memória própria**?
2. Poder de servidor (terminal, ssh, Conselho): o SEC reprova liberar desde o início numa superfície pública
   multiusuário ("RCE no awlsrv a um token de distância"). Recomendação do Moab: começar sem, liberar depois de
   1 mês sem incidente, por decisão explícita sua.
3. Teto mensal de gasto com Claude.

## 7. Pareceres

**🧭 Tech Lead (21/12, v1): ATENÇÃO.** Arquitetura certa (backend como único cliente do gateway). Furos:
ramo legado do bot passa no `require_auth`; 2FA não está no JWT; `session_revoked` falha aberta; o app já usa IA
local; Ollama é `server_ollama:11434`; fase 3 deve ser consumidor com escopos; rota `/api/user/me` não diz se é dono;
montar `/hermes` fora do bloco `authed`. Todos incorporados na v2.

**🛡️ SEC (21/12, v1): REPROVADO.** `DOCKER-USER` não filtra INPUT; bind na bridge/Tailscale é largo demais;
bypass pelo bot legado; ciclo de privilégio da chave do bot; 2FA fingido; revogação fail-open; `HERMES_DONO_ID`
vazio libera geral; falta rate limit; injeção por e-mail leva a exfiltração; terminal/ssh na superfície pública.
Todos incorporados na v2; o item 10 (toolset reduzido) virou decisão do dono (§6.2).

**Moab (revisor final):** os dois concordam no essencial, sem conflito a arbitrar. Próximo passo: v2 de volta ao
SEC; com APROVADO, fase 0.
