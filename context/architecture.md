# Arquitetura

## Stack

| Camada       | Ferramenta                                    | Papel                                  |
| ------------ | --------------------------------------------- | -------------------------------------- |
| Linguagem    | Rust 2021                                     | Binário único, sem runtime instalado   |
| Async        | `tokio` 1.34 (rt-multi-thread, signal, time)  | Turno, stream, sinal                   |
| Processos    | `tokio::process` + `libc` (unix)              | Tool externa e `shell` abortáveis      |
| UI terminal  | `crossterm` 0.28 + `reedline` 0.40            | Raw mode, cursor, editor de linha      |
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
    │   ├── mod.rs                  → print_tool_call / print_tool_result (M3)
    │   ├── markdown.rs
    │   └── stream.rs               → render incremental em raw mode
    ├── repl/
    │   ├── mod.rs                  → REPL loop, comando .help etc.
    │   ├── completer.rs / highlighter.rs / prompt.rs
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
| `render/`      | Saída para o terminal. Nunca decide nem executa.                                  |
| `repl/`        | Editor de linha e comandos `.xxx`. Delega o trabalho para `agent.rs`.             |
| `context/`     | Documentação apenas. Nenhum código roda daqui.                                    |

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

### Autorização / permissão

| Classe     | Tools                                          | `ask` | `auto` | `yolo` |
| ---------- | ---------------------------------------------- | ----- | ------ | ------ |
| `ReadOnly` | `fs_read`, `fs_list`, `fs_search`, `fs_stat`   | Ask   | Allow  | Allow  |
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

Flag de CLI: `--approval-mode <ask|auto|yolo>` (sobrescreve o config).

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
- Arquivos do upstream tocados: `main.rs`, `repl/mod.rs`, `function.rs`, `client/common.rs`,
  `client/mod.rs`, `config/mod.rs`, `cli.rs`, `utils/abort_signal.rs`, `Cargo.toml`,
  `config.example.yaml`, `README.md`.
- Nenhum `cfg(target_os = "android")` novo sem necessidade; o código deve compilar limpo em
  Linux/macOS/Windows (CI) **e** em `aarch64-linux-android`.
- Antes de rebasear: `git diff --stat upstream/main...HEAD` e conferir sobreposição de arquivos.
