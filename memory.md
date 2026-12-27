# Memory — M5 TUI híbrida (spec 0001), sessão 4

Last updated: 2026-12-27 (pós-5.9; novo protocolo: `/remember save` + commit a cada tarefa)

## What was built

- **5.6** (`d55cb2d`): REPL cortado para o editor próprio. `src/repl/line.rs` (raw mode só
  durante a linha, guard `Drop` com bracketed paste + `disable_raw_mode`, desenha `frame()`),
  `Repl` usa `Editor` + `ReplCompleter` + `History::open(Config::local_path("history.txt"))`.
  `print_status_line` ligado a cada prompt inline. `src/repl/prompt.rs`, `highlighter.rs` e a
  impl `reedline::Completer` removidos; `reedline` fora do `Cargo.toml`/`Cargo.lock`.
  Help do `.help` sem a linha do Ctrl+O.
- **5.7a** (`c0377ad`): crossterm 0.29 (`features = ["event-stream"]`; override do macOS também
  para 0.29.0) + `src/tui/sink.rs` — macros `out!`/`outln!`/`errln!` com captura global
  (`begin_capture`/`end_capture`/`snapshot`/`set_spinner`/`redraw`). Todos os
  `print!/println!/eprintln!` de `src/` fora `main.rs`/`serve.rs` passam pelo sink.
  `render_stream` usa `capture_stream` (texto cru no transcript) quando capturando; spinner em
  captura vira `sink::set_spinner`; `poll_abort_signal` é no-op em captura (o TUI é dono das
  teclas).
- **5.7b** (`617c03c`): `ratatui = "0.30.0"` (resolveu 0.30.2, crossterm 0.29). `layout.rs`
  movido de `repl/line.rs` para `src/tui/editor/layout.rs` (`frame`, `char_width` expostos);
  `src/tui/fullscreen.rs` (`TuiState { screen }`, `is_toggle_key`, `TerminalSession` com
  alternate screen/raw/bracketed paste e `Drop` restaura, `ViewState`, `render` com transcript
  topo / spinner / input / status fixos no rodapé, `wrap_rows` hard wrap por display width).
  `src/repl/fullscreen.rs`: loop `tokio::select!` sobre `EventStream`, `sink::redraw().notified()`
  e canal `done` do comando; PageUp/PageDown rolam o transcript; Ctrl+T volta ao inline;
  Esc/Ctrl+C durante execução abortam + `kill_all`. Comando submetido em tela cheia roda em
  `tokio::spawn` (loop continua desenhando).
- **5.8** (`08470af`): `sink::set_suspended` pausa captura; `SuspendHub::attach` + `pause()`
  (oneshot suspended/resumed) em `tui/fullscreen.rs`; `resolve_permission` virou `async` e faz
  `pause().await` antes de `prompt_approval` (no-op sem UI). No loop, `SuspendGuard` (Drop
  restaura captura), drop de `EventStream`/`TerminalSession` (restaura terminal) antes de
  avisar o task, re-entra depois.
- **5.9** (`a296fe6`): Ctrl+O expande o último bloco de tool. `tui/block.rs` guarda
  `LAST_BLOCK` (`full`, `end_offset` no transcript, `expanded`); `print_tool_result` grava o
  texto completo (lê o arquivo citado em `[full output saved to ...]` e faz parse do JSON pra
  recuperar stdout/stderr). `expand_transcript` insere o completo depois do bloco no
  `ViewState::build`; `sink::transcript_len` dá o offset; `reset_expansion` no início do
  fullscreen (transcript recomeça, texto completo mantido). `is_expand_key` em
  `tui/fullscreen.rs`; inline `line.rs::print_block` imprime sanitizado acima do prompt; tela
  cheia alterna (só quando idle). 5 testes novos, 243 passed.

## Decisions made

- **5.7 quebrada em 5.7a (sink + crossterm 0.29) e 5.7b (tela cheia)**, aprovado pelo humano.
- **Sink global** em vez de refatorar `print!` para um writer injetado: menor diff, um
  `LazyLock<Mutex<State>>` com `capture/suspended/transcript/spinner`.
- **`capture_stream`** usa texto cru (sem markdown) no transcript do fullscreen.
- **Redraw event-driven**: sem `tick`; spinner só redesenha quando o thread do spinner chama
  `sink::set_spinner` → `Notify` → redraw.
- **Ctrl+T e Ctrl+O não são tratados no editor**; `line.rs`/loop intercepta `is_toggle_key` /
  `is_expand_key` antes. Tecla abort/scroll é tratada no loop antes do editor.
- `ScreenMode` mora em `tui/status.rs`; `TuiState` em `tui/fullscreen.rs` (dono no `Repl`).
- **Processo (pedido do humano, 2026-12-27)**: ao FIM de cada tarefa, sempre `/remember save`
  + commit "M<n>: save memory" do `memory.md` (rastreado no git), mesmo no meio da fila.
  Registrado em `AGENTS.md` e `workflow.md` B9.
- 5.9: expansão usa offset capturado na hora do `print_tool_result`; só última saída; só idle.

## Problems solved

- `Paragraph::line_count` é unstable em ratatui 0.30 → wrap manual (`wrap_rows`) antes do draw.
- Testes com `TestBackend`: `trim_end()` remove o espaço de `"> "`; `status_line` com width 10
  corta para `"deepseek-c"` (sem `…`).
- `EventStream` spawna thread de poll; **drop antes de re-entrar no alternate screen** evita
  evento capturado no meio.
- clippy `await_holding_lock`: teste `tokio::test` não pode segurar `MutexGuard` através de
  `.await` (teste do sink reescrito em bloco).
- `Paused { _resumed }` para `dead_code`; receiver recebe `RecvError(())` no drop do `Paused` —
  é o wake esperado (teste não faz unwrap).
- `truncate_value` arquiva o **JSON** da tool em `-tool-output-*.txt`; `archived_output` faz
  `serde_json::from_str` e reusa `output_text`; se o arquivo sumir, cai no texto truncado.

## Current state

- **HEAD `f84fe37`** (pós-5.9 + protocolo de memória); `cargo test --all` 243 passed; clippy `-D warnings` e `cargo fmt --all --check` verdes.
- `memory.md` rastreado no git; `.git/info/exclude` sem a linha (mudança local, não commitada).
- M5: 5.1–5.9 ✅; **5.10–5.15 ⬜**. Tablet continua com binário antigo (rebuild pendente).
- Tela cheia/aprovação/Ctrl+O ainda não foram exercitados em terminal real (só unit/`TestBackend`).

## Next session starts with

1. `/remember restore`.
2. Declarar fila e aguardar aprovação. Próxima: **5.10** (shell ao vivo, classe C, ring buffer
   de 5 linhas no `exec.rs`, flush 50ms; gate: `safe-process-signals` + `rust-testing` +
   `security-review quick`). Depois 5.11 (`todo_write`, classe C).
3. Ler `docs/specs/0001-hybrid-terminal-ui/index.md` AC-7 e § Build plan item 10.

## Open questions

- Spinner em segundos inteiros (`0s`→`1s`): confirmar se quer décimos.
- **ratatui 0.30 + crossterm 0.29 no Termux**: confirmar no build do tablet (5.15); fallback
  ratatui 0.29. macOS override subiu junto para 0.29.0 (não testado em macOS).
- **Tela cheia sem markdown nem cores no transcript** (texto cru sanitizado); paridade visual
  seria tarefa nova.
- Aprovação em tela cheia: prompt aparece no terminal normal durante a suspensão e não volta
  ao transcript (comportamento aceito).
- Mascote corvo provisório; outras frentes sem spec (comandos/sessão, tools/tutor, identidade).
- Pendências antigas: `git push origin main`/PR (antes `review-review`), sync com upstream,
  automação (`marco.sh`, CI Android, `tablet.ps1`), remover/reinstalar `rust-review`.