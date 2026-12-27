# Visão do Projeto

## O que é

Um harness de agente em CLI para terminal. É um **fork** do [sigoden/aichat](https://github.com/sigoden/aichat)
(v0.30.0, Rust, edição 2021, licença dual `MIT OR Apache-2.0`) transformado em agente de código
capaz de rodar em tablet Android fraco (S12Plus) via Termux.

- `origin` = `deyvidyury/aichat` (fork)
- `upstream` = `sigoden/aichat` (fonte de sincronização)

## O problema que resolve

O aichat é um ótimo CLI de chat com *tool calling*, mas como **agente** ele falha em três pontos no
hardware alvo:

1. **Interrupção não confiável** — Ctrl+C cancela o stream HTTP, mas não mata o processo filho da
   tool que está em execução. O terminal fica preso a um comando pendurado.
2. **Sem gate de permissão** — qualquer tool que o modelo decidir chamar executa direto, sem
   aprovação e sem classificação de risco.
3. **Loop raso e sem visibilidade** — o turno é uma recursão sem limite de passos, sem checagem de
   abort entre steps e sem status legível de qual tool está rodando.

## Objetivo

Um agente CLI com DeepSeek como provider de primeira classe, TUI legível, interrupção confiável e
modos de permissão/aprovação. Alvo: Termux no tablet, `aarch64-linux-android` (libc **bionic**,
não musl), hardware fraco.

## Alvo de execução

| Item          | Valor                                                          |
| ------------- | -------------------------------------------------------------- |
| Dev           | Windows (máquina forte)                                        |
| Execução      | Termux no Tablet S12Plus — `aarch64-linux-android`, libc bionic |
| Build no alvo | `pkg install rust binutils` + `cargo build --release`          |
| Build no dev  | Cross-compile com NDK (opcional) + `adb push` do binário        |
| Perfil        | `lto = true`, `strip = true`, `opt-level = "z"`                 |

## Prioridades (ordem — não reordenar sem decisão explícita)

1. **Interrupt/kill** — handler de sinal que cancela o stream **e** encerra a árvore de processos da tool.
2. **Modos de permissão** — `ask` / `auto` / `yolo` com prompt de aprovação antes de tool de risco.
3. **TUI** — status de tool call + resultado em linha, streaming legível.
4. **Agent loop real** — loop multi-turn com limite de passos, abort entre steps e contrato claro.
5. **Polimento de config** — DeepSeek de primeira classe, `models.yaml`, exemplos, README.

## O que já existe no upstream (não reimplementar)

- Clientes de provider (`src/client/`): OpenAI, OpenAI-compatible, Claude, Gemini, Cohere, Bedrock,
  Vertex AI, Azure OpenAI.
- Streaming SSE (`reqwest` + `reqwest-eventsource`) e parser de JSON stream.
- Renderização de markdown em streaming (`syntect` + `textwrap`).
- REPL (o editor padrão `reedline` foi substituído no M5 pelo editor próprio sobre `crossterm`),
  sessões, roles, macros, RAG (hnsw + bm25), servidor HTTP opcional.
- Tool calling **externo** no padrão [llm-functions](https://github.com/sigoden/llm-functions):
  `functions.json` + executável + `LLM_OUTPUT`.

## O que este fork adiciona

- `src/tool/exec.rs` — execução de processo filho abortável com kill de árvore.
- `src/tool/builtin.rs` — tools nativas em Rust (`shell`, `fs_*`, `http_fetch`).
- `src/tool/permission.rs` — classificador de risco + gate de aprovação.
- `src/agent.rs` — turno de agente único, com `max_steps`.
- `src/client/deepseek.rs` — alias de provider DeepSeek.
- `src/tui/` — UI híbrida (spec 0001): blocos de tool, spinner com fase/tempo, linha de status,
  shell ao vivo, painel de todos (`todo_write`), boas vindas, editor próprio e tela cheia opcional
  com `ratatui` 0.30 (Ctrl+T). Inline é o padrão.
- Chaves de config: `approval_mode`, `max_tool_steps`, `max_tool_output`.
- Status de tool na saída do terminal.

## Fora de escopo

- Sandbox real (Docker/namespaces) — no Android não existe; aprovação é o único controle.
- Reescrever em C/Go/Rust alternativo — o fork em Rust é decisão fechada.
- Tela cheia como modo padrão: a tela cheia opcional (Ctrl+T) já existe; o padrão continue inline.
- Provider/protocolo novo que não seja OpenAI-compatible.
- Interface gráfica, servidor multiusuário, contas de usuário — isto é uma ferramenta de terminal.
- Substituir o sistema de `functions/` do upstream.
- Rodar Claude Code / Copilot CLI no tablet — hoje os dois exigem glibc (Termux é bionic) e só
  sobem com loader glibc/proot, que quebra a cada update; servem só como referência de UX. Detalhes
  e issues em [`termux-build.md`](termux-build.md) § "Alternativas descartadas".

## Licença e crédito

Manter `MIT OR Apache-2.0`. Ao renomear o projeto no `README.md`, creditar o upstream
`sigoden/aichat` de forma visível.
