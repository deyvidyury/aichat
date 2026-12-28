# Memory — M6 contexto de sessão (spec 0002), sessão S19 em andamento

Last updated: 2026-12-27 (sessão S19; 6.1 ✅; 6.2–6.4 na fila)

## What was built

- **Sessão S19 aberta** (fila aprovada pelo humano): tarefas **6.1–6.4** da spec 0002.
  Tracker ganhou seção M6 (9 tarefas), linha de gate M6 e linha S19 na fila de sessões.
- **6.1 ✅** (`80b342b`): `src/context/mod.rs` novo, registrado em `src/main.rs` com
  `#[cfg_attr(not(test), expect(dead_code))]` (remover quando o módulo for ligado em 6.4/6.5).
  Contém:
  - `project_root(cwd)` — sobe até achar `.git` (dir ou arquivo); sem `.git`, cwd.
  - `load_agents_md(cwd, home, global_path) -> LoadedContext` — global (`Config::local_path("AGENTS.md")`
    vem do caller) + `AGENTS.md` de cwd e ancestrais até `home` inclusive, do mais geral ao
    cwd; dedup do global; avisos via `tui::sink::errln!` (prefixo `warning:`).
  - `load_source` — leitura com `take(MAX_FILE_BYTES + 1)`, `from_utf8_lossy`, reusa
    `tui::sanitize::sanitize`, corta em 8192 bytes respeitando limite de char; `bytes` =
    `fs::metadata().len()` (tamanho original); `truncated` por arquivo.
  - `cap_total` — corta o total de conteúdo em 24000 chars, marca `LoadedContext.truncated`
    e `source.truncated`; ordem preservada (corta a cauda, mais específica).
  - 11 testes unitários com `TempTree` sob `std::env::temp_dir()` (uuid + contador).
- Gate da tarefa verde: `cargo fmt`, `clippy --all-targets -D warnings`, `cargo test --all`
  (288 unit + 1 integração).

## Decisions made

- **Checagem arquitetural do M6** (gate A4, relatório em
  `C:\Users\iuri_\AppData\Local\Temp\architecture-review-20261227-2108.html`):
  - Injeção do bloco: `context.apply(&mut messages)` chamado ao lado de `patch_messages` em
    `Input::prepare_completion_data` **e** em `serve.rs` (dois callers inevitáveis; `--serve`
    não passa por `Input`).
  - Tool `skill` (6.5): `ToolCall::eval` já tem `&GlobalConfig`; passar config (ou
    `Option<&LoadedContext>`) para `dispatch(name, args, ...)` em `tool/builtin.rs`. Nada de
    `OnceLock` de processo (quebraria AC-6).
  - `LoadedContext` guardado em `Config` (campo `Option<Arc<LoadedContext>>`), recarregado na
    troca de sessão/role e no início do REPL/serve; accessor único para injeção,
    `select_functions`, `.context` e boas vindas.
- Tipos de 6.1: `ContextKind` só tem `AgentsMd` e `ContextScope` só `Global | Ancestor`
  (variantes de instructions/skills entram nas tarefas 6.2/6.3 para não gerar dead code).
- `load_agents_md` só conhece `home` como parâmetro (testável); `dirs::home_dir()` e
  `Config::local_path` ficam para o caller real em 6.4.

## Problems solved

- Teste de arquivo ilegível: `path.is_file()` pulava diretório silenciosamente. `discover`
  passou a usar `path.exists()`; diretório em `AGENTS.md` vira `File::open`/read error,
  gera aviso e é pulado (AC-9). Funciona em Windows e Unix sem chmod/symlink.
- Antes do restore o HEAD já tinha um `70f6346 M6: save memory` (commit de memória feito
  logo após a criação da spec); `25b06d8` era o commit anterior.

## Current state

- **HEAD `80b342b`** (6.1), árvore limpa. M1–M5 ✅. M6 em andamento (6.1 ✅, 6.2–6.9 ⬜).
- Fila S19 aprovada: 6.2, 6.3, 6.4 restantes. Regra: uma tarefa por vez, fechar verde
  (commit + tracker + `/remember save` commitado) antes da próxima.
- Relatório arquitetural é temporário (fora do repo).

## Next session starts with

1. `/remember restore`.
2. Se 6.2 ainda estiver ⬜: B1 — aceite de **6.2**: instructions em `src/context/` (módulo
   novo ou extensão de `mod.rs`): `~/.config/aichat/instructions.md` global (path vindo do
   caller), `.github/copilot-instructions.md` e `.github/instructions/*.instructions.md` da
   raiz do projeto (via `project_root`), ordem alfabética; frontmatter YAML só com parser
   stdlib; `applyTo` glob (`*`, `**`, `?`) casando cwd relativo à raiz e caminhos `--file`
   dentro da raiz; sem `applyTo` entra sempre; avisos via `errln!`; sanitização/caps
   reusando `load_source`/`cap_total`. Testes com `TempTree`.
   (Se o restore mostrar 6.2 já ✅, seguir para 6.3 skills.)
3. Classe B: `cargo test --all` + `fmt` + `clippy -D warnings` antes do commit; depois
   `/remember save` e commit só de `memory.md`.

## Open questions

- Pendências antigas: rebuild no tablet dos fixes pós-`cb77bda` (`8f6c1ba`, `ab96c3c`,
  `5ad47bd`); teste de AC-12 (idle sem timers) com `tokio::time::pause`; push/PR; sync com
  upstream; `rust-review` incompleta; follow-ups da spec 0001.
- Spec 0002 follow-ups: `.claude/skills`, `AGENTS.md` de subpastas filhas, medir tamanho do
  bloco no tablet, segundo argumento na tool `skill` para ler `references/`.
- Cap total em 6.1 conta só conteúdo dos sources; cabeçalhos do bloco (6.4) entram no
  orçamento de 24000 chars em 6.4 — re-verificar e ajustar teste de AC-8 lá.
