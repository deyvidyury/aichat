# 0001. TUI híbrida no estilo Claude Code · racional

Spec de build: [index.md](index.md)

## Context

> ⚠️ Premise note: o objetivo pedido ("aichat o mais parecido com o Claude Code em função e UI")
> cobre mais de uma decisão independente. Esta spec trata só da TUI. Recomendo specs separados
> para: comandos e fluxo de sessão; pacote de tools e modo tutor; identidade e mascote. Também
> registro que "foco em performance" ainda não tem medição: a regra de render event driven é a
> restrição de projeto que entra agora, e a medição no tablet fica como tarefa de verificação
> (classe E).

O aichat hoje tem interface mínima: linha de status de tool em `src/render/mod.rs`, streaming
markdown em `src/render/stream.rs` com redraw por linha e lote de 50ms, input por reedline em
`src/repl/mod.rs`, aprovação em uma linha com `read_single_key` em `src/tool/permission.rs`.
O objetivo novo é ficar mais perto do Claude Code CLI em estrutura e função, com foco em
performance no tablet Android fraco (Termux, `aarch64`, libc bionic).

Forças em jogo:
- Hardware fraco: redraw contínuo e timers em idle custam CPU e bateria; cada frame custa caro.
- Terminal estreito: o tablet pode rodar em splitscreen, abaixo de 80 colunas.
- Decisão fechada em M3: `context/ui-rules.md` proíbe tela cheia, alternate screen e raw mode fora
  do streaming. O pedido de paridade com o Claude Code reabre essa decisão.
- Fork sincronizável com upstream `sigoden/aichat`: mudanças concentradas em módulos novos.
- O que já existe não pode quebrar: gate de permissão, kill de árvore, pipe e modos de sessão.

Consequência de não decidir: cada frente (blocos, input, tela cheia, todos) seria implementada de
forma ad hoc, sem contrato único de render e sem regra de performance clara.

## Options considered

### Opção 1: Só inline (conserto no lugar)

Aprofundar o render inline atual: blocos, status, todos, expandir, sem alternate screen e com
reedline mantido.

**Pros**: menor custo, nenhuma crate nova, preserva `ui-rules.md`, zero risco de terminal travado.
**Cons**: não entrega o que o pedido quer (tela cheia, painéis fixos, input estilo Claude Code);
o reedline limita o input próprio e o atalho Esc.

### Opção 2: Híbrida com editor próprio sobre crossterm e ratatui 0.30 na tela cheia (escolhida)

Inline por padrão, Ctrl+T alterna para tela cheia com ratatui, input próprio compartilhado pelos
dois modos, reedline removido, blocos e painéis novos em `src/tui/`.

**Pros**: atende todos os elementos pedidos; inline mantém histórico e custo baixo; event driven
mantém CPU em idle perto de zero; um só caminho de input.
**Cons**: editor próprio é a maior superfície de bugs; crate nova (ratatui) e subida de crossterm
para 0.29; reescreve `ui-rules.md`.

### Opção 3: Tela cheia obrigatória com ratatui

Substituir o inline por uma TUI de tela cheia sempre ligada, estilo painel.

**Pros**: layout único e mais próximo do Claude Code; input e painéis fixos sem esforço.
**Cons**: perde o histórico rolável do terminal e o pipe visual; redraw contínuo custa CPU no
tablet fraco; divergence maior do upstream; bloqueada por `ui-rules.md` sem ganho claro.

### Opção 4: Híbrida mantendo reedline

Tela cheia própria, mas manter reedline no inline e input próprio só na tela cheia.

**Pros**: menos risco no inline; vi/emacs de graça.
**Cons**: duas rotas de input, dois conjuntos de bugs, reedline preso ao crossterm antigo e sem
Esc para interromper; o corte para editor próprio depois vira trabalho dobrado.

## Rationale

A opção 2 é a única que atende o pedido inteiro sem trocar o inline que já funciona. O modo inline
preserva o principal do aichat hoje (saída rolando, pipe, teste no tablet) e o modo tela cheia
entrega os painéis fixos e a tela do Claude Code. A regra de performance escolhida (event driven,
sem timer em idle) responde ao hardware fraco sem inventar mecanismo: só desenha quando algo muda.

O editor próprio foi escolhido sobre o reedline porque o pedido pede comportamento de teclado do
Claude Code (Esc interrompe, Ctrl+C com input vazio sai, multit linha) e o reedline fica preso ao
crossterm 0.28 e ao seu próprio modelo de eventos. O custo é real e está registrado: reimplementar
edição, histórico, vi/emacs e colagem. Por isso o editor entra antes da tela cheia e com testes de
estado puro, sem terminal.

Reabrir a proibição de alternate screen de `ui-rules.md` é consciente: a regra nasceu do M3, quando
o objetivo era só status em linha. O pedido de paridade com o Claude Code muda a premissa, e a
tela cheia entra como opção, não como padrão.

## References

**Project sources** (verificáveis, no repo):
- `context/ui-rules.md` e `context/ui-tokens.md`: regras e tokens atuais (proibição de tela cheia, raw mode).
- `context/workflow.md`: unidades de tarefa, classes A a E, gate por classe.
- `AGENTS.md`: decisões fechadas, prioridades, skills obrigatórias (ponytail, rust-testing, safe-process-signals, security-review).
- `src/render/stream.rs`, `src/render/mod.rs`, `src/repl/mod.rs`, `src/tool/permission.rs`, `src/utils/spinner.rs`, `src/tool/exec.rs`.
- `Cargo.toml`: crossterm 0.28.1, reedline 0.40.0, perfil release com `lto`, `strip` e `opt-level = "z"`.

**Practices & standards**:
- Render event driven (desenhar só quando o estado muda), sem polling de frame fixo.
- Sanitização de texto não confiável antes de escrever no terminal (evitar escape ANSI e prompt falso).
- Strangler pattern para trocar o editor e o render sem quebrar o caminho inline.

**Links** (verificados na conversa web, 2026-12-27):
- ratatui 0.30.2 (crate atual, junho de 2026): https://crates.io/crates/ratatui
- crossterm 0.29.0 (crate atual): https://crates.io/crates/crossterm
- Dependências do ratatui 0.30.2 (pede crossterm 0.29): https://crates.io/api/v1/crates/ratatui/0.30.2/dependencies
- Claude Code CLI (referência dada pelo engenheiro): https://github.com/anthropics/claude-code
