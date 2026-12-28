use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};

use crate::config::GlobalConfig;
use crate::function::{FunctionDeclaration, JsonSchema};
use crate::tool::exec::run_child_capture;
use crate::tui::todos::{TodoItem, TodoStatus};
use crate::utils::{resolve_home_dir, safe_join_path};

/// Static JSON declarations of the built-in tools. These are exposed to the
/// model only in agent mode (see `Config::select_functions`); the executors
/// live alongside them and are dispatched by name in `ToolCall::eval`.
static DECLARATIONS: LazyLock<Vec<FunctionDeclaration>> = LazyLock::new(|| {
    vec![
        decl(
            "fs_read",
            "Read a file from the local filesystem and return its text content.",
            object_param(
                &[("path", string_param("Path of the file to read."))],
                &["path"],
            ),
        ),
        decl(
            "fs_list",
            "List the entries of a directory.",
            object_param(
                &[("path", string_param("Directory path to list."))],
                &["path"],
            ),
        ),
        decl(
            "fs_search",
            "Recursively search files under a directory for lines matching a regular expression.",
            object_param(
                &[
                    ("path", string_param("Directory to search recursively.")),
                    (
                        "pattern",
                        string_param("Regular expression to match against each line."),
                    ),
                ],
                &["path", "pattern"],
            ),
        ),
        decl(
            "fs_stat",
            "Return filesystem metadata (type, size, permissions, timestamps) for a path.",
            object_param(
                &[("path", string_param("Path to inspect."))],
                &["path"],
            ),
        ),
        decl(
            "fs_write",
            "Write text content to a file, overwriting it if it already exists.",
            object_param(
                &[
                    ("path", string_param("Path of the file to write.")),
                    ("content", string_param("Text content to write to the file.")),
                ],
                &["path", "content"],
            ),
        ),
        decl(
            "fs_edit",
            "Replace the single occurrence of a search string in a file. Fails if the match is not unique.",
            object_param(
                &[
                    ("path", string_param("Path of the file to edit.")),
                    ("search", string_param("Exact text to find, exactly once.")),
                    ("replace", string_param("Text that replaces the found text.")),
                ],
                &["path", "search", "replace"],
            ),
        ),
        decl(
            "fs_rm",
            "Remove a file or directory from the local filesystem.",
            object_param(
                &[("path", string_param("Path to remove."))],
                &["path"],
            ),
        ),
        decl(
            "shell",
            "Run a shell command and return its combined output.",
            object_param(
                &[(
                    "command",
                    string_param("Shell command line to execute."),
                )],
                &["command"],
            ),
        ),
        decl(
            "http_fetch",
            "Fetch an http(s) URL and return the response body as text, truncated to a maximum length.",
            object_param(
                &[
                    ("url", string_param("URL to fetch (http or https only).")),
                    (
                        "max_length",
                        integer_param("Maximum number of bytes to return (default 200000)."),
                    ),
                ],
                &["url"],
            ),
        ),
        decl(
            "todo_write",
            "Replace the session todo list. Pass the complete list of tasks; each item has content and a status of pending, in_progress or done.",
            object_param(
                &[(
                    "todos",
                    array_param(
                        "Complete list of todos.",
                        object_param(
                            &[
                                ("content", string_param("Todo text.")),
                                (
                                    "status",
                                    enum_param("Todo status.", &["pending", "in_progress", "done"]),
                                ),
                            ],
                            &["content", "status"],
                        ),
                    ),
                )],
                &["todos"],
            ),
        ),
        decl(
            "skill",
            "Load the full instructions of a skill listed in the session context. Returns the SKILL.md body and the files under its references/ and scripts/ directories.",
            object_param(
                &[("name", string_param("Name of the skill to load."))],
                &["name"],
            ),
        ),
    ]
});

pub(crate) fn declarations() -> &'static [FunctionDeclaration] {
    &DECLARATIONS
}

/// Shared HTTP client for `http_fetch`, with the same 16s timeout used by the
/// rest of the request layer.
static HTTP_CLIENT: LazyLock<Result<reqwest::Client>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(16))
        .build()
        .map_err(anyhow::Error::from)
});

const DEFAULT_HTTP_FETCH_MAX: usize = 200_000;

/// Runs a built-in tool by name. Returns `None` when `name` is not a built-in,
/// so the caller falls back to an external tool; the permission decision lives
/// in `tool::permission` and is applied by the caller before dispatching.
pub(crate) async fn dispatch(
    name: &str,
    args: &Value,
    config: &GlobalConfig,
) -> Option<Result<Value>> {
    match name {
        "fs_read" => Some(fs_read(args).await),
        "fs_list" => Some(fs_list(args).await),
        "fs_stat" => Some(fs_stat(args).await),
        "fs_search" => Some(fs_search(args).await),
        "fs_write" => Some(fs_write(args).await),
        "fs_edit" => Some(fs_edit(args).await),
        "fs_rm" => Some(fs_rm(args).await),
        "shell" => Some(shell(args).await),
        "http_fetch" => Some(http_fetch(args).await),
        "todo_write" => Some(Ok(todo_write(args))),
        "skill" => Some(Ok(skill(args, config))),
        _ => None,
    }
}

fn skill(args: &Value, config: &GlobalConfig) -> Value {
    let config = config.read();
    if !config.context_load {
        return json!({ "error": "context load is disabled" });
    }
    let Some(name) = args.get("name").and_then(Value::as_str) else {
        return json!({ "error": "skill: expected a string 'name'" });
    };
    let Some(meta) = config.context.find_skill(name) else {
        let available: Vec<&str> = config
            .context
            .skills
            .iter()
            .map(|skill| skill.name.as_str())
            .collect();
        let available = if available.is_empty() {
            "none".to_string()
        } else {
            available.join(", ")
        };
        let name = crate::tui::sanitize::sanitize(name);
        return json!({ "error": format!("unknown skill '{name}' (available: {available})") });
    };
    match meta.load() {
        Ok((content, files)) => json!({
            "name": meta.name,
            "content": content,
            "files": files,
        }),
        Err(err) => json!({ "error": err }),
    }
}

fn todo_write(args: &Value) -> Value {
    match parse_todos(args) {
        Ok(todos) => {
            let count = todos.len();
            crate::tui::todos::replace(todos);
            json!({ "ok": true, "count": count })
        }
        Err(err) => json!({ "error": format!("todo_write: {err}") }),
    }
}

fn parse_todos(args: &Value) -> std::result::Result<Vec<TodoItem>, String> {
    let list = args
        .get("todos")
        .and_then(Value::as_array)
        .ok_or_else(|| "expected a 'todos' array".to_string())?;
    list.iter()
        .enumerate()
        .map(|(idx, item)| {
            let content = item
                .get("content")
                .and_then(Value::as_str)
                .filter(|content| !content.trim().is_empty())
                .ok_or_else(|| format!("item {idx} needs a non-empty string 'content'"))?;
            let status = item
                .get("status")
                .and_then(Value::as_str)
                .and_then(TodoStatus::parse)
                .ok_or_else(|| {
                    format!("item {idx} needs a status of pending, in_progress or done")
                })?;
            Ok(TodoItem {
                content: content.to_string(),
                status,
            })
        })
        .collect()
}

async fn fs_read(args: &Value) -> Result<Value> {
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("fs_read requires a string 'path' argument"))?;
    let path = resolve_tool_path(path)?;
    let content = tokio::fs::read_to_string(&path)
        .await
        .with_context(|| format!("Failed to read '{}'", path.display()))?;
    Ok(json!(content))
}

async fn fs_write(args: &Value) -> Result<Value> {
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("fs_write requires a string 'path' argument"))?;
    let content = args
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("fs_write requires a string 'content' argument"))?;
    let path = resolve_tool_path_for_write(path)?;
    tokio::fs::write(&path, content.as_bytes())
        .await
        .with_context(|| format!("Failed to write '{}'", path.display()))?;
    Ok(json!({
        "bytes_written": content.len(),
    }))
}

async fn fs_edit(args: &Value) -> Result<Value> {
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("fs_edit requires a string 'path' argument"))?;
    let search = args
        .get("search")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("fs_edit requires a string 'search' argument"))?;
    let replace = args
        .get("replace")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("fs_edit requires a string 'replace' argument"))?;
    if search.is_empty() {
        bail!("fs_edit requires a non-empty 'search' string");
    }
    let path = resolve_tool_path(path)?;
    let content = tokio::fs::read_to_string(&path)
        .await
        .with_context(|| format!("Failed to read '{}'", path.display()))?;
    let matches = content.matches(search).count();
    if matches == 0 {
        bail!("fs_edit: search string not found in '{}'", path.display());
    }
    if matches > 1 {
        bail!(
            "fs_edit: search string matches {matches} times in '{}', expected exactly one",
            path.display()
        );
    }
    let edited = content.replacen(search, replace, 1);
    tokio::fs::write(&path, edited.as_bytes())
        .await
        .with_context(|| format!("Failed to write '{}'", path.display()))?;
    Ok(json!({
        "matches": matches,
        "bytes_written": edited.len(),
    }))
}

async fn fs_rm(args: &Value) -> Result<Value> {
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("fs_rm requires a string 'path' argument"))?;
    let path = resolve_tool_path(path)?;
    let meta = tokio::fs::symlink_metadata(&path)
        .await
        .with_context(|| format!("Failed to inspect '{}'", path.display()))?;
    if meta.is_dir() {
        tokio::fs::remove_dir(&path).await.with_context(|| {
            format!(
                "Failed to remove directory '{}' (only empty directories are supported)",
                path.display()
            )
        })?;
        Ok(json!({ "removed": "directory" }))
    } else {
        tokio::fs::remove_file(&path)
            .await
            .with_context(|| format!("Failed to remove '{}'", path.display()))?;
        Ok(json!({ "removed": "file" }))
    }
}

/// Runs an arbitrary shell command and returns its exit code and combined
/// output. Non-zero exit is reported as data, not an error: the model decides
/// how to react to the failure.
async fn shell(args: &Value) -> Result<Value> {
    let command = args
        .get("command")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("shell requires a string 'command' argument"))?;
    if command.trim().is_empty() {
        bail!("shell requires a non-empty 'command' string");
    }
    let (interpreter, flag) = shell_interpreter();
    let output = run_child_capture(&interpreter, &[flag.as_str(), command], None)
        .await
        .with_context(|| format!("Failed to run shell '{interpreter}'"))?;
    Ok(json!({
        "exit_code": output.status.code(),
        "stdout": String::from_utf8_lossy(&output.stdout),
        "stderr": String::from_utf8_lossy(&output.stderr),
    }))
}

/// Resolves the interpreter for the `shell` tool: `$SHELL` on unix, falling
/// back to `$PREFIX/bin/sh` on Android (Termux has no `/bin/sh`) and `/bin/sh`
/// elsewhere; `cmd.exe /C` on Windows.
fn shell_interpreter() -> (String, String) {
    #[cfg(windows)]
    {
        ("cmd.exe".to_string(), "/C".to_string())
    }
    #[cfg(not(windows))]
    {
        if let Ok(shell) = std::env::var("SHELL") {
            if !shell.is_empty() {
                return (shell, "-c".to_string());
            }
        }
        #[cfg(target_os = "android")]
        if let Ok(prefix) = std::env::var("PREFIX") {
            let sh = format!("{prefix}/bin/sh");
            if std::path::Path::new(&sh).exists() {
                return (sh, "-c".to_string());
            }
        }
        ("/bin/sh".to_string(), "-c".to_string())
    }
}

/// Fetches an http(s) URL and returns the body as text, capped at
/// `max_length` bytes (default 200000) to bound memory on the weak device.
async fn http_fetch(args: &Value) -> Result<Value> {
    let url = args
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("http_fetch requires a string 'url' argument"))?;
    let max_length = match args.get("max_length").and_then(Value::as_u64) {
        Some(0) => bail!("http_fetch 'max_length' must be positive"),
        Some(n) => n as usize,
        None => DEFAULT_HTTP_FETCH_MAX,
    };
    let url = validate_http_url(url)?;
    let url_str = url.to_string();
    let client = match &*HTTP_CLIENT {
        Ok(client) => client,
        Err(err) => bail!("{err}"),
    };
    let mut res = client
        .get(url.clone())
        .send()
        .await
        .with_context(|| format!("Failed to fetch '{url_str}'"))?;
    if !res.status().is_success() {
        bail!("http_fetch got HTTP status {}", res.status());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.context("Failed to read response body")? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() >= max_length {
            bytes.truncate(max_length);
            break;
        }
    }
    Ok(json!(String::from_utf8_lossy(&bytes)))
}

/// Validates a URL for `http_fetch`: it must parse and use http or https.
/// Everything else (`file://`, `ftp://`, etc.) is rejected at the boundary.
fn validate_http_url(url: &str) -> Result<reqwest::Url> {
    let parsed = reqwest::Url::parse(url).with_context(|| format!("Invalid URL '{url}'"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        bail!("http_fetch only supports http:// and https:// URLs");
    }
    Ok(parsed)
}

async fn fs_list(args: &Value) -> Result<Value> {
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("fs_list requires a string 'path' argument"))?;
    let path = resolve_tool_path(path)?;
    let mut read_dir = tokio::fs::read_dir(&path)
        .await
        .with_context(|| format!("Failed to list '{}'", path.display()))?;
    let mut entries = Vec::new();
    while let Some(entry) = read_dir
        .next_entry()
        .await
        .with_context(|| format!("Failed to read an entry of '{}'", path.display()))?
    {
        let file_type = entry
            .file_type()
            .await
            .with_context(|| format!("Failed to inspect an entry of '{}'", path.display()))?;
        let kind = if file_type.is_symlink() {
            "symlink"
        } else if file_type.is_dir() {
            "dir"
        } else if file_type.is_file() {
            "file"
        } else {
            "other"
        };
        entries.push((entry.file_name().to_string_lossy().into_owned(), kind));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let value = entries
        .into_iter()
        .map(|(name, kind)| json!({ "name": name, "type": kind }))
        .collect();
    Ok(Value::Array(value))
}

async fn fs_stat(args: &Value) -> Result<Value> {
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("fs_stat requires a string 'path' argument"))?;
    let path = resolve_tool_path(path)?;
    let meta = tokio::fs::symlink_metadata(&path)
        .await
        .with_context(|| format!("Failed to stat '{}'", path.display()))?;
    let file_type = meta.file_type();
    let kind = if file_type.is_symlink() {
        "symlink"
    } else if file_type.is_dir() {
        "dir"
    } else if file_type.is_file() {
        "file"
    } else {
        "other"
    };
    Ok(json!({
        "type": kind,
        "size": meta.len(),
        "permissions": permissions_string(&meta),
        "modified": meta.modified().ok().and_then(to_unix_seconds),
        "created": meta.created().ok().and_then(to_unix_seconds),
        "is_file": file_type.is_file(),
        "is_dir": file_type.is_dir(),
        "is_symlink": file_type.is_symlink(),
    }))
}

fn permissions_string(meta: &std::fs::Metadata) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode();
        let mut out = String::with_capacity(9);
        for (bit, ch) in [
            (0o400, 'r'),
            (0o200, 'w'),
            (0o100, 'x'),
            (0o040, 'r'),
            (0o020, 'w'),
            (0o010, 'x'),
            (0o004, 'r'),
            (0o002, 'w'),
            (0o001, 'x'),
        ] {
            out.push(if mode & bit != 0 { ch } else { '-' });
        }
        out
    }
    #[cfg(not(unix))]
    {
        if meta.permissions().readonly() {
            "readonly".to_string()
        } else {
            "read-write".to_string()
        }
    }
}

fn to_unix_seconds(time: std::time::SystemTime) -> Option<i64> {
    time.duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs() as i64)
}

const MAX_FILE_SIZE: u64 = 1 << 20;
const MAX_MATCHES: usize = 200;
const MAX_LINE_LEN: usize = 200;

async fn fs_search(args: &Value) -> Result<Value> {
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("fs_search requires a string 'path' argument"))?;
    let pattern = args
        .get("pattern")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("fs_search requires a string 'pattern' argument"))?;
    let path = resolve_tool_path(path)?;
    let re = fancy_regex::Regex::new(pattern)
        .with_context(|| format!("Invalid regular expression '{pattern}'"))?;
    let mut matches = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        walk(&path, &re, &mut out);
        out
    })
    .await
    .context("Filesystem search task failed")?;
    matches.sort_by(|a, b| {
        a["path"]
            .as_str()
            .unwrap_or("")
            .cmp(b["path"].as_str().unwrap_or(""))
            .then_with(|| a["line_number"].as_u64().cmp(&b["line_number"].as_u64()))
    });
    Ok(Value::Array(matches))
}

fn walk(dir: &Path, re: &fancy_regex::Regex, out: &mut Vec<Value>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_MATCHES {
            return;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            walk(&entry.path(), re, out);
        } else if file_type.is_file() {
            search_file(&entry.path(), re, out);
        }
    }
}

fn search_file(path: &Path, re: &fancy_regex::Regex, out: &mut Vec<Value>) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if meta.len() > MAX_FILE_SIZE {
        return;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        return;
    };
    for (idx, line) in content.lines().enumerate() {
        if out.len() >= MAX_MATCHES {
            return;
        }
        if !re.is_match(line).unwrap_or(false) {
            continue;
        }
        out.push(json!({
            "path": path.display().to_string(),
            "line": truncate_line(line),
            "line_number": idx + 1,
        }));
    }
}

fn truncate_line(line: &str) -> String {
    if line.chars().count() <= MAX_LINE_LEN {
        line.to_string()
    } else {
        let truncated: String = line.chars().take(MAX_LINE_LEN).collect();
        format!("{truncated}…")
    }
}

/// Returns the canonical roots that bound every tool path: the working
/// directory and (when available) the home directory.
fn tool_roots() -> Result<(PathBuf, Option<PathBuf>)> {
    let cwd = std::env::current_dir()
        .context("No current working directory")?
        .canonicalize()
        .context("Failed to resolve the current working directory")?;
    let home = dirs::home_dir().and_then(|p| p.canonicalize().ok());
    Ok((cwd, home))
}

/// Joins `raw` (after home expansion) against the working directory, rejecting
/// `..` traversal and absolute paths that `safe_join_path` refuses.
fn join_tool_path(raw: &str, cwd: &Path) -> Result<PathBuf> {
    let expanded = resolve_home_dir(raw);
    let path = Path::new(&expanded);
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        safe_join_path(cwd, path)
            .ok_or_else(|| anyhow!("Path escapes the working directory: '{raw}'"))
    }
}

fn within_roots(canonical: &Path, cwd: &Path, home: Option<&Path>) -> bool {
    canonical.starts_with(cwd) || home.map(|h| canonical.starts_with(h)).unwrap_or(false)
}

/// Resolves a tool path to a canonical location within the working directory or
/// the home directory. `..` traversal, absolute paths outside those roots and
/// symlink escapes are all rejected.
fn resolve_tool_path(raw: &str) -> Result<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        bail!("Empty path");
    }
    let (cwd, home) = tool_roots()?;
    let joined = join_tool_path(raw, &cwd)?;
    let canonical = joined
        .canonicalize()
        .with_context(|| format!("Failed to resolve path '{raw}'"))?;
    if !within_roots(&canonical, &cwd, home.as_deref()) {
        bail!("Path '{raw}' is outside the working directory and home directory");
    }
    Ok(canonical)
}

/// Resolves a path for a write target, which may not exist yet. Existing paths
/// (including symlinks) are canonicalized fully so a symlink escape is caught;
/// a new file is resolved through its canonicalized parent directory.
fn resolve_tool_path_for_write(raw: &str) -> Result<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        bail!("Empty path");
    }
    let (cwd, home) = tool_roots()?;
    let joined = join_tool_path(raw, &cwd)?;
    let canonical = if std::fs::symlink_metadata(&joined).is_ok() {
        joined
            .canonicalize()
            .with_context(|| format!("Failed to resolve path '{raw}'"))?
    } else {
        let parent = joined
            .parent()
            .ok_or_else(|| anyhow!("Path '{raw}' has no parent directory"))?;
        let file_name = joined
            .file_name()
            .ok_or_else(|| anyhow!("Path '{raw}' is not a file"))?;
        parent
            .canonicalize()
            .with_context(|| format!("Failed to resolve parent directory of '{raw}'"))?
            .join(file_name)
    };
    if !within_roots(&canonical, &cwd, home.as_deref()) {
        bail!("Path '{raw}' is outside the working directory and home directory");
    }
    Ok(canonical)
}

fn decl(name: &str, description: &str, parameters: JsonSchema) -> FunctionDeclaration {
    FunctionDeclaration {
        name: name.to_string(),
        description: description.to_string(),
        parameters,
        agent: false,
    }
}

fn object_param(properties: &[(&str, JsonSchema)], required: &[&str]) -> JsonSchema {
    JsonSchema {
        type_value: Some("object".to_string()),
        description: None,
        properties: Some(
            properties
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        ),
        items: None,
        any_of: None,
        enum_value: None,
        default: None,
        required: Some(required.iter().map(|s| s.to_string()).collect()),
    }
}

fn string_param(description: &str) -> JsonSchema {
    scalar("string", description)
}

fn integer_param(description: &str) -> JsonSchema {
    scalar("integer", description)
}

fn array_param(description: &str, items: JsonSchema) -> JsonSchema {
    JsonSchema {
        type_value: Some("array".to_string()),
        description: Some(description.to_string()),
        properties: None,
        items: Some(Box::new(items)),
        any_of: None,
        enum_value: None,
        default: None,
        required: None,
    }
}

fn enum_param(description: &str, values: &[&str]) -> JsonSchema {
    JsonSchema {
        type_value: Some("string".to_string()),
        description: Some(description.to_string()),
        properties: None,
        items: None,
        any_of: None,
        enum_value: Some(values.iter().map(|v| v.to_string()).collect()),
        default: None,
        required: None,
    }
}

fn scalar(type_value: &str, description: &str) -> JsonSchema {
    JsonSchema {
        type_value: Some(type_value.to_string()),
        description: Some(description.to_string()),
        properties: None,
        items: None,
        any_of: None,
        enum_value: None,
        default: None,
        required: None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use parking_lot::RwLock;
    use serde_json::json;
    use uuid::Uuid;

    use super::*;
    use crate::config::Config;
    use crate::context::{ContextScope, LoadedContext, SkillMeta};

    fn test_config() -> GlobalConfig {
        Arc::new(RwLock::new(Config::default()))
    }

    /// A unique directory under the working directory, so `resolve_tool_path`
    /// accepts it; removed on drop.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let dir = std::env::current_dir()
                .unwrap()
                .join(format!(".aichat-fs-test-{}", Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, name: &str, content: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, content).unwrap();
            path
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn declarations_cover_all_builtins() {
        let mut declared: Vec<&str> = declarations().iter().map(|d| d.name.as_str()).collect();
        let mut classified: Vec<&str> = super::super::BUILTIN_TOOLS
            .iter()
            .map(|spec| spec.name)
            .collect();
        declared.sort_unstable();
        classified.sort_unstable();
        assert_eq!(declared, classified);
    }

    #[test]
    fn declarations_are_well_formed() {
        assert_eq!(declarations().len(), 11);
        for decl in declarations() {
            assert!(
                !decl.description.is_empty(),
                "{} has empty description",
                decl.name
            );
            assert_eq!(
                decl.parameters.type_value.as_deref(),
                Some("object"),
                "{} parameters must be an object",
                decl.name
            );
            let required = decl.parameters.required.as_deref().unwrap_or(&[]);
            let properties = decl.parameters.properties.as_ref().unwrap();
            for name in required {
                assert!(
                    properties.contains_key(name),
                    "{} declares required property '{}' without a schema",
                    decl.name,
                    name
                );
            }
        }
    }

    #[tokio::test]
    async fn dispatch_routes_fs_read_and_returns_content() {
        let dir = TestDir::new();
        let file = dir.write("hello.txt", "hello world");

        let result = dispatch(
            "fs_read",
            &json!({ "path": file.to_string_lossy() }),
            &test_config(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(result, json!("hello world"));
    }

    #[tokio::test]
    async fn fs_read_resolves_relative_path() {
        let dir = TestDir::new();
        let file = dir.write("note.txt", "relative ok");
        let rel = file.strip_prefix(std::env::current_dir().unwrap()).unwrap();

        let result = fs_read(&json!({ "path": rel.to_string_lossy() }))
            .await
            .unwrap();
        assert_eq!(result, json!("relative ok"));
    }

    #[tokio::test]
    async fn fs_read_rejects_parent_traversal() {
        let err = fs_read(&json!({ "path": "../outside.txt" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("escapes"), "got: {err}");
    }

    #[tokio::test]
    async fn fs_read_rejects_absolute_path_outside_roots() {
        let outside = if cfg!(windows) {
            r"C:\Windows\win.ini"
        } else {
            "/etc/hostname"
        };
        let result = fs_read(&json!({ "path": outside })).await;
        assert!(result.is_err(), "expected rejection, got {result:?}");
    }

    #[tokio::test]
    async fn fs_read_requires_path() {
        let err = fs_read(&json!({})).await.unwrap_err();
        assert!(err.to_string().contains("path"), "got: {err}");
    }

    #[tokio::test]
    async fn dispatch_routes_fs_write_and_overwrites() {
        let dir = TestDir::new();
        let file = dir.write("data.txt", "before");

        let result = dispatch(
            "fs_write",
            &json!({ "path": file.to_string_lossy(), "content": "after" }),
            &test_config(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(result["bytes_written"], 5);
        assert_eq!(fs::read_to_string(&file).unwrap(), "after");
    }

    #[tokio::test]
    async fn fs_write_creates_new_file() {
        let dir = TestDir::new();
        let target = dir.0.join("new.txt");

        let result = fs_write(&json!({ "path": target.to_string_lossy(), "content": "hi" }))
            .await
            .unwrap();
        assert_eq!(result["bytes_written"], 2);
        assert_eq!(fs::read_to_string(&target).unwrap(), "hi");
    }

    #[tokio::test]
    async fn fs_write_requires_path_and_content() {
        let err = fs_write(&json!({ "content": "x" })).await.unwrap_err();
        assert!(err.to_string().contains("path"), "got: {err}");
        let err = fs_write(&json!({ "path": "." })).await.unwrap_err();
        assert!(err.to_string().contains("content"), "got: {err}");
    }

    #[tokio::test]
    async fn fs_write_rejects_parent_traversal() {
        let err = fs_write(&json!({ "path": "../out.txt", "content": "x" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("escapes"), "got: {err}");
    }

    #[tokio::test]
    async fn fs_write_rejects_absolute_path_outside_roots() {
        let outside = if cfg!(windows) {
            r"C:\Windows\aichat-write-test.txt"
        } else {
            "/etc/aichat-write-test.txt"
        };
        let result = fs_write(&json!({ "path": outside, "content": "x" })).await;
        assert!(result.is_err(), "expected rejection, got {result:?}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn fs_write_rejects_symlink_escape() {
        use std::os::unix::fs::symlink;

        let dir = TestDir::new();
        let outside = std::env::temp_dir().join(format!("aichat-escape-{}", Uuid::new_v4()));
        fs::write(&outside, "keep").unwrap();
        let link = dir.0.join("link.txt");
        symlink(&outside, &link).unwrap();

        let err = fs_write(&json!({ "path": link.to_string_lossy(), "content": "evil" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("outside"), "got: {err}");
        assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");

        let _ = fs::remove_file(&outside);
    }

    #[tokio::test]
    async fn dispatch_routes_fs_edit_and_replaces_once() {
        let dir = TestDir::new();
        let file = dir.write("note.txt", "hello world");

        let result = dispatch(
            "fs_edit",
            &json!({ "path": file.to_string_lossy(), "search": "world", "replace": "there" }),
            &test_config(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(result["matches"], 1);
        assert_eq!(fs::read_to_string(&file).unwrap(), "hello there");
    }

    #[tokio::test]
    async fn fs_edit_rejects_multiple_matches() {
        let dir = TestDir::new();
        let file = dir.write("note.txt", "foo foo");

        let err =
            fs_edit(&json!({ "path": file.to_string_lossy(), "search": "foo", "replace": "bar" }))
                .await
                .unwrap_err();
        assert!(err.to_string().contains("2 times"), "got: {err}");
        assert_eq!(fs::read_to_string(&file).unwrap(), "foo foo");
    }

    #[tokio::test]
    async fn fs_edit_rejects_missing_match() {
        let dir = TestDir::new();
        let file = dir.write("note.txt", "hello");

        let err =
            fs_edit(&json!({ "path": file.to_string_lossy(), "search": "zzz", "replace": "x" }))
                .await
                .unwrap_err();
        assert!(err.to_string().contains("not found"), "got: {err}");
    }

    #[tokio::test]
    async fn fs_edit_requires_args() {
        let err = fs_edit(&json!({ "search": "a", "replace": "b" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("path"), "got: {err}");
        let err = fs_edit(&json!({ "path": ".", "replace": "b" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("search"), "got: {err}");
        let err = fs_edit(&json!({ "path": ".", "search": "a" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("replace"), "got: {err}");
        let err = fs_edit(&json!({ "path": ".", "search": "", "replace": "b" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("non-empty"), "got: {err}");
    }

    #[tokio::test]
    async fn fs_edit_rejects_parent_traversal() {
        let err = fs_edit(&json!({ "path": "../out.txt", "search": "a", "replace": "b" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("escapes"), "got: {err}");
    }

    #[tokio::test]
    async fn dispatch_routes_fs_rm_and_removes_file() {
        let dir = TestDir::new();
        let file = dir.write("gone.txt", "bye");

        let result = dispatch(
            "fs_rm",
            &json!({ "path": file.to_string_lossy() }),
            &test_config(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(result["removed"], "file");
        assert!(!file.exists());
    }

    #[tokio::test]
    async fn fs_rm_removes_empty_directory() {
        let dir = TestDir::new();
        let empty = dir.0.join("empty");
        fs::create_dir(&empty).unwrap();

        let result = fs_rm(&json!({ "path": empty.to_string_lossy() }))
            .await
            .unwrap();
        assert_eq!(result["removed"], "directory");
        assert!(!empty.exists());
    }

    #[tokio::test]
    async fn fs_rm_rejects_non_empty_directory() {
        let dir = TestDir::new();
        let populated = dir.0.join("populated");
        fs::create_dir(&populated).unwrap();
        fs::write(populated.join("child.txt"), "x").unwrap();

        let err = fs_rm(&json!({ "path": populated.to_string_lossy() }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("directory"), "got: {err}");
        assert!(populated.exists());
    }

    #[tokio::test]
    async fn fs_rm_requires_path() {
        let err = fs_rm(&json!({})).await.unwrap_err();
        assert!(err.to_string().contains("path"), "got: {err}");
    }

    #[tokio::test]
    async fn fs_rm_rejects_parent_traversal() {
        let err = fs_rm(&json!({ "path": "../outside.txt" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("escapes"), "got: {err}");
    }

    #[tokio::test]
    async fn dispatch_routes_fs_list_and_sorts_entries() {
        let dir = TestDir::new();
        dir.write("b.txt", "b");
        dir.write("a.txt", "a");
        fs::create_dir(dir.0.join("sub")).unwrap();

        let result = dispatch(
            "fs_list",
            &json!({ "path": dir.0.to_string_lossy() }),
            &test_config(),
        )
        .await
        .unwrap()
        .unwrap();
        let entries = result.as_array().unwrap();
        let names: Vec<&str> = entries
            .iter()
            .map(|e| e["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["a.txt", "b.txt", "sub"]);
        let types: Vec<&str> = entries
            .iter()
            .map(|e| e["type"].as_str().unwrap())
            .collect();
        assert_eq!(types, vec!["file", "file", "dir"]);
    }

    #[tokio::test]
    async fn fs_list_requires_path() {
        let err = fs_list(&json!({})).await.unwrap_err();
        assert!(err.to_string().contains("path"), "got: {err}");
    }

    #[tokio::test]
    async fn fs_list_rejects_parent_traversal() {
        let err = fs_list(&json!({ "path": ".." })).await.unwrap_err();
        assert!(err.to_string().contains("escapes"), "got: {err}");
    }

    #[tokio::test]
    async fn fs_list_rejects_file() {
        let dir = TestDir::new();
        let file = dir.write("plain.txt", "x");
        let err = fs_list(&json!({ "path": file.to_string_lossy() }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("list"), "got: {err}");
    }

    #[tokio::test]
    async fn dispatch_routes_fs_stat_and_returns_file_metadata() {
        let dir = TestDir::new();
        let file = dir.write("data.txt", "hello world");

        let result = dispatch(
            "fs_stat",
            &json!({ "path": file.to_string_lossy() }),
            &test_config(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(result["type"], "file");
        assert_eq!(result["size"], 11);
        assert_eq!(result["is_file"], true);
        assert_eq!(result["is_dir"], false);
        assert_eq!(result["is_symlink"], false);
        assert!(result["permissions"].is_string());
        assert!(result["modified"].is_i64());
    }

    #[tokio::test]
    async fn fs_stat_returns_directory_metadata() {
        let dir = TestDir::new();
        fs::create_dir(dir.0.join("nested")).unwrap();

        let result = fs_stat(&json!({ "path": dir.0.join("nested").to_string_lossy() }))
            .await
            .unwrap();
        assert_eq!(result["type"], "dir");
        assert_eq!(result["is_dir"], true);
        assert_eq!(result["is_file"], false);
    }

    #[tokio::test]
    async fn fs_stat_requires_path() {
        let err = fs_stat(&json!({})).await.unwrap_err();
        assert!(err.to_string().contains("path"), "got: {err}");
    }

    #[tokio::test]
    async fn fs_stat_rejects_parent_traversal() {
        let err = fs_stat(&json!({ "path": ".." })).await.unwrap_err();
        assert!(err.to_string().contains("escapes"), "got: {err}");
    }

    #[tokio::test]
    async fn dispatch_routes_fs_search_recursively() {
        let dir = TestDir::new();
        dir.write("a.txt", "foo bar\nbaz\nfoo qux\n");
        fs::create_dir(dir.0.join("sub")).unwrap();
        fs::write(dir.0.join("sub").join("b.txt"), "hello foo world\n").unwrap();

        let result = dispatch(
            "fs_search",
            &json!({ "path": dir.0.to_string_lossy(), "pattern": "foo" }),
            &test_config(),
        )
        .await
        .unwrap()
        .unwrap();
        let matches = result.as_array().unwrap();
        assert_eq!(matches.len(), 3);

        let mut got: Vec<(String, u64, String)> = matches
            .iter()
            .map(|m| {
                (
                    Path::new(m["path"].as_str().unwrap())
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                    m["line_number"].as_u64().unwrap(),
                    m["line"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        got.sort();
        let mut want = vec![
            ("a.txt".to_string(), 1, "foo bar".to_string()),
            ("a.txt".to_string(), 3, "foo qux".to_string()),
            ("b.txt".to_string(), 1, "hello foo world".to_string()),
        ];
        want.sort();
        assert_eq!(got, want);
    }

    #[tokio::test]
    async fn fs_search_requires_path_and_pattern() {
        let err = fs_search(&json!({ "pattern": "x" })).await.unwrap_err();
        assert!(err.to_string().contains("path"), "got: {err}");
        let err = fs_search(&json!({ "path": "." })).await.unwrap_err();
        assert!(err.to_string().contains("pattern"), "got: {err}");
    }

    #[tokio::test]
    async fn fs_search_rejects_invalid_regex() {
        let dir = TestDir::new();
        let err = fs_search(&json!({ "path": dir.0.to_string_lossy(), "pattern": "(" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("regular expression"), "got: {err}");
    }

    #[tokio::test]
    async fn fs_search_rejects_parent_traversal() {
        let err = fs_search(&json!({ "path": "..", "pattern": "x" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("escapes"), "got: {err}");
    }

    #[tokio::test]
    async fn fs_search_skips_non_utf8_files() {
        let dir = TestDir::new();
        fs::write(dir.0.join("bin.dat"), [0xFF, 0xFE, 0x00, 0x01]).unwrap();

        let result = fs_search(&json!({ "path": dir.0.to_string_lossy(), "pattern": ".*" }))
            .await
            .unwrap();
        assert_eq!(result, json!([]));
    }

    #[tokio::test]
    async fn dispatch_returns_none_for_unknown_tool() {
        assert!(dispatch("not_a_builtin", &json!({}), &test_config())
            .await
            .is_none());
    }

    #[tokio::test]
    async fn shell_captures_stdout_and_exit_code() {
        let _lock = crate::tui::sink::tests_support::TEST_LOCK.lock().await;
        let script = if cfg!(windows) {
            "echo hello"
        } else {
            "printf hello"
        };
        let result = shell(&json!({ "command": script })).await.unwrap();
        assert_eq!(result["exit_code"], json!(0));
        assert!(
            result["stdout"].as_str().unwrap().contains("hello"),
            "stdout was {:?}",
            result["stdout"]
        );
    }

    #[tokio::test]
    async fn shell_captures_nonzero_exit_as_data() {
        let _lock = crate::tui::sink::tests_support::TEST_LOCK.lock().await;
        let result = shell(&json!({ "command": "exit 7" })).await.unwrap();
        assert_eq!(result["exit_code"], json!(7));
    }

    #[tokio::test]
    async fn shell_captures_stderr() {
        let _lock = crate::tui::sink::tests_support::TEST_LOCK.lock().await;
        let script = if cfg!(windows) {
            "echo err 1>&2"
        } else {
            "echo err >&2"
        };
        let result = shell(&json!({ "command": script })).await.unwrap();
        assert!(
            result["stderr"].as_str().unwrap().contains("err"),
            "stderr was {:?}",
            result["stderr"]
        );
    }

    #[tokio::test]
    async fn shell_requires_command() {
        let err = shell(&json!({})).await.unwrap_err();
        assert!(err.to_string().contains("command"), "got: {err}");
    }

    #[tokio::test]
    async fn shell_rejects_empty_command() {
        let err = shell(&json!({ "command": "   " })).await.unwrap_err();
        assert!(err.to_string().contains("non-empty"), "got: {err}");
    }

    #[test]
    fn validate_http_url_accepts_http_and_https() {
        assert!(validate_http_url("https://example.com/x").is_ok());
        assert!(validate_http_url("http://example.com/x").is_ok());
    }

    #[test]
    fn validate_http_url_rejects_non_http_schemes() {
        for url in [
            "file:///etc/passwd",
            "ftp://example.com",
            "javascript:alert(1)",
        ] {
            assert!(
                validate_http_url(url).is_err(),
                "expected rejection of {url}"
            );
        }
    }

    #[test]
    fn validate_http_url_rejects_unparseable() {
        assert!(validate_http_url("not a url").is_err());
    }

    #[tokio::test]
    async fn http_fetch_requires_url() {
        let err = http_fetch(&json!({})).await.unwrap_err();
        assert!(err.to_string().contains("url"), "got: {err}");
    }

    #[tokio::test]
    async fn http_fetch_rejects_non_http_url() {
        let err = http_fetch(&json!({ "url": "file:///etc/passwd" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("http"), "got: {err}");
    }

    #[tokio::test]
    async fn http_fetch_rejects_zero_max_length() {
        let err = http_fetch(&json!({ "url": "https://example.com", "max_length": 0 }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("positive"), "got: {err}");
    }

    #[tokio::test]
    async fn http_fetch_reads_body_and_respects_max_length() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let body = "a".repeat(500);
        let served = body.clone();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                loop {
                    match sock.read(&mut buf).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") => break,
                        Ok(_) => {}
                    }
                }
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    served.len(),
                    served
                );
                let _ = sock.write_all(response.as_bytes()).await;
                let _ = sock.flush().await;
            }
        });

        let url = format!("http://{addr}/");
        let result = http_fetch(&json!({ "url": url, "max_length": 10 }))
            .await
            .unwrap();
        assert_eq!(result.as_str().unwrap(), "a".repeat(10).as_str());
    }

    #[test]
    fn todo_write_replaces_the_list_and_reports_count() {
        use crate::tui::todos;
        let _lock = todos::TEST_LOCK.lock().unwrap();
        todos::reset();
        let args = json!({ "todos": [
            { "content": "read spec", "status": "done" },
            { "content": "write code", "status": "in_progress" },
            { "content": "run tests", "status": "pending" },
        ] });
        let result = todo_write(&args);
        assert_eq!(result, json!({ "ok": true, "count": 3 }));
        let items = todos::snapshot();
        assert_eq!(items.len(), 3);
        assert_eq!(items[1].content, "write code");
        assert_eq!(items[1].status, TodoStatus::InProgress);
        assert!(todos::take_dirty(), "first write changes the list");

        let result = todo_write(&args);
        assert_eq!(result, json!({ "ok": true, "count": 3 }));
        assert!(!todos::take_dirty(), "same list is not a change");

        let result = todo_write(&json!({ "todos": [] }));
        assert_eq!(result, json!({ "ok": true, "count": 0 }));
        assert!(todos::snapshot().is_empty());
        todos::reset();
    }

    #[test]
    fn todo_write_rejects_invalid_items_without_touching_the_list() {
        use crate::tui::todos;
        let _lock = todos::TEST_LOCK.lock().unwrap();
        todos::reset();
        let bad_status = todo_write(&json!({ "todos": [{ "content": "x", "status": "blocked" }] }));
        assert!(bad_status["error"]
            .as_str()
            .unwrap()
            .contains("item 0 needs a status"));
        let empty_content =
            todo_write(&json!({ "todos": [{ "content": "  ", "status": "done" }] }));
        assert!(empty_content["error"].as_str().unwrap().contains("content"));
        let missing_list = todo_write(&json!({}));
        assert!(missing_list["error"].as_str().unwrap().contains("todos"));
        assert!(todos::snapshot().is_empty());
        assert!(!todos::take_dirty());
    }

    #[tokio::test]
    async fn dispatch_routes_todo_write_and_returns_json_errors() {
        let args = json!({ "todos": [{ "content": "x", "status": "blocked" }] });
        let result = dispatch("todo_write", &args, &test_config())
            .await
            .unwrap()
            .unwrap();
        assert!(result["error"]
            .as_str()
            .unwrap()
            .contains("item 0 needs a status"));
    }

    fn skill_config(skill: SkillMeta) -> GlobalConfig {
        Arc::new(RwLock::new(Config {
            context: LoadedContext {
                skills: vec![skill],
                ..Default::default()
            },
            ..Default::default()
        }))
    }

    fn demo_skill(dir: &Path) -> SkillMeta {
        SkillMeta {
            name: "demo".to_string(),
            description: "does demo things".to_string(),
            scope: ContextScope::Project,
            dir: dir.to_path_buf(),
        }
    }

    #[tokio::test]
    async fn dispatch_routes_skill_to_body_and_listed_files() {
        let tree = TestDir::new();
        let skill_dir = tree.0.join("demo");
        fs::create_dir_all(skill_dir.join("references").join("sub")).unwrap();
        fs::create_dir_all(skill_dir.join("scripts")).unwrap();
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: demo\ndescription: does demo things\n---\nUse the demo body.\n",
        )
        .unwrap();
        fs::write(skill_dir.join("references").join("guide.md"), "x").unwrap();
        fs::write(
            skill_dir.join("references").join("sub").join("more.md"),
            "x",
        )
        .unwrap();
        fs::write(skill_dir.join("scripts").join("check.sh"), "x").unwrap();
        fs::write(skill_dir.join("notes.txt"), "ignored").unwrap();
        let config = skill_config(demo_skill(&skill_dir));

        let result = dispatch("skill", &json!({ "name": "demo" }), &config)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result["name"], json!("demo"));
        assert_eq!(result["content"], json!("Use the demo body."));
        assert_eq!(
            result["files"],
            json!([
                "references/guide.md",
                "references/sub/more.md",
                "scripts/check.sh"
            ])
        );
    }

    #[tokio::test]
    async fn skill_unknown_name_lists_available_and_never_joins_a_path() {
        let tree = TestDir::new();
        let skill_dir = tree.0.join("demo");
        fs::create_dir_all(&skill_dir).unwrap();
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: demo\ndescription: does demo things\n---\nbody\n",
        )
        .unwrap();
        let config = skill_config(demo_skill(&skill_dir));

        for name in ["nope", "demo/SKILL.md", "../demo"] {
            let result = dispatch("skill", &json!({ "name": name }), &config)
                .await
                .unwrap()
                .unwrap();
            let error = result["error"].as_str().unwrap();
            assert_eq!(
                error,
                format!("unknown skill '{name}' (available: demo)"),
                "got: {error}"
            );
        }
    }

    #[tokio::test]
    async fn skill_reports_disabled_context_load() {
        let tree = TestDir::new();
        let skill_dir = tree.0.join("demo");
        fs::create_dir_all(&skill_dir).unwrap();
        let config = Arc::new(RwLock::new(Config {
            context: LoadedContext {
                skills: vec![demo_skill(&skill_dir)],
                ..Default::default()
            },
            context_load: false,
            ..Default::default()
        }));
        let result = dispatch("skill", &json!({ "name": "demo" }), &config)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(result, json!({ "error": "context load is disabled" }));
    }

    #[tokio::test]
    async fn skill_without_valid_name_returns_json_error() {
        let tree = TestDir::new();
        let skill_dir = tree.0.join("demo");
        fs::create_dir_all(&skill_dir).unwrap();
        let config = skill_config(demo_skill(&skill_dir));
        for args in [json!({}), json!({ "name": 1 })] {
            let result = dispatch("skill", &args, &config).await.unwrap().unwrap();
            assert!(result["error"].as_str().unwrap().contains("name"));
        }
    }

    #[tokio::test]
    async fn skill_body_is_sanitized_and_truncated() {
        let tree = TestDir::new();
        let skill_dir = tree.0.join("demo");
        fs::create_dir_all(&skill_dir).unwrap();
        let body = format!("hello\x1b[2J{}", "x".repeat(9000));
        fs::write(
            skill_dir.join("SKILL.md"),
            format!("---\nname: demo\ndescription: d\n---\n{body}"),
        )
        .unwrap();
        let config = skill_config(demo_skill(&skill_dir));

        let result = dispatch("skill", &json!({ "name": "demo" }), &config)
            .await
            .unwrap()
            .unwrap();
        let content = result["content"].as_str().unwrap();
        assert!(!content.contains('\x1b'), "escape leaked");
        assert!(content.ends_with("[truncated]"), "got tail: {content:?}");
        assert!(content.len() <= crate::context::MAX_FILE_BYTES + 32);
    }
}
