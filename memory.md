# Memory — M6 contexto de sessão (spec 0002), sessão S19

Last updated: 2026-12-27 (sessão S19; 6.1–6.3 ✅; 6.4 pendente)

## What was built

- **Sessão S19 aberta**: fila aprovada 6.1–6.4. Tracker tem seção M6 (9 tarefas), gate M6 e S19.
- **6.1 ✅** (`80b342b`): `src/context/mod.rs` registrado em `src/main.rs` com
  `#[cfg_attr(not(test), expect(dead_code))]` (remover quando ligado em 6.4/6.5).
  - `project_root(cwd)` — sobe até `.git` (dir ou arquivo); sem `.git`, cwd.
  - `load_agents_md(cwd, home, global_path)` — global + ancestrais até `home` inclusive,
    geral → cwd; avisos via `tui::sink::errln!` (`warning:`).
  - `load_source` — `take(MAX_FILE_BYTES + 1)`, `from_utf8_lossy`, sanitiza via
    `tui::sanitize::sanitize`, corta em 8192 bytes em limite de char; `bytes` = metadata len.
  - `cap_total` — 24000 chars no conteúdo dos sources (corta cauda).
- **6.2 ✅** (`19155fd`): `frontmatter.rs`, `glob.rs`; `load_instructions(cwd, project_root,
  global_path, files: &[PathBuf])`. Ordem: global → `.github/copilot-instructions.md` →
  `.github/instructions/*.instructions.md` alfabético. `applyTo` só para `.github/instructions/`,
  lista vírgula, `*`/`**`/`**/`/`?`; alvos = cwd relativo à raiz (dir com `/`; `.` na raiz) +
  `--file` dentro da raiz. Frontmatter removido do corpo; inválido → aviso e pula.
  Parser: aspas simples/duplas, `>`/`|`, metadata aninhado ignorado, `#`, CRLF/BOM.
- **6.3 ✅** (`92b9819`): `SkillMeta { name, description, scope, dir }`; `LoadedContext`
  ganhou `skills: Vec<SkillMeta>`; `load_skills(home, project_root)` descobre
  `<base>/<dir>/SKILL.md` em `~/.agents/skills`, `~/.copilot/skills`, `<root>/.agents/skills`,
  `<root>/.github/skills`. Frontmatter `name`/`description` (ambos obrigatórios, não vazios);
  descrição truncada em 500 chars (499 + `…`); `SKILL.md` inválido/ilegível → aviso e pula;
  dir sem `SKILL.md` silencioso; projeto vence global; dentro do escopo, primeiro dir vence.
  Saída ordenada: projeto primeiro, depois global, por nome. `ContextKind::SkillMd`.
- 30 testes no módulo `context::` (11 agents + 8 instructions/frontmatter/glob + 5 skills + 4 fm/glob
  unit). Gate verde em 6.1–6.3: `fmt --check`, `clippy --all-targets -D warnings`,
  `cargo test --all` (307 unit + 1 integração).

## Decisions made

- **Checagem arquitetural do M6** (relatório temporário em
  `C:\Users\iuri_\AppData\Local\Temp\architecture-review-20261227-2108.html`):
  - Injeção: `context.apply(&mut messages)` ao lado de `patch_messages` em
    `Input::prepare_completion_data` **e** `serve.rs`.
  - `skill` (6.5): passar config/LoadedContext para `dispatch` (nada de `OnceLock`).
  - `LoadedContext` em `Config` (`Option<Arc<LoadedContext>>`), recarregado na troca de
    sessão/role; accessor único para injeção, `select_functions`, `.context`, boas vindas.
- Skills: nome vem do frontmatter (não do diretório); dentro do mesmo escopo primeiro
  diretório da lista vence (`~/.agents/skills` antes de `~/.copilot/skills`; `.agents/skills`
  antes de `.github/skills`); projeto sempre sobrescreve global.
- `discover` usa `path.exists()`: diretório com nome de arquivo de contexto vira erro de
  leitura → aviso e pula (testável em Windows/Unix).

## Current state

- M6: 6.1 ✅, 6.2 ✅, 6.3 ✅, 6.4–6.9 ⬜. Árvore limpa após commit desta memória.
- `context` ainda sob `expect(dead_code)`; nenhum caller real até 6.4.
- Fila S19: só **6.4** restante.

## Next session starts with

1. `/remember restore`.
2. B1 — aceite de **6.4**: montar o bloco de contexto e aplicar ao system message na hora da
   requisição (AC-6, AC-7, AC-8):
   - combinador: carregar AGENTS.md + instructions + skills (paths reais: cwd
     `std::env::current_dir`, home `dirs::home_dir`, global `Config::local_path("AGENTS.md")` e
     `Config::local_path("instructions.md")`, `project_root(cwd)`, files do `Input.raw.1`);
     juntar `sources` das três categorias na ordem global AGENTS → ancestrais → global
     instructions → projeto instructions; skills em `LoadedContext.skills`.
   - bloco com cabeçalhos de origem (`kind` + path), aviso de corte quando cortar, cap de
     24000 chars contando cabeçalhos (re-verificar AC-8; `cap_total` atual é por categoria).
   - `LoadedContext::apply(&self, messages: &mut Vec<Message>)` cria/mergeia system message
     depois do prompt de role/agente/`--prompt`; nunca gravar em sessão; chamar em
     `Input::prepare_completion_data` e em `serve.rs` ao lado de `patch_messages`.
   - ligar módulo em `main.rs` e remover `expect(dead_code)`.
   - testes: request com AGENTS+instructions+skill contém bloco; sessão salva sem contexto
     (reabrir com AGENTS novo usa conteúdo novo); role com/sem prompt; caps 8192/24000 com
     aviso.
3. Depois do commit de 6.4: `/remember save` (commit `memory.md`) e encerrar a sessão S19
   (fila fechada). Próxima sessão: 6.5 (tool `skill`, classe C, security-review quick).

## Open questions

- Pendências antigas: rebuild no tablet dos fixes pós-`cb77bda`; teste AC-12 com
  `tokio::time::pause`; push/PR; sync upstream; `rust-review` incompleta; follow-ups spec 0001.
- Spec 0002 follow-ups: `.claude/skills`, `AGENTS.md` filhas, medir bloco no tablet, segundo
  argumento na tool `skill`.
- Formato do bloco de 6.4 ainda não decidido (nome dos cabeçalhos/aviso de corte); decidir
  antes de codar e registrar no commit.
- Verificar parser de frontmatter contra as skills reais de `~/.agents/skills` quando houver
  caller (status esperado: ok; `caveman` usa `description: >`, demais 4 usam `metadata:`).
