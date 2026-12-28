# Memory — M6 contexto de sessão (spec 0002), sessão S20 em andamento

Last updated: 2026-12-27 (6.5 e 6.6 ✅; próxima tarefa: 6.7)

## What was built

- **Sessão S20 aberta** (Fluxo A, fila aprovada pelo usuário: 6.5 → 6.6 → 6.7).
  Tracker ganhou linha S20.
- **6.5 ✅** (`888e032`): tool built-in `skill` (`ReadOnly`).
  - `BUILTIN_TOOLS` + `classify`: `skill` = `RiskClass::ReadOnly`.
  - `tool/builtin.rs`: declaração `skill` `{name: string}` req; `dispatch(name, args, config)`
    (3º arg `&GlobalConfig`; `function.rs::ToolCall::eval` passa o config).
  - `skill(args, config)`: lê `config.context.find_skill(name)` só no mapa descoberto
    (nunca monta path com o argumento); `SkillMeta::load()` em `context/mod.rs` lê o
    `SKILL.md` via `load_source` (sanitiza, cap 8192 B, `[truncated]` no corpo cortado),
    repara frontmatter, devolve `(content, files)`; `files` = listagem recursiva ordenada de
    `references/` e `scripts/` relativa à pasta da skill.
  - Resposta `{"name","content","files"}`; nome desconhecido →
    `{"error": "unknown skill '<name>' (available: a, b, ...)"}` (`(available: none)` sem
    skills); nome ausente/não string → `{"error": "skill: expected a string 'name'"}`;
    erro de leitura → `{"error": ...}`; nome do erro passa por `sanitize`.
  - `SkillMeta.dir` perdeu `#[allow(dead_code)]`.
  - `Config::select_functions`: filtra `skill` dos built-ins quando `context.skills` vazio.
  - Testes: matriz ReadOnly (`ask` pede, `auto`/`yolo` permitem), exposicao de `skill` só
    com skills, dispatch do corpo + `files` (`references/guide.md`, `references/sub/more.md`,
    `scripts/check.sh`), nomes `nope`/`demo/SKILL.md`/`../demo` → unknown sem virar path,
    nome inválido, corpo sanitizado/truncado; `declarations` count 10 → 11; `test_config()`
    helper nos testes de `dispatch`.
- **6.6 ✅** (`ab3c7f6`): liga/desliga da carga de contexto (AC-10).
  - `Config.context_load: bool` (campo serializado, `#[serde(default)]` da struct → default
    `true` no `Default`); env `AICHAT_CONTEXT_LOAD` via `read_env_bool` (inválido ignora).
  - Flag CLI `--no-context` (`cli.rs`), aplicada no topo de `main::run` ANTES de
    `reload_context`; `reload_context(&files)` do topo de `run` agora é a única chamada
    inicial com files (o `reload_context(&[])` saiu de `Config::init` para não ler arquivo
    quando a flag está ligada). `context_files` continua guardado para `use_session`.
  - `reload_context`: com `context_load=false` não chama `load_current` (context Default).
  - `input.rs::prepare_completion_data`: só aplica bloco (e só re-lê por `files` do REPL)
    quando `context_load`.
  - `select_functions`: `has_skills = context_load && !context.skills.is_empty()`.
  - Tool `skill`: primeira checagem é `context_load` →
    `{"error": "context load is disabled"}`.
  - `serve.rs` usa `self.config.context` (já aplicado snapshot; desligado = vazio → no-op).
  - Testes: `context_load_defaults_to_true`, `reload_context_skips_reading_when_disabled`,
    `select_functions_exposes_skill_only_when_context_has_skills` (agora testa true e false),
    `skill_reports_disabled_context_load`,
    `prepare_completion_data_skips_context_when_context_load_is_off` (system == "BASE PROMPT").
- Gates verdes: fmt, clippy `-D warnings`, `cargo test --all` (321 unit + 1 integração);
  `cargo run -- --help` mostra `--no-context`.

## Decisions made

- `dispatch` recebe `&GlobalConfig` (tool `skill` lê `config.context` e `context_load`).
- `SkillMeta::load` → `Result<(String, Vec<String>), String>`; corpo trimado +
  `[truncated]` quando `load_source` cortou em 8192 B.
- `skill` está sempre em `BUILTIN_TOOLS`/declarations; `select_functions` decide expor
  (sem skills ou `context_load=false` → fora).
- `--no-context` tem que ser aplicado antes de qualquer leitura: por isso o reload inicial
  mora em `main::run` (não em `Config::init`).
- Nome do erro do `skill` sanitizado antes do JSON.

## Problems solved

- Testes antigos de `dispatch` precisavam de config: helper `test_config()` em
  `tool/builtin.rs` tests.
- `declarations_are_well_formed` checava len 10 → 11.

## Current state

- M6: 6.1–6.6 ✅, 6.7–6.9 ⬜. S20 em andamento.
- `skill` funcional e respeita `context_load`.
- Falta 6.7 (boas-vindas + `.context`) e depois 6.8 (tablet) / 6.9 (docs).
- Commit desta memória é o último da tarefa 6.6.

## Next session starts with

1. `/remember restore`. Continuar S20 na tarefa **6.7** (classe B, Fluxo A já aprovado):
   - Linha compacta no cabeçalho de boas vindas (TTY só, segue regras de supressão de
     `src/tui/welcome.rs`): `context: N AGENTS.md, N instructions, N skills`; omitida se
     desligado/zero. Ex.: contar `sources` por `ContextKind` + `skills.len()`.
   - Comando REPL `.context`: lista sources (kind, path, bytes) e skills (nome, escopo,
     descrição curta de 100 chars com `…`); com `context_load=false` imprime
     `context load is disabled`; comando em `src/repl/` (ver como `.role`/`.set` são
     registrados, completions em `.set`/`.delete` se houver), não polui pipe (AC-12).
   - Remover `#[allow(dead_code)]` de `LoadedContext.total_chars/truncated` e
     `ContextSource.bytes/scope` quando 6.7 passar a ler (contagens/bytes/scope).
   - Depois: fmt, clippy `-D warnings`, `cargo test --all`, commit `M6: ...`, ✅ tracker,
     `/remember save` + commit `M6: save memory` (tracker + memory).

## Open questions

- Pendências antigas: rebuild no tablet dos fixes pós-`cb77bda`; teste AC-12 com
  `tokio::time::pause`; push/PR; sync upstream; `rust-review` incompleta; follow-ups spec 0001.
- Spec 0002 follow-ups: `.claude/skills`, `AGENTS.md` filhas, medir bloco no tablet, segundo
  argumento na tool `skill`.
- `LoadedContext::total_chars/truncated`/`ContextSource.bytes/scope` ainda com
  `#[allow(dead_code)]` até 6.7.
- `serve.rs` usa `self.config.context` (snapshot do init/run), não recarrega por request.
- `context_load` não entra no `.set` do REPL nem no `Config::update`/completions (não pedido
  pela spec; env/flag/config cobrem AC-10).
- `--help` ok; `--info` não mostra o contexto (ficará para 6.7/6.9 se o `.context` cobrir).
