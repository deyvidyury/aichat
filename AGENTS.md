# AGENTS.md

Instruções para agentes de código trabalhando neste repositório. Leia antes de alterar qualquer arquivo.

## O que é este repositório

Fork do [sigoden/aichat](https://github.com/sigoden/aichat) (v0.30.0, Rust, edition 2021,
licença dual `MIT OR Apache-2.0`). O objetivo é transformá-lo em um **harness de agente**
para rodar em um tablet Android fraco (S12Plus) via Termux.

- `origin` = `deyvidyury/aichat` (fork)
- `upstream` = `sigoden/aichat` (para sincronizar)

## Objetivo

Um agente CLI com DeepSeek como provider de primeira classe, TUI legível, interrupção de
execução confiável e modos de permissão/aprovação. Alvo: Termux no tablet Android (libc
`bionic`, **não** musl), arquitetura `aarch64`, hardware fraco.

## Decisões já tomadas (não reabrir)

1. **Fork, não greenfield.** Reusar HTTP/JSON/tools/providers do aichat. Nada de reescrever do zero.
2. **Manter Rust.** Não reescrever em C. C só daria binário menor, não valor.
3. **Manter sincronizável com upstream.** Mudanças devem permitir `git fetch upstream` +
   merge/rebase sem catástrofe. Evitar divergência desnecessária.
4. **DeepSeek first-class.** API compatível com OpenAI; configurar como cidadão de primeira,
   não como "OpenAI-compatível genérico".

## Prioridades (ordem)

> **Estado:** M1–M6 fechados. M6 (contexto de sessão, `docs/specs/0002-project-context-instructions-skills.md`)
> fechou em 2026-12-27 com 6.1–6.9 ✅. Acompanhe em `context/progress-tracker.md`.

1. **Interrupt/kill.** ✅ (M1) Hoje Ctrl+C cancela o stream, mas não mata de forma confiável o
   processo filho de um tool em execução. Corrigir primeiro: handler de sinal que cancela o
   stream **e** encerra o processo filho.
2. **Modos de permissão.** ✅ (M2) `ask` / `auto` / `yolo`, com prompt de aprovação antes de tool
   arriscado (filesystem, shell, rede). Sem isolamento real (sem Docker/namespaces no
   Android) — só aprovação, não sandbox.
3. **TUI.** ✅ (M3 + M5, spec 0001) spinner por fase + render de tool call/result; depois UI
   híbrida: inline por padrão, tela cheia opcional com `ratatui` 0.30 (Ctrl+T), editor próprio
   sobre `crossterm` (reedline removido), blocos de tool, shell ao vivo, `todo_write` + painel,
   boas vindas, linha de status. Verificada no tablet (5.15).
4. **Agent loop real.** ✅ (M3) No aichat, "agente" = prompt + tools + docs; o loop multi-turn
   automático (chama tool, devolve resultado, repete até resolver) é raso. Implementar loop
   de verdade.
5. **Polimento de config** ✅ (M4) (config do DeepSeek, `models.yaml`, exemplos).

## Fatos técnicos do código

- **UI:** editor próprio sobre `crossterm` 0.29 (`src/tui/editor/`, `src/repl/line.rs`), inline
  por padrão; tela cheia opcional com `ratatui` 0.30 (`src/tui/fullscreen.rs`,
  `src/repl/fullscreen.rs`, Ctrl+T). `reedline` foi removido.
  - `src/tui/sink.rs` — captura/transcript da tela cheia, spinner, shell ao vivo; todo
    `print!`/`println!` em `src/` (fora `main.rs`/`serve.rs`) passa por `out!`/`outln!`/`errln!`.
  - `src/tui/block.rs` (blocos de tool + Ctrl+O), `status.rs` (linha de status),
  `todos.rs` (painel + `todo_write`), `sanitize.rs`, `welcome.rs`.
  - Regras/registro: `context/ui-rules.md`, `ui-tokens.md`, `ui-registry.md`; spec em
    `docs/specs/0001-hybrid-terminal-ui/index.md`.
  - `src/repl/line.rs` (leitura da linha inline), `src/repl/fullscreen.rs` (loop Ctrl+T).
  - Linha `context: ...` no cabeçalho (`welcome.rs`) e comando `.context` no REPL.
- **Rede/SSE:** `reqwest` + `rustls` (native roots) + `reqwest-eventsource` para streaming.
- **Runtime:** `tokio` (multi-thread), `tokio-graceful`.
- **Android:** já existe `cfg(target_os = "android")` no `arboard` (clipboard). O código já
  antecipa alvo Android — bom sinal para build em Termux.
- **Código-fonte:** `src/`. Config: `config.example.yaml`, `models.yaml`, `Argcfile.sh`.
  - `src/tool/` — built-ins (`builtin.rs`), spawn/kill de processo e shell ao vivo (`exec.rs`),
    gate de permissão (`permission.rs`) e `mod.rs` (`RiskClass`, `BUILTIN_TOOLS`, `classify`).
  - `src/agent.rs` — `agent_turn`, loop multi-step com `max_tool_steps` e abort.
  - `src/client/deepseek.rs` — client DeepSeek first-class reutilizando o wire format de
    `openai.rs`; registrado em `client/mod.rs` como `type: deepseek`.
  - `src/context/` — contexto de sessão (spec 0002): `AGENTS.md` global + ancestrais até o
    home; `instructions.md` global, `.github/copilot-instructions.md` e
    `.github/instructions/*.instructions.md` (frontmatter `applyTo`, ver `frontmatter.rs` e
    `glob.rs`); skills em `~/.agents/skills`, `~/.copilot/skills`, `.agents/skills`,
    `.github/skills` (projeto vence global). Bloco montado por `LoadedContext::render_block`
    e aplicado ao system prompt na montagem da requisição (`apply`), nunca gravado na sessão;
    tool `skill` (`ReadOnly`) carrega o `SKILL.md` sob demanda. Caps: 8192 B/arquivo, 24000
    chars no bloco, 500 chars por descrição de skill.
- **Chaves novas de config:** `approval_mode` (`ask`/`auto`/`yolo`), `max_tool_steps`,
  `max_tool_output`, `context_load` (default `true`);
  env `AICHAT_APPROVAL_MODE`, `AICHAT_MAX_TOOL_STEPS`, `AICHAT_MAX_TOOL_OUTPUT`,
  `AICHAT_CONTEXT_LOAD`; flags `--approval-mode`, `--no-context`. Desligar contexto:
  `context_load: false`, `AICHAT_CONTEXT_LOAD=0` ou `--no-context` (sem leitura, prompt igual
  ao padrão, `skill` fora das funções). DeepSeek: env `DEEPSEEK_API_KEY`/`DEEPSEEK_API_BASE`,
  `api_base` default `https://api.deepseek.com`.

## Fluxo de trabalho

- **Desenvolvimento** no Windows (máquina forte).
- **Build para o tablet:** nativamente no Termux (`rustup` + `cargo build --release` para
  `aarch64-linux-android`, libc bionic), ou cross-compile com NDK. Depois `adb push` do
  binário para o tablet.
- **Testar no tablet de verdade.** O problema que motivou o fork (interrupt/kill) só aparece
  em execução real.

**Protocolo de execução: `context/workflow.md`.** Três unidades distintas — tarefa (um commit),
sessão (3–5 tarefas, abre com `/remember restore`, fecha com `/remember save`), marco (gate
completo). Antes de codar qualquer tarefa:

1. `/remember restore` → se não houver `memory.md`, partir de `context/progress-tracker.md`.
2. Declarar a fila da sessão (3–5 tarefas) e **esperar aprovação**.
3. Por tarefa: critério de aceite → implementação + teste no mesmo commit → verificação
   delegada → gate da classe (A–E) → commit `M<n>: ...` → marcar ✅ no tracker →
   `/remember save` → commit `M<n>: save memory` (só o `memory.md`).
4. Fechar cada tarefa verde. Nunca atravessar `B3–B6` (implementar/testar) no fim da sessão.

Nada de tarefa sem teste, nada de duas tarefas no mesmo commit, nada de `review` por tarefa.

**Uma tarefa por vez, sempre.** Focar numa única tarefa até fechá-la verde (commit + ✅ no
tracker + `/remember save` commitado) antes de começar a próxima. A fila da sessão lista o que *pode* ser feito, não um lote
para paralelizar; mesmo que duas tarefas pareçam pequenas, faz uma, fecha, só então passa à outra.

## Skills e gates de processo

Skills globais ficam em `~/.agents/skills`. As abaixo são **obrigatórias** neste repositório; a
lista de "não usar" está no fim da seção.

| Skill | Quando invocar | Por quê |
| --- | --- | --- |
| `ponytail` | **Toda** alteração, modo `full`. Modo `ultra` em `src/tool/exec.rs`, `src/agent.rs` e em qualquer mudança de dependência | Alvo é hardware fraco e build nativo no Termux: stdlib primeiro, nenhuma crate nova sem justificativa, menor diff que resolve |
| `improve-codebase-architecture` | Antes de M2 e M3; ao mexer na fronteira `function.rs` ↔ `tool/` ↔ `agent.rs`; ao avaliar se um módulo é deep ou pass-through | Impede que o gate de permissão e o loop virem camadas rasas espalhadas; `ToolCall::eval` é a única costura de despacho |
| `security-review` | Depois de M2 (permissão, `shell`, `fs_*`, `http_fetch`); em toda mudança que toque spawn de processo, resolução de path, leitura de segredo ou `serve.rs` | `shell` + `fs_write` + `http_fetch` são exatamente a superfície de execução arbitrária; path traversal e fuga do cwd são o risco real |
| `review` | Ao fechar cada marco (M1–M5), contra `context/build-plan.md`, `context/architecture.md` e a spec vigente (`docs/specs/0001-hybrid-terminal-ui/`) | Checa alinhamento com o plano, fronteiras de módulo e prontidão; `review-review` só antes de abrir PR |
| `rust-testing` | Ao escrever os testes de M1 (kill de árvore, abort) e M2 (matriz de permissão); ao diagnosticar teste intermitente | Cobre processo real, daemon, platform matrix: esperar por `Notify`/contador em vez de `sleep`, timeout externo curto, pollar até a contagem de tasks zerar após cancelamento |
| `safe-process-signals` | Toda vez que tocar `tool/exec.rs`, `kill_tree` ou handler de SIGINT | Inspecionar → selecionar → sinalizar → esperar → verificar; nunca matar por nome, checar identidade antes do sinal, SIGTERM antes de SIGKILL, sinal aceito ≠ processo morto |
| `termux-environment` | Antes de qualquer diagnóstico no tablet: paths, arquitetura, libc, `$TMPDIR`, `$PREFIX` | `env::temp_dir()` e `$SHELL` não se comportam como num Linux comum; mede antes de assumir |
| `background-processes` | M1 e M4, quando um processo morrer com exit 137 / signal 9, ou ao spawnar muitos filhos no Android | Android 12+ mata processos-filho em segundo plano (phantom process limit ~32 no sistema todo); não é bug do nosso kill |
| `property-based-testing` | Opcional, só na matriz `decide(mode, class, allowlist)` do M2 | Propriedade sobre domínio inteiro (nunca Allow fora da política); exige `proptest` — decidir com `ponytail` antes |
| `recover` | Quando interrupt/kill ou o gate de permissão se comportarem diferente no tablet do que no Windows | Diagnostica o modo de falha (pontual / sessão poluída / fundação errada) antes de remendar `cfg` e sinais |
| `remember` | Fim de **cada tarefa** (`/remember save` → commit do `memory.md`) e de sessão | O trabalho atravessa semanas e quatro marcos; o tracker sozinho não guarda o "porquê" da última decisão |
| `architect` | Antes de mudar escopo de marco, reabrir decisão fechada ou iniciar marco novo | As decisões de `context/` são caras de refazer; planejar antes evita retrabalho de sinal/permissão |
| `find-skills` | Quando faltar skill para o domínio (ver "Sistemas embarcados" abaixo) | Evita improvisar regra de plataforma sem base |

Gates por marco: **M1** → `ponytail ultra` + `safe-process-signals` + `rust-testing` + `review`;
**M2** → `improve-codebase-architecture` + `security-review full` + `rust-testing` + `review`;
**M3** → `improve-codebase-architecture` + `rust-testing` + `review`;
**M4** → `termux-environment` + `background-processes` + `security-review quick` + `review`;
**M5** → `ponytail` + `rust-testing` + `safe-process-signals` (em `exec.rs`) + `security-review quick` + `review` (fechamento contra a spec 0001).
Segurança e `review` **não substituem** os testes do CI.

Como `security-review` foi escrita para SaaS, traduza as 5 categorias ao rodá-la aqui:

| Categoria da skill | Equivalente neste fork |
| --- | --- |
| Dado sensível em claro | API key em log/erro, `config.yaml`/`.env` com permissão frouxa, eco de mensagem com segredo em `--dry-run` |
| Autorização no cliente | Gate de permissão só no REPL — `--serve`/macro/`--execute` precisam passar pelo mesmo `decide()` |
| RLS / acesso a dados | Tool externa não pode escapar da aprovação; dispatch único em `ToolCall::eval` |
| IDOR | Path traversal: `fs_read`/`fs_write`/`fs_rm` fora do cwd/`$HOME`, `..`, symlink, caminho absoluto |
| Segredo vazado no build/repo | Nenhuma key em `models.yaml`, `config.example.yaml`, teste ou fixture |

Injeção de comando (`shell`, argv de tool externa) não está na lista original — cheque à parte:
nenhuma string do modelo vira shell sem passar pelo gate e sem `args` separados.

### Sistemas embarcados

Busca no ecossistema em 2026-11-30 (`skills find embedded|termux|ndk|cross-compile`): **nenhuma
skill de embarcados se aplica**. Todos os resultados (`domain-embedded`, `embedded-systems`,
`embedded-rust`, `rust-android-build`) tratam firmware/MCU (`no_std`, HAL, RTIC, STM32) ou
cdylib/Gradle — este projeto é um binário Linux/Android. Não instalar nenhuma delas.

O que existe de útil para o alvo já está instalado e cobre plataforma, não firmware:
`termux-environment` (paths, arquitetura, `$TMPDIR`) e `background-processes` (limite de processos
filho do Android 12+).

Regras que continuam valendo por escrito, em `context/code-standards.md` § "Restrições do alvo":

- `ponytail` em `ultra` para qualquer crate, `cfg` ou manipulação de processo;
- `security-review` cobre execução e path, **não** cobre orçamento de memória/CPU nem tamanho de
  binário — isso é verificação no dispositivo;
- se o trabalho exigir embarcado de verdade (`no_std`, HAL, NDK dedicado), rodar `find-skills` e
  propor a instalação **antes** de improvisar.

### Não usar neste repositório

`insforge`, `insforge-cli`, `insforge-debug`, `insforge-integrations`, `neon*`, `sentry*`,
`frontend-design`, `ui-ux-design`, `imprint`, `web-design-guidelines`,
`estacio-listas-exercicios`, `estilo-umberto-eco`, `literature-search-arxiv`,
`reverse-engineer-anything` (o projeto parte do código-fonte, não de artefato), `caveman`,
`mutation-testing` (exige `mewt`/`muton` em CI).

`rust-review` está instalada mas **não funcional** neste ambiente: o instalador copiou apenas o
`SKILL.md`, e ela depende dos subagentes e de `prompts/clusters/*` do plugin Claude
(`${RUST_REVIEW_PLUGIN_ROOT}`). Não invocar até ser reinstalada como plugin completo. Enquanto isso,
`security-review` + `review` cobrem o mesmo terreno no nível que o projeto precisa.

`writing-craft`, `avoid-ai-writing` e `humanizer-pt-br`: apenas para prosa de `README.md` e
documentação. Nunca para código, mensagens de erro ou os documentos técnicos de `context/`.

## Sincronização com upstream

```bash
git fetch upstream
git rebase upstream/main   # ou merge, conforme o caso
```

Manter o histórico do fork. Antes de rebasear, conferir se mudanças locais tocam nos mesmos
arquivos que o upstream mudou.

## Licença e crédito

Manter licença dual (`MIT OR Apache-2.0`). Ao renomear o projeto no `README.md`, creditar o
upstream `sigoden/aichat` de forma visível.
