# Memory — M6 contexto de sessão (spec 0002), sessão S19 fechada

Last updated: 2026-12-27 (sessão S19 fechada: 6.1–6.4 ✅; próxima sessão 6.5)

## What was built

- **Sessão S19 fechada** (fila 6.1–6.4 aprovada e concluída). Tracker tem seção M6 (9
  tarefas), gate M6 e S19. M1–M5 ✅.
- **6.1 ✅** (`80b342b`): `src/context/mod.rs` registro em `src/main.rs` (expect dead_code
  removido em 6.4). `project_root(cwd)` (.git dir/arquivo), `load_agents_md(cwd, home,
  global_path)` (global + ancestrais até `home` inclusive, geral→cwd), `load_source` (leitura
  limitada a 8193 B, lossy UTF-8, `tui::sanitize::sanitize`, corte 8192 B em limite de char,
  `bytes` = metadata len), `cap_total` (24000 chars no conteúdo).
- **6.2 ✅** (`19155fd`): `src/context/frontmatter.rs` (parser stdlib: aspas, `>`/`|`,
  metadata aninhado ignorado, `#`, CRLF/BOM), `src/context/glob.rs` (`*`, `**`, `**/`, `?`,
  lista vírgula), `load_instructions(cwd, root, global_path, files)` (global → copilot →
  `.github/instructions/*.instructions.md` alfabético; `applyTo` só nesses últimos; alvos
  cwd relativo à raiz com `/` final (`.` na raiz) + `--file` dentro da raiz, URL ignorada).
- **6.3 ✅** (`92b9819`): `SkillMeta { name, description, scope, dir }`; `LoadedContext.skills`;
  `load_skills(home, root)` nos 4 dirs; frontmatter `name`/`description` obrigatórios;
  descrição 500 chars (499+`…`); projeto vence global; mesmo escopo primeiro dir vence;
  ordenação projeto→global por nome; inválido avisa e pula.
- **6.4 ✅** (`307f3c8`): `load_context(cwd, home, root, global_agents, global_instructions,
  files)` junta AGENTS + instructions e reaplica cap 24000; `load_current(files)` usa
  `current_dir`, `dirs::home_dir`, `Config::local_path("AGENTS.md"/"instructions.md")`.
  - `LoadedContext::render_block()`: preface `# Session context`, seções `## AGENTS.md: path`,
    `## Instructions: path`, `## Skills available` (`- name [project|global]: desc` + linha
    da tool `skill`), `[truncated]` por source, corte final em 24000 chars com
    `[... context truncated at 24000 chars]`.
  - `LoadedContext::apply(&mut messages)`: anexa bloco ao system message existente (depois
    do prompt de role) ou insere system; nunca grava em sessão.
  - `Config` ganhou `#[serde(skip)] context: LoadedContext` e `context_files: Vec<PathBuf>`;
    `reload_context(files)`; chamado em `Config::init` (`[]`), no `main::run` com
    `cli.file`, e em `use_session` (reabrir sessão recarrega do disco; mantém context_files).
  - `Input::prepare_completion_data`: se `raw.1` (files) vazio usa `config.context` cacheado;
    senão `load_current(files)` (applyTo para `--file`/`.file` do REPL); antes de
    `patch_messages`.
  - `serve.rs`: `self.config.context.apply(&mut messages)` depois de `parse_messages`, antes
    de `patch_messages` (snapshot do Config carregado no init).
  - Testes novos: bloco com sources/skills, apply após prompt de role/cria system, cap 24000
    com aviso, aviso de truncamento, `prepare_completion_data` contém contexto e
    `build_messages` não contém.
- Gate final verde: `cargo fmt --check`, `clippy --all-targets -- -D warnings`,
  `cargo test --all` (311 unit + 1 integração). Smoke `aichat --info` com skills reais do
  usuário: 0 warnings (parser aceita todas).

## Decisions made

- **Checagem arquitetural do M6** (relatório temporário em
  `C:\Users\iuri_\AppData\Local\Temp\architecture-review-20261227-2108.html`):
  injeção via `LoadedContext::apply` ao lado de `patch_messages` em `Input` e `serve`;
  `skill` (6.5) recebe config/`LoadedContext` via `dispatch` (sem `OnceLock`);
  `LoadedContext` cacheado em `Config`, recarregado na troca de sessão/role.
- Bloco de contexto: formato escolhido em 6.4 (ver render_block acima); problema de
  truncamento genérico `[truncated]` (não afirma 8192 pois corte total também marca
  `source.truncated`).
- `--dry-run` usa `echo_messages` (não passa por `prepare_completion_data`), então não mostra
  o bloco; não é chamada de modelo (AC-7 não exige). Pipe test segue passando.
- Campos ainda sem leitor em produção (`LoadedContext.total_chars/truncated`,
  `ContextSource.scope/bytes`, `SkillMeta.dir`) marcados `#[allow(dead_code)]` até 6.5/6.7.
- `use_session` recarrega com `context_files` guardados; `Input` com files próprios
  (`--file`/REPL `.file`) recarrega por requisição com esses paths.

## Current state

- M6: 6.1–6.4 ✅, 6.5–6.9 ⬜. S19 fechada e commitada (memória logo após `307f3c8`).
- `context` ligado em `main.rs` (sem expect); cfg/flag de desligar só existem em 6.6.
- Feature ainda NÃO tem `context_load` (sempre ligada); sem tool `skill` (6.5); sem boas
  vindas/`.context` (6.7).
- Commit desta memória é o último da sessão.

## Next session starts with

1. `/remember restore`. Abrir sessão S20 (Fluxo A): declarar fila sugerida **6.5 + 6.6 + 6.7**
   (3 tarefas: tool `skill` classe C, config/env/flag classe A, visibilidade classe B) e
   aguardar aprovação antes de codar.
2. B1 — aceite de **6.5** (classe C, `security-review quick` no diff):
   - `BUILTIN_TOOLS` + `classify`: `skill` = `ReadOnly`; declarar por
     `crate::tool::declarations()` em `tool/builtin.rs` (schema `{name: string}` req).
   - `dispatch` passa a receber o `LoadedContext`/`&GlobalConfig` (ver decisão 6.4): `skill`
     busca só no mapa `skills` do contexto; nunca monta path com argumento do modelo; devolve
     `{"name","content","files"}` (corpo do `SKILL.md` + listagem relativa de `references/` e
     `scripts/`); nome inexistente → `{"error": "unknown skill '<name>' (available: a, b, ...)"}`;
     carga desligada (6.6) → `{"error": "context load is disabled"}`.
   - `select_functions`: `skill` só quando contexto carregado tem skills.
   - Testes: matriz de permissão (`ask`/`auto`, ReadOnly), unknown name, listagem de
     references/scripts, nome com `..`/`/` não vira path.
3. Depois 6.6: config `context_load` bool default true, env `AICHAT_CONTEXT_LOAD`, flag
   `--no-context`; desligado = não lê arquivos, prompt byte-idêntico ao de hoje, `skill` fora
   das funções. Depois 6.7 (boas vindas + `.context`).

## Open questions

- Pendências antigas: rebuild no tablet dos fixes pós-`cb77bda`; teste AC-12 com
  `tokio::time::pause`; push/PR; sync upstream; `rust-review` incompleta; follow-ups spec 0001.
- Spec 0002 follow-ups: `.claude/skills`, `AGENTS.md` filhas, medir bloco no tablet, segundo
  argumento na tool `skill`.
- `LoadedContext::total_chars/truncated`/`ContextSource.bytes/scope`/`SkillMeta.dir` estão
  `#[allow(dead_code)]`; remover quando 6.5 (`dir`) e 6.7 (contagens/bytes/scope) lerem.
- `serve.rs` usa `self.config.context` (snapshot do init), não recarrega por request; avaliar
  se serve deve recarregar em 6.6+.
- `Config::init` chama `reload_context(&[])` para todas as execuções (inclusive list/info);
  custo pequeno; se incomodar no tablet, mover para depois dos retornos de list.
