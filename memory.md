# Memory — M6 contexto de sessão (spec 0002), sessão S20 em andamento

Last updated: 2026-12-27 (6.5 ✅; próxima tarefa: 6.6)

## What was built

- **Sessão S20 aberta** (Fluxo A, fila aprovada pelo usuário: 6.5 → 6.6 → 6.7).
  Tracker ganhou linha S20.
- **6.5 ✅** (`888e032`): tool built-in `skill` (`ReadOnly`).
  - `BUILTIN_TOOLS` + `classify`: `ToolSpec { name: "skill", class: RiskClass::ReadOnly }`.
  - `tool/builtin.rs`: declaração `skill` `{name: string}` req; `dispatch(name, args, config)`
    (ganhou `&GlobalConfig` como 3º argumento; `function.rs::ToolCall::eval` passa o config).
  - `skill(args, config)`: lê `config.context.find_skill(name)` só no mapa descoberto
    (nunca monta path com o argumento); `SkillMeta::load()` (em `context/mod.rs`) lê o
    `SKILL.md` via `load_source` (sanitiza, cap 8192 B, `[truncated]` no corpo cortado),
    repara frontmatter, devolve `(content, files)`; `files` = listagem recursiva ordenada de
    `references/` e `scripts/` relativa à pasta da skill.
  - Resposta `{"name","content","files"}`; nome desconhecido →
    `{"error": "unknown skill '<name>' (available: a, b, ...)"}` (`(available: none)` sem
    skills); nome ausente/não string → `{"error": "skill: expected a string 'name'"}`;
    erro de leitura → `{"error": ...}`; nome do erro passa por `sanitize`.
  - `SkillMeta.dir` perdeu `#[allow(dead_code)]` (agora lido).
  - `Config::select_functions`: filtra `skill` do bloco de built-ins quando
    `self.context.skills.is_empty()` (filtro roda igual em agent mode).
  - Testes: `skill_passes_readonly_gate_in_auto_and_prompts_in_ask`, `classify("skill")`,
    `select_functions_exposes_skill_only_when_context_has_skills`,
    `dispatch_routes_skill_to_body_and_listed_files`,
    `skill_unknown_name_lists_available_and_never_joins_a_path` (`nope`, `demo/SKILL.md`,
    `../demo`), `skill_without_valid_name_returns_json_error`,
    `skill_body_is_sanitized_and_truncated`; `declarations` count 10 → 11; todas as chamadas
    de `dispatch` nos testes passam `&test_config()`.
- Gate 6.5 verde: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test --all` (317 unit + 1 integração). `security-review` quick: 5 categorias
  limpas (gate via `decide()`, sem path do modelo, sem segredo/shell).

## Decisions made

- `dispatch` recebe `&GlobalConfig` (em vez de `&LoadedContext`) — o tool `skill` lê
  `config.context` e, em 6.6, também vai ler `context_load` (precisa checar desligado).
- `SkillMeta::load` devolve `Result<(String, Vec<String>), String>`; corpo trimado e
  `[truncated]` quando `load_source` cortou em 8192 B.
- `skill` continua no `BUILTIN_TOOLS`/declarations sempre; `select_functions` decide expor
  (sem skills → fora da lista). Em 6.6, `context_load=false` também → fora.
- Nome do erro sanitizado antes de entrar no JSON de erro.

## Problems solved

- Testes antigos de `dispatch` precisavam de config: helper `test_config()` com
  `Config::default()` foi adicionado em `tool/builtin.rs` tests.
- `declarations_are_well_formed` checava len 10 → atualizado para 11.

## Current state

- M6: 6.1–6.5 ✅, 6.6–6.9 ⬜. S20 em andamento.
- `skill` já funcional, exposta só quando há skills no contexto.
- Feature ainda sempre ligada (`context_load` só existe em 6.6); sem boas-vindas/`.context`
  (6.7).
- Commit desta memória é o último da tarefa 6.5.

## Next session starts with

1. `/remember restore`. Continuar S20 na tarefa **6.6** (classe A, Fluxo A já aprovado —
   não re-perguntar a fila):
   - Config `context_load` bool default `true` em `Config` + `Default`; env
     `AICHAT_CONTEXT_LOAD` (`1/true/0/false`, valores inválidos ignorados como os outros
     bools — ver `load_envs`); flag CLI `--no-context` (ver `cli.rs`), força false na run.
   - Com `context_load=false`: `Config::init`/`reload_context` NÃO lê arquivos (context
     vazio, sem warning), `Input::prepare_completion_data` não aplica bloco,
     `serve.rs` idem (snapshot), `select_functions` tira `skill` das funções, tool `skill`
     devolve `{"error": "context load is disabled"}` (AC-10).
   - Testes: prompt byte-idêntico ao de hoje com desligado, `skill` fora das funções, env
     e flag parseando; `--dry-run`/pipe seguem.
   - Depois 6.7 (boas-vindas + `.context`).
2. Fechar 6.6 com: fmt, clippy `-D warnings`, `cargo test --all`, commit `M6: ...`,
   ✅ no tracker, `/remember save` + commit só de `memory.md`.

## Open questions

- Pendências antigas: rebuild no tablet dos fixes pós-`cb77bda`; teste AC-12 com
  `tokio::time::pause`; push/PR; sync upstream; `rust-review` incompleta; follow-ups spec 0001.
- Spec 0002 follow-ups: `.claude/skills`, `AGENTS.md` filhas, medir bloco no tablet, segundo
  argumento na tool `skill`.
- `LoadedContext::total_chars/truncated`/`ContextSource.bytes/scope` ainda com
  `#[allow(dead_code)]` até 6.7 ler contagens/bytes/scope (`SkillMeta.dir` já liberado em 6.5).
- `serve.rs` usa `self.config.context` (snapshot do init), não recarrega por request; em 6.6
  precisa checar `context_load` nesse snapshot.
- `Config::init` chama `reload_context(&[])` para todas as execuções (inclusive list/info);
  com 6.6, pular leitura quando `context_load=false`.
