# Build Plan — Harness de Agente sobre o Fork do aichat

Última atualização: 2026-11-30

## O que estamos construindo

Transformar o fork do aichat v0.30 — hoje um CLI de chat com tool calling **externo, síncrono e não
interrompível** — em um harness de agente rodável em Termux/Android: tools built-in em Rust (shell,
fs, rede) com classes de risco, gate de aprovação (`ask`/`auto`/`yolo`), interrupção confiável que
mata a árvore de processos da tool, turno único com limite de passos, status de tool legível em
linha e DeepSeek como provider de primeira classe. Tudo aditivo, para permitir rebase sobre
`upstream/main`.

## Linguagem acordada

- **Tool** — executável externo (`functions.json` + `LLM_OUTPUT`) **ou** built-in em Rust; ambos
  passam pelo mesmo gate de permissão.
- **Tool built-in** — `shell`, `fs_read`, `fs_list`, `fs_search`, `fs_stat`, `fs_write`, `fs_edit`,
  `fs_rm`, `http_fetch`, implementadas no binário.
- **Modo de permissão** — `ask` (pergunta em toda call), `auto` (pergunta só em `Mutating`, `Shell`
  e `Unknown`; rede built-in liberada), `yolo` (nunca pergunta). Não é sandbox.
- **Interrupt/kill** — Ctrl+C encerra o stream **e** mata a árvore da tool (`SIGTERM` → 2s →
  `SIGKILL`; no Windows `taskkill /T /F`), encerrando o turno.
- **Agente** — `agents/<nome>/` (`index.yaml`, `functions.json`, `config.yaml`); sem conceito novo.

## Decisões fechadas

- **Tools híbridas** (built-in + externas): dá classe de risco conhecida e kill determinístico sem
  exigir bash/jq no tablet; externas seguem válidas e são tratadas como risco desconhecido.
- **Default `auto`**; **rede liberada em `auto`**; negação devolvida ao modelo como
  `denied by user` (o loop continua).
- **Ctrl+C durante tool encerra o turno**; escalação `SIGTERM` → 2s → `SIGKILL`.
- **Loop unificado** em `agent_turn()` com `max_steps = 16` e abort entre steps; a recursão
  duplicada (`main.rs::start_directive` e `repl::ask`) sai.
- **TUI em linha** (status de call/resultado + spinner por fase), sem `ratatui` e sem painel com
  scroll region. *(Superada no M5 pela spec 0001: inline continua o padrão, tela cheia opcional
  com `ratatui` 0.30 via Ctrl+T; ver `docs/specs/0001-hybrid-terminal-ui/index.md`.)*
- **DeepSeek first-class**: `type: deepseek` com client próprio (`src/client/deepseek.rs`),
  preset de `api_base` (`https://api.deepseek.com`) e `DEEPSEEK_API_KEY`, reaproveitando o wire
  format de `openai.rs`. `openai-compatible` continua para os demais provedores.
- **4 marcos** em commits/branches separados; build no tablet em M1 e ao final.
- **Sync com upstream**: arquivos aditivos + hooks pontuais.

## Pressupostos

- Sem sandbox real (Termux não tem namespaces); aprovação é o único controle.
- `shell` roda via `$SHELL -c` (bash no Termux), herdando cwd/env; sem timeout por padrão — só
  interrupção.
- Tool calls continuam **sequenciais** (sem paralelismo), como hoje.
- Em ambiente não-TTY, `Ask` degrada para `Deny`; só `yolo` explícito executa.
- Built-ins são registradas sempre que `function_calling` está on — tanto em modo agente quanto
  no chat normal (`select_functions`), exceto para roles internos (`%shell%`, `%code%`, etc. que
  precisam de saída em texto puro). `use_tools`/`functions.json` continuam iguais. (Decisão
  atualizada em 2026-12-27, commit `d959ef6`; antes era só em modo agente.)
- Saída de tool é truncada em `max_tool_output` (cabeça + cauda); o output completo vai para
  arquivo temporário citado no resultado.
- CI exige `cargo test --all`, `cargo clippy --all --all-targets -- -D warnings` e
  `cargo fmt --all --check` em Linux/macOS/Windows — código `cfg(unix)` precisa compilar limpo no
  Windows e vice-versa.

## Marcos

### M1 — Interrupt/kill (prioridade #1)

1. `Cargo.toml`: adicionar feature `process` ao `tokio`; `libc` apenas em `cfg(unix)`.
2. Criar `src/tool/exec.rs`: `run_abortable_child(cmd, args, envs, abort)` com `tokio::process`,
   `kill_on_drop(true)` e, no Unix, `process_group(0)` via `pre_exec`; registro global
   (`parking_lot::Mutex`) dos filhos vivos.
3. `kill_tree(pid)`: Unix `killpg(SIGTERM)` → espera 2s → `killpg(SIGKILL)`; Windows
   `taskkill /PID <pid> /T /F`. Chamar no abort e no `Drop` do guard.
4. `src/utils/abort_signal.rs`: manter a API atual e adicionar `install_sigint_handler(abort)` —
   task única em `main` (`tokio::signal::ctrl_c()`) que seta `ctrlc` e dispara `kill_tree` em todos
   os filhos registrados. Não mexer no caminho de key events.
5. `src/function.rs`: manter `run_llm_function` síncrono para `_instructions` e adicionar
   `run_llm_function_abortable(...).await` usada por `eval_tool_calls`; tornar `eval_tool_calls`
   async e receber `&AbortSignal`; atualizar os call sites em `client/common.rs`, `main.rs`,
   `repl/mod.rs`.
6. Propagar abort: tool morta devolve `Err(aborted)`; o turno termina e o REPL volta ao prompt.
7. Testes: filho longo (`sh -c "sleep 30"` / `cmd /C timeout`) abortado termina em < ~4s; neto
   (`sh -c 'sleep 30 & wait'`) morre junto. Seguir `rust-testing`: esperar por `Notify`/contador,
   timeout externo curto, pollar até a contagem de filhos zerar.
8. **Verificação no tablet**: tool com `sleep 60`, Ctrl+C, prompt limpo, sem processo órfão (`ps`).
   Antes, rodar `termux-environment` (paths, `$TMPDIR`, arquitetura). Se um filho morrer com exit
   137 / signal 9, consultar `background-processes` antes de suspeitar do `kill_tree`.

### M2 — Built-ins + gate de permissão

1. `src/tool/mod.rs` + `builtin.rs`: declarações JSON e executores de `shell`, `fs_read`,
   `fs_list`, `fs_search`, `fs_stat`, `fs_write`, `fs_edit`, `fs_rm`, `http_fetch` (busca recursiva
   com `fancy-regex`, `http_fetch` via `reqwest`, saída limitada).
   No `shell`: resolver o interpretador por `$SHELL` e, no Android, cair para `$PREFIX/bin/sh` —
   `/bin/sh` não existe no Termux. Em `fs_*`: validar `env::temp_dir()` e falhar com erro claro se
   não for gravável.
2. `RiskClass` (`ReadOnly`, `Mutating`, `Shell`, `Network`, `Unknown`) + mapa nome→classe;
   externas = `Unknown`.
3. `src/tool/permission.rs`: decisão pura `decide(mode, class, allowlist) -> Allow | Ask | Deny` +
   prompt com `read_single_key(['y','a','n'])`, mostrando tool, args truncados e classe; `a` grava
   na allowlist de sessão.
4. `ToolCall::eval` despacha built-in primeiro, externo depois; negação vira
   `{"error":"denied by user"}`.
5. `src/config/mod.rs`: `approval_mode`, `max_tool_steps`, `max_tool_output`, allowlist de sessão
   (runtime, não serializada); atualizar `config.example.yaml`, `.set` e env. `src/cli.rs`:
   `--approval-mode`.
6. Não-TTY: `Ask` degrada para `Deny` com mensagem.
7. Testes: matriz modo × classe × allowlist; truncamento de output; `fs_edit` com match não único.

### M3 — Loop unificado + TUI em linha

1. `src/agent.rs::agent_turn(config, input, abort)`: loop explícito com `max_steps`, abort antes de
   cada tool e após cada resposta, parada quando `tool_results` é vazio, erro claro ao estourar
   `max_steps`.
2. Substituir a recursão em `main.rs::start_directive` e `repl::ask` por `agent_turn`, preservando
   `before/after_chat_completion`, autoname e compressão de sessão.
3. `src/render/`: `print_tool_call` (dimmed, args truncados) e `print_tool_result` (nome, duração,
   exit/erro, nº de linhas); spinner com fase (`Waiting for model` / `Running <tool>`).
4. Nada de painel/`ratatui`; `IS_STDOUT_TERMINAL == false` mantém o comportamento atual em pipe
   (status de tool é TTY-only — pipe fica silencioso, só o texto do modelo).

### M4 — DeepSeek + docs + Termux

1. `src/client/deepseek.rs`: config com default `api_base: https://api.deepseek.com`, env
   `DEEPSEEK_API_KEY`, reutilizando o parsing de `openai.rs`; registrar o tipo em `client/mod.rs`.
2. `config.example.yaml`: bloco `deepseek` no topo, `approval_mode`, `max_tool_steps`,
   `max_tool_output`; README com seção DeepSeek, modos de permissão e crédito ao upstream;
   `AGENTS.md` atualizado com os novos arquivos/chaves e o estado das prioridades.
3. Documentar build no Termux (`pkg install rust binutils`, `cargo build --release`, `adb push`) e o
   roteiro de teste no tablet. Usar `termux-environment` para os fatos do aparelho e
   `background-processes` para mortes por signal 9 durante o build.
4. Validação final: `cargo fmt --all --check`, `cargo clippy --all --all-targets -- -D warnings`,
   `cargo test --all`.

## Critério de conclusão por marco

Um marco só fecha quando: (a) os testes novos passam, (b) `clippy -D warnings` e `fmt --check`
passam, (c) o comportamento antigo continua igual em pipe (`--no-stream`, `--dry-run`), (d) o
diff não toca arquivos do upstream além dos listados em `architecture.md`, e (e) os gates de skill
do marco em `progress-tracker.md` foram executados (`security-review` obrigatório em M2).
