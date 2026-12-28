# Memory — M6 contexto de sessão (spec 0002), sessão S19 em andamento

Last updated: 2026-12-27 (sessão S19; 6.1–6.2 ✅; 6.3–6.4 na fila)

## What was built

- **Sessão S19 aberta** (fila aprovada pelo humano): tarefas **6.1–6.4** da spec 0002.
  Tracker ganhou seção M6 (9 tarefas), linha de gate M6 e linha S19 na fila de sessões.
- **6.1 ✅** (`80b342b`): `src/context/mod.rs` novo, registrado em `src/main.rs` com
  `#[cfg_attr(not(test), expect(dead_code))]` (remover quando o módulo for ligado em 6.4/6.5).
  - `project_root(cwd)` — sobe até achar `.git` (dir ou arquivo); sem `.git`, cwd.
  - `load_agents_md(cwd, home, global_path) -> LoadedContext` — global + `AGENTS.md` de cwd e
    ancestrais até `home` inclusive, do mais geral ao cwd; dedup do global; avisos via
    `tui::sink::errln!` (`warning:`).
  - `load_source` — `take(MAX_FILE_BYTES + 1)`, `from_utf8_lossy`, sanitiza via
    `tui::sanitize::sanitize`, corta em 8192 bytes em limite de char; `bytes` = metadata len;
    `truncated` por arquivo. `cap_total` corta conteúdo total em 24000 chars.
- **6.2 ✅** (commit da tarefa logo após `80b342b`): `src/context/frontmatter.rs` e
  `src/context/glob.rs` novos; `mod.rs` ganhou `ContextKind::Instructions`,
  `ContextScope::Project`, `load_instructions(cwd, project_root, global_path, files: &[PathBuf])`.
  - Ordem: global `instructions.md` → `<root>/.github/copilot-instructions.md` →
    `<root>/.github/instructions/*.instructions.md` ordenados por caminho (alfabético).
    Files lidos por `fs::read_dir`; `.md` fora do sufixo ignorado.
  - `applyTo` respeitado só para `.github/instructions/*`; sem `applyTo` entra sempre;
    aceita lista separada por vírgula. Alvos: cwd relativo à raiz como diretório com `/`
    final (`.` na raiz) + cada `--file` dentro da raiz (relativo resolvido contra cwd;
    fora da raiz ignorado). `*`, `**`, `**/` (zero dirs), `?`.
  - `load_instruction_file` usa `load_source`, faz `parse_frontmatter` (corpo sem
    frontmatter); frontmatter inválido → aviso e pula. Parser suporta aspas simples/duplas,
    `>`/`|` (folded/literal), YAML aninhado ignorado (metadata), `#` comentário, CRLF/BOM.
  - 25 testes no módulo `context::` (11 de 6.1 + 4 frontmatter + 4 glob + 6 instructions).
- Gates verdes em 6.1 e 6.2: `cargo fmt --check`, `clippy --all-targets -D warnings`,
  `cargo test --all` (302 unit + 1 integração no fim de 6.2).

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
- Tipos de 6.1/6.2: `ContextKind` = `AgentsMd | Instructions`; `ContextScope` =
  `Global | Ancestor | Project`; skills adicionam variantes/`SkillMeta` em 6.3.
- `instruction_targets`: representação de diretório com `/` final e `.` para a raiz;
  cwd sempre dentro da raiz (raiz é ancestral do cwd ou o próprio cwd).
- Parser de frontmatter é case-sensitive no nome das chaves (`applyTo`, `name`, `description`).
- `discover` usa `path.exists()` (não `is_file()`): diretório com nome de arquivo de contexto
  vira erro de leitura → aviso e pula (AC-9), testável em Windows e Unix.

## Problems solved

- Teste de arquivo ilegível: diretório em `AGENTS.md`/`.instructions.md` gera aviso via
  `File::open`/read error em vez de sumir silenciosamente.
- Ordem alfabética em `.github/instructions/` significa `always.instructions.md` antes de
  `src.instructions.md` (teste ajustado a isso).
- Antes do restore o HEAD já tinha um `70f6346 M6: save memory`; `25b06d8` era a spec.

## Current state

- M6 em andamento: **6.1 ✅, 6.2 ✅**, 6.3–6.9 ⬜. Árvore limpa após commit desta memória.
- Fila S19 aprovada: **6.3, 6.4 restantes**. Regra: uma tarefa por vez, fechar verde
  (commit + tracker + `/remember save` commitado) antes da próxima.
- Módulo `context` segue sob `expect(dead_code)` em `main.rs` (sem caller real até 6.4).
- Relatório arquitetural é temporário (fora do repo).

## Next session starts with

1. `/remember restore`.
2. Se 6.3 estiver ⬜: B1 — aceite de **6.3**: descoberta de skills em
   `~/.agents/skills`, `~/.copilot/skills` (globais) e `<root>/.agents/skills`,
   `<root>/.github/skills` (projeto), como `<dir>/<nome>/SKILL.md`; frontmatter com `name` e
   `description` (reusar `frontmatter::parse_frontmatter`; descrição truncada em 500 chars);
   skill de projeto vence global com mesmo nome; só `name` + `description` no prompt
   (`SkillMeta { name, description, scope, dir }`); `SKILL.md` inválido é ignorado com aviso
   em stderr; avisos via `errln!`. Testes com `TempTree`. Satisfaz AC-4, AC-8, AC-9.
   (Se o restore mostrar 6.3 já ✅, seguir para 6.4.)
3. Classe B: `cargo test --all` + `fmt` + `clippy -D warnings` antes do commit; depois
   `/remember save` e commit só de `memory.md`.

## Open questions

- Pendências antigas: rebuild no tablet dos fixes pós-`cb77bda` (`8f6c1ba`, `ab96c3c`,
  `5ad47bd`); teste de AC-12 (idle sem timers) com `tokio::time::pause`; push/PR; sync com
  upstream; `rust-review` incompleta; follow-ups da spec 0001.
- Spec 0002 follow-ups: `.claude/skills`, `AGENTS.md` de subpastas filhas, medir tamanho do
  bloco no tablet, segundo argumento na tool `skill` para ler `references/`.
- Cap total em 6.1/6.2 é por categoria (AGENTS e instructions separados); o bloco final de
  6.4 deve juntar sources das três categorias e aplicar 24000 chars incluindo cabeçalhos —
  re-verificar AC-8 lá.
- Parser de frontmatter: verificar contra todas as skills reais de `~/.agents/skills` em 6.3
  (4 têm `metadata:` aninhado, `caveman` usa `description: >`).
