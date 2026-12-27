# UI Rules

Regras da UI de terminal (spec 0001, M5). **Inline por padrão**, tela cheia opcional com Ctrl+T.
Alvo: Termux em tablet Android fraco — frame custa caro, idle não pode rodar timer.

## Princípios

- **Inline é o padrão.** O texto rola no terminal. Tela cheia é opcional (Ctrl+T) com `ratatui`
  0.30 em alternate screen.
- **Idle sem timer.** Spinner só existe com fase ativa; a tela cheia redesenha só em evento
  (tecla, chunk de stream, resize, mudança de estado). Sem polling de frame.
- **Um sink.** `print!`/`println!`/`eprintln!` em `src/` (fora `main.rs`/`serve.rs`) passam por
  `tui::sink` (`out!`/`outln!`/`errln!`). Em tela cheia vira transcript; suspenso (aprovação) vai
  direto ao terminal.
- **Sanitizar antes da cor.** Texto externo (modelo, tool, arquivo, nome, args) passa por
  `tui::sanitize` antes de `dimmed_text`/`color_text`, nunca depois.
- **Uma linha por evento.** Call, resultado e erro são uma linha cada; preview de até 3 linhas.
  Blocos de tool no estilo Claude Code, recuo de 2 espaços.
- **Pipe é texto puro.** Sem cor, spinner, status de tool, tela cheia ou boas vindas.

## Modos de tela

| Modo       | Ativação                  | Render |
| ---------- | ------------------------- | ------ |
| Inline     | padrão                    | saída rolando; editor próprio; linha de status uma vez acima do prompt |
| Tela cheia | Ctrl+T com input em idle  | transcript com scroll, live, spinner, todos, input e status fixos no rodapé |

Ctrl+T alterna os modos e é interceptado antes do editor (`repl/line.rs`, `repl/fullscreen.rs`).

## Raw mode

| Fase                            | Raw mode |
| ------------------------------- | -------- |
| Editor de linha (inline)        | ON só enquanto lê a linha; guard restaura raw, bracketed paste e cursor |
| Tela cheia                      | ON durante a sessão; `TerminalSession` Drop restaura |
| Tela cheia suspensa (aprovação) | OFF |
| Execução de tool                | OFF |
| Streaming markdown (inline)     | ON em `render/stream.rs`; na tela cheia o stream vai cru para o transcript |

- Todo caminho de saída restaura o terminal (guard `Drop`), inclusive em erro.
- Raw mode engole Ctrl+C como tecla: com tool rodando, raw fica OFF para o SIGINT chegar.

## Teclas

| Tecla           | Ação |
| --------------- | ---- |
| Ctrl+T          | alterna inline ↔ tela cheia |
| Ctrl+O          | expande o último bloco de tool (inline reimprime; tela cheia alterna) |
| Esc             | interrompe o turno (editor vi: volta ao modo normal com input vazio) |
| Ctrl+C          | interrompe o turno; com input vazio sai do programa |
| Ctrl+D          | sai (em input vazio) |
| Ctrl+J / Shift+Enter | nova linha no input |
| Tab / Shift+Tab | completion |
| Ctrl+R          | busca no histórico (emacs) |
| PageUp/PageDown | scroll do transcript na tela cheia |
| Vi / emacs      | config `keybindings`; padrão emacs |

## Conteúdo das linhas

- Recuo de 2 espaços para linhas de tool; 4 para preview de saída.
- Truncar: args 120 chars, preview 100 chars/linha, máximo 3 linhas; sempre `…`, nunca no meio de
  multibyte. Largura sempre por display width (`fit_width`).
- Duração `0.42s` (2 casas); linhas `1 line` / `12 lines`.
- Spinner: `<frame> <fase> <segundos>s`; fases `Waiting for model`, `Running <tool>`,
  `Generating`; 80ms por frame; sem spinner para `Shell`/`Unknown` (o filho pode escrever); para
  no primeiro token.
- Linha de status: `modelo · modo · cwd · role/agente · tela`. Abaixo de 80 colunas esconde
  role/tela; campos caem da direita até caber; modelo trunca com `…`. Inline: uma vez acima do
  prompt; tela cheia: rodapé fixo.
- Shell ao vivo: últimas 5 linhas de stdout+stderr, repinte no máximo a cada 50ms; bloco limpo no
  fim, onde o resumo mostra o exit code. O modelo recebe a saída limitada por `max_tool_output`.
- Painel de todos: inline imprime bloco compacto só quando a lista muda; tela cheia desenha
  painel fixo (escondido abaixo de 80 colunas), máximo 8 linhas, `… +N more`.
- Boas vindas: mascote corvo provisório + dicas (Ctrl+T, Ctrl+O, Esc, `.help`), uma vez por
  sessão; suprimido em agent, RAG e não-TTY.
- Ctrl+O: inline reimprime o bloco completo (do arquivo de truncamento se preciso); tela cheia
  alterna expandir/recolher.

## Cor

- Só via `nu-ansi-term` (helpers) e tokens de `ui-tokens.md`. Nenhum `\x1b[...` literal fora de
  `render/`. Cor nunca é o único sinal: acompanha símbolo ou texto.
- `light_theme: true`: `dimmed_text` continua válido; papéis `ok`/`err`/`warn` mantêm o tom.
- Em pipe: sem cor.

## Movimento e animação

- Spinner 80ms por frame; streaming em lote de 50ms (já existente).
- Movimento de cursor só em: `render/stream.rs`, `tui/sink.rs::paint_live`, `tui/editor` +
  `repl/line.rs`, `tui/fullscreen.rs` (ratatui).
- Live inline usa `MoveUp` + `Clear(FromCursorDown)` para repintar no lugar; só em TTY.

## Interrupção

- Ctrl+C/Esc com stream ativo: cancela a resposta e volta ao prompt.
- Ctrl+C/Esc com tool ativa: mata a árvore (`kill_all`) e encerra o turno.
- Mensagem após abort: só `Aborted.`, sem banner. Em tela cheia, as teclas são interceptadas no
  loop (`repl/fullscreen.rs`) antes do editor.

## Aprovação

- Uma pergunta por tool call; nunca empilhar prompts.
- Texto em `tool/permission.rs`; default `n`; tecla única `y`/`a`/`n` (`read_single_key`, sem
  `inquire`).
- `a` vale para a sessão daquela tool; informado na linha de opções.
- Tela cheia: TUI suspenso (sai do alternate screen, raw off), prompt no terminal normal, depois
  reentra. Não-TTY: `Ask` → `Deny`.

## Responsividade

- Não assumir > 80 colunas (tablet ~90, possível split screen).
- Sem padding fixo além de 2/4 espaços; sem colunas alinhadas.
- Evitar emojis: usar `→ ← ✓ ✗ ⚙ · …` e os frames do spinner.
- Painéis da tela cheia clampam ao espaço restante; o transcript encolhe, nunca some.

## O que não fazer

- Não mostrar JSON cru de tool call sem truncar.
- Não imprimir output completo de tool no terminal (vai para arquivo temporário).
- Não usar `position`/`Clear` fora dos donos listados em "Movimento e animação".
- Não adicionar prompt `inquire` no fluxo de tool.
- Não alterar `left_prompt`/`right_prompt` do usuário.
- Não quebrar `--no-stream`, `--dry-run`, `--serve`: nesses modos a UI é texto puro.