# Progress Tracker — Harness de Agente

Última atualização: 2026-12-27 (M6 fechado — spec 0002)

## Legenda

- ⬜ Não iniciado
- 🔄 Em andamento
- ✅ Completo
- ❌ Bloqueado

**Classe de gate** (definição completa em `workflow.md`):

- **A** mecânica (config, docs) — `cargo check` + `fmt`, nenhuma skill
- **B** código com teste — teste no mesmo commit; `rust-testing` se for processo/async
- **C** superfície de risco — B + `security-review quick` no diff; `safe-process-signals` se for sinal
- **D** costura estrutural — `improve-codebase-architecture` **antes** de codar
- **E** dispositivo — verificação no tablet, não substituível por teste local

**Regra**: um commit por tarefa. Tarefa só existe se `cargo test --all` passa ao terminar.

---

## Gates por marco (Fluxo C — uma vez, não por tarefa)

| Marco | Gates de fechamento                                                              |
| ----- | -------------------------------------------------------------------------------- |
| M1    | `review`; `security-review quick` nos commits de classe C; teste no tablet       |
| M2    | `improve-codebase-architecture` (antes), `security-review full`, `review`        |
| M3    | `improve-codebase-architecture` (antes), `review`                                |
| M4    | `termux-environment`, `background-processes`, `security-review quick`, `review`  |
| M6    | `improve-codebase-architecture` (antes), `rust-testing`, `security-review quick` (6.5), `review` |

`property-based-testing` é opcional em M2 (matriz de permissão), condicionada a `ponytail`.
`rust-review` está instalada incompleta — não usar. Skills que **não** se aplicam:
`AGENTS.md` § "Skills e gates de processo".

---

## M0 — Preflight ✅

| #   | Tarefa                                                            | Classe | Status |
| --- | ----------------------------------------------------------------- | ------ | ------ |
| 0.1 | `memory.md` rastreado no git (commit `M<n>: save memory` por tarefa)  | A      | ✅     |
| 0.2 | `context/workflow.md` registrado em `AGENTS.md` § Fluxo            | A      | ✅     |
| 0.3 | Baseline clippy 1.100 limpa (`-D warnings` verde)                  | A      | ✅     |

## M1 — Interrupt/kill ✅

| #    | Tarefa                                                                  | Classe | Status |
| ---- | ----------------------------------------------------------------------- | ------ | ------ |
| 1.1  | `Cargo.toml`: feature `process` no tokio; `libc` em `cfg(unix)`         | A      | ✅     |
| 1.2  | `tool/exec.rs`: spawn com `kill_on_drop` e `wait()` (sem kill ainda)    | B      | ✅     |
| 1.3  | Unix: `process_group(0)` + registro de filhos vivos                     | C      | ✅     |
| 1.4  | `kill_tree` Unix: `killpg` TERM → 2s → KILL                             | C      | ✅     |
| 1.5  | `kill_tree` Windows: `taskkill /PID /T /F`                              | C      | ✅     |
| 1.6  | Guard: `Drop` remove do registro; `kill_all()`                          | C      | ✅     |
| 1.7  | `install_sigint_handler` no `main`                                      | C      | ✅     |
| 1.8  | Teste: filho longo morre em < ~4s (Linux, macOS, Windows)               | B      | ✅     |
| 1.9  | Teste: neto (`sh -c 'sleep 30 & wait'`) morre junto                     | B      | ✅     |
| 1.10 | `eval_tool_calls` async + `&AbortSignal`; call sites compilam           | B      | ✅     |
| 1.11 | `run_llm_function_abortable` usada pelo eval (tool externa abortável)   | C      | ✅     |
| 1.12 | Abort durante tool encerra o turno (main + repl)                        | B      | ✅     |
| 1.13 | Tablet: Ctrl+C em tool de 60s, sem órfão                                | E      | ✅     |

## M2 — Built-ins + permissão ✅

| #    | Tarefa                                                                  | Classe | Status |
| ---- | ----------------------------------------------------------------------- | ------ | ------ |
| 2.1  | `RiskClass` + `ToolSpec` + mapa nome→classe                             | D      | ✅     |
| 2.2  | `builtin.rs`: declarações JSON aparecem no `Functions`                  | B      | ✅     |
| 2.3  | Tool `fs_read`                                                          | B      | ✅     |
| 2.4  | Tool `fs_list`                                                          | B      | ✅     |
| 2.5  | Tool `fs_stat`                                                          | B      | ✅     |
| 2.6  | Tool `fs_search` (recursivo, `fancy-regex`)                             | B      | ✅     |
| 2.7  | Tool `fs_write`                                                         | C      | ✅     |
| 2.8  | Tool `fs_edit` (match único obrigatório)                                | C      | ✅     |
| 2.9  | Tool `fs_rm`                                                            | C      | ✅     |
| 2.10 | Tool `shell` via `exec.rs`, `$SHELL`/`$PREFIX/bin/sh`                   | C      | ✅     |
| 2.11 | Tool `http_fetch` via `reqwest`, saída limitada                         | C      | ✅     |
| 2.12 | Truncamento `max_tool_output` + arquivo temporário                      | B      | ✅     |
| 2.13 | `permission::decide` pura + matriz modo × classe                        | B      | ✅     |
| 2.14 | Prompt `y/a/n` + allowlist de sessão                                    | C      | ✅     |
| 2.15 | `ToolCall::eval`: builtin → externo → negação vira `Value`              | D      | ✅     |
| 2.16 | `Config`: `approval_mode`, `max_tool_steps`, `max_tool_output`          | A      | ✅     |
| 2.17 | `config.example.yaml` + env + `--approval-mode`                         | A      | ✅     |
| 2.18 | Não-TTY: `Ask` → `Deny` com mensagem                                    | B      | ✅     |
| 2.19 | `detect_shell` Android: `$PREFIX/bin/sh`, nunca `/bin/sh`               | B      | ✅     |
| 2.20 | `env::temp_dir()` validado no Android                                   | B      | ✅     |
| 2.21 | Testes: truncamento e `fs_edit` ambíguo                                 | B      | ✅     |
| 2.22 | `shell`/tools externas não herdam segredos do env (`DEEPSEEK_API_KEY`)   | C      | ✅     |

## M3 — Loop unificado + TUI em linha ✅

| #    | Tarefa                                                                  | Classe | Status |
| ---- | ----------------------------------------------------------------------- | ------ | ------ |
| 3.1  | `agent.rs`: `agent_turn` de 1 passo (sem loop)                          | D      | ✅     |
| 3.2  | Loop + `max_tool_steps` + erro claro ao estourar                        | B      | ✅     |
| 3.3  | Abort entre steps                                                       | B      | ✅     |
| 3.4  | `start_directive` (main.rs) usa `agent_turn`                            | B      | ✅     |
| 3.5  | `repl::ask` usa `agent_turn`                                            | B      | ✅     |
| 3.6  | Preservar `before/after_chat_completion`, autoname, compressão          | B      | ✅     |
| 3.7  | `print_tool_call` em `render/`                                          | A      | ✅     |
| 3.8  | `print_tool_result` (duração, exit, linhas, preview)                    | A      | ✅     |
| 3.9  | Spinner por fase (`Waiting for model` / `Running <tool>`)               | B      | ✅     |
| 3.10 | Teste: `max_steps` estourado gera erro claro                            | B      | ✅     |
| 3.11 | Teste: pipe (`IS_STDOUT_TERMINAL = false`) continua igual               | B      | ✅     |

## M4 — DeepSeek + docs + Termux ✅

| #   | Tarefa                                                                  | Classe | Status |
| --- | ----------------------------------------------------------------------- | ------ | ------ |
| 4.1 | `client/deepseek.rs`: config + client sobre `openai.rs`                  | B      | ✅     |
| 4.2 | Registrar `type: deepseek` em `client/mod.rs`                            | A      | ✅     |
| 4.3 | `DEEPSEEK_API_KEY` + `api_base` default                                  | A      | ✅     |
| 4.4 | `config.example.yaml`: bloco `deepseek`                                  | A      | ✅     |
| 4.5 | README: DeepSeek, modos de permissão, crédito ao upstream                | A      | ✅     |
| 4.6 | `AGENTS.md`: arquivos/chaves novos e estado das prioridades              | A      | ✅     |
| 4.7 | Docs build Termux + `adb push` + roteiro de teste                        | A      | ✅     |
| 4.8 | Tablet: turno completo com DeepSeek real + tool                          | E      | ✅     |

## M5 — TUI híbrida (spec 0001) ✅

| #    | Tarefa                                                                        | Classe | Status |
| ---- | ----------------------------------------------------------------------------- | ------ | ------ |
| 5.1  | `src/tui/sanitize.rs`: remove ANSI/controle, mantém `\n`/`\t`; testes puros     | B      | ✅     |
| 5.2  | `src/tui/block.rs`: blocos de tool (recuo 2, tokens atuais), absorve render    | B      | ✅     |
| 5.3  | Spinner com fase e tempo decorrido em `utils/spinner.rs`, parando em idle      | B      | ✅     |
| 5.4  | `src/tui/status.rs`: linha de status, prioridade e compacto < 80 colunas       | B      | ✅     |
| 5.5  | Editor próprio em `src/tui/editor/` (vi/emacs, multi linha, histórico 0600)     | C      | ✅     |
| 5.6  | Corte do REPL para o editor novo; reedline fora do `Cargo.toml`                | D      | ✅     |
| 5.7a | Crossterm 0.29 e sink de saída capturável (`tui/sink.rs`), sem mudança visual | D      | ✅     |
| 5.7b | Tela cheia com ratatui 0.30, transcript, input/status fixos, Ctrl+T, evento    | D      | ✅     |
| 5.8  | Aprovação em tela cheia: suspende o TUI, `prompt_approval` com raw off         | C      | ✅     |
| 5.9  | Ctrl+O: expandir último bloco (inline reimprime; tela cheia alterna)            | B      | ✅     |
| 5.10 | Shell ao vivo: ring buffer de 5 linhas no `exec.rs`, flush 50ms                | C      | ✅     |
| 5.11 | Tool `todo_write` + painel de todos (memória da sessão, ReadOnly)               | C      | ✅     |
| 5.12 | Boas vindas com corvo provisório e dicas; suprimido em agent/RAG/non TTY      | B      | ✅     |
| 5.13 | Varredura de sanitização em todos os pontos de impressão + testes de pipe     | C      | ✅     |
| 5.14 | Docs: `context/ui-*.md`, `architecture.md`, `AGENTS.md`                       | A      | ✅     |
| 5.15 | Verificação no tablet: build release, tmux, CPU idle, tela cheia, aprovação   | E      | ✅     |

## M6 — Contexto de sessão (spec 0002) ✅

| #   | Tarefa                                                                              | Classe | Status |
| --- | ----------------------------------------------------------------------------------- | ------ | ------ |
| 6.1 | `src/context/`: raiz do projeto, AGENTS.md global + ancestrais, sanitização e caps  | B      | ✅     |
| 6.2 | Instructions: global, `copilot-instructions.md`, frontmatter e matcher `applyTo`     | B      | ✅     |
| 6.3 | Skills nos quatro diretórios, frontmatter, projeto vence global, 500 chars          | B      | ✅     |
| 6.4 | Bloco de contexto montado e aplicado ao system message na requisição               | B      | ✅     |
| 6.5 | Tool built-in `skill` (`ReadOnly`) + teste da matriz de permissão                   | C      | ✅     |
| 6.6 | Config `context_load`, env `AICHAT_CONTEXT_LOAD`, flag `--no-context`              | A      | ✅     |
| 6.7 | Visibilidade: linha no cabeçalho de boas vindas e comando `.context`               | B      | ✅     |
| 6.8 | Verificação no tablet via tmux (build release, cabeçalho, `.context`, skill)      | E      | ✅     |
| 6.9 | Docs: `config.example.yaml`, `AGENTS.md`, `architecture.md`, `ui-registry.md`      | A      | ✅     |

---

## Fila de sessões sugerida

Sessão = 3–5 tarefas. A fila é declarada e aprovada na abertura (Fluxo A), não inferida.

| Sessão | Tarefas | Objetivo verificável |
| ------ | ------- | -------------------- |
| S1     | 1.1–1.3 | `tool/exec.rs` compila e spawna filho em grupo próprio |
| S2     | 1.4–1.6 | kill de árvore nas duas plataformas + registro sem vazamento |
| S3     | 1.7–1.9 | Ctrl+C mata; testes de filho e neto verdes |
| S4     | 1.10–1.12 | tool externa abortável; turno encerra limpo |
| S5     | 1.13 + Fluxo C do M1 | fechamento com teste no tablet |
| S6     | 2.1–2.3 | costura de despacho + primeira tool read-only |
| S7     | 2.4–2.6 | restante das tools read-only |
| S8     | 2.7–2.9 | escrita em fs (gate ainda ausente; revisar diff com atenção) |
| S9     | 2.10–2.12 | `shell`, `http_fetch`, truncamento |
| S10    | 2.13–2.15 | permissão + prompt + despacho final |
| S11    | 2.16–2.18 | config, flags, não-TTY |
| S12    | 2.19–2.21 + Fluxo C do M2 | Android shell/temp + fechamento |
| S13    | 3.1–3.3 | `agent_turn` com limite e abort |
| S14    | 3.4–3.6 | os dois caminhos unificados |
| S15    | 3.7–3.11 + Fluxo C do M3 | TUI em linha + fechamento |
| S16    | 4.1–4.4 | DeepSeek funcional |
| S17    | 4.5–4.7 | docs e config |
| S18    | 4.8 + Fluxo C do M4 | e2e no tablet ✅ |
| M5     | 5.1–5.15 | TUI híbrida (spec 0001) fechada e verificada no tablet ✅ |
| S19    | 6.1–6.4 | descoberta de contexto/instructions/skills + injeção do bloco (spec 0002) |
| S20    | 6.5–6.7 | tool `skill`, liga/desliga do context load e visibilidade (spec 0002) |
| S21    | 6.8–6.9 + Fluxo C do M6 | verificação no tablet e docs; marco M6 fechado ✅ |

---

## Registro de decisões

| Data       | Decisão                                                        |
| ---------- | -------------------------------------------------------------- |
| 2026-11-30 | Tools híbridas (built-in + externas), externas = risco Unknown  |
| 2026-11-30 | `approval_mode` default `auto`; rede liberada em `auto`         |
| 2026-11-30 | Negação volta ao modelo como `denied by user`, não aborta turno |
| 2026-11-30 | Ctrl+C durante tool encerra o turno; `SIGTERM` → 2s → `SIGKILL` |
| 2026-11-30 | Loop unificado com `max_steps = 16`                             |
| 2026-11-30 | TUI em linha; sem `ratatui`                                     |
| 2026-11-30 | DeepSeek por alias de tipo, sem client próprio                  |
| 2026-11-30 | 4 marcos; build no tablet em M1 e no final                      |
| 2026-11-30 | Skills obrigatórias: `ponytail`, `improve-codebase-architecture`, `security-review`, `review`, `recover`, `remember`, `architect`, `find-skills` |
| 2026-11-30 | Embarcados sem skill global: restrições viram regra em `code-standards.md`; `find-skills` antes de improvisar |
| 2026-11-30 | Instaladas (global): `rust-testing`, `safe-process-signals`, `termux-environment`, `background-processes`, `property-based-testing` |
| 2026-11-30 | `rust-review` instalada incompleta (só `SKILL.md`); não usar até reinstalar como plugin |
| 2026-11-30 | Embarcados descartados após busca: todos os candidatos são firmware/MCU ou cdylib/Gradle |
| 2026-11-30 | Android 12+ phantom process limit (~32) pode matar filhos: distinguir de bug do kill |
| 2026-11-30 | graphify recusado: 15k LOC e `register_client!` opaco ao AST; grafo erraria `client/` |
| 2026-11-30 | Unidades separadas: tarefa = commit, sessão = 3–5 tarefas, marco = gate completo |
| 2026-11-30 | Gate proporcional por classe (A–E); `review` e `security-review full` só no fechamento |
| 2026-11-30 | Tarefas regranuladas para 55 (M0–M4), cada uma com `cargo test` verde ao terminar |
| 2026-11-30 | Toolchain stable 1.100, sem `rust-toolchain.toml`; baseline clippy silenciada em código (0.3) |
| 2026-11-30 | `tool/` sem chamador até 1.10: `cfg_attr(not(test), expect(dead_code))`, que o gate obriga a remover ao ligar |
| 2026-11-30 | `kill_tree` (1.4) verifica identidade do PID antes do sinal: registro guarda PID, e PID pode ser reciclado |
| 2026-11-30 | Achado de security-review: filho herda o env inteiro, vazando `DEEPSEEK_API_KEY` para tools → tarefa 2.22 |
| 2026-11-30 | Testes de 1.8/1.9 caíram inline nos commits de classe C (1.4–1.7); `run_child`/`kill_tree` já cobertos |
| 2026-11-30 | 1.12 achou bug real: `Repl::init` criava `AbortSignal` próprio, desconectado do handler de SIGINT do `main` — Ctrl+C durante tool matava o filho mas virava "Tool call exit", não "Aborted." |
