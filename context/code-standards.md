# Code Standards

Regras de implementação para o fork. O agente deve seguir isto em toda sessão, sem exceção. O
objetivo é evitar deriva de padrão entre sessões e manter o rebase sobre `upstream/main` viável.

## Mentalidade de engenharia

- **Pense antes de implementar** — entenda o que está sendo construído e por quê antes da primeira linha.
- **Leia o contexto primeiro** — `AGENTS.md`, `context/architecture.md` e `context/project-overview.md` antes de tocar código.
- **Escopo é sagrado** — só o que o marco atual exige. Nada de refactor de oportunidade.
- **Simples e legível** vence esperto.
- **Uma coisa por vez** — feche um marco antes de abrir o próximo.
- **Toda mudança precisa ser verificável** — teste ou comando concreto, senão está incompleta.

## Skills obrigatórias

A lista completa, com gatilhos e ordem por marco, está em `AGENTS.md` § "Skills e gates de
processo". O resumo operacional:

- **`ponytail`** — todo código. `ultra` em `tool/exec.rs`, `agent.rs` e mudança de dependência.
  Escada: precisa existir? já existe no repo? stdlib resolve? feature nativa? dependência já
  instalada? uma linha? só então código novo.
- **`improve-codebase-architecture`** — antes de M2/M3 e ao mexer na costura de despacho.
- **`security-review`** — obrigatório após M2; `full` quando tocar `shell`, `fs_rm` ou a lógica de
  aprovação.
- **`rust-testing`** — todo teste de processo, sinal, async ou "morre em N segundos".
- **`safe-process-signals`** — toda alteração em `tool/exec.rs`, `kill_tree` ou handler de SIGINT.
- **`termux-environment`** — antes de diagnosticar path/arquitetura no tablet.
- **`background-processes`** — quando um filho morrer com exit 137 / signal 9 no Android.
- **`review`** — fechamento de cada marco.
- **`remember`** — fim de sessão de marco.

Skill não substitui teste: `cargo test` continua sendo o gate final.

## Testes de processo e sinal

Regras herdadas de `rust-testing` (referência *concurrency-daemon-platform-testing*), obrigatórias
no M1:

- **Nunca `sleep` para esperar estado.** Use `Notify`, canal ou contador observável.
- **Timeout externo curto** em volta do teste, com mensagem que imprime o estado atual — sem isso o
  CI pendura.
- **Após cancelar/abortar, continue pollando até a contagem de tarefas/filhos chegar a zero.** É
  isso que prova o kill, não o `wait()` ter retornado.
- Um diretório temporário único por teste; nunca escrever em `$HOME` compartilhado.
- Não usar `--test-threads=1` global para "resolver" isolamento: primeiro recursos únicos por
  processo.
- Teste de kill precisa rodar em processo real (`sh -c 'sleep 30'` / `cmd /C timeout`), não em mock.
- Capturar stdout/stderr do filho que falhou; mascarar se houver segredo no ambiente.

## Restrições do alvo (Android/Termux)

O binário roda em `aarch64-linux-android`, libc **bionic**, hardware fraco. Regras com força de
requisito:

- **Libc:** crate que só compila com glibc está fora. Nada de `openssl` (usar `rustls`, já é o
  caso), nada de `musl` como alvo.
- **Dependências:** nenhuma crate nova que exija NDK, C++ ou build script pesado. Se for
  inevitável: `ponytail ultra`, justificar e medir o custo.
- **Tamanho:** perfil release já é `lto = true`, `strip = true`, `opt-level = "z"`. Toda crate nova
  aumenta o binário — comparar `cargo build --release` antes/depois quando a mudança for de peso.
- **CPU/memória:** sem threads extras além do runtime tokio; nenhum busy-loop novo (poll existente
  é de 25ms); espera longa sempre com `select!`/timeout, nunca spin.
- **Sem conceitos de desktop:** sem `systemd`, sem dbus, sem clipboard. Recurso de plataforma
  indisponível degrada graciosamente via `cfg` (padrão do `arboard`).
- **Paths do Android:** não existe `/bin/sh` nem `/tmp`. Shell vem de `$SHELL` /
  `$PREFIX/bin/sh`; temporários vêm de `$TMPDIR` (`$PREFIX/tmp`). `env::temp_dir()` respeita
  `TMPDIR`, mas o fallback `/tmp` do std quebra — sempre validar antes de usar.
- **Spawn de filhos:** Android 12+ impõe limite de *phantom processes* (~32 no sistema, somando
  todos os apps) e mata filhos em segundo plano. Exit 137 / signal 9 nem sempre é bug nosso:
  confirmar antes de "consertar" o kill.
- **Verificação no dispositivo:** mudança de processo, sinal ou caminho de arquivo só fecha depois
  de testada no tablet (`ps -A`, `pgrep -f`). Windows não reproduz o kill.
- **Sem `no_std`/HAL:** isto é um binário Linux/Android, não firmware. Se aparecer requisito de
  firmware/embarcado real, abrir sessão nova com `architect` + `find-skills`.

## Fronteira com o upstream

- Prefira **arquivo novo** a editar arquivo grande do upstream.
- Hook em arquivo do upstream: poucas linhas, óbvio, sem renomear símbolos existentes.
- Nunca reformatar arquivo do upstream inteiro (gera conflito em todo rebase).
- Nunca remover comportamento existente sem uma decisão registrada em `build-plan.md`.
- `cargo fmt` só nos arquivos tocados; ao final, o repositório inteiro precisa passar `fmt --check`.
- Antes de commitar um marco: `git diff --stat upstream/main...HEAD` e revisar se só os arquivos
  previstos aparecem.

## Rust

- Edição 2021, `rustfmt` padrão, 4 espaços.
- `anyhow::Result` + `bail!` / `with_context` na borda; `thiserror` não é usado neste projeto.
- Sem `unwrap()`/`expect()` fora de testes, `LazyLock` e invariantes óbvias.
- Sem `unsafe`, exceto `pre_exec` do `tokio::process` (documentar com `// SAFETY:`).
- `async fn` só quando há espera real. Processo filho **sempre** via `tokio::process` no caminho de
  tool; `std::process::Command` continua válido em `utils/command.rs` (loader, editor).
- Nunca bloquear a thread do runtime: nada de `std::thread::sleep` em `async`.
- `cfg` explicitamente:

```rust
#[cfg(unix)]
mod imp { /* killpg */ }

#[cfg(windows)]
mod imp { /* taskkill */ }
```

  O código precisa compilar nos três alvos do CI (Linux, macOS, Windows) **e** em
  `aarch64-linux-android`. Se uma API não existe no Android (ou no Windows), isole com `cfg`.
- Novas dependências: justificar, evitar crate com C/NDK (`openssl`, `libsqlite3`, etc.). Preferir o
  que já está no `Cargo.toml`.
- Nomes: módulos e tools `snake_case`; structs/enums `PascalCase`; erros em inglês (mensagem ao
  usuário em inglês, como o upstream).
- Comentários e código em **inglês** (padrão do upstream). Documentação de `context/` em português.

## Organização de módulo

- `ToolCall::eval` é o único ponto de despacho. Nenhum outro lugar executa tool.
- Decisão de permissão vive em `tool/permission.rs`. Nunca espalhar `if approval_mode == ...` por
  tool.
- Tool built-in devolve `Value` serializável; nunca `panic!`.
- Tool externa mantém o contrato atual: argv + JSON em `$1`, saída em `$LLM_OUTPUT`.
- Estado global só onde é inevitável (registro de processos filhos, `AbortSignal`), sempre via
  `parking_lot`, nunca `std::sync::Mutex` dentro de `async`.
- Um módulo por responsabilidade; arquivos acima de ~400 linhas novos devem ser questionados.

## Processos e sinais

- Todo `Command` de tool: `kill_on_drop(true)`.
- Unix: `process_group(0)` e kill via `killpg` — matar só o PID direto deixa netos vivos.
- Windows: `taskkill /PID <pid> /T /F`.
- Escalação fixa: `SIGTERM`, 2s, `SIGKILL`.
- Raw mode do terminal **desligado** enquanto há processo filho rodando.
- Abort nunca pode ser engolido: `Err(aborted)` sobe até `agent_turn`, que encerra o turno.

## Config

- Toda chave nova entra em três lugares: campo no `Config`, `config.example.yaml` e override por
  env (`AICHAT_<CHAVE>` derivado de `get_env_name`).
- Defaults no `impl Default`/`Config::default`, não no call site.
- Config inválida → erro na inicialização, não `unwrap`.
- Estado de runtime de sessão (allowlist de aprovação) fica fora da serialização.

## Testes

- `#[cfg(test)] mod tests` no próprio arquivo.
- Testes de processo/sinal precisam ser cross-platform (helpers com `cfg`).
- Sem teste que dependa de rede real; `http_fetch` testa parsing/limites, não a internet.
- Sem teste de constante trivial. Teste comportamento: matriz de permissão, truncamento, kill,
  limite de steps.
- `rand` e `pretty_assertions` já estão em `dev-dependencies`.

## Qualidade obrigatória (igual ao CI)

```bash
cargo fmt --all --check
cargo clippy --all --all-targets -- -D warnings
cargo test --all
```

`RUSTFLAGS=--deny warnings` está ativo no CI: warning é falha.

Gates de processo, além do CI: `security-review` (obrigatório em M2, `full` na lógica de
aprovação) e `review` no fechamento de cada marco. Testes de processo seguem `rust-testing`
(`concurrency-daemon-platform-testing`). Ver `AGENTS.md` § "Skills e gates de processo".

## Terminal

- Cor só via `nu-ansi-term` (helpers `color_text`/`dimmed_text`) ou tokens de `ui-tokens.md`.
- Nada de ANSI cru em string de lógica; só em camada de render.
- Toda saída de tool passa por truncamento antes de ir para o modelo.
- `IS_STDOUT_TERMINAL == false` deve continuar funcionando (pipe, `--serve`, script).
