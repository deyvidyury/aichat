# Arquitetura

## Stack

| Camada       | Ferramenta                                    | Papel                                  |
| ------------ | --------------------------------------------- | -------------------------------------- |
| Linguagem    | Rust 2021                                     | Binário único, sem runtime instalado   |
| Async        | `tokio` 1.34 (rt-multi-thread, signal, time)  | Turno, stream, sinal                   |
| Processos    | `tokio::process` + `libc` (unix)              | Tool externa e `shell` abortáveis      |
| UI terminal  | `crossterm` 0.29 + `ratatui` 0.30 + editor próprio | Inline por padrão; tela cheia opcional |
| Cor          | `nu-ansi-term` 0.50                           | Tokens de cor do terminal              |
| HTTP/SSE     | `reqwest` 0.12 (rustls) + `reqwest-eventsource` | Chat completions e `http_fetch`      |
| Markdown     | `syntect` + `textwrap`                        | Render incremental do stream           |
| Config       | `serde` + `serde_yaml`                        | `config.yaml`, `models.yaml`           |
| CLI          | `clap` 4.4 derive                             | Flags                                  |
| Prompt       | `inquire` 0.7                                 | Input pontual (`revise`, variáveis)    |

## Estrutura de pastas (estado alvo)

```
/
├── AGENTS.md                       → instruções permanentes do repositório
├── context/                        → esta pasta (documentação, sem código)
│   └── workflow.md                 → protocolo de execução (tarefa/sessão/marco)
├── Cargo.toml
├── config.example.yaml
├── config.agent.example.yaml
├── models.yaml
├── Argcfile.sh
├── scripts/                        → completions + shell integration
└── src/
    ├── main.rs                     → bootstrap, dispatch de modo, SIGINT
    ├── cli.rs                      → flags (inclui --approval-mode)
    ├── agent.rs                    → NOVO (M3): agent_turn()
    ├── function.rs                 → tool calling: declaração, dispatch, eval
    ├── serve.rs
    ├── context/                    → contexto de sessão (M6, spec 0002)
    │   ├── mod.rs                  → descoberta, LoadedContext, render_block/apply
    │   ├── frontmatter.rs          → parser YAML frontmatter (stdlib)
    │   └── glob.rs                 → matcher applyTo `*`, `**`, `?`
    ├── tool/                       → NOVO (M1/M2)
    │   ├── mod.rs                  → ToolSpec, RiskClass, registro
    │   ├── exec.rs                 → spawn + kill de árvore (M1)
    │   ├── builtin.rs              → shell, fs_*, http_fetch (M2)
    │   └── permission.rs           → decide() + prompt de aprovação (M2)
    ├── client/
    │   ├── mod.rs                  → registro de tipos de client
    │   ├── common.rs               → trait Client, call_chat_completions*
    │   ├── openai.rs               → protocolo + reasoning_content
    │   ├── openai_compatible.rs
    │   ├── deepseek.rs             → NOVO (M4): alias sobre openai-compatible
    │   ├── stream.rs               → SseHandler, sse_stream, json_stream
    │   └── ...                     → claude, gemini, cohere, bedrock, vertexai, azure
    ├── config/
    │   ├── mod.rs                  → Config + campos novos
    │   ├── input.rs                → Input, merge_tool_results
    │   ├── agent.rs                → Agent, AgentDefinition, AgentConfig
    │   ├── role.rs / session.rs
    ├── render/
    │   ├── mod.rs                  → render_stream / render_error
    │   ├── markdown.rs
    │   └── stream.rs               → render incremental em raw mode
    ├── repl/
    │   ├── mod.rs                  → REPL loop, comando .help etc.
    │   ├── completer.rs            → completion (Tab)
    │   ├── line.rs                 → editor inline sobre crossterm
    │   └── fullscreen.rs           → loop da tela cheia (Ctrl+T)
    ├── tui/                        → NOVO (M5, spec 0001)
    │   ├── sink.rs                 → captura/transcript, spinner, shell ao vivo
    │   ├── sanitize.rs             → remove ANSI/controle
    │   ├── block.rs                → blocos de tool + Ctrl+O
    │   ├── status.rs               → linha de status
    │   ├── todos.rs                → painel de todos + todo_write
    │   ├── welcome.rs              → cabeçalho de boas vindas
    │   ├── fullscreen.rs           → ratatui 0.30: ViewState, render, suspensão
    │   └── editor/                 → editor próprio (buffer, história, layout, completion)
    └── utils/
        ├── abort_signal.rs         → AbortSignal + install_sigint_handler (M1)
        ├── command.rs              → run_command síncrono (loader, editor)
        ├── spinner.rs
        └── ...
```

## Fronteiras do sistema

| Pasta          | É dona de                                                                        |
| -------------- | -------------------------------------------------------------------------------- |
| `tool/`        | Decisão de permissão, classificação de risco, execução de processo, tools nativas |
| `agent.rs`     | Orquestração do turno (loop, limite, abort entre steps). Não executa tool.        |
| `function.rs`  | Contrato de tool call: dedup, validação de argumentos, despacho built-in/externo |
| `client/`      | Protocolo HTTP/SSE e parsing de cada provider. Nenhuma decisão de permissão.      |
| `config/`      | Carregamento, defaults, env override, validação. Sem I/O de rede.                 |
| `render/`      | Streaming de markdown, `render_error`. Nunca decide nem executa.                  |
| `tui/`         | Captura/sanitização/render, blocos, status, editor, tela cheia. Não decide permissão. |
| `repl/`        | Loop do REPL, leitura de linha e fullscreen; comandos `.xxx`. Delega a `agent.rs`. |
| `context/`     | Documentação apenas. Nenhum código roda daqui.                                    |
| `src/context/` | Descoberta de AGENTS.md/instructions/skills, bloco de contexto e `SkillMeta::load`. Só leitura de disco; sem rede, sem processo. |

## Fluxos

### Turno de agente (`agent.rs` — M3)

```
usuário digita / CLI text
        ↓
agent_turn(config, input, abort)
        ↓ loop (step = 1..max_tool_steps)
call_chat_completions[_streaming] → (texto, tool_calls)
        ↓
abort? ──sim──► encerra turno e volta ao prompt
        ↓ não
tool_calls vazio? ──sim──► salva sessão / autoname / compress → fim
        ↓ não
eval_tool_calls(config, calls, abort)  → Vec<ToolResult>
        ↓
input.merge_tool_results(texto, results) → próximo step
        ↓
step > max_tool_steps ──► erro claro: "tool step limit reached (N)"
```

O mesmo `agent_turn()` é usado por `main.rs` (`start_directive`) e por `repl/mod.rs` (`ask`).
Nenhuma recursão duplicada.

### Despacho de tool (`function.rs` + `tool/`)

```
ToolCall { name, arguments, id }
        ↓
builtin registrado com esse nome? ──sim──► RiskClass conhecida
        ↓ não
functions.json / agent functions   ──sim──► RiskClass::Unknown
        ↓ não
erro "Unexpected call: <name>"
        ↓
permission::decide(approval_mode, class, allowlist_sessão)
        ↓ Allow ──────────────► exec (built-in ou externo)
        ↓ Ask ─── TTY ───────► prompt y/a/n → Allow | Deny (grava allowlist)
        ↓ Ask ─── não-TTY ──► Deny
        ↓ Deny ───────────────► output = {"error":"denied by user"}
        ↓
ToolResult { call, output }
```

Negação **não** aborta o turno: vira resultado e o modelo escolhe outro caminho.

### Contexto de sessão (`src/context/`, spec 0002)

```
Config::init (config.yaml + env AICHAT_CONTEXT_LOAD)
        ↓
main::run: --no-context? → reload_context(context_files)
        ↓ context_load == false: não lê nada, LoadedContext vazio
        ↓ context_load == true : load_current(files)
  AGENTS.md  ~/.config/aichat/AGENTS.md + cwd/ancestrais até o home (geral→cwd)
  instructions  ~/.config/aichat/instructions.md, .github/copilot-instructions.md,
                .github/instructions/*.instructions.md (applyTo casa cwd relativo à raiz
                do projeto (.git) e --file dentro da raiz; URLs ignoradas)
  skills     ~/.agents/skills, ~/.copilot/skills, .agents/skills, .github/skills
             (projeto vence global; descrição ≤500 chars)
        ↓ por source: load limitado a 8192 B, UTF-8 lossy, sanitize, cap total 24000 chars
        ↓
Config.context (cache, reload em use_session) + context_files
        ↓ na montagem da requisição (Input::prepare_completion_data, serve.rs)
LoadedContext::apply(&mut messages) → anexa bloco após o prompt de role/agente/--prompt
        ↓
modelo vê nomes/descrições; tool `skill` (ReadOnly) carrega SKILL.md + lista
references/ e scripts/ por nome achado no mapa descoberto (nunca vira path)
```

O bloco nunca é gravado na sessão; `--dry-run` (`echo_messages`) não mostra o bloco. Com
`context_load` off: sem leitura, system prompt igual ao padrão e `skill` fora de
`select_functions`. Visibilidade: linha `context: ...` no cabeçalho de boas vindas (TTY) e
comando `.context`, ambos lendo o mesmo `LoadedContext`.

### Interrupção e kill (M1)

```
Ctrl+C (raw mode OFF durante tool)
        ↓
SIGINT → install_sigint_handler
        ↓
abort_signal.set_ctrlc()  +  registry.kill_all()
        ↓
kill_tree(pid):
  unix    : killpg(SIGTERM) → 2s → killpg(SIGKILL)
  windows : taskkill /PID <pid> /T /F
        ↓
child.wait() retorna → tool devolve Err(aborted)
        ↓
agent_turn encerra o turno (não realimenta o modelo)
        ↓
REPL volta ao prompt com o AbortSignal resetado
```

Detalhe crítico: enquanto um processo filho roda, o terminal **não** pode estar em raw mode — raw
mode engole o Ctrl+C como *key event* e o SIGINT nunca chega ao grupo de processos.

### Tela e UI (`tui/`, spec 0001)

- **Inline (padrão):** editor próprio lê a linha em raw mode só durante a linha; saída rola no
  terminal; `tui/sink` imprime direto e repinta o bloco live com `MoveUp`/`Clear`.
- **Tela cheia (Ctrl+T):** `TerminalSession` entra em alternate screen + raw; `sink::begin_capture`
  manda tudo para o transcript; `ViewState` desenha transcript, live, spinner, todos, input e
  status; loop `tokio::select!` sobre `EventStream`, `sink::redraw` e o canal de `done` (sem tick).
- **Aprovação:** `tui/fullscreen::pause` pede à UI que suspenda (sai do alternate screen, raw off);
  `prompt_approval` roda no terminal normal; ao voltar, `TerminalSession` reentra.
- **Shell ao vivo:** `tool/exec.rs::run_child_capture` lê stdout/stderr por tarefas tokio, mantém
  ring de 5 linhas e chama `sink::set_live` a cada ≤50ms; o buffer completo segue para a tool.
- **Todos:** tool `todo_write` (`ReadOnly`) valida e substitui o estado em memória; inline imprime
  quando muda, tela cheia desenha painel fixo; reseta ao trocar/encerrar sessão.

### Autorização / permissão

| Classe     | Tools                                          | `ask` | `auto` | `yolo` |
| ---------- | ---------------------------------------------- | ----- | ------ | ------ |
| `ReadOnly` | `fs_read`, `fs_list`, `fs_search`, `fs_stat`, `todo_write`, `skill` | Ask | Allow | Allow |
| `Mutating` | `fs_write`, `fs_edit`, `fs_rm`                 | Ask   | Ask    | Allow  |
| `Shell`    | `shell`                                        | Ask   | Ask    | Allow  |
| `Network`  | `http_fetch`                                   | Ask   | Allow  | Allow  |
| `Unknown`  | tool externa (`functions.json`, `LLM_OUTPUT`)  | Ask   | Ask    | Allow  |

Não-TTY (pipe, `--serve`): `Ask` degrada para `Deny`. Só `yolo` explícito executa.

### Aprovação (prompt no terminal)

```
⚙ shell: "ls -la" [Shell]
  y = allow once · a = always this tool (session) · n = deny
```

`read_single_key(&['y','a','n'], 'n', ...)` — sem `inquire`, para não brigar com raw mode.

## Configuração nova

| Chave (YAML)      | Tipo                | Default | Env                       |
| ----------------- | ------------------- | ------- | ------------------------- |
| `approval_mode`   | enum `ask`/`auto`/`yolo` | `auto`  | `AICHAT_APPROVAL_MODE`    |
| `max_tool_steps`  | usize               | `16`    | `AICHAT_MAX_TOOL_STEPS`   |
| `max_tool_output` | usize (chars)       | `16000` | `AICHAT_MAX_TOOL_OUTPUT`  |
| `context_load`    | bool                | `true`  | `AICHAT_CONTEXT_LOAD`     |

Flags de CLI: `--approval-mode <ask|auto|yolo>` (sobrescreve o config); `--no-context`
(força `context_load` false na run).

Allowlist de sessão (`a` no prompt) é **runtime**, não serializada no `config.yaml`.

DeepSeek é cidadão de primeira classe na **superfície** (`type: deepseek`, `DEEPSEEK_API_KEY`,
preset de `api_base`), mesmo reaproveitando o protocolo OpenAI internamente. `openai-compatible`
continua existindo para os demais provedores.

## Sincronização com upstream

```
git fetch upstream
git rebase upstream/main     # ou merge, quando o histórico importar
```

Regras para manter isso viável:

- Preferir **arquivos novos** (`tool/`, `agent.rs`, `deepseek.rs`) a cirurgia em arquivos grandes.
- Hooks em arquivos do upstream devem ser de poucas linhas e autoexplicativos.
- Arquivos do upstream tocados: `main.rs`, `serve.rs`, `repl/mod.rs`, `render/mod.rs`,
  `render/stream.rs`, `function.rs`, `client/common.rs`, `client/mod.rs`, `config/mod.rs`,
  `config/input.rs`, `cli.rs`, `utils/abort_signal.rs`, `utils/spinner.rs`, `Cargo.toml`
  (reedline saiu; ratatui entrou), `config.example.yaml`, `README.md`. Módulos novos: `tui/`,
  `repl/line.rs`, `repl/fullscreen.rs`, `tool/`, `agent.rs`, `client/deepseek.rs`,
  `src/context/`.
- Nenhum `cfg(target_os = "android")` novo sem necessidade; o código deve compilar limpo em
  Linux/macOS/Windows (CI) **e** em `aarch64-linux-android`.
- Antes de rebasear: `git diff --stat upstream/main...HEAD` e conferir sobreposição de arquivos.
