# Build no Termux + roteiro de teste no tablet

Última atualização: 2026-12-01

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
