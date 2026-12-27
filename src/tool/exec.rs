use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsStr,
    process::ExitStatus,
    sync::LazyLock,
    time::Duration,
};

#[cfg(windows)]
use anyhow::bail;
use anyhow::Result;
use parking_lot::Mutex;
use std::process::Stdio;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::mpsc;

use crate::tui::sink;
use crate::utils::{is_secret_env_name, secret_env_names, AbortSignal};

static LIVE_CHILDREN: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(Default::default);

/// Registers a child while it runs and unregisters it on drop, including abort.
struct ChildGuard(u32);

impl ChildGuard {
    fn new(pid: u32) -> Self {
        LIVE_CHILDREN.lock().insert(pid);
        Self(pid)
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        LIVE_CHILDREN.lock().remove(&self.0);
    }
}

pub(crate) fn live_children() -> Vec<u32> {
    let mut pids: Vec<u32> = LIVE_CHILDREN.lock().iter().copied().collect();
    pids.sort_unstable();
    pids
}

/// Builds a child command with the abort guarantees shared by every tool
/// runner: `kill_on_drop`, and on unix a dedicated process group.
fn base_command<T: AsRef<OsStr>>(
    cmd: &str,
    args: &[T],
    envs: Option<HashMap<String, String>>,
) -> Command {
    let mut command = Command::new(cmd);
    let envs = envs.unwrap_or_default();
    command.args(args.iter()).envs(&envs).kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    strip_secret_env(&mut command, &envs);
    command
}

/// Removes secret-bearing env vars so a tool cannot read the provider API
/// keys the parent uses. Covers both the inherited environment and explicit
/// overrides.
fn strip_secret_env(command: &mut Command, overrides: &HashMap<String, String>) {
    let mut names = secret_env_names();
    names.extend(
        overrides
            .keys()
            .filter(|name| is_secret_env_name(name))
            .cloned(),
    );
    for name in names {
        command.env_remove(name);
    }
}

/// Runs a child to completion on the tokio runtime.
///
/// `kill_on_drop` means a dropped future cannot leave the process behind.
/// On unix the child leads its own process group, so a signal can reach its
/// descendants too (see `kill_tree`).
pub(crate) async fn run_child<T: AsRef<OsStr>>(
    cmd: &str,
    args: &[T],
    envs: Option<HashMap<String, String>>,
) -> Result<ExitStatus> {
    let mut child = base_command(cmd, args, envs).spawn()?;
    let _guard = child.id().map(ChildGuard::new);
    Ok(child.wait().await?)
}

/// Captured output of a child process that has run to completion.
pub(crate) struct ChildOutput {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Last lines of a running child shown live on the terminal.
const LIVE_LINES: usize = 5;
/// Minimum interval between live repaints.
const LIVE_FLUSH: Duration = Duration::from_millis(50);
/// A partial line longer than this is sent to the live block early so a
/// child printing without newlines cannot buffer unbounded text for display.
const MAX_LIVE_LINE: usize = 1024;

/// Owns the reader and live-pump tasks. If the capture future is dropped
/// (abort), the tasks are aborted and the live block is erased; the child
/// itself is killed by `kill_on_drop` when its handle drops.
struct ReaderTasks {
    pump: Option<tokio::task::JoinHandle<()>>,
    stdout: Option<tokio::task::JoinHandle<Vec<u8>>>,
    stderr: Option<tokio::task::JoinHandle<Vec<u8>>>,
}

impl Drop for ReaderTasks {
    fn drop(&mut self) {
        let unfinished = self.pump.is_some() || self.stdout.is_some() || self.stderr.is_some();
        if let Some(task) = self.pump.take() {
            task.abort();
        }
        if let Some(task) = self.stdout.take() {
            task.abort();
        }
        if let Some(task) = self.stderr.take() {
            task.abort();
        }
        if unfinished {
            sink::clear_live();
        }
    }
}

/// Runs a child to completion, capturing its stdout and stderr, with the same
/// abort guarantees as `run_child`. The last lines of output are streamed to
/// the live block while the child runs; the full bytes stay in `ChildOutput`.
pub(crate) async fn run_child_capture<T: AsRef<OsStr>>(
    cmd: &str,
    args: &[T],
    envs: Option<HashMap<String, String>>,
) -> Result<ChildOutput> {
    let mut command = base_command(cmd, args, envs);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let _guard = child.id().map(ChildGuard::new);
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = mpsc::unbounded_channel();
    let pump = tokio::spawn(pump_live(rx));
    let stdout_tx = tx.clone();
    let stdout_task = tokio::spawn(async move {
        match stdout {
            Some(reader) => tee_stream(reader, stdout_tx).await,
            None => Vec::new(),
        }
    });
    let stderr_task = tokio::spawn(async move {
        match stderr {
            Some(reader) => tee_stream(reader, tx).await,
            None => Vec::new(),
        }
    });
    let mut tasks = ReaderTasks {
        pump: Some(pump),
        stdout: Some(stdout_task),
        stderr: Some(stderr_task),
    };
    let status = child.wait().await?;
    let stdout = match tasks.stdout.take() {
        Some(task) => task.await.unwrap_or_default(),
        None => Vec::new(),
    };
    let stderr = match tasks.stderr.take() {
        Some(task) => task.await.unwrap_or_default(),
        None => Vec::new(),
    };
    if let Some(pump) = tasks.pump.take() {
        let _ = pump.await;
    }
    Ok(ChildOutput {
        status,
        stdout,
        stderr,
    })
}

/// Reads one pipe to EOF: full bytes go to the returned buffer, complete
/// lines go to the live channel. Tokio tasks keep the thread count down,
/// which matters on Android's child process budget.
async fn tee_stream<R: AsyncRead + Unpin>(
    mut reader: R,
    tx: mpsc::UnboundedSender<String>,
) -> Vec<u8> {
    let mut full = Vec::new();
    let mut pending = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        full.extend_from_slice(&chunk[..n]);
        pending.extend_from_slice(&chunk[..n]);
        while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
            let mut line: Vec<u8> = pending.drain(..=pos).collect();
            line.pop();
            let _ = tx.send(line_text(&line));
        }
        if pending.len() > MAX_LIVE_LINE {
            let _ = tx.send(line_text(&pending));
            pending.clear();
        }
    }
    if !pending.is_empty() {
        let _ = tx.send(line_text(&pending));
    }
    full
}

fn line_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .trim_end_matches('\r')
        .to_string()
}

fn push_live(ring: &mut VecDeque<String>, line: String) {
    if ring.len() == LIVE_LINES {
        ring.pop_front();
    }
    ring.push_back(line);
}

/// Keeps the last `LIVE_LINES` lines from both streams and repaints the live
/// block at most once per `LIVE_FLUSH`; the first line is shown immediately.
async fn pump_live(mut rx: mpsc::UnboundedReceiver<String>) {
    let mut ring: VecDeque<String> = VecDeque::with_capacity(LIVE_LINES);
    while let Some(first) = rx.recv().await {
        push_live(&mut ring, first);
        let deadline = tokio::time::Instant::now() + LIVE_FLUSH;
        while let Ok(Some(line)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            push_live(&mut ring, line);
        }
        sink::set_live(ring.iter().cloned().collect());
        if rx.is_closed() && rx.is_empty() {
            break;
        }
    }
    sink::clear_live();
}

#[cfg(unix)]
#[derive(Debug, PartialEq, Eq)]
enum GroupState {
    /// The pid no longer leads or belongs to a live group of ours.
    Gone,
    /// The pid still leads its own group, or the leader is gone but descendants remain.
    Ours,
    /// The pid exists but belongs to some other process group: a recycled pid.
    Foreign,
}

/// Decides whether `pid` still names the group we spawned.
///
/// A pid can be recycled once our group leader exits, so a bare signal would
/// risk hitting an unrelated process.
#[cfg(unix)]
fn group_state(pid: u32) -> GroupState {
    let pid = pid as libc::pid_t;
    // SAFETY: getpgid takes a pid and writes nothing; it only reports the group.
    let pgid = unsafe { libc::getpgid(pid) };
    if pgid == pid {
        return GroupState::Ours;
    }
    let err = std::io::Error::last_os_error();
    if pgid >= 0 {
        return GroupState::Foreign;
    }
    match err.raw_os_error() {
        // Leader exited; descendants keep the group alive, and it is still ours.
        Some(libc::ESRCH) => {
            // SAFETY: signal 0 performs the existence/permission check only.
            if unsafe { libc::kill(-pid, 0) } == 0 {
                GroupState::Ours
            } else if std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
                GroupState::Gone
            } else {
                GroupState::Foreign
            }
        }
        _ => GroupState::Foreign,
    }
}

#[cfg(unix)]
fn signal_group(pid: u32, signal: i32) -> std::io::Result<()> {
    // SAFETY: a negative pid makes kill target the process group led by `pid`,
    // which run_child created for us. Disappearance is reported as ESRCH.
    if unsafe { libc::kill(-(pid as libc::pid_t), signal) } == 0 {
        return Ok(());
    }
    let err = std::io::Error::last_os_error();
    match err.raw_os_error() {
        Some(libc::ESRCH) => Ok(()),
        _ => Err(err),
    }
}

/// Terminates a task's whole process group: SIGTERM, a 2s grace period, then SIGKILL.
///
/// Only groups this process created are signalled; a recycled pid is refused.
#[cfg(unix)]
pub(crate) async fn kill_tree(pid: u32) -> Result<()> {
    match group_state(pid) {
        GroupState::Gone => return Ok(()),
        GroupState::Foreign => {
            warn!("refusing to signal pid {pid}: it is no longer our process group");
            return Ok(());
        }
        GroupState::Ours => {}
    }
    signal_group(pid, libc::SIGTERM)?;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline {
        if group_state(pid) != GroupState::Ours {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    Ok(signal_group(pid, libc::SIGKILL)?)
}

/// Terminates a task's process tree on Windows via `taskkill /T /F`.
///
/// There is no SIGTERM equivalent here, so this is a forced kill. A target
/// that is already gone is not an error: `taskkill` reports it as exit 128.
#[cfg(windows)]
pub(crate) async fn kill_tree(pid: u32) -> Result<()> {
    let output = Command::new("taskkill")
        .arg("/PID")
        .arg(pid.to_string())
        .arg("/T")
        .arg("/F")
        .output()
        .await?;
    if output.status.success() {
        return Ok(());
    }
    // 128 is taskkill's "process not found" exit code, independent of locale.
    if output.status.code() == Some(128) {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    bail!(
        "taskkill /PID {pid} /T /F failed ({}): {}",
        output.status,
        stderr.trim()
    )
}

/// Terminates every live child process tree tracked by `run_child`.
///
/// Best-effort: a single failure is logged and does not stop the remaining
/// children from being killed. The registry empties as each guard drops on
/// its child's exit.
pub(crate) async fn kill_all() {
    for pid in live_children() {
        if let Err(err) = kill_tree(pid).await {
            warn!("failed to kill child {pid}: {err:#}");
        }
    }
}

/// Installs the SIGINT handler: Ctrl+C aborts in-flight work and kills every
/// running tool child. `tokio::signal::ctrl_c()` fires even while the main
/// task is awaiting a child, when crossterm is not polling for keys.
pub(crate) fn install_sigint_handler(abort_signal: AbortSignal) {
    tokio::spawn(async move {
        loop {
            if tokio::signal::ctrl_c().await.is_err() {
                break;
            }
            abort_signal.set_ctrlc();
            kill_all().await;
        }
    });
}

#[cfg(test)]
mod tests {
    use std::{future::Future, time::Duration};

    use tokio::runtime::Runtime;

    use super::*;

    /// Children go to a process-wide registry, so these tests take turns.
    /// The guard stays in the sync test body, never across an await.
    static SPAWN_LOCK: Mutex<()> = Mutex::new(());

    fn block_on(future: impl Future<Output = ()>) {
        Runtime::new().unwrap().block_on(future);
    }

    fn run_script(script: &str) -> (&'static str, Vec<String>) {
        if cfg!(windows) {
            ("cmd.exe", vec!["/C".to_string(), script.to_string()])
        } else {
            ("sh", vec!["-c".to_string(), script.to_string()])
        }
    }

    fn slow_script() -> &'static str {
        if cfg!(windows) {
            // `timeout` refuses redirected stdin, so ping provides the delay.
            "ping -n 3 127.0.0.1 > nul"
        } else {
            "sleep 1"
        }
    }

    /// Polls observable state instead of sleeping a fixed amount.
    async fn poll_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
        let deadline = tokio::time::Instant::now() + timeout;
        while tokio::time::Instant::now() < deadline {
            if done() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        done()
    }

    #[test]
    fn run_child_reports_exit_code() {
        let _serial = SPAWN_LOCK.lock();
        block_on(async {
            let (cmd, args) = run_script("exit 3");
            let status = run_child(cmd, &args, None).await.unwrap();
            assert_eq!(status.code(), Some(3));
        });
    }

    #[test]
    fn run_child_capture_captures_stdout() {
        let _serial = SPAWN_LOCK.lock();
        block_on(async {
            let script = if cfg!(windows) {
                "echo hello"
            } else {
                "printf hello"
            };
            let (cmd, args) = run_script(script);
            let output = run_child_capture(cmd, &args, None).await.unwrap();
            assert!(output.status.success(), "status: {:?}", output.status);
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(stdout.contains("hello"), "stdout was {stdout:?}");
        });
    }

    #[test]
    fn run_child_capture_streams_last_five_lines_live() {
        let _serial = SPAWN_LOCK.lock();
        let _sink = sink::tests_support::TEST_LOCK.blocking_lock();
        block_on(async {
            sink::begin_capture();
            let script = if cfg!(windows) {
                "(for /L %i in (1,1,7) do @echo line %i) & ping -n 2 127.0.0.1 > nul"
            } else {
                "for i in 1 2 3 4 5 6 7; do echo line $i; done; sleep 1"
            };
            let (cmd, args) = run_script(script);
            let running = tokio::spawn(async move { run_child_capture(cmd, &args, None).await });

            let shown = poll_until(Duration::from_secs(5), || {
                let live = sink::live_lines();
                live.len() == LIVE_LINES && live.last().map(String::as_str) == Some("line 7")
            })
            .await;
            let live = sink::live_lines();
            let output = running.await.unwrap().unwrap();
            assert!(shown, "live block never showed the last lines: {live:?}");
            assert_eq!(live, ["line 3", "line 4", "line 5", "line 6", "line 7"]);

            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                stdout.contains("line 1") && stdout.contains("line 7"),
                "full stdout was {stdout:?}"
            );
            assert!(
                sink::live_lines().is_empty(),
                "live block must be cleared when the child ends"
            );
            sink::end_capture();
        });
    }

    #[test]
    fn pump_live_batches_lines_within_the_flush_window() {
        let _sink = sink::tests_support::TEST_LOCK.blocking_lock();
        block_on(async {
            sink::begin_capture();
            sink::LIVE_FLUSHES.store(0, std::sync::atomic::Ordering::SeqCst);
            let (tx, rx) = mpsc::unbounded_channel::<String>();
            for i in 1..=7 {
                tx.send(format!("l{i}")).unwrap();
            }
            drop(tx);

            pump_live(rx).await;

            assert_eq!(
                sink::LIVE_FLUSHES.load(std::sync::atomic::Ordering::SeqCst),
                1,
                "lines within the flush window must batch into one repaint"
            );
            assert!(sink::live_lines().is_empty());
            sink::end_capture();
        });
    }

    #[test]
    fn aborting_run_child_capture_clears_the_live_block() {
        let _serial = SPAWN_LOCK.lock();
        let _sink = sink::tests_support::TEST_LOCK.blocking_lock();
        block_on(async {
            sink::begin_capture();
            let script = if cfg!(windows) {
                "echo one & ping -n 8 127.0.0.1 > nul"
            } else {
                "echo one; sleep 5"
            };
            let (cmd, args) = run_script(script);
            let running = tokio::spawn(async move { run_child_capture(cmd, &args, None).await });

            let shown = poll_until(Duration::from_secs(5), || {
                sink::live_lines().iter().any(|line| line.trim() == "one")
            })
            .await;
            assert!(shown, "live line never arrived: {:?}", sink::live_lines());

            running.abort();
            let aborted = running.await;
            assert!(aborted.is_err(), "the capture task must be cancelled");
            assert!(
                sink::live_lines().is_empty(),
                "abort must clear the live block: {:?}",
                sink::live_lines()
            );
            sink::end_capture();
        });
    }

    #[test]
    fn pump_live_flushes_again_for_later_lines() {
        let _sink = sink::tests_support::TEST_LOCK.blocking_lock();
        block_on(async {
            sink::begin_capture();
            sink::LIVE_FLUSHES.store(0, std::sync::atomic::Ordering::SeqCst);
            let (tx, rx) = mpsc::unbounded_channel::<String>();
            tx.send("early".to_string()).unwrap();
            let sender = tokio::spawn(async move {
                tokio::time::sleep(LIVE_FLUSH * 3).await;
                let _ = tx.send("late".to_string());
            });

            pump_live(rx).await;

            assert_eq!(
                sink::LIVE_FLUSHES.load(std::sync::atomic::Ordering::SeqCst),
                2,
                "a line after the window must trigger a new repaint"
            );
            sender.await.unwrap();
            sink::end_capture();
        });
    }

    #[test]
    fn run_child_passes_envs() {
        let _serial = SPAWN_LOCK.lock();
        block_on(async {
            let script = if cfg!(windows) {
                r#"if "%AICHAT_TEST_ENV%"=="ok" (exit 0) else (exit 1)"#
            } else {
                r#"test "$AICHAT_TEST_ENV" = ok"#
            };
            let (cmd, args) = run_script(script);
            let envs = HashMap::from([("AICHAT_TEST_ENV".to_string(), "ok".to_string())]);
            let status = run_child(cmd, &args, Some(envs)).await.unwrap();
            assert!(status.success(), "env not propagated, got {status:?}");
        });
    }

    #[test]
    fn run_child_strips_secret_env() {
        let _serial = SPAWN_LOCK.lock();
        block_on(async {
            let script = if cfg!(windows) {
                r#"if defined AICHAT_TEST_API_KEY (exit 1) else (exit 0)"#
            } else {
                r#"test -z "$AICHAT_TEST_API_KEY""#
            };
            let (cmd, args) = run_script(script);
            let envs = HashMap::from([(
                "AICHAT_TEST_API_KEY".to_string(),
                "should-not-leak".to_string(),
            )]);
            let status = run_child(cmd, &args, Some(envs)).await.unwrap();
            assert!(
                status.success(),
                "secret env var leaked into child: {status:?}"
            );
        });
    }

    #[cfg(unix)]
    #[test]
    fn run_child_leads_own_process_group() {
        let _serial = SPAWN_LOCK.lock();
        block_on(async {
            let (cmd, args) = run_script(r#"test "$(ps -o pgid= -p $$ | tr -d ' ')" = "$$""#);
            let status = run_child(cmd, &args, None).await.unwrap();
            assert!(
                status.success(),
                "child kept the parent's process group: {status:?}"
            );
        });
    }

    #[test]
    fn registry_tracks_child_until_exit() {
        let _serial = SPAWN_LOCK.lock();
        block_on(async {
            let (cmd, args) = run_script(slow_script());
            let running = tokio::spawn(async move { run_child(cmd, &args, None).await });

            let started = poll_until(Duration::from_secs(5), || live_children().len() == 1).await;
            assert!(started, "child never registered: {:?}", live_children());

            running.await.unwrap().unwrap();

            let cleaned = poll_until(Duration::from_secs(5), || live_children().is_empty()).await;
            assert!(cleaned, "child still registered: {:?}", live_children());
        });
    }

    #[cfg(unix)]
    #[test]
    fn kill_tree_terminates_child_and_grandchildren() {
        let _serial = SPAWN_LOCK.lock();
        block_on(async {
            let running = tokio::spawn(async {
                run_child("sh", &["-c", "sleep 30 & sleep 30 & wait"], None).await
            });
            let registered =
                poll_until(Duration::from_secs(5), || live_children().len() == 1).await;
            assert!(registered, "child never registered");
            let pid = live_children()[0];

            let started = std::time::Instant::now();
            kill_tree(pid).await.unwrap();
            running.await.unwrap().unwrap();

            let elapsed = started.elapsed();
            assert!(
                elapsed < Duration::from_secs(4),
                "kill_tree took {elapsed:?}, expected well under the 2s grace"
            );
            // The grandchildren are reaped by init asynchronously, so poll
            // rather than asserting an exact instant.
            let gone = poll_until(Duration::from_secs(5), || {
                group_state(pid) == GroupState::Gone
            })
            .await;
            assert!(gone, "group survived: {:?}", group_state(pid));
            let cleaned = poll_until(Duration::from_secs(5), || live_children().is_empty()).await;
            assert!(cleaned, "child still registered: {:?}", live_children());
        });
    }

    #[cfg(unix)]
    #[test]
    fn kill_tree_escalates_to_sigkill() {
        let _serial = SPAWN_LOCK.lock();
        block_on(async {
            // The shell ignores TERM, so the group outlives the grace period.
            let running = tokio::spawn(async {
                run_child(
                    "sh",
                    &["-c", r#"trap "" TERM; while :; do sleep 1; done"#],
                    None,
                )
                .await
            });
            let registered =
                poll_until(Duration::from_secs(5), || live_children().len() == 1).await;
            assert!(registered, "child never registered");
            let pid = live_children()[0];

            let started = std::time::Instant::now();
            kill_tree(pid).await.unwrap();
            running.await.unwrap().unwrap();

            let elapsed = started.elapsed();
            assert!(
                elapsed >= Duration::from_secs(2),
                "escalated before the grace period: {elapsed:?}"
            );
            assert!(
                elapsed < Duration::from_secs(5),
                "escalation stuck: {elapsed:?}"
            );
            let gone = poll_until(Duration::from_secs(5), || {
                group_state(pid) == GroupState::Gone
            })
            .await;
            assert!(gone, "group survived SIGKILL: {:?}", group_state(pid));
        });
    }

    #[cfg(unix)]
    #[test]
    fn kill_tree_refuses_pid_outside_our_group() {
        let _serial = SPAWN_LOCK.lock();
        // A plain std child stays in the parent's group, so its pid does not
        // lead a group of ours: the shape of a recycled pid.
        let mut outsider = std::process::Command::new("sleep")
            .arg("5")
            .spawn()
            .unwrap();
        let pid = outsider.id();
        assert_eq!(group_state(pid), GroupState::Foreign);

        block_on(async { kill_tree(pid).await.unwrap() });

        let survived = outsider.try_wait().unwrap().is_none();
        let _ = outsider.kill();
        let _ = outsider.wait();
        assert!(survived, "kill_tree signalled a process it did not own");
    }

    #[cfg(windows)]
    #[test]
    fn kill_tree_terminates_child() {
        let _serial = SPAWN_LOCK.lock();
        block_on(async {
            let (cmd, args) = run_script("ping -n 30 127.0.0.1 > nul");
            let running = tokio::spawn(async move { run_child(cmd, &args, None).await });
            let registered =
                poll_until(Duration::from_secs(5), || live_children().len() == 1).await;
            assert!(registered, "child never registered: {:?}", live_children());
            let pid = live_children()[0];

            let started = std::time::Instant::now();
            kill_tree(pid).await.unwrap();
            running.await.unwrap().unwrap();

            assert!(
                started.elapsed() < Duration::from_secs(5),
                "kill_tree took {:?}",
                started.elapsed()
            );
            let cleaned = poll_until(Duration::from_secs(5), || live_children().is_empty()).await;
            assert!(cleaned, "child still registered: {:?}", live_children());
        });
    }

    #[cfg(windows)]
    #[test]
    fn kill_tree_ignores_missing_pid() {
        let _serial = SPAWN_LOCK.lock();
        block_on(async {
            // 0xFFFFFFFF is not a valid Windows pid; taskkill reports it as
            // "not found" (exit 128), which kill_tree must treat as success.
            kill_tree(u32::MAX).await.unwrap();
        });
    }

    #[test]
    fn kill_all_terminates_every_child() {
        let _serial = SPAWN_LOCK.lock();
        block_on(async {
            let long_script = if cfg!(windows) {
                "ping -n 30 127.0.0.1 > nul"
            } else {
                "sleep 30"
            };
            let (cmd, args) = run_script(long_script);
            let a = tokio::spawn(async move { run_child(cmd, &args, None).await });
            let (cmd, args) = run_script(long_script);
            let b = tokio::spawn(async move { run_child(cmd, &args, None).await });

            let registered =
                poll_until(Duration::from_secs(5), || live_children().len() == 2).await;
            assert!(
                registered,
                "children never registered: {:?}",
                live_children()
            );

            kill_all().await;

            a.await.unwrap().unwrap();
            b.await.unwrap().unwrap();
            let cleaned = poll_until(Duration::from_secs(5), || live_children().is_empty()).await;
            assert!(cleaned, "children still registered: {:?}", live_children());
        });
    }

    #[cfg(unix)]
    #[test]
    fn sigint_handler_sets_abort_and_kills_children() {
        let _serial = SPAWN_LOCK.lock();
        block_on(async {
            let abort = crate::utils::create_abort_signal();
            // Constructing ctrl_c() installs tokio's OS signal handler, so the
            // raise below cannot fall through to the default action and kill
            // this test process. The future is dropped; the handler stays.
            let _prewarm = tokio::signal::ctrl_c();
            install_sigint_handler(abort.clone());

            let (cmd, args) = run_script("sleep 30");
            let child = tokio::spawn(async move { run_child(cmd, &args, None).await });
            let registered =
                poll_until(Duration::from_secs(5), || live_children().len() == 1).await;
            assert!(registered, "child never registered: {:?}", live_children());

            // SAFETY: SIGINT is a valid signal; it triggers the tokio handler.
            unsafe { libc::raise(libc::SIGINT) };

            let aborted = poll_until(Duration::from_secs(5), || abort.aborted_ctrlc()).await;
            assert!(aborted, "abort flag never set after SIGINT");

            child.await.unwrap().unwrap();
            let cleaned = poll_until(Duration::from_secs(5), || live_children().is_empty()).await;
            assert!(
                cleaned,
                "child still registered after SIGINT: {:?}",
                live_children()
            );
        });
    }
}
