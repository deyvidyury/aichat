# Library Docs

Padrões de uso das bibliotecas neste projeto. Leia a seção relevante antes de implementar. A ordem
de autoridade é:

```
AGENTS.md (skills obrigatórias) → documentação oficial da crate → este arquivo (regras do projeto) → conhecimento geral
```

Não há MCP server configurado para este repositório. Para comportamento de API, prefira ler o
código existente em `src/` antes de assumir — o fork é a fonte da verdade.

---

## `tokio` — runtime, sinal, tempo

Features atuais: `rt`, `time`, `macros`, `signal`, `rt-multi-thread`. **Adicionar `process`** no M1.

### Loop principal

```rust
#[tokio::main]
async fn main() -> Result<()> { /* ... */ }
```

### Sinal

```rust
tokio::spawn(async move {
    loop {
        if tokio::signal::ctrl_c().await.is_ok() {
            abort_signal.set_ctrlc();
            registry.kill_all();
        }
    }
});
```

- Um único handler de SIGINT no `main`. O REPL e o `render/stream.rs` continuam tratando Ctrl+C
  como *key event* (crossterm) — são caminhos complementares, não concorrentes: raw mode ON durante
  stream, OFF durante execução de tool.
- Não usar `tokio::signal::ctrl_c()` dentro de loop de render (cria handlers duplicados no Windows).

### Espera de abort em `select!`

Padrão existente em `client/common.rs`:

```rust
tokio::select! {
    ret = do_work() => { /* ... */ }
    _ = wait_abort_signal(&abort_signal) => Ok(()),
}
```

`wait_abort_signal` faz poll de 25ms. Para espera longa, isso é aceitável (barato); para espera
curta, use timeout explícito.

---

## `tokio::process` + `libc` — processo abortável (M1)

Base de `src/tool/exec.rs`. Regras:

```rust
#[cfg(unix)]
fn process_group(cmd: &mut tokio::process::Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

let mut cmd = tokio::process::Command::new(name);
cmd.args(args)
    .envs(envs)
    .kill_on_drop(true);
#[cfg(unix)]
process_group(&mut cmd);

let mut child = cmd.spawn().context("Failed to spawn tool")?;
registry.insert(child.id());
let status = child.wait().await?;
registry.remove();
```

- **Sempre** `kill_on_drop(true)`; sem isso, `?` precoce deixa processo órfão.
- `process_group(0)` no Unix cria grupo próprio: `sh -c 'sleep 30 & wait'` fica no mesmo grupo e o
  `killpg` pega os netos.
- `child.id()` é `Option<u32>`; registrar só quando `Some`.
- Kill:

```rust
#[cfg(unix)]
unsafe {
    // SAFETY: signaling a process group we created; ignore ESRCH.
    libc::killpg(pid as i32, libc::SIGTERM);
}
// aguarda até 2s com timeout; se ainda vivo:
#[cfg(unix)]
unsafe { libc::killpg(pid as i32, libc::SIGKILL); }
```

- Windows: `taskkill /PID <pid> /T /F` via `std::process::Command`, ignorando erro de processo já
  morto. Não use `Job Objects` (dependência extra, sem ganho aqui).
- `libc` só em `[target.'cfg(unix)'.dependencies]`.
- Nunca `child.kill()` isolado como solução final: mata só o PID direto.

---

## `crossterm` 0.29 — terminal

Em uso em `utils/abort_signal.rs`, `render/stream.rs`, `utils/spinner.rs`, `repl/line.rs`
(editor inline), `repl/fullscreen.rs` (loop da tela cheia, feature `event-stream`) e `tui/sink.rs`
(bloco live). `ratatui` 0.30 usa o crossterm 0.29 como backend.

### Leitura de tecla única

```rust
use crossterm::event::{self, Event, KeyCode, KeyModifiers};

if event::poll(Duration::from_millis(25))? {
    if let Event::Key(key) = event::read()? {
        match key.code { /* ... */ }
    }
}
```

Usado por `poll_abort_signal` e `read_single_key`. É o mecanismo do prompt de aprovação (`y/a/n`).

### Raw mode

```rust
terminal::enable_raw_mode()?;   // editor inline, tela cheia e stream de markdown
terminal::disable_raw_mode()?;  // antes de executar tool / aprovação
```

- **Regra dura**: raw mode desligado enquanto houver `Command` rodando, senão Ctrl+C não vira SIGINT.
- Todo `enable_raw_mode` tem guard (`Drop`) que restaura raw, bracketed paste e cursor, inclusive
  em erro (`repl/line.rs::RawMode`, `tui/fullscreen.rs::TerminalSession`,
  `render/stream.rs::markdown_stream`).
- Não usar `enable_raw_mode` no prompt de aprovação.

### Cursor/scroll

`queue!(writer, cursor::MoveTo(0, row), terminal::Clear(...))` é usado pelo render incremental.
Movimento de cursor fora de `render/stream.rs` só nos donos listados em `ui-rules.md` §
"Movimento e animação" (editor, bloco live inline, tela cheia). O `KeyAction` da tela cheia ignora
Ctrl+T/Ctrl+O enquanto um turno roda; só Esc/Ctrl+C abortam.

---

## `reedline` 0.40 — removido no M5

`reedline` saiu do `Cargo.toml`/`Cargo.lock` na tarefa 5.6. O editor de linha é próprio
(`src/tui/editor/` + `src/repl/line.rs`): buffer, vi/emacs (`keybindings`), histórico em
`~/.config/aichat/history.txt` (0600), completion e bracketed paste. O prompt esquerdo/direito
continua vindo dos templates do YAML (`left_prompt`, `right_prompt`).

---

## `reqwest` 0.12 + `reqwest-eventsource` 0.6

- `rustls-tls` + `rustls-tls-native-roots`: **não** usar OpenSSL (evita problema de build no Termux).
- Streaming:

```rust
let mut es = builder.eventsource()?;
while let Some(event) = es.next().await { /* ... */ }
```

  `Event::Open`, `Event::Message`, `EventSourceError::StreamEnded` são normais. Em
  `InvalidStatusCode`, ler o body e usar `catch_error`.

- Timeout de conexão vem de `ClientConfig::extra.connect_timeout` (default 10s). Não adicionar
  timeout de resposta global: modelo em hardware fraco pode demorar.
- `http_fetch` (M2) reutiliza o client builder existente; respeitar `proxy` do config.

---

## `clap` 4.4 (derive) — CLI

```rust
#[derive(Debug, Parser)]
pub struct Cli {
    /* ... */
    #[clap(long, value_name = "MODE", value_enum)]
    pub approval_mode: Option<ApprovalMode>,
}
```

- `ApprovalMode` com `#[derive(ValueEnum)]` e `#[value(rename_all = "lower")]`.
- Flag nova não pode quebrar `--help`/completions geradas em `scripts/completions/`.

---

## `serde` + `serde_yaml` — config

Padrão do projeto (`Config`):

- `#[serde(default)]` em todo campo novo, para config antigo continuar válido.
- Enum de config com `#[serde(rename_all = "lowercase")]`.
- Env override em `Config::load_envs` via `read_env_value` / `read_env_bool`:

```rust
if let Some(v) = read_env_value::<String>(&get_env_name("approval_mode")) {
    // parse para ApprovalMode (aceita só ask/auto/yolo)
}
```

  A chave de env é derivada de `get_env_name("approval_mode")` → `AICHAT_APPROVAL_MODE`.
- `models.yaml` e `config.example.yaml` sempre atualizados junto do struct.

---

## `inquire` 0.7 — input pontual

- Usar somente onde já é usado (revisão de comando, variáveis de agente, confirmação de RAG).
- **Não** usar no prompt de aprovação de tool: `inquire` assume controle do terminal e conflita com
  o fluxo de raw mode/spinner. Use `read_single_key`.
- `Text::new(...).prompt()?` falha em não-TTY; sempre guardar com `IS_STDOUT_TERMINAL` ou usar
  `no_interaction`.

---

## `nu-ansi-term` 0.50 — cor

```rust
color_text(text, Color::Rgb(255, 165, 0));   // destaque
dimmed_text(text);                            // contexto/status
```

- Tokens semânticos em `ui-tokens.md`; não espalhar `Color::Rgb(...)` novo.
- `light_theme: true` troca a paleta em `print_markdown`; status de tool deve seguir o mesmo critério
  (dimmed funciona nos dois temas).

---

## `serde_json` + `indexmap`

- Argumentos de tool chegam como `Value`; validar objeto antes de usar.
- `serde_json::Value` com `preserve_order` está ativo: ordem de keys importa para debug e diff.
- Schema de tool usa `IndexMap` (`JsonSchema`) para manter ordem das propriedades.

---

## Testes (`cargo test`, `cargo nextest`)

Skill instalada: `rust-testing` (`~/.agents/skills/rust-testing`). Antes de escrever teste de
processo, sinal, daemon ou async, ler
`references/concurrency-daemon-platform-testing.md` dessa skill.

Regras curtas (completas em `code-standards.md` § "Testes de processo e sinal"):

- esperar estado com `Notify`/canal/contador, **nunca** `sleep`;
- `tokio::time::timeout` curto em volta do teste, com mensagem que imprime o estado;
- depois do abort, pollar até a contagem de filhos/tarefas zerar — é a prova do kill;
- diretório temporário único por teste; sem tocar `$HOME`;
- `--test-threads=1` global não é solução de isolamento; use recursos únicos por processo e
  `nextest` test-groups para os caros;
- `tokio::test` com `time_pause`/`start_paused` quando o teste depende de tempo, sem dormir de
  verdade.

Não introduzir `rstest`, `proptest`, `mockall` ou `cargo-llvm-cov` por padrão: só se o marco exigir
e depois de `ponytail`. `rand` e `pretty_assertions` já estão em `dev-dependencies`.

## DeepSeek (API)

- Base: `https://api.deepseek.com` (OpenAI-compatible: `POST /chat/completions`).
- Modelos: `deepseek-chat` (64k entrada / 8k saída, function calling) e `deepseek-reasoner`
  (64k / 32k, raciocínio).
- `reasoning_content` é devolvido em `message` (non-stream) e `delta` (stream). `openai.rs` já
  converte para `<think>...</think>`; `strip_think_tag` remove antes de reenviar no histórico.
- Não é preciso client novo: M4 cria `type: deepseek` → `DeepSeekConfig` com default de `api_base` e
  leitura de `DEEPSEEK_API_KEY`, reaproveitando `openai.rs`.
- `models.yaml` já declara `provider: deepseek`; não duplicar entradas.

---

## Termux / Android

- Alvo: `aarch64-linux-android`, libc **bionic** (não musl).
- Build: `pkg install rust rust-std-aarch64-linux-android binutils` e `cargo build --release`
  nativo no tablet. Roteiro completo (fatos do aparelho, `adb push`, teste e gotchas) em
  [`termux-build.md`](termux-build.md).
- Evitar crate com build script que exija NDK não instalado.
- `arboard` já tem `cfg(target_os = "android")` tratado no `Cargo.toml`: clipboard desabilitado.
- Sinais: `SIGTERM`/`SIGKILL` funcionam; `killpg` existe. `libc` do Android expõe as mesmas funções.
- Processos: `ps -A` (não `ps aux`); para checar órfãos use `pgrep -f`.
- Sem `systemd`; a sessão Termux é o supervisor. Não criar daemon.
- Armazenamento compartilhado precisa de `termux-setup-storage` (só para `shell`/`fs_*` fora do
  `$HOME`).

### Fatos que quebram suposições de Linux comum

Skill `termux-environment` e `background-processes` (instaladas em 2026-11-30). Antes de assumir
path ou limite, medir no dispositivo.

| Suposição | Realidade no Termux | Impacto |
| --- | --- | --- |
| `/bin/sh` existe | Não existe. Shell em `$SHELL` ou `$PREFIX/bin/sh` | `detect_shell()` cai em `("/bin/sh", "sh")` quando `$SHELL` está vazio → tool `shell` falha |
| `/tmp` existe | Não existe. `$TMPDIR` = `$PREFIX/tmp` | `env::temp_dir()` respeita `TMPDIR`; sem ela, o fallback `/tmp` do std quebra |
| `#!/usr/bin/env bash` funciona | `termux-exec` reescreve shebangs; caminho absoluto de `/usr/bin/env` não existe | Tool externa precisa de shebang válido ou ser invocada pelo caminho |
| Arquitetura = modelo do aparelho | `uname -m` pode ser `armv8l` (userland 32-bit) | Binário aarch64 não roda; checar `architecture`, não o modelo |
| Todo filho morto = bug nosso | Android 12+ mata filhos em segundo plano (phantom limit ~32) | Exit 137 / signal 9 pode ser o sistema, não o `kill_tree` |
| Tela apagada = nada acontece | CPU suspensa sem wake lock | Build longo precisa de `termux-wake-lock` (custa bateria) |

Diagnóstico: `detect-environment.sh` e `check-process-limits.sh` (read-only) das skills instaladas.
