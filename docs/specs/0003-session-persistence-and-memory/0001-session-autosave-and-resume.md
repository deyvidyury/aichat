# Sessões salvas a cada turno, retomada e listagem

## Summary

O REPL abre uma sessão automática e grava o arquivo depois de cada turno completo, no mesmo arquivo
até o fim. `--continue` retoma a última sessão da pasta e `--resume` (ou `.resume` no REPL) deixa
escolher uma antiga. A sessão passa a guardar pasta, título, datas e branch para a lista ficar
legível.

## Feature design

**Data model sketch** (campos novos no YAML do `Session`, todos com `#[serde(default)]`; os atuais não mudam):

| Campo | Tipo | Obrigatório | Regra |
|---|---|---|---|
| `id` | string | não (derivado) | Stem do arquivo, `AAAAMMDDTHHMMSS`, com `-2`, `-3` se colidir (a primeira gravação usa `create_new`). Sessão nomeada usa o nome como id. Na tela aparece como `auto:ID` ou `nome`, para o namespace ficar inequívoco. |
| `cwd` | string | não | Caminho canônico do diretório de trabalho na criação. Se a canonicalização falhar, o caminho bruto. Ausente em sessões antigas. |
| `title` | string | não | Primeira linha não vazia de `input.raw()` do primeiro turno, sem quebra de linha, até 60 caracteres. Se a entrada for só arquivo ou imagem, `(sem texto)`. |
| `created_at` | string RFC 3339 | não | Momento da criação da sessão. |
| `updated_at` | string RFC 3339 | não | Momento da última gravação bem sucedida. |
| `git_branch` | string | não | Branch lida de `.git/HEAD` da raiz do projeto, seguindo `gitdir:` quando `.git` é um arquivo (worktree). Vazio fora de um repositório git, em HEAD solto ou ilegível. |

Relações: uma sessão é um arquivo. Uma pasta (`cwd`) tem N sessões. Sessões automáticas ficam em
`sessions/_/<id>.yaml`, nomeadas em `sessions/<nome>.yaml`.

**State transitions**:
`nenhuma` → `aberta e vazia` (REPL abre, ou `--continue` sem nenhuma) → `salva` (primeiro turno completo grava) → `salva e atualizada` (cada turno completo regrava) → `fechada` (`.exit`, `.resume`, EOF). Uma sessão vazia nunca é gravada. Se uma gravação falha, a sessão fica `pendente` e a próxima tenta de novo.

**Surface** (CLI e REPL, sem HTTP):

| Comando | Entradas | Resultado | Erros principais |
|---|---|---|---|
| (REPL sem flags) | nenhuma | abre sessão automática depois de `apply_prelude`, só sem sessão nem agente | nenhum |
| `--continue` | nenhuma | abre a sessão mais recente do cwd, ou uma nova com aviso | erro se combinada com `--resume`, `-s` ou `-a` |
| `--resume` | nenhuma | seletor das sessões do cwd, `a` alterna todas as pastas, Esc cancela | sem nenhuma sessão: mensagem e sai |
| `--resume=ID` | id (`auto:ID`) ou nome | abre a sessão direto. Exige `=` para não disputar com o texto posicional | id inválido ou inexistente: erro; mesma exclusão do `--continue` |
| `.resume` | opcional `ID` | abre e valida o destino antes de fechar a atual, e só então troca | falha ou cancelamento: a atual segue aberta |
| `.session`, `.role`, `.agent` | como hoje | trocam a sessão automática (já salva) | nenhum |
| `.exit session` | nenhuma | deixa o REPL sem sessão e avisa | nenhum |
| `--no-save-session` | nenhuma | desliga o autosave nesta execução | nenhum |
| `session_autosave` | bool, padrão `true` | liga ou desliga o autosave | valor inválido: erro de config |

**Value sourcing** (de onde vem cada valor que uma ação produz ou mostra):

| Ação | Valor | Fonte |
|---|---|---|
| Criar sessão | `cwd` | `std::env::current_dir()` canonicalizado |
| Criar sessão | `created_at`, `updated_at` | relógio local (`chrono`, já no projeto) |
| Criar sessão | `id` (automática) | `AAAAMMDDTHHMMSS` do relógio, mais sufixo se o arquivo existir |
| Primeiro turno | `title` | primeira linha não vazia de `input.raw()`, cortada em 60 caracteres, `(sem texto)` se vazio, sem chamada ao modelo |
| Criar sessão | `git_branch` | linha `ref: refs/heads/X` de `<raiz do projeto>/.git/HEAD` (seguindo `gitdir:` se `.git` for arquivo), sem executar `git` |
| Listar | "número de mensagens" | mensagens de role `User` em `messages` mais `compressed_messages` |
| Listar | "data" e ordem | `updated_at` comparado como instante; se ausente ou inválido, o `mtime`; desempate por id |
| `--continue` | "mais recente do cwd" | a maior data acima entre as sessões cujo `cwd` canônico é igual ao atual |
| Listar | quais arquivos ler | os 200 mais recentes por `mtime`, de `sessions/_/` e das nomeadas juntas, ignorando `.tmp.*` |
| Autosave | diretório de destino | `Config::sessions_dir()` (`sessions/_/` para automáticas) |
| Retomar | modelo | `--model` se dado; senão o `model` salvo; se `Model::retrieve_model` falhar, o modelo atual da config, que passa a ser o da sessão no próximo save |
| Salvar? | decisão de gravar | desligado se `--no-save-session` ou `session_autosave: false`; senão `session.save_session.or(config.save_session).unwrap_or(true)` |

**Key invariants**:
- **Um arquivo por sessão.** Retomar uma sessão de `sessions/_/` a grava de volta no arquivo de origem. Hoje `Session::load` zera `path` e renomeia para `temp`, e a saída geraria um arquivo novo por execução. O build corrige isso mantendo `path` e o id.
- Só gravar depois de um turno completo (resposta final entregue, sem erro). Checar o abort **antes** de `after_chat_completion` (hoje `src/agent.rs` checa depois), para nunca gravar resposta parcial. Nunca gravar em `dry_run`, inclusive no caminho de `shell_execute`. Nunca gravar sessão vazia.
- Gravar sempre pelo contrato compartilhado: primeira gravação com `create_new`, as seguintes com `write_atomic`, `0600` e `0700`. O estado (incluindo `updated_at`) só é publicado depois de gravar com sucesso.
- Um turno inteiro (todos os passos de tools) entra como mensagens de uma vez, como `after_chat_completion` já faz hoje.
- A sessão automática só abre depois de `apply_prelude`, e só se não houver sessão, agente ou `-s`. Um prelude só de role mantém o role e ganha a sessão.
- O cwd da lista é comparado pelo caminho canônico. Sessões sem `cwd` aparecem só na visão de todas as pastas.
- Listar lê no máximo os 200 arquivos mais recentes por `mtime`. Arquivo corrompido é pulado com aviso na busca e só dá erro na abertura direta. Sem índice até haver medida.

**Security model**:
- Uma sessão guarda resultados de tools (saída de `shell`, conteúdo de `fs_read`), que podem ter segredos. A proteção é permissão de arquivo (`0600` e `0700`). Não se tenta mascarar por regex.
- O caminho do arquivo nunca vem do modelo: vem do id gerado pelo código ou do nome dado pelo usuário em `-s` ou `--resume=ID`. Hoje `Config::session_file` não valida o nome, então o build cria a validação (AC-20): um componente só, sem `/` nem `\`, sem `..`, sem nome reservado do Windows (`CON`, `NUL`, `COM1` e afins), sem caractere de controle.
- `--resume=ID` aceita só o stem de um arquivo existente em `sessions/_/` (`auto:ID`) ou o nome de uma sessão nomeada.

**Configuration required**:
- `session_autosave` (bool, padrão `true`), env `AICHAT_SESSION_AUTOSAVE`, flag `--no-save-session`. Mesmo molde do `context_load`.
- Flags `--continue` e `--resume[=ID]` (`require_equals`, para não disputar com o texto posicional). Sem flag curta (`-c`, `-r`, `-s` já existem). `--continue`, `--resume` e `-s` são mutuamente exclusivos, e os dois primeiros também com `-a`.

**Critical test scenarios** (cada um mapeia um AC):
- Dois turnos no REPL: o segundo enxerga o primeiro, verifica **AC-1**.
- Turno completo grava o arquivo; matar entre turnos deixa o arquivo do último turno completo válido, verifica **AC-2**.
- Turno abortado, com erro, ou em `dry_run` não altera o arquivo, e um abort logo depois do fim do stream não grava resposta parcial, verifica **AC-3**.
- `session_autosave: false`, env e flag: nenhum arquivo é criado e a pergunta de sair volta. Com `save_session: true` na sessão e autosave ligado, grava, verifica **AC-4**.
- `-s nome` salva sozinha, e `save_session: false` na sessão respeita, verifica **AC-5**.
- Modo de um comando só não cria arquivo, e `--continue "texto"` cria e retoma, verifica **AC-6**.
- `--continue` escolhe o `updated_at` mais novo do cwd, e numa pasta sem sessão avisa e abre nova, verifica **AC-7**.
- Seletor lista só o cwd, alterna para todas, Esc cancela, e `--resume=ID` abre direto. `.resume` com destino inválido mantém a atual aberta, verifica **AC-8**.
- Título é a primeira linha não vazia da primeira mensagem, cortada em 60, `(sem texto)` para entrada só com arquivo, sem chamar o modelo, verifica **AC-9**.
- Modelo que `retrieve_model` não acha abre com o atual e aviso, e `--model` vence o salvo. YAML corrompido dá erro com o caminho e o arquivo segue intacto, e a lista o pula com aviso, verifica **AC-10**.
- Um YAML sem nenhum campo novo abre, verifica **AC-11**.
- Permissões `0600` e `0700` na criação (teste só em Unix), e arquivos e pastas antigos não são alterados, verifica **AC-12**.
- Retomar e sair N vezes deixa exatamente um arquivo para aquela sessão, verifica **AC-2**.
- Falha de rename (destino somente leitura) avisa, não diz que salvou e a gravação seguinte funciona, verifica **AC-19**.
- Nomes `../x`, `a/b`, `CON`, vazio e com controle são recusados em `-s` e `--resume=`, verifica **AC-20**.
- `.session x` a partir da sessão automática troca sem perder a anterior, `.exit session` deixa sem sessão, e `--continue` com `-s` ou `-a` dá erro, verifica **AC-21**.

## Rationale curta

Gravar a cada turno (e não ao sair) é o que protege contra Ctrl+C e contra o Android matando o Termux. Reusar `sessions/_/` e o YAML evita formato novo; `.info` continua igual, e `.delete session` e `.edit session` precisam de um ajuste pequeno para enxergar `sessions/_/` (tarefa 7 do Build plan). Título sem chamada ao modelo poupa rede e tokens no tablet. Opção descartada: JSONL de acréscimo, por formato novo sem problema de desempenho medido (ver [rationale.md](rationale.md)).
