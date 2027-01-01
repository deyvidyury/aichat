# 0003. Rationale

Registro da decisão da spec [0003](index.md). O `/develop` não lê este arquivo.

## Context

> ⚠️ Premise note: o pedido "ele não lembra das conversas" tem duas causas diferentes e esta spec cobre as duas como um guarda chuva: (1) o REPL sem sessão não acumula histórico entre turnos, então cada prompt começa quase do zero; (2) não existe memória entre sessões. Cada uma é uma decisão independente, por isso há dois filhos. Os dois compartilham pasta, permissões, escrita atômica e a flag `context_load`, que ficam no contrato do `index.md`.

Como o código funciona hoje (lido em 2027-01-01):
- `Config::use_session` só roda com `-s`, com `.session` ou com um prelude. Sem isso não há `Session`, e `Config::save_message` cai no log `messages.md` (`save`, padrão `false`), que nunca volta ao modelo.
- `Session::exit` pergunta "Save session?" com padrão `não`, só no REPL. Quem fecha o terminal ou perde o processo não salva nada.
- `Session::load` de um arquivo em `sessions/_/` define `name = temp` e `path = None`. Sem cuidado, cada saída geraria um arquivo novo com outro carimbo de hora em vez de atualizar o mesmo.
- `after_chat_completion` só chama `save_message` no último passo do loop de tools, com `tool_calls` já mesclados de todos os passos. Um turno inteiro vira uma mensagem de tool e uma do assistente.
- O bloco de contexto do M6 (spec 0002) já é montado por requisição e nunca gravado na sessão, com caps de 8192 bytes por arquivo e 24000 caracteres no total.
- O gate de permissão (`decide`) deixa passar `ReadOnly` e `Network` em `auto`, pergunta `Mutating`, e `yolo` libera tudo. O prompt de aprovação corta os argumentos em 200 caracteres, e responder `a` põe a tool numa allowlist da sessão que dispensa perguntas seguintes. Por isso `memory_write` é tratada à parte (AC-16, AC-22).

Sem decidir, o aichat continua sem memória de conversa, que é o que o harness precisa ter para ser usável no dia a dia.

## Options considered

### Option 1: Estender o `Session` atual e o bloco de contexto do M6

Autosave por turno no mesmo YAML, metadados opcionais, `--continue` e `--resume` sobre `sessions/_/`, memória em bullets markdown injetada no bloco de contexto.

**Pros**:
- Menor diff: reaproveita `Session`, `sessions/_/`, `.info` e `render_block`. `.delete session` e `.edit session` precisam de um ajuste pequeno para enxergar `sessions/_/`.
- Sem dependência nova e sem formato novo; sessões antigas continuam abrindo.
- A memória segue o mesmo caminho de leitura e os mesmos caps do contexto.

**Cons**:
- O YAML é regravado inteiro a cada turno, e o custo cresce com a conversa.
- Sem índice, listar sessões lê cada arquivo.

### Option 2: Transcript JSONL só de acréscimo e índice de sessões

Um arquivo por sessão com uma linha por evento, mais um índice para a lista.

**Pros**:
- Gravação barata e resistente a falha, sem regravar nada.
- Lista rápida com o índice.

**Cons**:
- Formato novo, leitor novo, migração das sessões YAML e quebra de `.info` e `.edit session`.
- Mais código num alvo de hardware fraco, sem problema de desempenho medido.

### Option 3: Salvar só no fim da sessão e memória só manual

Manter o salvar ao sair, trocar o padrão para `sim` e deixar a memória só em arquivo editado à mão.

**Pros**:
- Quase nenhuma mudança.

**Cons**:
- Perde a conversa quando o processo morre (o caso comum no Android).
- O REPL sem sessão continua sem histórico entre turnos, que é a queixa original.

## Rationale

A Option 1 ataca a causa real: o REPL precisa de uma sessão sempre aberta e de um salvar que não dependa do usuário nem de um fim limpo do processo (forças: Android mata processos, hardware fraco, Ctrl+C frequente). Ela faz isso com o menor número de peças novas, então o custo de manter é baixo (força: o fork precisa continuar sincronizável com o upstream).

O YAML regravado por turno é aceito porque uma escrita atômica de poucas dezenas de KB é barata no tablet. A compressão em 4000 tokens (`compress_threshold`) resume as mensagens antigas, mas move o original para `compressed_messages`, então o arquivo continua crescendo. Isso vai para o Follow-up com medida no tablet. O JSONL (Option 2) só vale quando houver medida de que isso pesa.

A memória entra como seção do bloco de contexto porque esse bloco já é por requisição, fora da sessão e com caps. Gravar memória como mensagem de sessão duplicaria o texto em todo arquivo e o deixaria velho.

O modelo só grava memória com `Mutating` porque o texto volta ao prompt de toda sessão futura: uma injeção plantada por uma página lida com `http_fetch` ficaria para sempre. Por isso também o prompt de aprovação mostra o texto inteiro (o corte de 200 caracteres esconderia o final de uma memória de 300) e cada memória é uma linha só.

## Decisões tomadas sem pergunta (RECOMMEND)

- Flags só longas: `-c`, `-r` e `-s` já estão em uso. `--resume` usa `require_equals` (`--resume=ID`) para não disputar com o texto posicional. `--continue`, `--resume` e `-s` são mutuamente exclusivos.
- Um arquivo por sessão, com id único: dois REPLs na mesma pasta não disputam arquivo. Duas instâncias na mesma sessão nomeada seguem o "vale a última gravação" (Follow-up).
- Nunca gravar arquivo de sessão vazia: a sessão só é escrita depois do primeiro turno completo. Isso evita lixo de quem abre o REPL e sai.
- Memória relida a cada pedido, não guardada na sessão: uma edição com `.memory edit` vale no próximo prompt.
- Memória duplicada exata é ignorada com mensagem, não gravada de novo.
- A tool `memory_write` some junto com o contexto (`context_load: false`), para `--no-context` significar "sem nada carregado".
- Nome do arquivo da memória do projeto: `<slug de até 40 caracteres>-<hash16>.md`, com os 16 dígitos do FNV 1a de 64 bits do caminho canônico da raiz do projeto (8 dígitos davam chance real de colisão).
- A listagem lê os 200 arquivos mais recentes por `mtime` e ordena por `updated_at`. Ler só os 30 primeiros do cwd por nome poderia perder a sessão mais recente de fato, e o cross check apontou isso.
- O cross check (mesmo modelo, 2027-01-01) achou 40 lacunas. As de decisão foram fechadas na spec: gravação e rename (AC-19), precedência do autosave (AC-4), flags e sessão automática (AC-21), validação de nomes (AC-20), abort antes de gravar (AC-3) e a allowlist do `a` (AC-22). Não foi rodada revisão por outro modelo.
