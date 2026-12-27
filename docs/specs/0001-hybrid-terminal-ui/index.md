# 0001. TUI híbrida no estilo Claude Code, inline por padrão e tela cheia opcional

**Date**: 2026-12-27
**Status**: Accepted (implementado em M5, 2026-12-27)

## Summary

Esta decisão define a nova interface de terminal do aichat. Por padrão ela continua rolando o
texto no terminal (modo inline), e o atalho Ctrl+T liga uma tela cheia opcional desenhada com
ratatui. A interface ganha blocos de tool no estilo Claude Code, spinner com tempo e dica de Esc,
linha de status, saída de shell ao vivo, painel de tarefas e um editor de linha próprio no lugar
do reedline. O alvo é paridade de estrutura e função com o Claude Code gastando o mínimo de CPU
no tablet fraco: nenhum timer roda quando o app está parado.

## Requirements

**User stories**:
- Como usuário em terminal, quero ver cada chamada de tool e o seu resultado em blocos legíveis, para acompanhar o que o agente faz na pasta.
- Como usuário de terminal estreito, quero a saída continuar rolando normalmente, para não perder histórico e gastar pouca CPU.
- Como usuário que quer mais contexto, quero alternar para tela cheia com um atalho e ver os painéis fixos.
- Como usuário, quero interromper com Esc e sair com Ctrl+C ou Ctrl+D no estilo Claude Code.
- Como usuário, quero ver a lista de tarefas que o agente mantém durante a sessão.
- Como usuário em pipe (saída redirecionada, `--execute`, `--serve`), quero que nada mude na saída em texto puro.

**Acceptance criteria** (o contrato, cada um verificável de forma independente):
- **AC-1**: O aichat inicia em modo inline. Ctrl+T alterna para tela cheia (alternate screen do ratatui) e de volta. Ao sair da tela cheia o terminal volta ao estado anterior: raw mode desligado, cursor visível, conteúdo anterior restaurado.
- **AC-2**: Cada chamada de tool imprime linha com nome, argumentos truncados em 120 chars com `…` e classe de risco; o resultado imprime símbolo `✓` ou `✗`, nome, duração em segundos com 2 casas e meta (exit code e contagem de linhas). Os símbolos atuais (`→ ✓ ✗ ⚙ ·`) são mantidos; a estrutura se aproxima do Claude Code (chamada e resultado em bloco, recuo de 2 espaços).
- **AC-3**: Enquanto o modelo responde ou uma tool roda, um spinner (80ms por frame) mostra a fase atual (`Waiting for model`, `Running <tool>`) e o tempo decorrido; sem spinner para `Shell`/`Unknown` (regra M3); para assim que a resposta começa.
- **AC-4**: O prompt de aprovação continua em uma linha com `y = allow once · a = always this tool (session) · n = deny`, padrão `n`, classe de risco e argumentos truncados. Funciona igual nos dois modos, com raw mode desligado (na tela cheia o TUI é suspenso durante a pergunta) e não empilha prompts.
- **AC-5**: Linha de status mostra modelo, modo de permissão, cwd encurtado, role ou agente ativo e modo de tela. Na tela cheia fica fixa no rodapé; no inline é impressa uma vez acima do prompt a cada turno.
- **AC-6**: Ctrl+O expande o último bloco de tool: no inline reimprime abaixo o bloco completo (saída inteira do buffer da tool ou do arquivo temporário citado no truncamento); na tela cheia alterna expandir e recolher do bloco em foco.
- **AC-7**: Enquanto `shell` roda, as últimas 5 linhas de saída (stdout e stderr) aparecem ao vivo, atualizadas no máximo a cada 50ms, nos dois modos. No fim o bloco mostra o resumo com exit code. O modelo continua recebendo a saída limitada por `max_tool_output`.
- **AC-8**: Cabeçalho de boas vindas no início do REPL com o mascote do corvo (desenho em texto) e dicas curtas de atalho (Ctrl+T, Ctrl+O, Esc). Aparece uma vez por sessão e é suprimido em agent mode, RAG e quando stdout não é terminal.
- **AC-9**: A tool built-in `todo_write` aceita a lista completa de itens (`content` e `status` em `pending`, `in_progress` ou `done`), substitui o estado da sessão e devolve confirmação. O painel mostra a lista no inline como bloco compacto impresso quando a lista muda e na tela cheia como painel fixo. O estado vive só na memória da sessão.
- **AC-10**: O editor de linha próprio sobre crossterm substitui o reedline e mantém: completion no Tab de comandos e caminhos, histórico com setas e busca Ctrl+R gravado em `~/.config/aichat/history.txt`, mensagem multi linha (Shift+Enter quando o terminal suportar, Ctrl+J sempre, barra invertida no fim também), modos vi e emacs via config `keybindings`, colagem com bracketed paste. Esc interrompe o turno; Ctrl+C interrompe o turno e, com input vazio, sai do programa; Ctrl+D sai.
- **AC-11**: Todo texto vindo de fora (saída de tool, conteúdo de arquivo, nome de arquivo, argumentos) perde sequências de escape ANSI e caracteres de controle antes de ir para a tela, mantendo quebra de linha, tab e a cor aplicada pelo render. O sanitizador roda também em pipe.
- **AC-12**: Em idle nenhum timer roda. O spinner só existe enquanto há fase ativa. O streaming continua em lote de 50ms. A tela cheia redesenha apenas em evento (tecla, chunk de stream, resize, mudança de estado), sem polling de frame fixo.
- **AC-13**: Sem terminal (pipe, `--execute`, `--serve`, stdout redirecionado) nada muda: sem cor, sem spinner, sem status de tool, sem tela cheia, texto puro. `--no-stream`, `--dry-run` e `--serve` seguem iguais.
- **AC-14**: Abaixo de 80 colunas o layout fica compacto: campos da linha de status encurtados ou escondidos por prioridade (modelo, modo, cwd, role, tela), painel de todos escondido, blocos truncam com `…` sem quebrar caractere multibyte.
- **AC-15**: reedline sai do `Cargo.toml` e do código. O projeto compila e passa `cargo test --all`, `cargo clippy --all --all-targets -- -D warnings` e `cargo fmt --all --check` em Linux, macOS e Windows (código `cfg(unix)` e `cfg(windows)`), e no Termux `aarch64-linux-android`.

## Decision

**Chosen option**: Opção 2: TUI híbrida com editor próprio sobre crossterm, inline por padrão, tela cheia opcional com ratatui 0.30.

A conversa escolheu, item a item: modelo híbrido (inline + tela cheia com Ctrl+T), todos os elementos
visuais (blocos, spinner, aprovação, status, expandir, shell ao vivo, boas vindas, painel de todos),
foco em latência de render e CPU em idle, input próprio sobre crossterm, ratatui 0.30 na tela cheia,
reedline removido, tokens atuais mantidos (`→ ✓ ✗ ⚙ ·`), mascote provisório corvo, linha de status
com modelo/modo/cwd/role/tela, aprovação com teclas y/a/n, `todo_write` com lista completa e estado
só em memória, interrupção no estilo Claude Code (Esc/Ctrl+C/Ctrl+D), sanitização sempre, saída de
shell com as últimas 5 linhas, histórico em `~/.config/aichat/history.txt`, e regras de pipe mantidas.

**Decisões internas (recomendadas, fixadas aqui)**:
- **Alinhamento de crossterm**: ratatui 0.30 pede crossterm 0.29; o projeto está em 0.28.1. Subir o crossterm do projeto para 0.29 na tarefa da tela cheia. Alternativa: fixar ratatui 0.29. Escolhida a subida porque 0.29 é a versão atual e a 0.30 é a mantida em 2026.
- **Módulo novo `src/tui/`** para editor, blocos, status, painel e sanitizador. `src/render/` continua dono do streaming de markdown (`stream.rs`, `markdown.rs`). O antigo `render/mod.rs` de status de tool é absorvido por `src/tui/`.
- **Aprovação em tela cheia**: suspender o TUI (sair do alternate screen, raw off), rodar o prompt `prompt_approval` existente, depois reentrar. Mantém AC-4 e a regra de `ui-rules.md` sem duplicar o prompt.
- **Histórico**: arquivo texto UTF 8, uma mensagem por registro; quebras de linha viram `\n` literal na gravação e voltam ao carregar; entradas vazias ignoradas; máximo de 1000 entradas (as mais antigas caem); no unix o arquivo nasce com permissão 0600.
- **Prioridade da linha de status em terminal estreito**: modelo, modo, cwd, role, tela; esconde da direita para a esquerda.
- **Captura do shell ao vivo**: o `exec.rs` passa a ler stdout e stderr por threads leitoras com um ring buffer de 5 linhas e canal para a UI; o texto completo continua indo para o mesmo buffer que hoje alimenta o resultado da tool.
- **Redraw da tela cheia**: um loop `tokio::select!` sobre eventos do crossterm (`EventStream`) e o canal da UI; sem `tick`; o spinner usa um timer temporário só enquanto há fase ativa.
- **Foco e scroll na tela cheia**: setas e PageUp/PageDown navegam o transcript; o bloco em foco é o último ou o selecionado; Tab continua completion no input.
- **`todo_write` classificada como `ReadOnly`**: só mexe na memória da sessão, não toca disco nem rede; passa por `decide()` como qualquer built-in.

**Implementation skills**: `ponytail` (`~/.agents/skills/ponytail/`) · `rust-testing` (`~/.agents/skills/rust-testing/`) · `safe-process-signals` (`~/.agents/skills/safe-process-signals/`) · `security-review` (`~/.agents/skills/security-review/`)

## Feature design

**Data model sketch**:
- `TodoItem { content: String (obrigatório), status: TodoStatus (obrigatório: pending | in_progress | done) }`.
- `TodoList = Vec<TodoItem>` na memória da sessão, uma por sessão; a posição na lista é o id.
- `HistoryEntry { text: String }`, persistido em `~/.config/aichat/history.txt`, máximo 1000.
- `ScreenMode { Inline, Fullscreen }` dentro do estado do TUI (`TuiState`), dono no REPL.
- `ToolBlock { name, args, output: Value, full_text: String, expanded: bool, duration: Duration }` guarda o último bloco para Ctrl+O.

**State transitions**:
- Tela: `Inline ↔ Fullscreen` (Ctrl+T). Entrar em tela cheia liga alternate screen e raw; sair desliga na ordem inversa e restaura o cursor.
- Todo: o modelo pode mandar qualquer lista; cada chamada substitui a lista inteira. `pending → in_progress → done` é o uso esperado, não uma restrição.
- Bloco: `collapsed ↔ expanded` (Ctrl+O). No inline expandir é reimpressão, não muda estado visual anterior.
- Fase do spinner: `Idle → WaitingForModel → RunningTool → Idle`.

**API surface**:
| Superfície | Entrada | Saída | Observação |
|---|---|---|---|
| tool `todo_write` | `{"todos":[{"content":"texto","status":"pending\|in_progress\|done"}]}` | `{"ok":true,"count":N}`; erro JSON em item inválido | built-in, classe `ReadOnly`, gate normal |
| Ctrl+T | tecla global no REPL | alterna `ScreenMode` | não dispara dentro do prompt de aprovação |
| Ctrl+O | tecla global no REPL | reimprime ou alterna o último bloco | só quando há bloco |
| Ctrl+C / Esc / Ctrl+D | teclas do editor | interrompe turno, limpa ou sai | regra estilo Claude Code |
| Ctrl+R | tecla do editor | busca no histórico | como no reedline |
| Tab / Shift+Tab | tecla do editor | completion de `.comandos` e caminhos | menu suspenso |
| PageUp / PageDown | tecla da tela cheia | rola o transcript | só em tela cheia |

**Value sourcing**:
| Ação | Valor produzido ou exibido | Fonte |
|---|---|---|
| Linha de status | modelo ativo | `config.read()` (modelo corrente do REPL) |
| Linha de status | modo de permissão | `config.read().approval_mode` |
| Linha de status | cwd encurtado | `std::env::current_dir()`, com `$HOME` virando `~` e últimos 2 componentes |
| Linha de status | role ou agente ativo | estado do REPL (`config.read().role` ou agente) |
| Linha de status | modo de tela | `TuiState.screen` |
| Bloco de tool | duração | `Instant` do início ao fim da execução da tool |
| Bloco de tool | exit code e contagem de linhas | `Value` de saída da tool |
| Bloco expandido | texto completo | buffer da tool / arquivo temporário citado por `truncate_tool_output` |
| Spinner | fase atual | chamada do `agent_turn` (`Waiting for model`, `Running <tool>`) |
| Spinner | tempo decorrido | `Instant` do início da fase |
| Painel de todos | itens e status | argumento da chamada `todo_write`, validado |
| Shell ao vivo | últimas 5 linhas | ring buffer alimentado pelos leitores do `exec.rs` |
| Layout compacto | largura do terminal | `crossterm::terminal::size()` (já usado em `render/stream.rs`) |
| Histórico | caminho do arquivo | dir de config do aichat + `history.txt` |

**Key invariants**:
- Nenhum timer em idle; spinner só enquanto há fase ativa.
- Raw mode nunca ativo durante tool de processo nem durante aprovação; toda saída de raw mode acontece também em erro (guard com `Drop`).
- Texto externo é sanitizado antes de qualquer escrita no terminal; cor nunca é o único sinal.
- Pipe e non TTY continuam silenciosos para status, spinner e cor.
- O gate de permissão não muda: toda tool, incluindo `todo_write`, passa por `classify` → `decide` → `eval`.
- Os todos vivem só na memória da sessão e zeram ao trocar de sessão ou sair.
- Símbolos atuais preservados: `→ ← ✓ ✗ ⚙ · …`.

**Security model**:
- Conteúdo vindo do modelo, de arquivos e de saída de tool é tratado como não confiável: o sanitizador (AC-11) impede sequências ANSI de reescrever a tela ou imitar um prompt de aprovação falso.
- O prompt de aprovação não muda: padrão negar, `a` vale só para a sessão daquela tool, não TTY degrada `Ask` para `Deny`.
- `todo_write` não toca disco nem rede; qualquer escape fica contido na memória da sessão.
- Arquivo de histórico no unix nasce com permissão 0600 (pode conter texto do usuário).
- Nenhuma chave ou segredo novo; o env dos filhos continua com `strip_secret_env`.

**Configuration required**:
- Nenhuma variável de ambiente nova. Config existente `keybindings` (`emacs` ou `vi`) passa a ser honrada pelo editor próprio.
- Caminho fixo do histórico: `~/.config/aichat/history.txt`.

**Critical test scenarios** (cada um mapeia para um critério em `## Requirements`):
- Caminho feliz inline: pergunta, stream, bloco de tool, resultado, linha de status, verifica **AC-2**, **AC-5**.
- Alternar Ctrl+T e voltar: terminal restaurado, raw mode desligado, cursor visível, verifica **AC-1**.
- Idle sem timers: teste com tempo pausado do tokio ou contador de tarefas, sem spinner ativo não existe timer, verifica **AC-12**.
- Pipe: saída de `--execute` continua texto puro sem status, verifica **AC-13**.
- Sanitização: `\x1b[2J` e controles somem, `\n` e `\t` ficam, verifica **AC-11**.
- Editor: Esc interrompe turno, Ctrl+C com input vazio sai, Ctrl+C com texto interrompe, Ctrl+D sai, verifica **AC-10**.
- Histórico persiste entre execuções e sobrevive a mensagem multi linha, verifica **AC-10**.
- Aprovação em tela cheia suspende e restaura o TUI, verifica **AC-4**.
- Terminal de 79 colunas: status compacto, painel de todos escondido, bloco trunca com `…`, verifica **AC-14**.
- `todo_write` substitui a lista inteira e o bloco inline aparece só quando muda, verifica **AC-9**.
- Shell de 60s mostra as últimas 5 linhas e o resumo final, verifica **AC-7**.
- Ctrl+O reimprime o bloco completo no inline, verifica **AC-6**.
- Falha no meio do stream ou da tool restaura raw mode e cursor, verifica **AC-1**, **AC-4**.

## Build plan

Abordagem: o projeto não registra nome de abordagem em `AGENTS.md`; `context/workflow.md` define tarefa igual a um commit verde com classes A a E. Adoto fatias finas ponta a ponta (Tracer Bullet) começando pelo modo inline existente, que reaproveita o M3 e é o de menor risco. Cada tarefa é um commit.

1. (Classe B) Módulo `src/tui/sanitize.rs`: remove sequências ANSI e caracteres de controle mantendo `\n` e `\t`; testes puros. Satisfaz **AC-11**.
2. (Classe B) Blocos de tool em `src/tui/block.rs`: layout de chamada e resultado com recuo de 2 e tokens atuais, absorvendo `render/mod.rs`; testes de string. Satisfaz **AC-2**.
3. (Classe B) Spinner com fase e tempo decorrido em `utils/spinner.rs`, parando em idle; testes de formatação sem sleep. Satisfaz **AC-3**, **AC-12**.
4. (Classe B) Linha de status em `src/tui/status.rs`: campos em ordem de prioridade e modo compacto abaixo de 80 colunas; teste puro com largura fixa. Satisfaz **AC-5**, **AC-14**.
5. (Classe C) Editor próprio em `src/tui/editor/`: buffer, cursor, modos vi e emacs, multi linha, bracketed paste, Esc/Ctrl+C/Ctrl+D, histórico em arquivo com permissão 0600, completion a partir do `ReplCompleter`; testes de estado puro sem terminal. Satisfaz **AC-10**.
6. (Classe D) Corte do REPL para o editor novo e remoção do reedline do `Cargo.toml`; `cargo test --all`. Satisfaz **AC-10**, **AC-15**.
7. (Classe D) Tela cheia com ratatui 0.30: alternate screen, transcript com scroll, input e status fixos, Ctrl+T, redraw só em evento; subir crossterm para 0.29. Satisfaz **AC-1**, **AC-12**.
8. (Classe C) Aprovação em tela cheia: suspender o TUI, rodar `prompt_approval` com raw off, retomar; pipe e non TTY como hoje. Satisfaz **AC-4**, **AC-13**.
9. (Classe B) Expandir com Ctrl+O: inline reimprime o último bloco a partir do buffer ou arquivo temporário; tela cheia alterna. Satisfaz **AC-6**.
10. (Classe C) Shell ao vivo: leitores do `exec.rs` alimentam o ring buffer de 5 linhas com flush de 50ms; repaint inline e tela cheia. Satisfaz **AC-7**.
11. (Classe C) Tool built-in `todo_write` e painel de todos: registro no `src/tool/builtin.rs` como `ReadOnly`, estado na sessão, bloco inline quando muda, painel fixo na tela cheia; testes da matriz de permissão e do painel. Satisfaz **AC-9**.
12. (Classe B) Cabeçalho de boas vindas com o mascote corvo e dicas, suprimido em agent e RAG e non TTY. Satisfaz **AC-8**.
13. (Classe C) Varredura de sanitização em todos os pontos de impressão (argumentos, nomes, preview) e testes de pipe. Satisfaz **AC-11**, **AC-13**.
14. (Classe A) Docs: atualizar `context/ui-rules.md`, `context/ui-tokens.md`, `context/ui-registry.md`, `context/architecture.md` e `AGENTS.md` para a nova decisão. Satisfaz **AC-2**, **AC-5**, **AC-12**.
15. (Classe E) Verificação no tablet: build release no Termux, PTY real via tmux, medir CPU em idle, alternar tela cheia, aprovação e shell ao vivo. Satisfaz **AC-1**, **AC-4**, **AC-7**, **AC-12** na plataforma alvo.

## Consequences

**Positive**:
- Interface próxima do Claude Code em estrutura, com blocos, status, todos e tela cheia opcional.
- CPU em idle zerada por design (event driven) e modo inline preservado para terminal estreito.
- Editor e render ficam num módulo próprio, mais fáceis de testar sem terminal.
- reedline fora: uma crate pesada a menos e um só caminho de input.

**Negative / tradeoffs**:
- O editor próprio reimplementa edição, histórico, vi/emacs e colagem; maior superfície de bugs que o reedline.
- ratatui e crossterm 0.29 entram no build; compilação no Termux fica mais longa e o binário cresce.
- `context/ui-rules.md` (proibição de alternate screen e raw mode) precisa ser reescrito; a decisão do M3 é reaberta.
- Subir crossterm para 0.29 pode exigir ajustes nos pontos de streaming existentes.
- Mascote corvo é provisório até a frente de identidade.

**Neutral**:
- Novos módulos `src/tui/`; `src/render/` mantém só markdown e stream.
- Novo arquivo `~/.config/aichat/history.txt` fora do repo.
- Comandos `--no-stream`, `--dry-run` e `--serve` não mudam.

## Migration plan

**Strategy**: strangler
**Phases**:
1. Novos módulos em `src/tui/`, com o código antigo de `src/render/mod.rs` ainda vivo.
2. Corte do REPL para o editor novo e remoção do reedline no mesmo commit (tarefa 6).
3. Tela cheia entra atrás do Ctrl+T, sem tocar no caminho inline.
4. Remover funções antigas de status de tool que ficaram sem uso.
**Rollback**: cada fase é um commit verde; reverter o commit volta ao estado anterior. Reverter a fase 2 restaura o reedline do `Cargo.lock`.
**Risks**: raw mode preso em erro (mitigado por guard com `Drop`); bugs de Unicode no editor próprio (testes de estado); tempo de build maior no Termux; diferenças de vi/emacs em relação ao reedline (documentar e testar).

## Follow-up

- [ ] Frentes separadas do objetivo maior, cada uma com spec próprio: comandos e fluxo de sessão (slash commands, init, memory, compact); pacote de tools e modo tutor; identidade e mascote.
- [ ] Mascote corvo provisório; confirmar na frente de identidade.
- [x] Confirmar na tarefa 7 que ratatui 0.30 com crossterm 0.29 compila no Termux `aarch64-linux-android`; se não, cair para ratatui 0.29. (Confirmado em 5.15: ratatui 0.30.2 compilou no tablet, sem fallback.)
- [ ] Se o editor próprio crescer demais, reavaliar uma crate de input do ecossistema ratatui.
- [ ] Medir startup e tamanho do binário no tablet depois da migração, se fizer sentido.
- [ ] `ponytail` em modo ultra nas tarefas que tocam editor, tela cheia, `exec.rs` e dependências (5, 6, 7, 10).

## Rationale

O raciocínio completo, as opções comparadas e as referências estão em
[rationale.md](rationale.md).
