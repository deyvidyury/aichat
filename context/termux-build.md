# Build no Termux + roteiro de teste no tablet

Última atualização: 2026-12-27

Como compilar o binário no S12Plus e validar o harness em execução real. Fatos medidos no
dispositivo (não assumidos) em 2026-12-01 via `termux-environment` + `rustc -Vv` + `dpkg -l`.

## Fatos do aparelho

| Fato               | Valor medido                                     |
| ------------------ | ------------------------------------------------ |
| Classificação      | `termux-native`                                  |
| Arquitetura        | `aarch64`                                        |
| libc               | `bionic`                                         |
| Android            | 10 (API 29), kernel `3.18.119`                   |
| `$PREFIX`          | `/data/data/com.termux/files/usr`                |
| `$HOME`            | `/data/data/com.termux/files/home`               |
| `$TMPDIR`          | `$PREFIX/tmp`                                    |
| Shell              | `$PREFIX/bin/sh` → `dash`                        |
| Memória livre      | ~2.4 GiB                                         |
| Disco livre ($HOME)| ~68 GiB                                          |

> **Correção de pressuposto.** Este tablet é **Android 10 (API 29)**, não Android 12+ como
> suposto no início. O *phantom process limit* (~32 filhos, Android 12+) tratado pela skill
> `background-processes` **não se aplica aqui**. Um filho morto com exit 137 / signal 9 neste
> aparelho é mais provável OOM (memória baixa) do que o limite do Android 12+.

## Toolchain (já instalado)

| Componente                  | Versão  | Fonte                                        |
| --------------------------- | ------- | -------------------------------------------- |
| `rustc` / `cargo`           | 1.99.1  | pacote Termux `rust` (**não** rustup)        |
| std do alvo                 | 1.99.1  | pacote `rust-std-aarch64-linux-android`      |
| `clang` / LLVM              | 21.1.8  | pacote `clang`                               |
| `binutils`                  | 2.47    | pacote `binutils`                            |
| `make`                      | 4.4.1   | pacote `make`                                |
| `cmake`                     | 4.5.0   | pacote `cmake`                               |
| `git`                       | 2.56.1  | pacote `git`                                 |

`rustc -Vv` → `host: aarch64-linux-android`. O build é **nativo**: o alvo host já é o alvo
Android, então **não** há `--target`, NDK nem rustup no caminho. O pacote
`rust-std-aarch64-linux-android` fornece a stdlib do host e é obrigatório.

## Instalar numa instalação nova do Termux

```sh
pkg install rust rust-std-aarch64-linux-android binutils clang make cmake git
```

> **`pkg` não roda como root** (`Cannot run 'pkg' command as root`). Instalar os pacotes como o
> usuário do Termux (`u0_a129`), dentro do app Termux — não via `adb shell su -c`.

## Build nativo

```sh
cd ~/aichat                 # onde o repo foi clonado
termux-wake-lock            # mantém a CPU acordada durante o build
cargo build --release
termux-wake-unlock
```

- ~24 min no S12Plus (medido em M1). Sem `--target`: `rustc` já é `aarch64-linux-android`.
- O binário sai em `target/release/aichat`.
- Sem `termux-wake-lock`, o build morre quando a tela apaga (CPU suspensa). Custa bateria.
- `termux-wake-unlock` sempre ao terminar, inclusive em falha.

## Instalar o binário no `$PATH` (opcional)

```sh
install -Dm755 target/release/aichat "$PREFIX/bin/aichat"
```

`$PREFIX/bin` pertence ao usuário do Termux, então isso roda sem root, dentro do app Termux.

## `adb push` (fluxo alternativo: cross-compile no Windows)

O fluxo primário é o build nativo acima. Se preferir compilar no Windows com o NDK e empurrar o
binário:

```powershell
adb push target\aarch64-linux-android\release\aichat /data/local/tmp/aichat
adb shell "su -c 'install -Dm755 /data/local/tmp/aichat /data/data/com.termux/files/usr/bin/aichat'"
```

Este caminho cross-compile com NDK **não foi validado** neste fork (M1 e o build final usam o
nativo). Usar só se o build nativo for inviável; o binário precisa ser `aarch64-linux-android`
com libc bionic.

## Config no tablet

O `config.yaml` vive em `$HOME/.config/aichat/config.yaml` (o crate `dirs` resolve para
`$HOME/.config` no Termux). A chave DeepSeek fica **neste arquivo do tablet**, nunca no repo.

```yaml
model: deepseek:deepseek-chat

clients:
  - type: deepseek
    api_key: sk-...            # ou export DEEPSEEK_API_KEY
```

- `$HOME` deve ser `/data/data/com.termux/files/home` ao rodar via `su`.
- Executar aichat como **root** (`su -c`) para ter DNS/resolução de `api.deepseek.com`;
  `su 10129` (usuário Termux) perde DNS.

## Roteiro de teste (gate E do M4)

Rodar no tablet, em execução real, na ordem:

1. **Smoke**: `aichat --list-models` lista `deepseek:*` (verificar `type: deepseek` registrado).
2. **Turno completo com tool** (aceite da 4.8): um prompt de agente que dispare uma tool
   read-only (`fs_list`/`fs_read`) e feche a resposta — confirma DeepSeek real + function calling.
3. **Gate de permissão**: em `approval_mode: auto`, uma tool `shell`/`fs_write` deve pedir `y/a/n`;
   `y` executa, `n` devolve `denied by user` e o turno continua.
4. **Interrupt/kill (regressão do M1)**: `shell` com `sleep 60`, Ctrl+C, prompt limpo e
   `pgrep -f` sem órfão. Já PASSou em M1; repetir para fechar o M4.
5. **Não-TTY**: `echo '...' | aichat` com `auto` não pode pendurar esperando aprovação (degrada
   para `denied by user`).

## Roteiro de teste (gate E do M5) — 5.15

Rodado em 2026-12-27 no S12Plus (PTY real via tmux, viewport 100×30), binário novo instalado em
`$PREFIX/bin/aichat`. Build nativo `cargo build --release` em 27m09s, exit 0, 11,070,424 bytes
(`ratatui` 0.30.2 + `crossterm` 0.29 baixados e compilados no Termux — sem fallback).

Resultados:

1. **Boas vindas + status inline**: corvo, dicas e `deepseek:deepseek-chat · auto · … · inline`.
2. **CPU em idle**: 0 ticks de CPU em 5s, inline e em tela cheia (`/proc/<pid>/stat`).
3. **Ctrl+T**: alterna para tela cheia (`… · fullscreen`, input e status no rodapé) e volta.
4. **Aprovação em tela cheia**: TUI suspende (sai do alternate screen), `⚙ shell: … [Shell]` com
   `y/a/n` no terminal normal; `y` retoma o TUI com o transcript.
5. **Shell ao vivo**: `for i in 1..7; do echo …; sleep 2; done` mostra as últimas linhas durante
   a execução (tela cheia e inline) e o resumo `✓ shell (…, exit 0, 7 lines)` no fim.
6. **Ctrl+O**: alterna o bloco completo (7 → 14 linhas do output) e recolhe.
7. **Ctrl+C em `sleep 60`**: aborta (`Error: Aborted.`) e não deixa `sleep` órfão.

> O `shell` tool rodou com `PREFIX` exportado no ambiente do tmux (como no app Termux);
> `shell_interpreter` resolve `$PREFIX/bin/sh` na ausência de `$SHELL`.

## Roteiro de teste (gate E do M6) — 6.8

Rodado em 2026-12-27 no S12Plus (via `adb shell su -c` + tmux 3.8, viewport 100×30), sobre
`HEAD` do M6 (`target/release/aichat` instalado em `$PREFIX/bin/aichat`, 11,118,072 B). Build
nativo `cargo build --release` em 18m18s, exit 0. `Cargo.lock` normalizado (CRLF→LF) idêntico
ao do dev.

Fixtures de QA (removidas ao final): `~/m6-qa/` com `AGENTS.md` + skill
`.agents/skills/m6-project-demo` (`references/guide.md`, `scripts/check.sh`), mais
`~/.config/aichat/AGENTS.md`, `~/.config/aichat/instructions.md` e `~/.agents/skills/m6-global-demo`.

Resultados:

1. **Cabeçalho**: `context: 2 AGENTS.md, 1 instructions, 2 skills` entre `Welcome to` e as dicas.
2. **`.context`**: lista `AGENTS.md [global]`, `AGENTS.md [ancestor]`, `Instructions [global]`
   com path e bytes, as 2 skills (`m6-project-demo [project]`, `m6-global-demo [global]`) com
   descrição curta, e `total: 202 chars`.
3. **Turno real com tool `skill`** (DeepSeek `deepseek-chat`, `approval_mode: auto`):
   `→ skill "{"name":"m6-project-demo"}" [ReadOnly]` → `✓ skill (0.03s, 1 line)`; resposta com
   `M6-SKILL-OK-7319` e `references/guide.md` + `scripts/check.sh` (AC-1/4/5/11).
4. **`--no-context`**: sem linha de contexto no cabeçalho; `.context` → `context load is
   disabled`.
5. **Pipe (non-TTY)**: turno real com o bloco de contexto (skill carregada, frase exata na
   saída); stdout sem linha de contexto (AC-12). `--dry-run` imprime só o texto do usuário.

## Alternativas descartadas: Claude Code / Copilot CLI no Termux

Nenhum dos dois CLIs oficiais roda no Termux sem workaround: os dois distribuem binário nativo
ligado a **glibc**, e Termux é bionic (`process.platform` = `android`, kernel rejeita ELF glibc
com `unexpected e_type: 2`). Checado em 2026-12-27 nos issues públicos.

| CLI | Quebra | Último estado que funciona no Termux |
| --- | --- | --- |
| Claude Code | desde **v2.1.113**: binário nativo glibc, sem fallback JS (`anthropics/claude-code#50270`) | **v2.1.112** (JS): `npm i -g @anthropic-ai/claude-code@2.1.112` |
| Copilot CLI | desde **v1.0.48**: addon Rust `runtime.node` contra glibc (`github/copilot-cli#3333`) | **v1.0.45** com patches de `pty.node`/`rg`; v1.0.105 via loader glibc |

Workaround comum (exige refazer a cada update): `pkg install glibc-repo glibc-runner` e lançar o
pacote oficial `linux-arm64` pelo loader
`$PREFIX/glibc/lib/ld-linux-aarch64.so.1 --library-path $PREFIX/glibc/lib <bin> "$@"`.
No Claude Code isso ainda quebra os shims `grep`/`find` do Bash tool (exit 127;
`anthropics/claude-code#119223`). `proot-distro` roda, mas é lento demais para uso interativo
(`anthropics/claude-code#50270`; crash `uv__io_poll` no Copilot: `github/copilot-cli#1002`).
`gh copilot` também falha sem o loader (`github/copilot-cli#1257`).

Motivos de descarte neste fork:

1. **Contra o alvo:** Node + binário grande + centenas de filhos em tablet fraco (S12Plus,
   ~2.4 GiB livres) → lentidão e OOM/signal 9 (relatos em `github/copilot-cli#2816`).
2. **Fragilidade:** loader glibc, pacote de plataforma e launcher precisam ser refeitos a cada
   update dos CLIs.
3. **Já resolvido aqui:** este fork é binário Rust nativo bionic, sem runtime externo.

Uso permitido: **referência de UX/comportamento** (como o upstream `sigoden/aichat`). No tablet,
o runtime é este binário.

## Gotchas que quebram suposições de Linux comum

| Suposição                     | Realidade no Termux                                        |
| ----------------------------- | ---------------------------------------------------------- |
| `/bin/sh` existe              | Não. Shell em `$SHELL` ou `$PREFIX/bin/sh` (`dash`)        |
| `/tmp` existe                 | Não. `$TMPDIR` = `$PREFIX/tmp`                             |
| `pkg` roda como root          | Não. Só como usuário Termux (`u0_a129`)                    |
| DNS como `su 10129`           | Perde DNS. Rodar aichat como root (`su -c`)                |
| Android 12+ phantom limit     | Este aparelho é Android 10 — não se aplica                 |
| `#!/usr/bin/env bash`         | `termux-exec` reescreve shebang; caminho absoluto não existe |
| Build com tela apagada        | CPU suspensa; usar `termux-wake-lock`                      |
