# Memory — M6 contexto de sessão (spec 0002), todas as tarefas ✅, falta Fluxo C

Last updated: 2026-12-27 (6.8 ✅ no tablet; 6.1–6.9 todas ✅; próximo: Fluxo C do M6)

## What was built

- **6.5–6.7 ✅** (S20): tool `skill` (`888e032`), `context_load`/`AICHAT_CONTEXT_LOAD`/
  `--no-context` (`ab3c7f6`), linha no cabeçalho + `.context` (`52e54c4`).
- **6.9 ✅** (`ab10f36`): docs AC-14 em `config.example.yaml`, `AGENTS.md`,
  `context/architecture.md`, `context/ui-registry.md`.
- **6.8 ✅** (`e6e7e60`): verificação no S12Plus via `adb` (`C:\Users\iuri_\AppData\Local\Android\Sdk\platform-tools\adb.exe`)
  + `adb shell su -c` + tmux 3.8 (viewport 100×30).
  - `adb` não está no PATH; usar o caminho completo. `su -c` é root (`phhsu_daemon`), sem
    PATH do Termux: rodar scripts `.sh` com `export PREFIX=/data/data/com.termux/files/usr
    HOME=/data/data/com.termux/files/home PATH=$PREFIX/bin:/system/bin` no topo
    (`adb shell 'su -c "..."'` com aspas aninhadas quebra; usar script em `/data/local/tmp`).
  - Tablet não tem git: fonte enviada via `git archive --format=tar.gz HEAD`, push adb e
    `tar xzf` sobre `~/aichat` (Cargo.lock normalizado CRLF→LF era idêntico ao local).
  - Build nativo `cargo build --release` em 18m18s, exit 0, 11,118,072 B; `install -Dm755`
    em `$PREFIX/bin/aichat`.
  - Fixtures de QA (removidas ao final): `~/m6-qa/` (AGENTS.md + skill projeto
    `m6-project-demo` com `references/guide.md` e `scripts/check.sh`), `~/.config/aichat/
    {AGENTS.md,instructions.md}`, `~/.agents/skills/m6-global-demo`.
  - Resultados: cabeçalho `context: 2 AGENTS.md, 1 instructions, 2 skills`; `.context`
    com paths/bytes/escopos/skills/total `202 chars`; turno real DeepSeek com
    `→ skill "{"name":"m6-project-demo"}" [ReadOnly]` → `✓ skill (0.03s, 1 line)` →
    `M6-SKILL-OK-7319` + `references/guide.md` e `scripts/check.sh`; `--no-context` sem
    linha e `.context` → `context load is disabled`; pipe non-TTY com skill usada e stdout
    sem linha de contexto; `--dry-run` só texto do usuário.
  - Roteiro + resultados registrados em `context/termux-build.md` § "Roteiro de teste
    (gate E do M6) — 6.8".

## Decisions made

- `dispatch(name, args, config)`; `skill` sempre no registro, `select_functions` expõe só
  com `context_load && !skills.is_empty()`.
- `--no-context` aplicado no topo de `main::run` antes do reload (reload inicial saiu de
  `Config::init`).
- `.context` mostra escopo dos sources e rodapé total/truncated; descrição curta 100 chars.
- QA no tablet é sempre fixture temporária e é removida ao final (não deixar `AGENTS.md`
  global falso no dispositivo).

## Problems solved

- Adb root shell sem PATH do Termux: scripts em `/data/local/tmp` com exports no topo.
- CRLF do Windows fazia hash de `Cargo.lock` divergir; normalizar com `tr -d '\r'` antes de
  comparar.
- Build demorou ~18 min na primeira rodada (recompilou o crate aichat com `src/context/`);
  comandos adb de polling (`Start-Sleep` 300s) foram usados para esperar.

## Current state

- M6: **6.1–6.9 todas ✅**. Tracker em `context/progress-tracker.md` só falta flipar o
  título do marco para ✅ no fechamento.
- Binário M6 instalado no tablet em `$PREFIX/bin/aichat`; fixtures removidas.
- Último commit: `e6e7e60 M6: verify session context on tablet`.

## Next session starts with

1. `/remember restore`. Fazer o **Fluxo C do M6** (`context/workflow.md`):
   - C1 gate completo visível: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
     `cargo test --all`.
   - C2 skill `review` contra `context/build-plan.md`, `context/architecture.md` e
     `docs/specs/0002-project-context-instructions-skills.md`.
   - C3 `security-review` (M6 teve superfície: tool `skill` → `security-review quick` no
     diff já feito em 6.5; conferir se o gate do marco pede algo mais).
   - C4 achados → tarefas novas, cada uma um commit próprio.
   - C5 flipar M6 para ✅ no tracker (`## M6 — ... 🔄` → ✅) só com gate verde e árvore limpa.
   - C6 divergência de plano → uma linha em `build-plan.md`, se houver.
   - C7 `/remember save` → `memory.md`; C8 commit `M6: close milestone`.
2. Antes de fechar, conferir a lista de pendências antigas (ver Open questions).

## Open questions

- Pendências antigas: rebuild no tablet dos fixes pós-`cb77bda`; teste AC-12 com
  `tokio::time::pause`; push/PR; sync upstream; `rust-review` incompleta; follow-ups spec 0001.
- Spec 0002 follow-ups: `.claude/skills`, `AGENTS.md` filhas, medir bloco no tablet
  (no QA pequeno deu 202 chars; medir com `AGENTS.md` real do repo ainda não feito), segundo
  argumento na tool `skill`.
- `serve.rs` usa `self.config.context` (snapshot montado no `run`), não recarrega por request.
- `context_load` não está no `.set` do REPL nem em `Config::update`/completions.
- `--dry-run` usa `echo_messages` e não mostra o bloco de contexto (intencional, 6.4).
- Tablet sem git: futuras verificações repetem o fluxo `git archive` + `adb push` + `tar`.
