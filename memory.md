# Memory — M6 fechado (spec 0002, contexto de sessão)

Last updated: 2026-12-27 (M6 fechado: 6.1–6.9 ✅, Fluxo C rodado)

## What was built

- M6 completo: `src/context/` (AGENTS.md, instructions, skills), bloco aplicado ao system
  prompt por requisição, tool `skill` (`ReadOnly`), `context_load` (env/flag
  `--no-context`), linha no cabeçalho de boas vindas, comando `.context`, docs.
- Gates 6.5–6.9: fmt, clippy `-D warnings`, 325 unit + 1 integração; `security-review`
  quick em 6.5; verificação no S12Plus em 6.8.
- **Fluxo C do M6** (`8ba2bad`):
  - C1 gate completo: fmt OK, clippy `-D warnings` limpo, `cargo test --all` 325+1 verde.
  - C2 `review` contra spec 0002/arquitetura: sem achados (AC-1..14 cobertos; `--dry-run`
    sem bloco é intencional, não chama modelo).
  - C3 `security-review` (tradução de 5 categorias): sem achados — `skill` só lê nome no
    mapa descoberto (nunca path do modelo), `decide()` aplicado, erros sanitizados, sem
    segredo/RCE.
  - C5 heading M6 flipado para ✅ em `context/progress-tracker.md`, "Última atualização"
    atualizada, S21 adicionada na fila de sessões; `AGENTS.md` § Estado → M1–M6 fechados.
  - C6 sem divergência em `build-plan.md`.

## Decisions made (valem pós-M6)

- `dispatch(name, args, config)`; `skill` sempre no registro, exposto por `select_functions`
  só com `context_load && !skills.is_empty()`.
- `--no-context` aplicado no topo de `main::run` antes do reload inicial (reload saiu de
  `Config::init`).
- QA no tablet: fixtures temporárias em `~/m6-qa` + `~/.config/aichat/{AGENTS.md,
  instructions.md}` + `~/.agents/skills/...`, sempre removidas ao final. `adb` está em
  `C:\Users\iuri_\AppData\Local\Android\Sdk\platform-tools\adb.exe` (fora do PATH).
- Tablet sem `.git`: enviar fonte via `git archive --format=tar.gz HEAD` + `adb push` + `tar xzf`.

## Problems solved

- Build nativo no tablet: 18m18s; `Cargo.lock` normalizado CRLF→LF idêntico.
- Scripts adb: usar `/data/local/tmp/*.sh` com `PREFIX/HOME/PATH` exportados no topo
  (`su -c` não herda PATH do Termux).

## Current state

- M1–M6 fechados. Árvore limpa, último commit `8ba2bad M6: close milestone`.
- Binário M6 instalado no tablet (`$PREFIX/bin/aichat`), fixtures removidas.
- Sem marco aberto para M7; próximos passos são as pendências em Open questions.

## Next session starts with

1. `/remember restore`.
2. Escolher pendência: rebuild no tablet de fixes pós-`cb77bda` (feito no M6 build); push/PR;
   sync upstream (`git fetch upstream` + rebase); pendências da spec 0001/0002 (ver abaixo).
   Nenhum marco novo definido — propor fila ao humano antes de codar.

## Open questions

- Pendências: push/PR; sync upstream; `rust-review` incompleta (não usar); teste AC-12 com
  `tokio::time::pause` (opcional); follow-ups spec 0001.
- Spec 0002 follow-ups: `.claude/skills`, `AGENTS.md` filhas, medir bloco no tablet com
  `AGENTS.md` real do repo, segundo argumento na tool `skill`.
- `serve.rs` usa `self.config.context` (snapshot montado no `run`), não recarrega por request.
- `context_load` não está no `.set` do REPL nem em `Config::update`/completions.
- `--dry-run` usa `echo_messages` e não mostra o bloco de contexto (intencional, 6.4).
