# 0003. Session persistence and long term memory

**Date**: 2027-01-01
**Status**: Proposed

## Summary

Hoje o REPL do aichat não guarda a conversa: sem `-s` ou prelude cada pedido começa quase do zero, e
a sessão só é salva se você confirmar ao sair. Esta spec faz o REPL abrir uma sessão automática,
gravada sozinha depois de cada turno, e permite retomar com `--continue`, `--resume` e `.resume`,
como os outros harnesses. Também cria uma memória de longo prazo (fatos e preferências em arquivos
markdown) que entra no prompt de toda sessão e que o modelo só grava com a sua aprovação.

## Structure

- [0001-session-autosave-and-resume.md](0001-session-autosave-and-resume.md): sessões salvas a cada turno, metadados, `--continue`, `--resume`, `.resume`. Cobre AC-1 a AC-12 e AC-19 a AC-21.
- [0002-long-term-memory.md](0002-long-term-memory.md): arquivos de memória global e por projeto, seção `Memory` no bloco de contexto, tool `memory_write`, comando `.memory`. Cobre AC-13 a AC-18 e AC-22.

## Requirements

**User stories**:
- Como usuário do REPL, quero que a conversa seja salva sozinha para não perdê-la se o Termux morrer ou eu sair sem confirmar.
- Como usuário, quero continuar ou escolher uma conversa antiga para o modelo lembrar do que já foi dito e feito.
- Como usuário, quero que o assistente lembre de preferências e fatos entre sessões, e quero ver, editar e apagar essas memórias.

**Acceptance criteria** (o contrato, cada item é verificável sozinho):
- **AC-1**: Um REPL sem `-s`, sem prelude de sessão e sem agente abre uma sessão automática. O segundo prompt já enxerga o primeiro.
- **AC-2**: Depois de cada turno completo a sessão é gravada de forma atômica (arquivo temporário e rename) em `sessions/_/`. Matar o processo perde no máximo o turno em andamento.
- **AC-3**: Um turno abortado (Ctrl+C) ou com erro não é gravado, e o histórico salvo fica como estava. O abort é checado antes de gravar, e `dry_run` nunca grava nem atualiza metadados.
- **AC-4**: `session_autosave: false`, `AICHAT_SESSION_AUTOSAVE=0` ou `--no-save-session` desligam a gravação automática e têm prioridade máxima. Com ela desligada, o fluxo atual (perguntar ao sair) volta como está. Ligada, vale `session.save_session`, depois `config.save_session`, e o padrão é `true`.
- **AC-5**: Sessões nomeadas (`-s nome`) também salvam sozinhas em `sessions/nome.yaml`, a menos que a sessão ou a config digam `save_session: false`.
- **AC-6**: O modo de um comando só (fora do REPL) não salva por padrão. Salva e retoma só com `--continue`, `--resume` ou `-s`.
- **AC-7**: `--continue` abre a sessão mais recente (por `updated_at`) do cwd atual. Sem nenhuma, abre uma nova e imprime uma linha de aviso.
- **AC-8**: `--resume` sem valor mostra um seletor das sessões do cwd (título, data, número de mensagens) com a tecla `a` para ver todas as pastas e Esc para cancelar. `--resume=ID` vai direto. `.resume` faz o mesmo dentro do REPL, abre e valida o destino antes de fechar a sessão atual, e em qualquer falha a atual continua aberta.
- **AC-9**: A sessão guarda `id`, `cwd`, `title`, `created_at`, `updated_at` e `git_branch`. O título é a primeira linha da primeira mensagem do usuário, sem chamada ao modelo.
- **AC-10**: Se o modelo salvo não existe mais, a sessão abre com o modelo atual e um aviso. Um arquivo ilegível dá erro claro com o caminho e não é alterado, e a lista o pula com aviso.
- **AC-11**: Sessões antigas, sem os campos novos, continuam abrindo.
- **AC-12**: Arquivos de sessão e de memória ficam `0600` e as pastas `0700` no Unix e no Android.
- **AC-13**: A tool `memory_write` acrescenta `- texto` ao arquivo de memória do projeto ou global. Recusa texto acima de 300 caracteres, arquivo com 64 memórias e texto duplicado, e é classificada `Mutating`.
- **AC-14**: O bloco de contexto ganha uma seção `Memory` (global e depois projeto, no máximo 4096 bytes por arquivo, ficando as linhas mais novas), remontada a cada pedido e nunca gravada na sessão. `context_load: false` ou `--no-context` a desligam e escondem `memory_write`.
- **AC-15**: `.memory` lista as memórias com ids `g1..` e `p1..`. `.memory forget ID` apaga, `.memory edit [global|project]` abre no editor, `.memory add [--global] texto` grava direto sem o gate, e `--list-memory` lista fora do REPL.
- **AC-16**: O prompt de aprovação do `memory_write` mostra o escopo e o texto inteiro já sanitizado que será gravado (até 300 caracteres), sem o corte de 200 caracteres dos outros argumentos.
- **AC-17**: A memória do projeto fica fora do repositório, no diretório de config, com nome derivado do caminho da raiz do projeto.
- **AC-18**: Uma memória é uma linha só: quebras de linha viram espaço e caracteres de controle somem antes de gravar, e o limite de 300 caracteres conta o texto já sanitizado.
- **AC-19**: Se a gravação da sessão falhar (disco cheio, rename), o aichat avisa numa linha, não afirma que salvou, mantém o estado pendente e tenta de novo no próximo turno.
- **AC-20**: Nomes de sessão vindos de `-s` ou de `--resume=ID` são validados: um componente só, sem separador, sem `..` e sem nome reservado do Windows. Um id inválido dá erro antes de qualquer acesso a disco.
- **AC-21**: `.session`, `.role` e `.agent` trocam a sessão automática (que já está salva). `.exit session` deixa o REPL sem sessão e avisa. `--continue`, `--resume` e `-s` são mutuamente exclusivos, e os dois primeiros também com `-a`, com erro claro.
- **AC-22**: `memory_write` nunca entra na allowlist "sempre" (`a`): fora do modo `yolo` ela pergunta a cada chamada.

## Decision

**Chosen option**: Option 1: Estender o `Session` atual e o bloco de contexto do M6.

Reaproveitar o YAML de sessão, a pasta `sessions/_/` e o bloco de contexto por requisição, adicionando
autosave, metadados, retomada e uma seção de memória, sem formato novo e sem dependência nova.

**Implementation skills**: nenhuma skill da comunidade se aplica.

## Cross child contract

Regras que os dois filhos compartilham:

- **Configuração de pasta**: tudo fica no diretório de config do aichat (`Config::config_dir`). Sessões em `sessions/`, memória em `memory/`. Nada é gravado dentro do repositório do usuário.
- **Permissões**: todo arquivo criado por esta spec nasce `0600` (modo passado na criação, não um `chmod` depois) e toda pasta nova `0700` no Unix. Arquivos e pastas que já existiam não são alterados. No Windows vale o padrão do sistema.
- **Escrita atômica**: um helper único `write_atomic(path, bytes)` serve sessões e memória. Usa um temporário exclusivo por processo no mesmo diretório (`.<nome>.tmp.<pid>`), cria com a permissão final e faz `rename` por cima, sem apagar o destino antes (no Windows, `std::fs::rename` substitui). Se falhar, remove o temporário e devolve o erro. Sobras de `.tmp.*` de processos mortos são ignoradas pelas listagens. Não há duas implementações.
- **Primeira gravação de uma sessão**: cria o arquivo final com `create_new` (falha se existir) e tenta o sufixo `-2`, `-3` em caso de colisão, para dois processos nunca reservarem o mesmo id. As gravações seguintes usam `write_atomic`.
- **Falha de gravação**: avisa numa linha, não afirma que salvou, mantém a sessão como pendente e tenta de novo no próximo turno. O estado em memória só é publicado (incluindo `updated_at`) depois que a gravação dá certo.
- **`context_load`**: a flag única que liga e desliga tudo o que é lido automaticamente para o prompt (contexto e memória) e a tool `memory_write`. Os comandos do próprio usuário (`.memory`) não dependem dela.
- **Gate de permissão**: toda ferramenta nova passa por `ToolCall::eval` e `decide()`. Nenhum caminho novo escreve sem passar por ele, exceto os comandos do próprio usuário (`.memory add`, `.memory forget`, `.memory edit`).
- **Sem dependência nova**: hash estável para o nome do arquivo de memória do projeto é um FNV 1a de 64 bits escrito à mão, não `DefaultHasher` (que muda entre versões do Rust) e não uma crate.

## Build plan

Abordagem do projeto não registrada; assumo fatias ponta a ponta (Tracer Bullet): primeiro o REPL salvando e retomando uma conversa, depois engrossa. Cada tarefa é um commit com teste, uma tarefa por vez, como em `context/workflow.md`. Classes entre parênteses.

1. Helper `write_atomic` (temporário por processo, `0600` na criação, `create_new` para a primeira gravação, falha sem apagar o destino) e criação de pastas `0700`, com testes de rename por cima, de permissões e de falha. (B, C) satisfaz **AC-12**, **AC-19**.
2. Validação de nome de sessão (um componente, sem separador, sem `..`, sem nome reservado do Windows), usada por `-s` e `--resume=ID`. (B, C) satisfaz **AC-20**.
3. REPL abre sessão automática (depois de `apply_prelude`, só sem sessão nem agente) e grava depois de cada turno completo em `sessions/_/`, sempre no mesmo arquivo. Checar o abort antes de `after_chat_completion`, nunca gravar em `dry_run`. Chave `session_autosave`, env e `--no-save-session` com a precedência do AC-4. (D, C) satisfaz **AC-1**, **AC-2**, **AC-3**, **AC-4**.
4. Sessões nomeadas salvam sozinhas, o modo de um comando só salva com flag, e `.session`, `.role`, `.agent` e `.exit session` trocam a sessão automática. Flags mutuamente exclusivas. (B) satisfaz **AC-5**, **AC-6**, **AC-21**.
5. Metadados novos (`id`, `cwd`, `title`, `created_at`, `updated_at`, `git_branch`) com defaults para arquivos antigos. (B) satisfaz **AC-9**, **AC-11**.
6. `--continue` e tratamento de modelo ausente e arquivo corrompido. (B) satisfaz **AC-7**, **AC-10**.
7. Seletor `--resume`, `--resume=ID` e `.resume`. Adaptar `.delete session` e `.edit session` para enxergar `sessions/_/`. (B, E) satisfaz **AC-8**.
8. Módulo de memória: arquivos global e por projeto, caps, formato em bullets, sanitização de linha única, nome por hash de 64 bits, mutex por arquivo. (B, C) satisfaz **AC-13** (parte de armazenamento), **AC-17**, **AC-18**.
9. Seção `Memory` no bloco de contexto e linha `memory:` no cabeçalho e no `.context`. (B) satisfaz **AC-14**.
10. Tool `memory_write` como `Mutating`, fora da allowlist `a`, exposta só com `context_load` (declaração e dispatch), com escopo e texto inteiro no prompt de aprovação. (D, C) satisfaz **AC-13**, **AC-16**, **AC-22**.
11. Comandos `.memory` e `--list-memory`. (B, C) satisfaz **AC-15**.
12. Docs: `AGENTS.md` (chaves de config, flags, tools), `config.example.yaml`, spec 0002 (nota de que a memória agora entra no bloco). (A).
13. Verificação no S12Plus: reiniciar o Termux no meio de uma conversa, `--continue`, `--resume=ID`, memória entre duas sessões. (E) cobre AC-2, AC-7, AC-8, AC-14.

Gate do marco: fmt, clippy `-D warnings`, `cargo test --all`, `security-review` (caminho, permissão, gate) e `review` contra esta spec.

## Migration plan

**Strategy**: no migration needed (campos novos opcionais) e `session_autosave` funciona como chave de reversão.
**Phases**:
1. Campos novos de sessão entram com `#[serde(default)]`, então YAMLs antigos abrem sem mudança.
2. O autosave vem ligado por padrão. Quem quiser o comportamento antigo usa `session_autosave: false`.
**Rollback**: `session_autosave: false` restaura o fluxo antigo. Reverter o commit não deixa arquivo inválido, porque os campos extras são ignorados por uma versão antiga do `Session` (o YAML não usa `deny_unknown_fields`).
**Risks**: sessões antigas em `sessions/_/` que o código atual carrega com nome `temp` e `path` vazio (ver o invariante de um arquivo por sessão no filho 0001). Disco do tablet enchendo sem poda, aceito e registrado no Follow-up.

## Consequences

**Positive**:
- O REPL passa a lembrar da conversa entre turnos, e entre execuções com `--continue` e `--resume`.
- Sobrevive a Ctrl+C e ao Android matando o Termux, porque cada turno completo já está no disco.
- Preferências e fatos duram entre sessões, com controle total do usuário (ver, editar, apagar).
- Sem dependência nova e sem formato novo de arquivo.

**Negative / tradeoffs**:
- Toda conversa do REPL vira um arquivo em disco por padrão. Sem poda automática, o diretório só cresce.
- Uma sessão guarda resultados de tools, que podem conter segredos. A defesa é só permissão de arquivo, sem máscara por regex. Os argumentos de `memory_write` também ficam no histórico de tools da sessão.
- O YAML é regravado inteiro a cada turno. A compressão (`compress_threshold`) move mensagens para `compressed_messages` e não limita o tamanho do arquivo, então o custo cresce com a conversa. Fica no Follow-up.
- A seção `Memory` soma até 8192 bytes ao prompt de toda requisição, além do teto de 24000 caracteres do bloco atual.
- Memória gravada pelo modelo é um canal de injeção de prompt que persiste, por isso fica atrás do gate `Mutating`. Em `yolo` ela grava sem perguntar.

**Neutral**:
- `repl_prelude` com sessão e `-s` continuam mandando: a sessão automática só abre quando nada disso foi pedido.
- `serve` e agentes (`-a`) não mudam.

## Follow-up

- [ ] Poda de sessões (`max_saved_sessions` ou por dias) se o disco do tablet apertar.
- [ ] Índice de sessões (um arquivo só com título e cwd) se listar lendo cada YAML ficar lento.
- [ ] Bloqueio de arquivo se duas instâncias usarem a mesma sessão nomeada (hoje vale a última gravação).
- [ ] Decidir em spec própria se o modelo pode gravar memória sozinho no fim da sessão (foi descartado aqui).
- [ ] Reavaliar JSONL só de acréscimo se o regravar do YAML pesar.
- [ ] Medir o tamanho do YAML de uma conversa longa no tablet e decidir se a compressão precisa de um teto duro.

## Rationale

Raciocínio e opções: ver [rationale.md](rationale.md).
