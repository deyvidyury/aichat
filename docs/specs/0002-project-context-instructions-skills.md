# 0002. Session context from AGENTS.md, instructions and skills

**Date**: 2026-12-27
**Status**: Proposed

## Summary

O aichat passa a ler no início de cada sessão as regras do projeto e do usuário, como o harness de
agentes faz: arquivos `AGENTS.md`, arquivos de instructions no padrão Copilot e skills (pacotes de
instrução com um arquivo `SKILL.md`). Esse conteúdo entra no system prompt (o texto de sistema que
o modelo recebe antes da conversa) antes do primeiro turno, e as skills ficam listadas por nome e
descrição, com o corpo carregado sob demanda por uma tool built-in. Com isso o aichat conhece o
repositório em que roda sem precisar de role customizada. A carga pode ser desligada por
configuração, variável de ambiente ou flag.

## Context

Hoje o aichat só recebe system prompt de role (`--role`, `.role`, `--prompt`) ou das instructions
do agente (`index.yaml`). Nada procura `AGENTS.md`, instructions ou skills. Este repositório tem um
`AGENTS.md` cheio de regras, e a máquina do usuário tem dezenas de skills em `~/.agents/skills`;
um aichat rodando aqui ignoraria tudo isso.

O harness de desenvolvimento lê no começo de cada sessão o `AGENTS.md` do workspace e dos
diretórios acima, as instruções globais, os arquivos de custom instructions do projeto e a lista de
skills com nome e descrição, carregando o `SKILL.md` inteiro só quando a skill é usada. Esses
arquivos são texto markdown lido do disco, não código executado.

O alvo é um tablet Android fraco via Termux: contexto grande custa tokens e o modelo tem janela
limitada (por exemplo 64000 tokens de entrada no `deepseek-chat`). O aichat também guarda o system
prompt na primeira mensagem de uma sessão salva, então reabrir uma sessão poderia manter contexto
velho se o bloco fosse persistido junto.

Sem essa decisão, o modelo só conhece regras que o usuário cola à mão em cada role, e as skills
instaladas na máquina ficam invisíveis. O aichat continua cego para o projeto em que roda.

## Requirements

**User stories**:
- Como usuário do aichat num repositório com `AGENTS.md`, quero que a sessão já comece com as
  regras do projeto e as globais no system prompt, para não precisar montar role customizada.
- Como usuário com skills instaladas, quero que o modelo saiba que cada skill existe e carregue o
  texto dela quando precisar.
- Como usuário, quero desligar a carga automática e quero ver o que foi carregado.

**Acceptance criteria** (the contract, each criterion is IDed and independently checkable):

- **AC-1**: No início de cada sessão, o aichat descobre e anexa ao system prompt o `AGENTS.md`
  global (`~/.config/aichat/AGENTS.md`) e o `AGENTS.md` do cwd e de cada ancestral até o home, em
  ordem do mais geral para o mais específico (cwd por último).
- **AC-2**: No início de cada sessão, o aichat lê instructions: `~/.config/aichat/instructions.md`
  global, `.github/copilot-instructions.md` do projeto e `.github/instructions/*.instructions.md`
  do projeto (ordem alfabética). Um arquivo de `.github/instructions/` com frontmatter `applyTo`
  (glob) entra só quando o glob casa com o cwd relativo à raiz do projeto ou com algum caminho
  passado em `--file`; sem `applyTo`, entra sempre.
- **AC-3**: O projeto tem a raiz do repositório, achada subindo do cwd até achar `.git`; sem
  `.git`, vale o cwd. `.github/...` e `.agents/skills` do projeto saem dessa raiz.
- **AC-4**: Skills são descobertas como `<dir>/<nome>/SKILL.md` com frontmatter YAML (`name` e
  `description`) nestes diretórios: `~/.agents/skills`, `~/.copilot/skills` (escopo global) e
  `.agents/skills`, `.github/skills` (escopo projeto). Skill do projeto vence a global com o mesmo
  nome. Só `name` e `description` vão no prompt; a descrição é truncada em 500 chars.
- **AC-5**: A tool built-in `skill` (classe `ReadOnly`, passa pelo gate normal) recebe
  `{"name": "..."}` e devolve o corpo do `SKILL.md` da skill, mais a lista de arquivos em
  `references/` e `scripts/` da pasta da skill. Nome inexistente devolve erro JSON com a lista de
  nomes disponíveis. O argumento nunca é tratado como caminho.
- **AC-6**: O bloco de contexto é aplicado ao system message na hora de montar a requisição, não
  no arquivo de sessão. Reabrir uma sessão salva recarrega o contexto atual do disco, e o arquivo
  de sessão não guarda caminhos nem conteúdo dos arquivos de contexto.
- **AC-7**: O bloco entra em todos os modos que chamam o modelo: REPL, diretiva CLI, `--execute`,
  macro, `--serve` e agent mode, anexado depois do prompt de role, agente ou `--prompt`. Role sem
  prompt recebe só o bloco.
- **AC-8**: Limites: cada arquivo de contexto é truncado em 8 KB (`8192` bytes) e o bloco inteiro
  em 24000 chars; quando cortar, o bloco avisa o modelo do corte; a descrição de skill fica em
  500 chars (AC-4).
- **AC-9**: Falha de leitura ou frontmatter inválido em um arquivo: avisa uma linha em stderr e
  segue sem o item; `SKILL.md` inválido é ignorado. Não aborta a sessão.
- **AC-10**: `context_load` no `config.yaml` (default `true`), env `AICHAT_CONTEXT_LOAD` e flag
  `--no-context` desligam a carga. Com a carga desligada, não há leitura de arquivos de contexto,
  o system prompt fica igual ao de hoje e a tool `skill` não é declarada para o modelo.
- **AC-11**: O cabeçalho de boas vindas do REPL mostra uma linha compacta com a contagem do que
  foi carregado (exemplo: `context: 2 AGENTS.md, 1 instructions, 45 skills`), e o comando
  `.context` lista os arquivos (caminho e tamanho) e as skills (nome, escopo e descrição curta).
- **AC-12**: Em pipe e non TTY o bloco de contexto continua entrando no modelo (não é saída de
  terminal); a linha do cabeçalho e o `.context` seguem as regras de TTY e não poluem pipe.
- **AC-13**: O conteúdo carregado é sanitizado (ANSI e caracteres de controle removidos, `\n` e
  `\t` mantidos) antes de ir para o prompt, e a carga é somente leitura: nada é executado e
  nenhum gate de permissão é pedido para ler os arquivos.
- **AC-14**: `config.example.yaml`, `AGENTS.md` e `context/architecture.md` documentam o bloco de
  contexto, os caminhos procurados e as três formas de desligar.

## Options considered

### Option 1: Carga automática no início da sessão com skills sob demanda (escolhida)

O aichat descobre `AGENTS.md`, instructions e skills no início da sessão, anexa um bloco de
contexto ao system prompt na hora de montar cada requisição e expõe o corpo de cada skill pela
tool built-in `skill`.

**Pros**:
- Igual ao comportamento do harness, sem passo manual por sessão.
- O contexto de skills fica pequeno: só nome e descrição no prompt.
- O bloco é recalculado na requisição, então sessão salva não congela contexto velho.

**Cons**:
- Prompt cresce com o `AGENTS.md` do usuário (limitado pelos caps).
- Mais uma tool built-in e um módulo novo para manter.

### Option 2: Injetar o corpo inteiro de toda skill no system prompt

O aichat junta `AGENTS.md`, instructions e o texto completo de todos os `SKILL.md` num bloco
único no system prompt, sem tool nova.

**Pros**:
- Nenhuma tool nova; o modelo sempre vê tudo.

**Cons**:
- Dezenas de skills (a máquina do usuário tem mais de 40) estouram a janela do tablet e gastam
  tokens em todo turno.
- Skill que o usuário nunca vai usar ocupa o contexto de todo mundo.

### Option 3: Role embutida opcional (`--role %agents%`)

A carga fica numa role embutida que o usuário ativa por sessão, sem mudança no caminho padrão.

**Pros**:
- Zero mudança de comportamento para quem não usa.
- Nenhuma lógica no caminho padrão do aichat.

**Cons**:
- Não é "início de cada sessão": exige lembrar de ativar em toda sessão.
- Diverge do harness que motivou o pedido; skills continuariam invisíveis por omissão.

## Decision

**Chosen option**: Option 1: Carga automática no início da sessão com skills sob demanda.

O aichat descobre `AGENTS.md`, instructions e skills no início da sessão, anexa o bloco de
contexto ao system prompt na hora de montar a requisição e expõe o corpo de cada skill pela tool
built-in `skill`.

## Rationale

O pedido é paridade com o harness, e o harness faz exatamente a Opção 1: regras do projeto e do
usuário sempre presentes, skills anunciadas por descrição e carregadas quando usadas. No tablet
fraco, a janela do modelo e o custo por turno mandam: a máquina do usuário tem dezenas de skills,
e a Opção 2 colocaria dezenas de kilobytes no prompt de todo turno.

A Opção 3 pareceria conservadora, mas falha no objetivo declarado ("no começo de cada sessão"):
exigiria um flag por sessão e deixaria o agente cego por padrão. Como o bloco é aplicado na
montagem da requisição e não gravado na sessão, reabrir uma sessão salva também fica correto.

## Feature design

**Data model sketch** (in memory only, no persistence):

| Entity | Fields | Rules |
|---|---|---|
| `ContextSource` | `path: PathBuf`, `kind: AgentsMd \| Instructions`, `scope: Global \| Project \| Ancestor`, `bytes: usize`, `content: String` | `content` sanitized and capped at 8192 bytes; `bytes` is the original file size read for display |
| `SkillMeta` | `name: String`, `description: String`, `scope: Global \| Project`, `dir: PathBuf` | `name` unique in the final map, project wins; `description` capped at 500 chars |
| `LoadedContext` | `sources: Vec<ContextSource>`, `skills: Vec<SkillMeta>`, `total_chars: usize`, `truncated: bool` | built once per session start; `skills` is the lookup map for the `skill` tool |

**State transitions**: not applicable (no state machine; loaded context is immutable after session
start).

**API surface**:

| Surface | Kind | Key inputs | Key outputs | Auth | Key errors |
|---|---|---|---|---|---|
| `skill` tool | builtin function call | `name: string (req)` | `{"name": "...", "content": "<SKILL.md body>", "files": ["references/x.md", ...]}` (paths relative to the skill dir) | normal gate via `decide()`, class `ReadOnly` | unknown name: `{"error": "unknown skill '<name>' (available: a, b, ...)"}`; load disabled: `{"error": "context load is disabled"}` |
| `.context` | REPL command | none | list of loaded sources (kind, path, size) and skills (name, scope, short description) | REPL user | prints `context load is disabled` when off |
| `context_load` | config key (bool) | default `true` | n/a | n/a | invalid type follows existing config parsing errors |
| `AICHAT_CONTEXT_LOAD` | env override | `1/true/0/false` | n/a | n/a | invalid values ignored, like other bool env overrides |
| `--no-context` | CLI flag | n/a | forces `context_load` false for that run | n/a | n/a |
| welcome line | REPL header text | `LoadedContext` counts | `context: N AGENTS.md, N instructions, N skills` | TTY only, follows welcome suppression (agent, RAG, non TTY) | omitted when disabled or zero items |

**Value sourcing**:

| Action | Value produced / displayed | Source |
|---|---|---|
| AGENTS.md list | paths and order (global, then ancestors from rootmost to cwd) | `Config::local_path("AGENTS.md")` plus walk from cwd up to home, including home |
| Project root | directory for `.github` and `.agents/skills` | walk from cwd up until a `.git` entry exists; cwd when none |
| instructions list | paths in deterministic order + `applyTo` decision | global `Config::local_path("instructions.md")`, project `.github/copilot-instructions.md`, `.github/instructions/*.instructions.md` sorted; glob matched against cwd relative to project root and against `--file` paths that fall inside the project root (URLs ignored) |
| skills list | name, description, scope, dir | frontmatter of `<dir>/<name>/SKILL.md` in the four skill dirs |
| `.context` skill line | short description | `SkillMeta.description` cut to 100 chars with `…` |
| file size shown in `.context` | original bytes read | filesystem metadata / bytes read before truncation |
| truncation | notice inside the block | computed from cap constants (8192 bytes and 24000 chars) |
| welcome counts | number of sources per kind and number of skills | `LoadedContext` |
| skill body | `content` and `files` of the `skill` tool | `SkillMeta.dir` from the discovered map (`SKILL.md` and the `references/` and `scripts/` listings) |

**Key invariants**:
- The context block is never written into session files, and never stored in `role_prompt`.
- The `skill` tool looks up `name` only in the discovered map; it never joins a user supplied
  string into a path.
- Order of the block is deterministic: global `AGENTS.md`, ancestor `AGENTS.md` from rootmost to
  cwd, global instructions, project instructions, then skills (project first, then global,
  sorted by name).
- Caps are enforced on sanitized content. Files are read with a hard read limit, so a huge file
  never loads whole into memory. Truncation always leaves the notice inside the block.
- With `context_load` off, no context file is opened, the system prompt is byte identical to
  today, and `skill` is not offered in the function list.
- No new crate: the `applyTo` glob matcher (`*`, `**`, `?` on `/` separated paths) and the
  frontmatter parser are written with the standard library.

**Security model**:
- Reads happen only from fixed roots: the aichat config dir, cwd ancestors up to home, the
  project root `.github` dir, project skill dirs, and the home skill dirs. No network, no command
  execution.
- Context files are untrusted text from the repository: control and ANSI sequences are stripped,
  caps bound size, and the block is labeled with the source path so the model can tell where each
  text came from. Prompt injection from repository files is inherent to AGENTS.md and skills, same
  as in the harness; the user controls which repository and skills exist locally.
- The `skill` tool is `ReadOnly` and passes `decide()` like every built-in; its result goes
  through the existing `max_tool_output` truncation.
- Session files never contain context paths or content, so sharing a session does not leak local
  paths.

**Configuration required**:
- `context_load`: config key (bool, default `true`), env `AICHAT_CONTEXT_LOAD`, flag
  `--no-context`
- Fixed paths: `~/.config/aichat/AGENTS.md`, `~/.config/aichat/instructions.md`,
  `~/.agents/skills`, `~/.copilot/skills`, project `.github/copilot-instructions.md`,
  `.github/instructions/*.instructions.md`, `.agents/skills`, `.github/skills`

**Critical test scenarios** (each maps to an acceptance criterion in ## Requirements):
- Happy path: temp repository with `AGENTS.md`, `.github/copilot-instructions.md` and a
  `.agents/skills/<name>/SKILL.md`; building the request includes the block with the three items,
  and the `skill` tool returns the body plus the `references/` listing, verifies **AC-1**, **AC-2**,
  **AC-4**, **AC-5**, **AC-7**.
- Failure case: a malformed or unreadable `SKILL.md` and an unreadable `AGENTS.md` produce one
  warning line on stderr and the session continues with the other items, verifies **AC-9**.
- Auth/permission: `skill` passes the `ReadOnly` gate in `ask` and `auto`; an unknown name returns
  the JSON error with the available names and touches no path, verifies **AC-5**, **AC-13**.
- Session reload: save a session, edit `AGENTS.md`, reopen it; the new content is in the request
  and the session file has no context path or content, verifies **AC-6**.
- Caps: a 20 KB `AGENTS.md` arrives truncated to 8192 bytes with the notice; a set of files that
  exceeds 24000 chars is cut at the block cap with the notice, verifies **AC-8**.
- `applyTo`: an instructions file with `applyTo: "src/**"` enters when cwd is `src/` or `--file`
  points inside `src/`, and stays out otherwise, verifies **AC-2**.
- Opt out: with `context_load: false`, `AICHAT_CONTEXT_LOAD=0` or `--no-context`, the prompt is
  byte identical to today and `skill` is absent from the functions sent, verifies **AC-10**.
- Pipe: a non TTY run sends the block to the model with no context lines on stdout,
  verifies **AC-12**.
- Tablet: on the S12Plus via tmux, the welcome line appears, `.context` lists the items, and a
  model turn uses a skill through the `skill` tool, verifies **AC-1**, **AC-4**, **AC-5**,
  **AC-11**.

## Build plan

Abordagem: o projeto não registra nome de abordagem em `AGENTS.md`. Assumo fatias ponta a ponta
(Tracer Bullet), uma tarefa igual a um commit verde com classe A a E, como em `context/workflow.md`.

1. (Classe B) `src/context/`: detecção da raiz do projeto (`.git`), descoberta do `AGENTS.md`
   global e dos ancestrais, sanitização e caps (8192 bytes por arquivo, 24000 chars no total);
   testes puros com diretórios temporários. Satisfaz **AC-1**, **AC-3**, **AC-8**, **AC-13**.
2. (Classe B) Descoberta de instructions (global, `copilot-instructions.md`,
   `.github/instructions/*.instructions.md`) com parser de frontmatter e matcher de `applyTo`
   (`*`, `**`, `?`) casando cwd relativo à raiz e caminhos de `--file`; sem crate nova. Satisfaz
   **AC-2**, **AC-13**.
3. (Classe B) Descoberta de skills nos quatro diretórios, frontmatter `name`/`description`,
   projeto vence global, descrição em 500 chars, aviso em stderr para item inválido. Satisfaz
   **AC-4**, **AC-8**, **AC-9**.
4. (Classe B) Montagem do bloco de contexto com cabeçalhos de origem e aviso de corte; aplicação
   ao system message na hora da requisição (anexado depois do prompt de role/agente/`--prompt`,
   em todos os modos, sem gravar na sessão). Satisfaz **AC-6**, **AC-7**, **AC-8**.
5. (Classe C) Tool built-in `skill` no registro (`ReadOnly`), schema e dispatch: busca só no mapa
   descoberto, corpo do `SKILL.md` mais lista de `references/` e `scripts/`, erro JSON com nomes
   disponíveis, e teste da matriz de permissão. Satisfaz **AC-5**, **AC-10**.
6. (Classe A) Config `context_load` (default `true`), env `AICHAT_CONTEXT_LOAD` e flag
   `--no-context`; com a carga desligada, nenhuma leitura de contexto e `skill` fora das funções
   enviadas. Satisfaz **AC-10**.
7. (Classe B) Visibilidade: linha de contagem no cabeçalho de boas vindas e comando `.context`
   listando arquivos e skills; regras de TTY preservadas. Satisfaz **AC-11**, **AC-12**.
8. (Classe E) Verificação no tablet via tmux: build release, cabeçalho com a contagem, `.context`,
   turno real usando uma skill pela tool `skill`. Satisfaz **AC-1**, **AC-4**, **AC-5**,
   **AC-11**.
9. (Classe A) Docs: `config.example.yaml`, `AGENTS.md`, `context/architecture.md` e seção nova em
   `context/ui-registry.md` para a linha do cabeçalho e o `.context`. Satisfaz **AC-14**.

## Consequences

**Positive**:
- O aichat passa a conhecer as regras do repositório e as skills instaladas em toda sessão, como
  o harness.
- O custo de contexto das skills fica limitado ao índice de nomes e descrições.
- Sessões salvas reabrem com contexto atual e sem caminhos locais no arquivo.

**Negative / tradeoffs**:
- O system prompt cresce até 24000 chars de contexto em todos os turnos; em repositórios com
  `AGENTS.md` grande isso pesa contra a janela do modelo no tablet.
- Arquivos de contexto são texto não confiável: um repositório clonado pode conter instruções para
  o modelo (mesmo risco do harness).
- Um módulo novo (`src/context/`) e um matcher de glob próprio para manter e testar.
- Leitura de disco no início de cada sessão e de cada execução CLI.

**Neutral**:
- Tool `skill` entra no registro de built-ins e some da lista de funções quando não há skills ou
  quando `context_load` está desligado.
- `AGENTS.md` de subpastas abaixo do cwd não é lido (só cwd e ancestrais até o home).
- Nenhuma mudança de dependência.

## Follow-up

- [ ] Avaliar `.claude/skills` e outros diretórios se o harness adicionar novos locais.
- [ ] Considerar `AGENTS.md` de subpastas filhas do cwd quando elas forem tocadas por tools.
- [ ] Medir o tamanho do bloco com o `AGENTS.md` real deste repositório no tablet e ajustar os
  caps se necessário.
- [ ] Avaliar se a tool `skill` deve ganhar a leitura direta de arquivos de `references/` por um
  segundo argumento (hoje o modelo usa `fs_read`).
