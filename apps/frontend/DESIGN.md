# Design — Não Te Esquece (frontend)

Referência rápida dos temas do app. Cor **só por token**: nenhum componente deve escrever
um HEX de superfície direto; quem precisa de cor nova acrescenta token aqui e nos três modos.

## Onde mora cada coisa

| Arquivo | Papel |
|---|---|
| `src/composables/useTheme.ts` | `ThemeMode = 'dark' \| 'light' \| 'glass'`, cor de destaque, classes no `<html>` |
| `src/styles/main.css` | tokens de `dark` (`:root`) e de `light` (`html.light`), `.card`, `.modal-*` |
| `src/styles/glass.css` | **tudo** do modo Vidro, escopado em `html.glass` |
| `src/styles/money.css` | tokens `--m-*` da aba Dinheiro, que apontam para os tokens do app |
| `src/components/SettingsModal.vue` | seletor dos três modos + cor de destaque |

O modo é gravado em `localStorage['theme-mode']` (valor desconhecido cai em `dark`) e a cor de
destaque em `localStorage['theme-accent']`. `apply()` liga/desliga `html.light` e `html.glass`
de forma mutuamente exclusiva — `html.light.glass` daria texto branco sobre card branco.

## Os três modos

| | **Escuro** (padrão) | **Claro** | **Vidro** |
|---|---|---|---|
| classe no `<html>` | nenhuma | `light` | `glass` |
| canvas | `#1c1c1e` sólido | `#f2f2f7` sólido | gradiente fixo em `body::before` |
| superfícies | sólidas | sólidas | translúcidas (vidro) |
| `backdrop-filter` | não | não | só no chrome fixo |
| destaque do financeiro | card lima | card lima | 4 cards sólidos com gradiente + lima |

Escuro e Claro **não mudaram** com a entrada do Vidro: a diferença de pixel entre antes e depois
é zero em todas as telas medidas, menos a linha "Tema" das Configurações, que ganhou o terceiro
botão.

## Modo Vidro — tokens

Estilo visionOS / *liquid glass* escuro: janela cinza-grafite translúcida sobre um gradiente
fixo, borda interna clara de 1 px, cantos grandes e cards de destaque sólidos e saturados.

### Tokens do app (sobrescrevem o `:root`)

```
--bg:          rgba(255,255,255,0.055)   superfícies internas; as cascas de tela viram transparentes
--bg-side:     rgba(22,22,28,0.58)       barra lateral e dock
--bg-card:     rgba(28,28,34,0.62)       cards e painéis
--bg-hover:    rgba(255,255,255,0.10)
--border:      rgba(255,255,255,0.12)
--border-soft: rgba(255,255,255,0.07)
--text:        #ffffff
--muted:       #c7c7d1    (o #8e8e93 do escuro dá 3,31:1 no vidro e REPROVA em AA)
--muted2:      #b8b8c2
```

### Tokens próprios do vidro

```
--glass-blur      20px (12px no celular)      --glass-saturate   160%
--glass-tint      rgba(28,28,34,0.62)         --glass-tint-deep  rgba(16,16,20,0.78)  (modal, dock)
--glass-inner     rgba(0,0,0,0.25)            --glass-border     rgba(255,255,255,0.12)
--glass-highlight inset 0 1px 0 0 rgba(255,255,255,0.14)
--glass-shadow / --glass-shadow-sm
--radius-window 28px   --radius-card 20px   --radius-inner 14px
```

### Cards de destaque (sólidos, sem blur — o contraponto do vidro)

```
--grad-magenta  #9b1f8a → #6d1a7a   tinta clara (--on-grad-dark  #ffffff)
--grad-green    #27624a → #1f4d3a   tinta clara
--grad-sky      #9cc7ff → #7fb3f5   tinta ESCURA (--on-grad-light #141418)
--grad-orange   #f0922b → #d9731a   tinta ESCURA
```

`#fff` sobre `#9cc7ff` dá 1,75:1 e sobre `#f0922b` dá 2,37:1 — os cards claros levam tinta
escura, nunca branca. Na aba Dinheiro os cinco KPIs ficam, em ordem: magenta (Saldo), céu
(Faturas), verde (Receitas), laranja (Despesas), lima (Custo fixo, já existia).

### Fundo da página

`html.glass body::before` com `position: fixed; inset: 0; z-index: -1` (nunca
`background-attachment: fixed`, que quebra no iOS) e três `radial-gradient` compostos com
`color-mix(... , #07070a)`. Compor o destaque **com preto** trava o pico de luminância em
L ≤ 0,05 qualquer que seja a cor escolhida pelo dono — é isso que garante o AA do vidro sem
depender de papel de parede.

## Regras que não se quebram

1. **`backdrop-filter` só no chrome fixo**: barra lateral, dock inferior, painel de modal.
   Item de lista, card, chip, badge e FAB usam cor translúcida **sem** filtro — borrar N vezes
   por frame é gargalo de pintura (ver o comentário em `main.css` sobre o `.card`).
2. **Nunca blur num ancestral de elemento `fixed`**: `backdrop-filter` vira *containing block*
   e tira modais e menus do lugar. Por isso a janela (`.glass-window`) não tem filtro.
3. **Contraste AA (≥ 4,5:1)** para texto sobre vidro. Se precisar de mais, escureça o vidro —
   nunca clareie o texto para cinza.
4. **Fallbacks**: `@supports not (backdrop-filter)` e
   `@media (prefers-reduced-transparency: reduce)` trocam o vidro por sólido;
   `prefers-reduced-motion` corta transição de blur/opacidade. Nos três o contraste **sobe**.
5. **Safe area**: dock inferior com `padding-bottom: max(6px, env(safe-area-inset-bottom))`.
6. `.card` e `.modal-panel` usam `surface-*` do `tailwind.config.ts`, que são **HEX fixos** e
   **não** seguem os tokens do tema — qualquer modo novo precisa sobrescrevê-los explicitamente.
7. Comparação de tema em código: use `theme.value !== 'light'` para decidir paleta escura
   (`=== 'dark'` deixa o Vidro cair na paleta clara).

## Classes auxiliares do Vidro

| Classe | Onde | Efeito em `html.glass` |
|---|---|---|
| `glass-canvas` | casca de tela inteira (raiz do Dashboard) | fundo transparente, o gradiente aparece |
| `glass-window` | `<main>` do Dashboard | painel grafite translúcido, de borda a borda (sem margem nem cantos arredondados) |

Fora do modo Vidro as duas não têm nenhum estilo — são inertes nos modos Escuro e Claro.
