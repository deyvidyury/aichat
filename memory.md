# Memory — M6 contexto de sessão (spec 0002), sessão S20 fechada

Last updated: 2026-12-27 (S20 fechada: 6.5, 6.6 e 6.7 ✅; próxima sessão 6.8/6.9)

## What was built

- **Sessão S20 fechada** (fila aprovada: 6.5 → 6.6 → 6.7). Tracker com linha S20 e 6.5–6.7 ✅.
- **6.5 ✅** (`888e032`): tool built-in `skill` (`ReadOnly`).
  - `BUILTIN_TOOLS` + `classify`: `skill` = `RiskClass::ReadOnly`; declaração `skill`
    `{name: string}` req; `dispatch(name, args, config)` (3º arg `&GlobalConfig`;
    `function.rs::ToolCall::eval` passa o config).
  - `skill(args, config)`: busca só em `config.context.find_skill(name)` (nunca monta path
    com o argumento); `SkillMeta::load()` lê `SKILL.md` via `load_source` (sanitiza, cap
    8192 B, `[truncated]` no corpo cortado), repara frontmatter, devolve
    `(content, files)`; `files` = listagem recursiva ordenada de `references/` e `scripts/`
    relativa à pasta da skill. Resposta `{"name","content","files"}`; nome desconhecido →
    `{"error": "unknown skill '<name>' (available: a, b, ...)"}` (`none` sem skills);
    nome inválido → `{"error": "skill: expected a string 'name'"}`; erro de leitura →
    `{"error": ...}`; nome no erro passa por `sanitize`.
  - `Config::select_functions` filtra `skill` quando `context.skills` vazio.
- **6.6 ✅** (`ab3c7f6`): `context_load` (bool, default true) no `Config` (campo serde),
  env `AICHAT_CONTEXT_LOAD` via `read_env_bool` (inválido ignora), flag `--no-context`
  (`cli.rs`). Flag aplicada no topo de `main::run` ANTES de `reload_context`;
  `reload_context(&context_files)` do topo de `run` é agora a única chamada inicial (o
  `reload_context(&[])` saiu de `Config::init`); `reload_context` não lê nada com
  `context_load=false`; `input.rs::prepare_completion_data` só aplica o bloco (e só re-lê
  por `files` do REPL) quando `context_load`; `select_functions` esconde `skill` quando
  desligado; tool `skill` devolve `{"error": "context load is disabled"}`.
- **6.7 ✅** (`52e54c4`): visibilidade (AC-11/12).
  - `LoadedContext::summary_line()`: `context: N AGENTS.md, M instructions, K skills`
    (só categorias > 0; `None` quando vazio). `LoadedContext::render_overview()`: linhas
    `AGENTS.md [ancestor|global|project]: path (N B[, truncated])`, `Instructions [...]...`,
    `skill: nome [escopo] descrição` (descrição cortada em 100 chars com `…`, `sanitize` em
    nome/path), rodapé `total: N chars[ (truncated)]`; vazio → `context: none loaded`.
  - `tui/welcome.rs::welcome_header(tty, state, context_summary: Option<&str>)` põe a linha
    depois de `Welcome to ...` (TTY só, agent/RAG suprimem como antes); `repl::run` passa
    `summary_line()` quando `context_load`.
  - Comando `.context` ola REPL_COMMANDS (agora 37) e handler em `run_repl_command`:
    imprime `render_overview()` ou `context load is disabled`.
  - Removidos todos `#[allow(dead_code)]` de `LoadedContext.total_chars/truncated` e
    `ContextSource.bytes/scope` (agora lidos pelo overview).
  - Testes: summary_line, overview (path/bytes/skill curta/…), `.context` no REPL via
    sink capture (`context: none loaded\n\n` / `context load is disabled\n\n`),
    welcome com e sem linha de contexto.
- Gates: fmt, clippy `-D warnings`, `cargo test --all` (325 unit + 1 integração).

## Decisions made

- `dispatch` recebe `&GlobalConfig` (tool `skill` lê `config.context` e `context_load`).
- `--no-context` precisa ser aplicado antes de qualquer leitura: reload inicial mora em
  `main::run`, não em `Config::init`.
- `skill` está sempre em `BUILTIN_TOOLS`/declarations; `select_functions` decide expor
  (sem skills ou `context_load=false` → fora).
- `.context` mostra escopo também dos sources (`[ancestor|global|project]`) e rodapé com
  total chars/truncated; descrição curta de skill = `truncate_chars(desc, 100)`.
- `run_repl_command` sempre imprime linha em branco no fim (`outln!()`), então capturas
  de teste terminam com `\n\n`.

## Problems solved

- Testes de `dispatch` precisavam de config: helper `test_config()` em `tool/builtin.rs`.
- Windows: `PathBuf::join("proj/AGENTS.md")` mantém `/` misturado, diferente de
  `join("proj").join("AGENTS.md")` — teste do overview usa `root.join("AGENTS.md")`.
- `TempTree::dir` cria diretório: não usar para caminho de arquivo existente.

## Current state

- M6: 6.1–6.7 ✅, 6.8 (tablet) e 6.9 (docs) ⬜. S20 fechada.
- Feature completa em comportamento local: descoberta, bloco, tool `skill`, liga/desliga,
  boas-vindas e `.context`.
- Commit desta memória é o último da sessão S20.

## Next session starts with

1. `/remember restore`. Abrir sessão S21: declarar fila **6.8 + 6.9** (verificação no
   tablet clique E + docs clique A) e aguardar aprovação antes de codar.
   - **6.9 (docs, pode vir antes se o tablet não estiver à mão)**: `config.example.yaml`
     (chave `context_load` comentada + `--no-context`), `AGENTS.md` (bloco de contexto,
     caminhos, 3 formas de desligar, tool `skill`), `context/architecture.md`
     (seção do `src/context/`), `context/ui-registry.md` (linha do cabeçalho e `.context`).
     AC-14.
   - **6.8**: build release no Termux, tmux, conferir cabeçalho com `context: ...`,
     `.context` listando itens, turno real usando skill via tool `skill` (AC-1/4/5/11).
     Antes: rodar `termux-environment` para checar paths/arch.

## Open questions

- Pendências antigas: rebuild no tablet dos fixes pós-`cb77bda`; teste AC-12 com
  `tokio::time::pause`; push/PR; sync upstream; `rust-review` incompleta; follow-ups spec 0001.
- Spec 0002 follow-ups: `.claude/skills`, `AGENTS.md` filhas, medir bloco no tablet, segundo
  argumento na tool `skill`.
- `serve.rs` usa `self.config.context` (snapshot montado no `run`), não recarrega por request.
- `context_load` não está no `.set` do REPL nem em `Config::update`/completions (spec pede
  config/env/flag apenas).
- `--dry-run` usa `echo_messages` e não mostra o bloco de contexto (intencional, 6.4).
