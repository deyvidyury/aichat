# UI Registry

Documento vivo. Atualizado a cada elemento de terminal novo. Leia antes de inventar formatação
nova — copie o padrão existente.

## Como usar

1. Verifique se o elemento já existe aqui.
2. Se existe — use exatamente as mesmas strings, cores e larguras.
3. Se não existe — construa seguindo `ui-rules.md` e `ui-tokens.md` e registre aqui.

Depois de construir, adicione: nome, arquivo, contexto e o formato.

---

## Elementos

### Prompt do REPL (`src/repl/line.rs`, `src/tui/editor/layout.rs`)

Prompt esquerdo/direito vêm dos templates `left_prompt` / `right_prompt` do `config.yaml`:

```
{?session {?agent {agent}>}{session}{?role /}}{!session {?agent {agent}>}}{role}{?rag @{rag}}{?session )}{!session >}
```

- Cores por `{color.*}`; nunca hardcode ANSI no prompt.
- Direita mostra consumo de tokens/percentual quando há sessão.
- Renderizado pelo editor próprio (`tui/editor`); o editor não imprime marcador próprio antes da
  linha digitada. Raw mode só durante a leitura da linha (`repl/line.rs`).
- Vi/emacs via config `keybindings`; vi normal desenha cursor em bloco.

### Status de tool call (`src/tui/block.rs::print_tool_call`)

```
  → shell "ls -la src" [Shell]
```

- 2 espaços de recuo; `→`; nome; args JSON entre aspas, truncados em 120 chars; classe entre
  colchetes.
- Cor: dimmed; label `[Mutating]`/`[Shell]`/`[Unknown]` em `warn`.
- Sanitiza nome e args antes da cor.
- `IS_STDOUT_TERMINAL == false`: nada é impresso.

### Resultado de tool (`src/tui/block.rs::print_tool_result`)

```
  ✓ shell (0.42s, exit 0, 12 lines)
```

```
  ✗ shell (0.08s, exit 127, 1 line)
    sh: lsx: command not found
```

- 2 espaços de recuo; `✓` verde em sucesso, `✗` vermelho em falha; nome puro; parênteses com
  duração, exit code e nº de linhas.
- Em falha, até 3 linhas de preview indentadas em 4 espaços, truncadas em 100 chars cada.
- Output completo nunca é impresso aqui: vai para arquivo temporário e para o modelo (truncado).
- Negação pelo usuário:

```
  ✗ shell (denied by user)
```

- Último bloco guardado para Ctrl+O (`tui/block.rs::last_block_text`).

### Aprovação (`src/tool/permission.rs`)

```
⚙ shell: "rm -rf build" [Shell]
  y = allow once · a = always this tool (session) · n = deny 
```

- `⚙` texto puro (sem cor); nome; args truncados em 200 chars com `...`; classe.
- Não usa `inquire`; tecla única via `read_single_key` (default `n`).
- Em tela cheia o TUI é suspenso antes do prompt (`tui/fullscreen.rs::pause`).

### Spinner (`src/utils/spinner.rs`)

```
⠋ Waiting for model 2s
```

- Mensagens: `Generating`, `Waiting for model`, `Running <tool>`; formato
  `<frame> <fase> <segundos>s`, segundos inteiros, 80ms por frame.
- Sanitiza e achata `\n`/`\t` na mensagem.
- Só quando `IS_STDOUT_TERMINAL`; para no primeiro token; só existe com fase ativa.
- Nunca desenhar spinner para `Shell`/`Unknown` (processo filho pode escrever no terminal).
- Na tela cheia vira linha acima do input (`sink::set_spinner`); no inline desenha no stdout.

### Linha de status (`src/tui/status.rs`)

```
deepseek-chat · auto · ~/projects/aichat · coder · inline
```

- Campos em prioridade: modelo (`accent`), modo (`ask`/`auto`/`yolo`), cwd encurtado (`~/` +
  últimos 2 componentes), role/agente, tela (`inline`/`fullscreen`); todos menos o modelo em
  `dimmed_text`; separador ` · `.
- Abaixo de 80 colunas esconde role e tela; campos caem da direita até caber; modelo trunca com
  `…` por display width.
- Inline: impressa uma vez acima do prompt (`print_status_line`). Tela cheia: rodapé fixo.
- Pipe: nada.

### Shell ao vivo (`src/tool/exec.rs`, `src/tui/sink.rs`)

- Enquanto `shell` roda, mostra as últimas 5 linhas de stdout+stderr (ordem de chegada).
- Inline: bloco de 2 espaços de recuo repintado no lugar (`paint_live`, `MoveUp` +
  `Clear(FromCursorDown)`, só TTY).
- Tela cheia: linhas fixas entre o transcript e o spinner (clampadas ao espaço).
- Repinte no máximo a cada 50ms; limpo ao terminar, quando o resumo com exit code aparece.

### Painel de todos (`src/tui/todos.rs`, tool `todo_write`)

```
todos (1/3 done)
  ✓ read spec
  → write code
  · run tests
  … +5 more
```

- Símbolos: `✓` done, `→` in_progress, `·` pending; conteúdo sanitizado e truncado por largura.
- Inline: bloco compacto com 2 espaços de recuo externo, impresso só quando a lista muda.
- Tela cheia: painel fixo acima do input, escondido abaixo de 80 colunas, máximo 8 linhas.
- Lista vazia: `todos (empty)` (só inline).

### Boas vindas (`src/tui/welcome.rs`)

```
    ___
   /   \____
  | o  o    \
   \   __   /
    `-'  `-'
Welcome to aichat 0.30.0
context: 2 AGENTS.md, 1 instructions, 45 skills
  Ctrl+T fullscreen · Ctrl+O expand last tool · Esc interrupt
Type ".help" for additional help.
```

- Mascote corvo provisório; uma vez por sessão no início do REPL.
- Suprimido quando `!tty`, em agent mode e com RAG ativo.
- Linha `context: ...` (de `LoadedContext::summary_line`) só lista categorias > 0; omitida
  quando `context_load` está off ou nada foi carregado.

### Comando `.context` (`src/repl/mod.rs`)

```
AGENTS.md [ancestor]: /home/u/proj/AGENTS.md (1234 B)
Instructions [project]: /home/u/proj/.github/copilot-instructions.md (456 B)
skill: demo [project] does demo things
total: 1690 chars
```

- Uma linha por source: `KIND [scope]: path (N B[, truncated])`; scope `global`/`ancestor`/
  `project`. Path sanitizado.
- Uma linha por skill: `skill: nome [project|global] descrição` (descrição cortada em 100
  chars com `…`).
- Rodapé `total: N chars` + ` (truncated)` se o bloco foi cortado; vazio → `context: none loaded`.
- Com `context_load` off: `context load is disabled`.
- Saída por `outln!` (sink); segue a linha em branco que fecha todo comando do REPL.

### Tela cheia (`src/tui/fullscreen.rs`)

- Alternate screen + raw mode (`TerminalSession`, Drop restaura); bracketed paste ligado.
- Layout fixo de cima para baixo: transcript (scroll com PageUp/PageDown, segue o tail), live
  shell, spinner, todos, input (cursor + bracket paste), status no rodapé.
- Hard wrap por display width (`wrap_rows`); painéis clampam ao espaço restante.
- Redraw só em evento (tecla, stream/chunk, resize, `sink::redraw`); sem tick.
- Ctrl+O alterna a expansão do último bloco; Ctrl+T volta ao inline; Esc/Ctrl+C abortam quando
  há turno rodando.

### Erro (`src/render/mod.rs::render_error`)

- Prefixo `Error: ` em vermelho, mensagem crua do `anyhow` sanitizada; sem wrap.
- Em REPL: linha em branco depois do erro.

### Bloco de markdown em streaming (`src/render/stream.rs`)

- Render incremental com raw mode (inline); posiciona cursor por `cursor::MoveTo` e
  `terminal::Clear(FromCursorDown)`.
- Sanitiza `SseEvent::Text` antes do render.
- Na tela cheia o stream é capturado cru (`capture_stream`) para o transcript.
- Não alterar essa lógica sem necessidade; é sensível a terminal (kitty, Termux).

### Linha de eco do comando de shell gerado (`src/main.rs::shell_execute`)

- Comando gerado em laranja `Rgb(255, 165, 0)`.
- Opções `execute | revise | describe | copy | quit` com primeira letra em ciano.