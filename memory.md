# Memory — M5 TUI híbrida (spec 0001) fechado, sessão 6

Last updated: 2026-12-27 (M5 fechado; M1–M5 ✅; falta só push/PR e follow-ups)

## What was built

- **M5 fechado**: 5.1–5.15 ✅; spec `docs/specs/0001-hybrid-terminal-ui/index.md` aceita.
  Sessão 6 entregou 5.10 (shell ao vivo), 5.14 (docs) e 5.15 (verificação no tablet).
- **5.10** (`0c2cac3`): shell ao vivo (AC-7). `tool/exec.rs`: `run_child_capture` lê
  stdout/stderr por tarefas tokio (`tee_stream`) para buffer completo + canal de linhas;
  `pump_live` mantém ring `VecDeque` de `LIVE_LINES=5`, agrupa por `LIVE_FLUSH=50ms` e chama
  `sink::set_live`; `sink::clear_live` no fim. Linha parcial > `MAX_LIVE_LINE=1024` emitida cedo.
  `tui/sink.rs`: `State.live`/`painted_live`/`painted_width`, `set_live`, `live_lines`,
  `clear_live`, `paint_live` (inline redesenha; só TTY), `painted_rows` (reflow pós-resize),
  `LIVE_FLUSHES` (cfg(test)). `tui/fullscreen.rs`: `ViewState.live` clampa entre transcript e
  spinner.
- **5.14** (`1d8783e`): docs alinhados à spec 0001 — `context/ui-rules.md`, `ui-tokens.md`,
  `ui-registry.md`, `architecture.md`, `AGENTS.md`.
- **5.15** (`cb77bda`): verificação no S12Plus. Build release nativo (`cargo build --release`
  no Termux) 27m09s, exit 0, binário 11,070,424 bytes; ratatui 0.30.2 + crossterm 0.29
  compilam sem fallback (`aarch64-linux-android`/bionic). PTY real via tmux 100×30:
  boas vindas + status inline; 0 ticks de CPU em 5s inline e em tela cheia; Ctrl+T alterna;
  aprovação em tela cheia suspende o TUI e `y` retoma; shell ao vivo mostra as linhas e o
  resumo final; Ctrl+O alterna 7↔14 linhas; Ctrl+C em `sleep 60` aborta sem órfão. Binário
  instalado em `$PREFIX/bin/aichat`. Roteiro registrado em `context/termux-build.md`.
- **Fixes do review (C4)**:
  - `8f6c1ba`: `KeyAction` + `key_action(key, running)` na tela cheia; teste documenta que
    Ctrl+T/Ctrl+O são ignorados com turno rodando (o achado "Ctrl+T abandona a task" era falso
    positivo: a guard `if running` já capturava todas as teclas).
  - `ab96c3c`: `ReaderTasks` em `exec.rs` aborta `pump_live`/`tee_stream` no drop do future e
    limpa o bloco live (`sink::clear_live`); teste de abort.
  - `5ad47bd`: `paint_live` reconhece reflow após resize (`painted_rows` com display width) e
    reserva 1 coluna para evitar auto-wrap; teste puro.
  - `49d0913`: `tests/pipe_plain.rs` — integração `--execute --dry-run` em pipe com
    `AICHAT_CONFIG_DIR` temporário: texto puro sem ANSI nem status.
  - `21fdba0`: `build-plan.md` (nota M5 supersede a decisão M3 "sem ratatui"),
    `project-overview.md`, `library-docs.md` (crossterm 0.29, reedline removido), spec
    `Accepted` + follow-up ratatui/Termux marcado.
  - `989ba48`: `M5: close milestone` (tracker ✅ + fila M5 + `AGENTS.md` M1–M5 fechados).

## Decisions made

- **Processo**: fim de cada tarefa sempre `/remember save` + commit `M<n>: save memory` do
  `memory.md`, mesmo no meio da fila. Achados de review viram commits próprios, não correção
  silenciosa.
- Fila da sessão 6 aprovada pelo humano: 5.10 → 5.14 → 5.15.
- 5.10: leitores são tarefas tokio (não `std::thread`); ring fica no `pump_live`; bloco live na
  tela cheia entre transcript e spinner; inline só TTY; `set_live` sanitiza; saída completa
  segue para `ChildOutput`/`max_tool_output`.
- 5.10 (`5ad47bd`): live inline reserva 1 coluna (largura útil `width-3` com recuo 2) para nunca
  auto-wrap e desincronizar `MoveUp`; o cálculo de linhas antigas usa o texto pintado + largura
  nova, não a contagem antiga.
- 5.14: docs descrevem o código real; M3 "sem ratatui" marcado como superado pela spec 0001.
- 5.15: `shell_interpreter` usa `$PREFIX/bin/sh` no tablet com `PREFIX` exportado.

## Problems solved

- Revisão: `KeyAction` extraído para provar que teclas de toggles ficam bloqueadas durante um
  turno (o `match` já garantia por ordem de guard, mas não era testável).
- Revisão: abort de `run_child_capture` (drop do future) deixava `pump_live` vivo; agora
  `ReaderTasks::drop` aborta as três tasks e limpa o bloco live; `ChildGuard` + `kill_on_drop`
  continuam matando o filho.
- Revisão: resize inline com bloco live — `painted_rows` recalcula linhas do bloco antigo na
  largura nova; `fit_width` com `width-3` evita wrap no último coluna.
- Teste de pipe: `--execute --dry-run` lê `config.example.yaml` copiado para
  `AICHAT_CONFIG_DIR` temporário e tem saída determinística (o dry-run ecoa as mensagens).
- Tablet: comando de build rodado via `su -c` precisa exportar `PATH=$PREFIX/bin` e
  `HOME`/`PREFIX`; `tmux` idem (`tmux kill-server` para limpar). `cargo` do Termux é 1.99.1
  (não rustup) e o binário novo fica em `target/release/aichat`.

## Current state

- **HEAD `989ba48`** (`M5: close milestone`), sobre `21fdba0`, `49d0913`, `5ad47bd`, `ab96c3c`,
  `8f6c1ba`, `cb77bda`.
- Gate completo verde: `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test --all` = **277 unit + 1 integration** (pipe_plain). (Rodar de novo se duvidar.)
- M1–M5 ✅; tablet com binário novo (11,070,424 bytes) em `$PREFIX/bin/aichat`.
- Spec 0001 Accepted; `context/termux-build.md` tem o roteiro 5.15 e o resultado.

## Next session starts with

1. Follow-ups do M5 (ver spec § Follow-up): frentes novas com spec próprio (comandos/sessão,
   tools/tutor, identidade/mascote), confirmar corvo provisório, reavaliar editor próprio se
   crescer, medir startup/tamanho no tablet. Nada disso é tarefa aberta sem aprovação.
2. Pendências antigas: `git push origin main`/PR (antes `review-review`), sync com upstream,
   automação (`marco.sh`, CI Android, `tablet.ps1`), remover/reinstalar `rust-review`.
3. Para nova tarefa: abrir sessão com `/remember restore`, declarar fila e aguardar aprovação
   (`context/workflow.md`).

## Open questions

- Spinner em segundos inteiros (`0s`→`1s`): confirmar se quer décimos.
- Tela cheia sem markdown nem cores no transcript (texto cru sanitizado); paridade visual seria
  tarefa nova.
- Aprovação em tela cheia: prompt aparece no terminal normal durante a suspensão e não volta ao
  transcript (aceito).
- Mascote corvo provisório.
- `tests/pipe_plain.rs` cobre `--execute` em pipe; `--serve` e `--no-stream` seguem só com
  testes unitários.
- Docs: `build-plan.md` mantém o texto histórico (com nota de superação); `architecture.md`
  e `ui-*.md` estão alinhados.