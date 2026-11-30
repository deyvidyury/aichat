# UI Tokens

Tokens semânticos da interface de terminal. Os "tokens" são papéis que mapeiam para cor ANSI via
`nu-ansi-term` e para símbolos/limites de largura — não há arquivo de tema CSS. Nunca use
`Color::Rgb` novo sem registrar aqui.

## Como usar

```rust
use nu_ansi_term::Color;

// Preferir os helpers já existentes
dimmed_text("  → shell \"ls -la\" [Shell]");
color_text("→", Color::Cyan);

// Direto, quando a camada de render precisa de controle
format!("{}", Color::Green.paint("✓"))
```

| Papel                | Helper / valor                          |
| -------------------- | --------------------------------------- |
| `dim` (contexto)     | `dimmed_text(...)`                      |
| `accent` (destaque)  | `Color::Cyan`                           |
| `ok`                 | `Color::Green`                          |
| `err`                | `Color::Red`                            |
| `warn` (aprovação)   | `Color::Yellow`                         |
| `command` (gerado)   | `Color::Rgb(255, 165, 0)` — já existente |
| `reset`              | `Style::default()` / `.reset()`         |

---

## Papéis semânticos

### `dim` — contexto e metadado

Usado em: linha de tool call, opções de aprovação, spinner, texto `(#)`, duração.

```rust
dimmed_text(&format!("  → {name} \"{args}\" [{class}]"))
```

### `accent` — ação que o usuário reconhece

Usado em: letra de atalho (`y`/`a`/`n`, `e`/`r`/`d`/`c`/`q`), nome de comando sugerido.

### `ok` — sucesso de tool

`✓` + texto de metadado. Só em `IS_STDOUT_TERMINAL`.

### `err` — falha de tool ou erro de execução

`✗` + texto. Erros do programa usam `render_error` (vermelho, sem ícone).

### `warn` — precisa de decisão do usuário

Classe de risco `Mutating` / `Shell` / `Unknown` na linha de aprovação e no status de call.

### `command` — comando de shell gerado pelo modelo

Continua `Rgb(255, 165, 0)` (laranja) em `shell_execute`; não migrar.

---

## Símbolos

| Símbolo | Nome          | Uso                                  |
| ------- | ------------- | ------------------------------------ |
| `→`     | U+2192        | tool call                            |
| `←`     | U+2190        | resultado (quando separado do call)  |
| `✓`     | U+2713        | sucesso                              |
| `✗`     | U+2717        | falha / negação                      |
| `⚙`     | U+2699        | prompt de aprovação                  |
| `·`     | U+00B7        | separador de opções                  |
| `…`     | U+2026        | truncamento                          |
| `►`/`❯` | U+25BA/U+276F | não usar — manter `>` do upstream    |

Regra: símbolo sempre acompanhado de texto — nunca só o símbolo.

---

## Larguras e limites

| Item                    | Limite                       |
| ----------------------- | ---------------------------- |
| Args na linha de call   | 120 chars (truncar com `…`)  |
| Preview de saída        | 3 linhas × 100 chars         |
| Mensagem de erro        | sem limite (não truncar)     |
| Nome de tool            | sem limite (nomes são curtos)|
| Saída de tool → modelo  | `max_tool_output` (16000)    |
| Spinner                 | 80ms por frame               |

Referência de largura de página: 80 colunas é o mínimo garantido; nada de layout acima de 100.

---

## Recuo e espaçamento

| Elemento                | Recuo     |
| ----------------------- | --------- |
| Linha de tool call      | 2 espaços |
| Linha de resultado      | 2 espaços |
| Preview de saída        | 4 espaços |
| Opções de aprovação     | 2 espaços |
| Linha em branco pós-REPL| 1 (já existe em `run_repl_command`) |

Nunca alinhar colunas com padding dinâmico: quebra em terminal estreito.

---

## Modo não-TTY

Quando `IS_STDOUT_TERMINAL == false`:

- nenhuma cor, nenhum símbolo, nenhum spinner;
- tool call vira linha `tool: <name> (<class>)`; resultado vira `tool: <name> exit <code>`;
- output de tool continua indo para o modelo, não para o stdout.

## Tema claro

`light_theme: true` hoje afeta a paleta do markdown (`syntect`). Para as linhas de status:

- `dim` continua `dimmed_text`;
- `ok`/`err`/`warn` mantêm nome do papel (o terminal do usuário decide o tom);
- não introduzir branco fixo como cor de texto.
