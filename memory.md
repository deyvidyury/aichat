# Memory — M5 TUI híbrida (spec 0001), sessão 6

Last updated: 2026-12-27 (pós-5.14; fila 5.10 → 5.14 → 5.15; falta só 5.15)

## What was built

- **5.14** (`1d8783e`): docs alinhados à spec 0001 —
  `context/ui-rules.md` (inline padrão, tela cheia Ctrl+T, raw mode por fase, teclas, linhas,
  status, shell ao vivo, todos, boas vindas, Ctrl+O, movimento, aprovação, responsividade),
  `context/ui-tokens.md` (papéis reais: modelo cyan, label warn, aprovação/spinner sem cor;
  símbolos incl. frames do spinner; limites 120/200/3×100, 80ms, 50ms, 5 linhas, 8 linhas),
  `context/ui-registry.md` (arquivos atuais `tui/*`, `repl/line.rs|fullscreen.rs`, novos
  elementos: status, shell ao vivo, todos, boas vindas, tela cheia; prompt agora renderizado
  pelo editor próprio), `context/architecture.md` (stack crossterm 0.29 + ratatui 0.30 +
  editor próprio; estrutura com `tui/`; fronteiras; seção "Tela e UI"; arquivos do upstream),
  `AGENTS.md` (estado M5, TUI híbrida, fatos técnicos, gate M5, `review` M1–M5).
  Gate classe A: `cargo check` + `fmt --check` verdes.

- **5.10** (`0c2cac3`): shell ao vivo (AC-7). `src/tool/exec.rs`: `run_child_capture` lê
  stdout/stderr por tarefas tokio (`tee_stream`, sem threads OS extras) que copiam para o
  buffer completo e mandam linhas por canal; `pump_live` mantém ring `VecDeque` de
  `LIVE_LINES=5`, agrupa durante `LIVE_FLUSH=50ms` e chama `sink::set_live`; ao fechar o canal,
  `sink::clear_live`. Linha parcial > `MAX_LIVE_LINE=1024` é emitida cedo.
  `src/tui/sink.rs`: `State.live`/`live_rows`, `set_live` (sanitiza + `\t`→4 espaços),
  `live_lines`, `clear_live`, `paint_live` (inline redesenha com MoveUp/Clear; só TTY),
  `LIVE_FLUSHES` (cfg(test)). `src/tui/fullscreen.rs`: `ViewState.live`, `live` no
  `layout_heights` (entre transcript e spinner, clampa) e render. 273 passed.

- **5.13** (`63d232f`): sanitização antes da cor em todos os pontos de impressão (`tui/block.rs`,
  `tool/permission.rs`, `utils/spinner.rs`, `render/mod.rs`, `render/stream.rs`,
  `config/mod.rs`, `main.rs`); `sink::tests_support::TEST_LOCK` (`tokio::sync::Mutex`).
- **5.12** (`040dbb0`): `src/tui/welcome.rs` — `welcome_header` com corvo provisório, dicas
  `Ctrl+T fullscreen · Ctrl+O expand last tool · Esc interrupt`, suprimido em `!tty`/agent/RAG.
- **5.11** (`371cf91`): `src/tui/todos.rs` + tool `todo_write` (`ReadOnly`); painel fixo na
  tela cheia, bloco inline quando muda; reset em `.session`/`.agent`/`.empty session`/`.exit`.
- **5.6–5.9**: editor próprio (`src/repl/line.rs`), reedline fora, crossterm 0.29 + sink
  capturável, tela cheia ratatui 0.30 (`src/tui/fullscreen.rs`), aprovação suspende o TUI,
  Ctrl+O expande último bloco.

## Decisions made

- **Processo**: fim de cada tarefa sempre `/remember save` + commit `M<n>: save memory` do
  `memory.md`, mesmo no meio da fila.
- Fila da sessão 6 aprovada pelo humano (2026-12-27): **5.10 → 5.14 → 5.15**.
- 5.14: docs descrevem o estado real do código (não o plano antigo). `context/build-plan.md`
  ainda tem a decisão antiga "TUI em linha, sem ratatui" (M3) — superseded pela spec 0001;
  `context/library-docs.md` (seção reedline) e `context/project-overview.md` (cita reedline)
  também estão defasados e ficaram fora do escopo de 5.14.
- 5.10: leitores são tarefas tokio (não `std::thread`), para não gastar processos no Android;
  ring no `pump_live`; bloco live na tela cheia entre transcript e spinner, clampa; inline só
  TTY; `set_live` sanitiza; texto completo segue para `ChildOutput`/`max_tool_output`.
- 5.7: sink global `LazyLock<Mutex<State>>`, redraw event-driven sem tick.
- 5.13: sanitizar **antes** de `dimmed_text`/`color_text`, nunca depois.

## Problems solved

- `tokio::spawn` com `tx` clonado precisou de `let stdout_tx = tx.clone()` fora do closure.
- clippy `while_let_loop` no agrupamento do `pump_live` → `while let Ok(Some(line)) =
  timeout_at(deadline, rx.recv()).await`.
- Testes de `builtin.rs` que chamam `shell` seguram `sink::tests_support::TEST_LOCK` para não
  disputar o estado global do sink.
- `run_child_capture` com abort: `ChildGuard` dropa, `kill_on_drop` mata o filho; EOF fecha os
  pipes e as tarefas terminam.
- Docs antigas citavam `src/repl/prompt.rs`/`highlighter.rs` e `render/mod.rs::print_tool_call`;
  registro atualizado para `tui/block.rs`, `tui/status.rs`, `repl/line.rs|fullscreen.rs`.

## Current state

- **HEAD `1d8783e`** (5.14); 5.10 `0c2cac3`. `cargo test --all` 273 passed (última execução após
  5.10); clippy `-D warnings` e `cargo fmt --all --check` verdes.
- M5: 5.1–5.14 ✅; **5.15 ⬜**. Tablet continua com binário antigo.
- Tela cheia/aprovação/Ctrl+O/painel de todos/boas vindas/shell ao vivo ainda não exercitados
  em terminal real — é exatamente o que 5.15 cobre.

## Next session starts with

1. **5.15** (classe E, tablet): build release no Termux, PTY real via tmux, CPU em idle (sem
   timers), alternar tela cheia (Ctrl+T), aprovação (y/a/n), shell ao vivo (60s, últimas 5
   linhas), Ctrl+O, painel de todos, boas vindas. Ler `context/termux-build.md` e
   `docs/specs/0001-hybrid-terminal-ui/index.md` item 15 do Build plan.
2. Carregar `termux-environment` + `background-processes` antes de diagnosticar no tablet.
3. Ao fechar 5.15: gate completo (fmt/clippy/test), `review` contra a spec 0001 e
   `security-review quick` (M5 tocou exec.rs), depois `M5: close milestone`.

## Open questions

- Spinner em segundos inteiros (`0s`→`1s`): confirmar se quer décimos.
- **ratatui 0.30 + crossterm 0.29 no Termux**: confirmar no build do tablet (5.15); fallback
  ratatui 0.29. macOS override subiu junto para 0.29.0 (não testado em macOS).
- **Tela cheia sem markdown nem cores no transcript** (texto cru sanitizado).
- Aprovação em tela cheia: prompt aparece no terminal normal durante a suspensão e não volta
  ao transcript (aceito).
- Mascote corvo provisório.
- 5.10 inline: `paint_live` escreve no stdout sem raw mode (o editor só liga raw na linha) —
  validar visualmente em 5.15.
- Docs defasadas fora de 5.14: `build-plan.md` (decisão M3 "sem ratatui"),
  `library-docs.md` (reedline), `project-overview.md` (reedline).
- Pendências antigas: `git push origin main`/PR (antes `review-review`), sync com upstream,
  automação (`marco.sh`, CI Android, `tablet.ps1`), remover/reinstalar `rust-review`.