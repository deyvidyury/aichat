# UI Rules

Regras para a interface de terminal deste projeto. A UI é **linha de status**, não tela cheia. O
terminal alvo é Termux em tablet Android com hardware fraco — cada frame redesenhado custa caro.

## Princípios

- **Sem tela cheia.** Nada de `ratatui`, scroll region, alternate screen ou redesenho de área. A
  interface é a própria saída do terminal, rolando normalmente.
- **Uma linha por evento.** Tool call, resultado e erro são uma linha cada; detalhe vai indentado
  abaixo, no máximo 3 linhas de preview.
- **Streaming só onde já existe.** O único lugar com raw mode é `render/stream.rs` (markdown
  incremental do aichat).
- **Nada de UI bloqueante durante tool.** Enquanto um processo filho roda, o terminal está em modo
  normal: o filho pode escrever, e Ctrl+C precisa virar SIGINT.

## Raw mode

| Fase                          | Raw mode |
| ----------------------------- | -------- |
| Streaming de resposta do LLM  | ON       |
| Execução de tool (built-in e externa) | OFF |
| Prompt de aprovação           | OFF      |
| Editor de linha (reedline)    | OFF      |

- Toda saída de raw mode precisa acontecer mesmo em erro (`disable_raw_mode()` antes do `?`).
- Nunca chamar `enable_raw_mode` fora de `render/stream.rs`.

## Conteúdo das linhas

- Recuo de 2 espaços para linhas de tool; 4 espaços para preview de saída.
- Truncar: args em 120 chars, preview em 100 chars por linha, máximo 3 linhas.
- Truncamento sempre com `…` (U+2026) — nunca cortar no meio de um caractere multibyte.
- Duração em segundos com 2 casas: `0.42s`.
- Contagem de linhas: `1 line` / `12 lines`.

## Cor

- Só através de `nu-ansi-term` (helpers existentes) e dos tokens em `ui-tokens.md`.
- Nunca `\x1b[...` literal fora de `render/`.
- Cor nunca é o único sinal: sempre acompanhada de símbolo (`✓`/`✗`) ou texto (`exit 0`).
- Em `light_theme: true`, dimmed continua válido; verde/vermelho mantêm o tom base.
- Em pipe (`IS_STDOUT_TERMINAL == false`): nenhuma cor, nenhum spinner, nenhum símbolo Unicode
  decorativo.

## Movimento e animação

- Spinner: 80ms por frame (já implementado), sem barra de progresso falsa.
- Não animar nada que exija redesenho de mais de uma linha.
- Nunca mover o cursor para cima fora do render de markdown.

## Interrupção

- Ctrl+C com stream ativo: cancela a resposta e volta ao prompt (comportamento atual).
- Ctrl+C com tool ativa: mata a árvore de processos e encerra o turno.
- Mensagem após abort: nada além do erro `Aborted.` que já existe — sem banner.

## Aprovação

- Uma pergunta por tool call; nunca empilhar prompts.
- Default = `n` (negar) para ação de risco; `read_single_key` aceita só `y`, `a`, `n`.
- `a` vale para a sessão inteira daquela tool; informar isso na linha de opções.

## Responsividade de texto

- Não assumir largura > 80 colunas: tablet em Termux pode estar em ~90, mas o app pode rodar em
  splitscreen.
- Não alinhar em colunas com padding fixo além de 2/4 espaços de recuo.
- Emojis: evitar. Usar `→ ← ✓ ✗ ⚙ ·` (todos presentes nas fontes de terminal comuns).

## O que não fazer

- Não mostrar JSON cru de tool call sem truncar.
- Não imprimir output completo de tool no terminal (vai para arquivo temporário).
- Não usar `position`/`Clear` fora de `render/stream.rs`.
- Não adicionar prompt interativo com `inquire` no fluxo de tool.
- Não alterar `left_prompt`/`right_prompt` do usuário; são configuração dele.
- Não quebrar `--no-stream`, `--dry-run` e `--serve`: nesses modos, UI é texto puro.
