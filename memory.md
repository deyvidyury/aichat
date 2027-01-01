# Memory — Spec 0003 (sessões e memória) e visualização com glow

Last updated: 2027-01-01

## What was built

- M1–M6 fechados (M6 = contexto de sessão, spec 0002). Binário M6 instalado no tablet.
- Spec 0003 escrita e aceita pelo humano:
  `docs/specs/0003-session-persistence-and-memory/` (index, rationale, 0001 autosave/resume,
  0002 memória de longo prazo). Status `Proposed`, **não commitada**, fora do tracker.
- Nenhum código mudou nesta sessão.

## Decisions made

- Spec 0003 tem prioridade sobre os follow-ups da spec 0002, porque resolve "o chat não lembra
  das conversas". Propor como M7 ao humano antes de codar.
- Visualização de respostas: `glow -t` (TUI), nunca `glow -p` (não refaz o wrap no resize).
  Usar `-w 120` (senão não volta a alargar) e temporário com sufixo `.md` (senão vira código,
  sem wrap).
- Humano escolheu: wrapper de shell agora; comando `.view` no REPL planejado, sem codar.

## Problems solved

- No tablet, `su -c '...' 10129` roda como usuário do Termux, mas sem o grupo `inet`: sem rede
  (`curl` dá `000`) e o `su` não tem `-G`. Para chamar a API via `adb`, disparar script em
  `$PREFIX/tmp` pelo `com.termux/.app.RunCommandService` (`am start-foreground-service`,
  como root) e ler o log gravado pelo script.
- `run-as com.termux` não funciona (pacote não debuggable).

## Current state

- Wrapper testado no S12Plus (tmux 3.8): refaz o wrap em 60/110/40 e 60/100 colunas, `q` sai
  com 0, temporário removido. Falta o teste manual de pinça/rotação no app Termux.
- O `~/.bashrc` do tablet não foi alterado; o humano cola a função:

  ```bash
  aiv() {
    local f
    f=$(mktemp --suffix=.md) || return
    aichat "$@" > "$f" && glow -t -w 120 "$f"
    rm -f "$f"
  }
  ```

- Limites do wrapper: sem streaming, só one-shot, e tools que pedem aprovação são negadas
  (stdout não é TTY).

## Fila pendente (aguarda aprovação)

1. Spec 0003, Build plan de 13 tarefas (tarefa 1 = helper `write_atomic`). Proposta de M7.
2. `.claude/skills` em `discover_skills` (global e projeto, por último na precedência).
3. `context_load` no `.set` do REPL e completions, chamando `reload_context` após gravar.
4. Medir o bloco de contexto no tablet com o `AGENTS.md` real do repo.
5. Segundo argumento opcional na tool `skill` (só se `fs_read` em `references/` for ruim).
6. `AGENTS.md` de subpastas filhas: só spec.
7. `.view` no REPL: última resposta em temporário `.md`, `glow -t -w 120` sem shell,
   `tui::fullscreen::pause` na tela cheia, erro claro se faltar `glow`, Ctrl+C no glow não
   derruba o REPL.

## Next session starts with

1. `/remember restore`.
2. Perguntar o resultado do teste de pinça/rotação do `aiv`.
3. Propor a fila (spec 0003 como M7) e esperar aprovação antes de codar.

## Open questions

- Abrir marco M7 no `context/progress-tracker.md` e commitar a spec 0003?
- `.set context_load true` deve recarregar mesmo após `--no-context`? (proposta: sim)
- Pendências antigas: push/PR; sync upstream; follow-ups spec 0001; teste AC-12 com
  `tokio::time::pause` (opcional); `rust-review` incompleta (não usar).
- `serve.rs` usa o contexto montado no `run`, sem recarregar por request.
