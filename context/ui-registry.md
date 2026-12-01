# UI Registry

Documento vivo. Atualizado a cada elemento de terminal novo. Leia antes de inventar formatação nova —
copie o padrão existente.

## Como usar

1. Verifique se o elemento já existe aqui.
2. Se existe — use exatamente as mesmas strings, cores e larguras.
3. Se não existe — construa seguindo `ui-rules.md` e `ui-tokens.md` e registre aqui.

Depois de construir, adicione: nome, arquivo, contexto (stream / tool / prompt / REPL) e o formato.

---

## Elementos

### Prompt do REPL (`src/repl/prompt.rs`)

Prompt esquerdo/direito vêm dos templates `left_prompt` / `right_prompt` do `config.yaml`:

```
{?session {?agent {agent}>}{session}{?role /}}{!session {?agent {agent}>}}{role}{?rag @{rag}}{?session )}{!session >}
```

- Cores por `{color.*}`; nunca hardcode ANSI no prompt.
- Direita mostra consumo de tokens/percentual quando há sessão.
- O prompt é renderizado pelo `reedline`; não imprimir marcador próprio antes da linha digitada.

### Status de tool call (`src/render/mod.rs::print_tool_call` — M3)

```
  → shell "ls -la src" [Shell]
```

- 2 espaços de recuo; seta `→`; nome da tool; args entre aspas, truncados em 120 chars;
  classe entre colchetes.
- Cor: dimmed. Classe `Mutating`/`Shell`/`Unknown` pode ir em amarelo (ver `ui-tokens.md`).
- Em `IS_STDOUT_TERMINAL == false`: nada é impresso (status é TTY-only; pipe = só o texto do modelo).

### Resultado de tool (`src/render/mod.rs::print_tool_result` — M3)

```
  ✓ shell (0.42s, exit 0, 12 lines)
```

```
  ✗ shell (0.08s, exit 127, 1 line)
    sh: lsx: command not found
```

- 2 espaços de recuo; `✓` verde em sucesso, `✗` vermelho em falha; nome entre backticks? não — nome
  puro; parênteses com duração, exit code e nº de linhas.
- Em falha, até 3 linhas de preview indentadas em 4 espaços, truncadas em 100 chars cada.
- Output completo nunca é impresso aqui: vai para arquivo temporário e para o modelo (truncado).
- Negação pelo usuário:

```
  ✗ shell (denied by user)
```

### Aprovação (`src/tool/permission.rs` — M2)

```
⚙ shell: "rm -rf build" [Shell]
  y = allow once · a = always "shell" (session) · n = deny
```

- `⚙` dimmed; nome da tool; args truncados; classe.
- Linha de opções em dimmed; letras `y`/`a`/`n` em ciano.
- Não usa `inquire`; lê tecla única com `read_single_key`.

### Spinner (`src/utils/spinner.rs`, existente)

- Mensagens: `Generating`, `Waiting for model`, `Running <tool>`.
- Só quando `IS_STDOUT_TERMINAL`; para no primeiro token recebido.
- Nunca desenhar spinner com processo filho em execução — o filho pode escrever no terminal.

### Erro (`src/render/mod.rs::render_error`, existente)

- Prefixo em vermelho, mensagem crua do `anyhow` (sem wrap de "algo deu errado").
- Em REPL: linha em branco depois do erro.

### Bloco de markdown em streaming (`src/render/stream.rs`, existente)

- Render incremental com raw mode; posiciona cursor por `cursor::MoveTo` e
  `terminal::Clear(FromCursorDown)`.
- Não alterar essa lógica sem necessidade; é sensível a terminal (kitty, Termux).

### Linha de eco do comando de shell gerado (`main.rs::shell_execute`, existente)

- Comando gerado em laranja `Rgb(255, 165, 0)`.
- Opções `execute | revise | describe | copy | quit` com primeira letra em ciano.
