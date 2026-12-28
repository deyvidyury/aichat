# Memory — M5 fechado + spec 0002 (contexto de sessão) criada

Last updated: 2026-12-27 (fim da sessão; M1–M5 ✅; M6 só tem spec, nada codado)

## What was built

- **M5 fechado** (`989ba48` `M5: close milestone`; memória `2d861bd`). 5.1–5.15 ✅; spec 0001
  `Accepted`. Sessão 6 entregou 5.10 (shell ao vivo), 5.14 (docs), 5.15 (tablet) e os fixes de
  review:
  - `0c2cac3` 5.10 shell ao vivo (ring 5 linhas, flush 50ms, tee_stream/pump_live em `tool/exec.rs`,
    bloco live em `tui/sink.rs` e `tui/fullscreen.rs`).
  - `1d8783e` 5.14 docs (`context/ui-*.md`, `architecture.md`, `AGENTS.md`).
  - `cb77bda` 5.15 tablet S12Plus: build release nativo 27m09s, exit 0, binário 11,070,424 bytes;
    ratatui 0.30.2 + crossterm 0.29 compilam no Termux sem fallback. PTY via tmux: boas vindas,
    0 ticks CPU em 5s idle (inline e fullscreen), Ctrl+T, aprovação suspende TUI, shell ao vivo,
    Ctrl+O, Ctrl+C sem órfão. Roteiro em `context/termux-build.md` (§ 5.15).
  - `8f6c1ba` `KeyAction`/`key_action(key, running)` em `repl/fullscreen.rs` + testes (Ctrl+T/O
    ignorados com turno rodando; falso positivo do review).
  - `ab96c3c` `ReaderTasks::drop` aborta leitores e limpa bloco live no abort.
  - `5ad47bd` `painted_rows` (reflow pós-resize) e margem de 1 coluna no `paint_live`.
  - `49d0913` `tests/pipe_plain.rs` (integração `--execute --dry-run` em pipe, `AICHAT_CONFIG_DIR`).
  - `21fdba0` docs reconciliados (build-plan com nota de superação, project-overview,
    library-docs, spec 0001 Accepted).
- **Spec 0002** (`25b06d8`): `docs/specs/0002-project-context-instructions-skills.md`, status
  `Proposed`. Feature nova desenhada com `/architect`: aichat lê AGENTS.md/instructions/skills no
  início da sessão e entrega o corpo de cada skill pela tool builtin `skill`. 14 ACs, 9 tarefas no
  Build plan. Nada implementado.

## Decisions made

- **Processo**: fim de cada tarefa sempre `/remember save` + commit `M<n>: save memory` do
  `memory.md`. Achados de review viram commits próprios (Fluxo C4).
- **M6 spec 0002 (escolhas do humano, 2026-12-27)**:
  - AGENTS.md: global `~/.config/aichat/AGENTS.md` + cwd e ancestrais até o home (mais geral →
    mais específico).
  - Skills: `~/.agents/skills`, `~/.copilot/skills` (global) e `.agents/skills`,
    `.github/skills` (projeto); projeto vence global no nome duplicado.
  - Instructions: `~/.config/aichat/instructions.md` global + `.github/copilot-instructions.md` +
    `.github/instructions/*.instructions.md` (frontmatter `applyTo` casado contra cwd relativo à
    raiz do projeto e contra `--file` dentro do projeto; sem `applyTo` entra sempre).
  - Skills sob demanda: nome + descrição (500 chars) no prompt; tool `skill` (`ReadOnly`) devolve
    corpo do `SKILL.md` + listagem de `references/` e `scripts/`.
  - Anexar o bloco DEPOIS do prompt de role/agente/`--prompt`, aplicado ao system message na hora
    da requisição (não gravar em sessão; reabrir recarrega do disco).
  - Aparece em todos os modos (incl. agent); raiz do projeto = primeiro ancestral com `.git`
    (senão cwd); falha = aviso em stderr e segue.
  - Caps: 8192 bytes por arquivo, 24000 chars no bloco, descrição 500 chars.
  - Desliga: `context_load` (default true) + env `AICHAT_CONTEXT_LOAD` + `--no-context`; desligado
    = prompt idêntico ao de hoje e `skill` fora das funções.
  - Visibilidade: linha compacta no cabeçalho de boas vindas + comando `.context`.
  - Sem crate nova (matcher de glob `applyTo` e parser de frontmatter na stdlib).
  - Spec escrita como arquivo único, sem seção References; cross check pulado; accept.
- 5.15: binário no tablet (11,070,424 bytes) é o de `cb77bda`; fixes posteriores (`8f6c1ba`,
  `ab96c3c`, `5ad47bd`) NÃO foram recompilados no tablet.
- 5.10: leitores são tarefas tokio; live inline reserva 1 coluna (`width-3`).

## Problems solved

- Review: Ctrl+T mid-turn era falso positivo (guard `if running` já capturava); agora provado por
  teste de `KeyAction`.
- Review: abort de `run_child_capture` deixava `pump_live` vivo; `ReaderTasks::drop` resolve.
- Review: resize inline do bloco live dessincronizava `MoveUp`; `painted_rows` recalcula.
- Teste de pipe: `--execute --dry-run` com `config.example.yaml` copiado para `AICHAT_CONFIG_DIR`
  temporário dá saída determinística.
- Tablet: rodar via `su -c` precisa `HOME`, `PREFIX`, `PATH=$PREFIX/bin` exportados (cargo/rustc/
  tmux/git do Termux); `tmux kill-server` para limpar. Build precisa `termux-wake-lock`.
- `adbd`/`adb` em `%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe` (não está no PATH).

## Current state

- **HEAD `25b06d8`** (spec 0002), árvore limpa.
- Gate M5 verde: fmt --check OK, clippy -D warnings OK, `cargo test --all` = 277 unit + 1 integração
  (`tests/pipe_plain.rs`).
- M1–M5 ✅. M6 (spec 0002) só planejado.
- Idle-timer AC-12: garantido por desenho + medido no tablet (0 ticks/5s), sem teste automático
  com tempo pausado do tokio.

## Next session starts with

1. `/remember restore`. Abrir a sessão do **M6** pelo protocolo (`context/workflow.md` Fluxo A):
   declarar a fila da spec 0002 (9 tarefas, fatias Tracer Bullet) e aguardar aprovação antes de
   codar. Ler a spec `docs/specs/0002-project-context-instructions-skills.md` § Build plan.
2. Ordem proposta da fila: tarefas 1–4 (descoberta de contexto/instructions/skills + montagem e
   injeção do bloco), 5–6 (tool `skill` + config/flag), 7 (visibilidade), 8 (tablet), 9 (docs).
   Ajustar para 3–5 tarefas por sessão conforme o protocolo.
3. Tarefa 1 começa em `src/context/` novo, classe B, com testes em diretórios temporários.

## Open questions

- Rebuild do tablet para os fixes pós-`cb77bda` (`8f6c1ba`, `ab96c3c`, `5ad47bd`) não feito (~27
  min de build nativo).
- Teste automatizado de AC-12 (idle sem timers) com `tokio::time::pause` não escrito.
- Follow-ups da spec 0001 abertos (spec própria para comandos/sessão, tools/tutor, identidade);
  corvo provisório; medir startup/tamanho no tablet.
- Pendências antigas: `git push origin main`/PR (antes `review-review`), sync com upstream,
  automação (`marco.sh`, CI Android, `tablet.ps1`), `rust-review` incompleta.
- Spec 0002: `CLAUDE.md`/`.cursorrules` fora de escopo; `.claude/skills` não lido de propósito
  (follow-up se o harness mudar); só `AGENTS.md` do cwd e ancestrais (filhos não).