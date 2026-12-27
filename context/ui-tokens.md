# UI Tokens

Tokens semânticos da UI de terminal (spec 0001). Mapeiam para cor ANSI via `nu-ansi-term` e para
símbolos/limites de largura — não há arquivo de tema. Nunca use `Color::Rgb` novo sem registrar
aqui.

## Como usar

```rust
use nu_ansi_term::Color;

// Preferir os helpers existentes
dimmed_text("  → shell \"ls -la\" [Shell]");
color_text("→", Color::Cyan);

// Direto, quando a camada de render precisa de controle
format!("{}", Color::Green.paint("✓"))
```

| Papel               | Helper / valor                           | Uso |
| ------------------- | ---------------------------------------- | --- |
| `dim` (contexto)    | `dimmed_text(...)`                       | tool call/resultado, status (campos não-modelo), preview, separador, opções |
| `accent` (destaque) | `color_text(..., Color::Cyan)`           | modelo na linha de status; `→` de todo `in_progress` |
| `ok`                | `color_text(..., Color::Green)`          | `✓` de sucesso e de todo `done` |
| `err`               | `color_text(..., Color::Red)`            | `✗` de falha/negação, `render_error` |
| `warn`              | `Color::Yellow`                          | label de classe `Mutating`/`Shell`/`Unknown` na linha de call |
| `command` (gerado)  | `Color::Rgb(255, 165, 0)` — já existente | comando gerado em `shell_execute`; não migrar |
| `reset`             | `Style::default()` / `.reset()`          | — |

## Papéis semânticos

- **`dim`** — linha de tool call, resultado, status (modo/cwd/role/tela), preview, separador
  ` · `, todo `pending` (`·`). No target `Shell`/`Unknown` a label da classe vai em `warn`.
- **`accent`** — modelo na linha de status; `→` do item de todo `in_progress`.
- **`ok`** — `✓` + metadado em sucesso.
- **`err`** — `✗` + metadado; erros do programa via `render_error` (vermelho).
- **`warn`** — label `[Mutating|Shell|Unknown]` na linha de call.
- **`command`** — comando gerado pelo modelo em `shell_execute`.
- **Aprovação** — texto puro, sem cor própria (renderizado com a tela suspensa).
- **Spinner** — texto puro, sem cor.

## Símbolos

| Símbolo        | Nome              | Uso |
| -------------- | ----------------- | --- |
| `→`            | U+2192            | tool call / todo `in_progress` |
| `←`            | U+2190            | reservado (resultado separado do call) |
| `✓`            | U+2713            | sucesso / todo `done` |
| `✗`            | U+2717            | falha / negação |
| `⚙`            | U+2699            | prompt de aprovação |
| `·`            | U+00B7            | separador de opções/status, todo `pending` |
| `…`            | U+2026            | truncamento |
| `⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏` | U+280B… | frames do spinner |
| `►`/`❯`        | U+25BA/U+276F     | não usar — manter `>` do upstream |

Regra: símbolo sempre acompanhado de texto; nunca só o símbolo.

## Larguras e limites

| Item                    | Limite |
| ----------------------- | ------ |
| Args na linha de call   | 120 chars, trunca com `…` |
| Args no prompt de aprovação | 200 chars, trunca com `...` |
| Preview de saída        | 3 linhas × 100 chars |
| Mensagem de erro        | sem limite (não truncar) |
| Nome de tool            | sem limite (nomes são curtos) |
| Saída de tool → modelo  | `max_tool_output` (16000) |
| Spinner                 | 80ms por frame; segundos inteiros |
| Streaming               | lote de 50ms |
| Shell ao vivo           | 5 linhas, flush 50ms, linha parcial > 1024 chars emitida cedo |
| Painel de todos         | máx. 8 linhas; escondido < 80 colunas; `… +N more` |
| Linha de status         | compacta < 80 colunas; trunca com `…` |
| Largura de página       | 80 colunas garantido; nada de layout acima de 100 |

## Recuo e espaçamento

| Elemento                   | Recuo |
| -------------------------- | ----- |
| Linha de tool call         | 2 espaços |
| Linha de resultado         | 2 espaços |
| Preview de saída           | 4 espaços |
| Shell ao vivo              | 2 espaços (inline) |
| Painel de todos (tela cheia)| header 0, itens 2 espaços |
| Opções de aprovação        | 2 espaços |
| Linha em branco pós-REPL   | 1 (já existe em `run_repl_command`) |

Nunca alinhar colunas com padding dinâmico: quebra em terminal estreito.

## Modo não-TTY

Quando `IS_STDOUT_TERMINAL == false`:

- nenhuma cor, símbolo, spinner, linha de status, tela cheia, boas vindas ou bloco live;
- status de tool (call/resultado) não é impresso: pipe = só o texto do modelo;
- output de tool continua indo para o modelo, não para o stdout.

## Tema claro

`light_theme: true` hoje afeta a paleta do markdown (`syntect`). Para os tokens:

- `dim` continua `dimmed_text`;
- `ok`/`err`/`warn` mantêm o papel (o terminal do usuário decide o tom);
- não introduzir branco fixo como cor de texto.