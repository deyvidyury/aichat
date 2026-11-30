use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    process::ExitStatus,
    sync::LazyLock,
};

use anyhow::Result;
use parking_lot::Mutex;
use tokio::process::Command;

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

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "used by kill_all once it lands (task 1.6)")
)]
pub(crate) fn live_children() -> Vec<u32> {
    let mut pids: Vec<u32> = LIVE_CHILDREN.lock().iter().copied().collect();
    pids.sort_unstable();
    pids
}

/// Runs a child to completion on the tokio runtime.
///
/// `kill_on_drop` means a dropped future cannot leave the process behind.
/// On unix the child leads its own process group, so a signal can reach its
/// descendants too (see `kill_tree`).
// ponytail: real wiring lands in tasks 1.10-1.11 (ToolCall::eval becomes async);
// the expect then goes unfulfilled and fails the build until it is deleted.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "wired into ToolCall::eval when it becomes async (tasks 1.10-1.11)"
    )
)]
pub(crate) async fn run_child<T: AsRef<OsStr>>(
    cmd: &str,
    args: &[T],
    envs: Option<HashMap<String, String>>,
) -> Result<ExitStatus> {
    let mut command = Command::new(cmd);
    command
        .args(args.iter())
        .envs(envs.unwrap_or_default())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn()?;
    let _guard = child.id().map(ChildGuard::new);
    Ok(child.wait().await?)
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
}
