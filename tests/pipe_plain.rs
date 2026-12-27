use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

fn config_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aichat-pipe-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("config.example.yaml");
    fs::copy(example, dir.join("config.yaml")).unwrap();
    dir
}

#[test]
fn execute_in_pipe_emits_plain_text_without_status_or_ansi() {
    let dir = config_dir("execute");
    let mut child = Command::new(env!("CARGO_BIN_EXE_aichat"))
        .args(["--dry-run", "--execute"])
        .env("AICHAT_CONFIG_DIR", &dir)
        .env_remove("DEEPSEEK_API_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"echo hello\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let _ = fs::remove_dir_all(&dir);

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "exit {:?}\nstdout: {stdout}\nstderr: {stderr}",
        output.status
    );
    assert!(stdout.contains("echo hello"), "stdout: {stdout:?}");
    assert!(
        !stdout.contains('\x1b'),
        "pipe output must not contain ANSI escapes: {stdout:?}"
    );
    assert!(
        !stdout.contains("→") && !stdout.contains("· auto ·"),
        "pipe output must not contain TUI status lines: {stdout:?}"
    );
}
