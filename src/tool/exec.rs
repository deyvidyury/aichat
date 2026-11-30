use std::{collections::HashMap, ffi::OsStr, process::ExitStatus};

use anyhow::Result;
use tokio::process::Command;

/// Runs a child to completion on the tokio runtime.
///
/// `kill_on_drop` means a dropped future cannot leave the process behind.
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
    let mut child = Command::new(cmd)
        .args(args.iter())
        .envs(envs.unwrap_or_default())
        .kill_on_drop(true)
        .spawn()?;
    Ok(child.wait().await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_script(script: &str) -> (&'static str, Vec<String>) {
        if cfg!(windows) {
            ("cmd.exe", vec!["/C".to_string(), script.to_string()])
        } else {
            ("sh", vec!["-c".to_string(), script.to_string()])
        }
    }

    #[tokio::test]
    async fn run_child_reports_exit_code() {
        let (cmd, args) = run_script("exit 3");
        let status = run_child(cmd, &args, None).await.unwrap();
        assert_eq!(status.code(), Some(3));
    }

    #[tokio::test]
    async fn run_child_passes_envs() {
        let script = if cfg!(windows) {
            r#"if "%AICHAT_TEST_ENV%"=="ok" (exit 0) else (exit 1)"#
        } else {
            r#"test "$AICHAT_TEST_ENV" = ok"#
        };
        let (cmd, args) = run_script(script);
        let envs = HashMap::from([("AICHAT_TEST_ENV".to_string(), "ok".to_string())]);
        let status = run_child(cmd, &args, Some(envs)).await.unwrap();
        assert!(status.success(), "env not propagated, got {status:?}");
    }
}
