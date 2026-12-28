# Memory — M6 contexto de sessão (spec 0002), 6.8 (tablet) pendente

Last updated: 2026-12-27 (S20 fechada 6.5–6.7 ✅; S21: 6.9 ✅, 6.8 ⬜ bloqueada sem tablet)

## What was built

- **S20 fechada** (6.5–6.7) e **S21 aberta** (6.8 + 6.9). Tracker: 6.1–6.7 ✅, 6.9 ✅, 6.8 ⬜.
- **6.5 ✅** (`888e032`): tool `skill` (`ReadOnly`) — schema `{name}`, busca só em
  `config.context.find_skill`, `SkillMeta::load()` lê `SKILL.md` via `load_source` (sanitiza,
  cap 8192 B, `[truncated]`) e lista recursivamente `references/`+`scripts/` relativo;
  erros JSON `unknown skill '<n>' (available: ...)`, `skill: expected a string 'name'`;
  `dispatch(name, args, config)` ganhou `&GlobalConfig`.
- **6.6 ✅** (`ab3c7f6`): `context_load` bool (default true, campo serde) + env
  `AICHAT_CONTEXT_LOAD` (read_env_bool) + flag `--no-context` aplicada no topo de
  `main::run` antes do `reload_context` (reload inicial saiu de `Config::init`).
  Off: sem leitura, `input.rs::prepare_completion_data` não aplica bloco,
  `select_functions` esconde `skill`, tool responde `{"error":"context load is disabled"}`.
- **6.7 ✅** (`52e54c4`): `LoadedContext::summary_line()` (`context: N AGENTS.md, M
  instructions, K skills`, só >0) no cabeçalho (`welcome_header(tty, state, Some/None)`,
  TTY só, suprimido em agent/RAG); `.context` (REPL_COMMANDS 37) → `render_overview()`
  linhas `KIND [scope]: path (N B[, truncated])`, `skill: nome [scope] desc (corta 100 com
  …)`, rodapé `total: N chars[ (truncated)]`, vazio `context: none loaded`, off →
  `context load is disabled`. Removidos todos `#[allow(dead_code)]` do contexto.
- **6.9 ✅** (`ab10f36`): docs AC-14 — `config.example.yaml` (seção session context,
  `context_load: true`), `AGENTS.md` (bullet `src/context/`, chaves novas/env/flag e 3
  formas de desligar), `context/architecture.md` (árvore `src/context/`, fronteira, fluxo
  "Contexto de sessão", `skill` na tabela ReadOnly, linha `context_load`/`--no-context`,
  arquivos upstream), `context/ui-registry.md` (linha no cabeçalho + seção `.context`).
- Gates: fmt, clippy `-D warnings`, `cargo test --all` (325 unit + 1 integração) para o
  código; `cargo check` + `fmt --check` para 6.9.

## Decisions made

- `dispatch` recebe `&GlobalConfig`; `skill` sempre no registro, `select_functions` decide expor
  (`context_load && !skills.is_empty()`).
- `--no-context` aplicado antes de qualquer leitura: reload inicial em `main::run`.
- `.context` mostra escopo dos sources também e rodapé com total/truncated; descrição curta =
  `truncate_chars(desc, 100)`.
- `run_repl_command` fecha com `outln!()` → capturas de teste terminam com `\n\n`.

## Problems solved

- `PointBuf`/path misto no Windows: usar `root.join("AGENTS.md")` (não `join("proj/AGENTS.md")`).
- `TempTree::dir` cria diretório (não usar para arquivo existente).

## Current state

- M6: 6.1–6.7 ✅, 6.8 ⬜ (classe E, bloqueada por dispositivo), 6.9 ✅.
- Feature completa em código + docs; falta só a verificação no tablet.
- **6.8 bloqueada neste ambiente**: sem `adb` e sem tablet conectado (comandos disponíveis:
  git, curl, gh). Não marcar ✅ sem rodar no S12Plus.
- Commit desta memória é o último (após `ab10f36`).

## Next session starts with

1. `/remember restore`. Fazer **6.8** no S12Plus (classe E, `termux-environment` antes):
   - Build `cargo build --release` no Termux (nativo, ~27 min) e
     `install -Dm755 target/release/aichat "$PREFIX/bin/aichat"` (ver
     `context/termux-build.md`; `su -c` + `$HOME` do Termux).
   - Em tmux 100×30: abrir `aichat`; conferir cabeçalho with `context: ...`; rodar `.context`
     (arquivos com path/bytes + skills); pedir turno real que use uma skill pela tool
     `skill` (AC-1/4/5/11); testar `aichat --no-context` (sem linha de contexto, `.context`
     → `context load is disabled`).
   - Registrar resultado no tracker (6.8 ✅), commit `M6: verify session context on tablet`,
     `/remember save` + commit; depois Fluxo C do M6 (`review`, `security-review quick`,
     commit `M6: close milestone`).
2. Se o tablet não estiver disponível: não inventar resultado; perguntar ao humano.

## Open questions

- Pendências antigas: rebuild no tablet dos fixes pós-`cb77bda`; teste AC-12 com
  `tokio::time::pause`; push/PR; sync upstream; `rust-review` incompleta; follow-ups spec 0001.
- Spec 0002 follow-ups: `.claude/skills`, `AGENTS.md` filhas, medir bloco no tablet, segundo
  argumento na tool `skill`.
- `serve.rs` usa `self.config.context` (snapshot montado no `run`), não recarrega por request.
- `context_load` não está no `.set` do REPL nem em `Config::update`/completions.
- `--dry-run` usa `echo_messages` e não mostra o bloco de contexto (intencional, 6.4).
