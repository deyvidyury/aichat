# Memory — M5 TUI híbrida (spec 0001), sessão 6

Last updated: 2026-12-27 (pós-5.10; fila 5.10 → 5.14 → 5.15)

## What was built

- **5.10** (`0c2cac3`): shell ao vivo (AC-7). `src/tool/exec.rs`:
  `run_child_capture` lê stdout/stderr por tarefas tokio (`tee_stream`, sem threads
  OS extras — limite de processos do Android) que copiam para o buffer completo e
  mandam linhas por canal; `pump_live` mantém ring `VecDeque` de `LIVE_LINES=5`,
  agrupa durante `LIVE_FLUSH=50ms` e chama `sink::set_live`; ao fechar o canal,
  `sink::clear_live`. Linha parcial > `MAX_LIVE_LINE=1024` é emitida cedo.
  `src/tui/sink.rs`: `State.live`/`live_rows`, `set_live` (sanitiza + `\t`→4 espaços),
  `live_lines`, `clear_live`, `paint_live` (inline redesenha com MoveUp/Clear; só TTY;
  pipe não desenha), `LIVE_FLUSHES` (cfg(test)) para provar o agrupamento.
  `src/tui/fullscreen.rs`: `ViewState.live` + `live` no `layout_heights` (entre
  transcript e spinner, clampa ao espaço restante) e render. Testes: ring de 5 +
  limpeza no fim, batching em 1 flush, segundo flush após janela, bloco live na
  tela cheia, sanitize. 273 passed.

- **5.13** (`63d232f`): sanitização antes da cor em todos os pontos de impressão —
  `tui/block.rs`, `tool/permission.rs`, `utils/spinner.rs`, `render/mod.rs`,
  `render/stream.rs`, `config/mod.rs`, `main.rs`. `tui/sink.rs`: `TEST_LOCK` virou
  `pub(crate) mod tests_support` com `tokio::sync::Mutex`.
- **5.12** (`040dbb0`): `src/tui/welcome.rs` — `welcome_header` com corvo provisório,
  dicas `Ctrl+T fullscreen · Ctrl+O expand last tool · Esc interrupt`, suprimido em
  `!tty`/agent/RAG.
- **5.11** (`371cf91`): `src/tui/todos.rs` + tool `todo_write` (`ReadOnly`), painel
  fixo na tela cheia e bloco inline; reset em `.session`/`.agent`/`.empty session`/`.exit`.
- **5.6–5.9**: editor próprio (`src/repl/line.rs`), reedline fora, crossterm 0.29 +
  sink capturável, tela cheia ratatui 0.30 (`src/tui/fullscreen.rs`), aprovação
  suspende o TUI, Ctrl+O expande último bloco.

## Decisions made

- **Processo**: fim de cada tarefa sempre `/remember save` + commit `M<n>: save memory`
  do `memory.md`, mesmo no meio da fila.
- Fila da sessão 6 aprovada pelo humano (2026-12-27): **5.10 → 5.14 → 5.15**.
- 5.10: leitores são tarefas tokio (não `std::thread`), para não gastar processos no
  Android; ring vive no `pump_live` (canal único, order interleaved estável o
  suficiente); bloco live na tela cheia fica entre transcript e spinner, clampa ao
  espaço (paridade com o painel de todos); inline só desenha em TTY.
- 5.10: `set_live` sanitiza a linha; o texto completo continua indo para
  `ChildOutput` (mesmo caminho de truncamento/`max_tool_output`).
- 5.7: sink global `LazyLock<Mutex<State>>`, redraw event-driven sem tick.
- 5.13: sanitizar **antes** de `dimmed_text`/`color_text`, nunca depois.

## Problems solved

- `tokio::spawn` com `tx` clonado precisou de `let stdout_tx = tx.clone()` fora do
  closure (mover `tx` uma vez só).
- clippy `while_let_loop` no laço de agrupamento do `pump_live` → `while let
  Ok(Some(line)) = timeout_at(deadline, rx.recv()).await`.
- Testes de `builtin.rs` que chamam `shell` (via `run_child_capture`→`set_live`)
  agora seguram `sink::tests_support::TEST_LOCK` para não disputar o estado global
  do sink com testes de captura.
- `run_child_capture` com abort (drop do future): `ChildGuard` dropa, `kill_on_drop`
  mata o filho; EOF fecha os pipes e as tarefas `tee_stream`/`pump_live` terminam.

## Current state

- **HEAD `0c2cac3`** (5.10); `cargo test --all` 273 passed; clippy `-D warnings` e
  `cargo fmt --all --check` verdes.
- M5: 5.1–5.13 ✅; **5.14, 5.15 ⬜**. Tablet continua com binário antigo.
- Tela cheia/aprovação/Ctrl+O/painel de todos/boas vindas/shell ao vivo ainda não
  exercitados em terminal real.

## Next session starts with

1. Se fila em andamento: **5.14** (docs, classe A) — atualizar `context/ui-rules.md`,
   `context/ui-tokens.md`, `context/ui-registry.md`, `context/architecture.md` e
   `AGENTS.md` para a nova decisão (AC-2, AC-5, AC-12). Não toca código.
2. Depois **5.15** (tablet, classe E): build release no Termux, PTY real via tmux,
   CPU idle, alternar tela cheia, aprovação e shell ao vivo.
3. Ler `docs/specs/0001-hybrid-terminal-ui/index.md` itens 14 e 15 do Build plan.

## Open questions

- Spinner em segundos inteiros (`0s`→`1s`): confirmar se quer décimos.
- **ratatui 0.30 + crossterm 0.29 no Termux**: confirmar no build do tablet (5.15);
  fallback ratatui 0.29. macOS override subiu junto para 0.29.0 (não testado em macOS).
- **Tela cheia sem markdown nem cores no transcript** (texto cru sanitizado).
- Aprovação em tela cheia: prompt aparece no terminal normal durante a suspensão e
  não volta ao transcript (aceito).
- Mascote corvo provisório.
- 5.10 inline: `paint_live` escreve no stdout sem raw mode; durante streaming de
  resposta o modo inline não está em raw (o editor só liga raw na linha) — validar
  visualmente em 5.15.
- Pendências antigas: `git push origin main`/PR (antes `review-review`), sync com
  upstream, automação (`marco.sh`, CI Android, `tablet.ps1`), remover/reinstalar
  `rust-review`.