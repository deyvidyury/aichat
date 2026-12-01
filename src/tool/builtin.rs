use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};

use crate::function::{FunctionDeclaration, JsonSchema};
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
            "Fetch a URL and return the response body as text, truncated to a maximum length.",
            object_param(
                &[
                    ("url", string_param("URL to fetch.")),
                    (
                        "max_length",
                        integer_param("Maximum number of characters to return."),
                    ),
                ],
                &["url"],
            ),
        ),
    ]
});

pub(crate) fn declarations() -> &'static [FunctionDeclaration] {
    &DECLARATIONS
}

/// Runs a built-in tool by name. Returns `None` when `name` is not a built-in,
/// so the caller falls back to an external tool; the permission decision lives
/// in `tool::permission` and is applied by the caller before dispatching.
#[cfg_attr(not(test), expect(dead_code))]
pub(crate) async fn dispatch(name: &str, args: &Value) -> Option<Result<Value>> {
    match name {
        "fs_read" => Some(fs_read(args).await),
        "fs_list" => Some(fs_list(args).await),
        _ => None,
    }
}

#[cfg_attr(not(test), expect(dead_code))]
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

#[cfg_attr(not(test), expect(dead_code))]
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

/// Resolves a tool path to a canonical location within the working directory or
/// the home directory. `..` traversal, absolute paths outside those roots and
/// symlink escapes are all rejected.
#[cfg_attr(not(test), expect(dead_code))]
fn resolve_tool_path(raw: &str) -> Result<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        bail!("Empty path");
    }
    let expanded = resolve_home_dir(raw);
    let path = Path::new(&expanded);
    let cwd = std::env::current_dir()
        .context("No current working directory")?
        .canonicalize()
        .context("Failed to resolve the current working directory")?;
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        safe_join_path(&cwd, path)
            .ok_or_else(|| anyhow!("Path escapes the working directory: '{raw}'"))?
    };
    let canonical = joined
        .canonicalize()
        .with_context(|| format!("Failed to resolve path '{raw}'"))?;
    let home = dirs::home_dir().and_then(|p| p.canonicalize().ok());
    let allowed = canonical.starts_with(&cwd)
        || home
            .as_deref()
            .map(|h| canonical.starts_with(h))
            .unwrap_or(false);
    if !allowed {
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

    use serde_json::json;
    use uuid::Uuid;

    use super::*;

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
        assert_eq!(declarations().len(), 9);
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

        let result = dispatch("fs_read", &json!({ "path": file.to_string_lossy() }))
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
    async fn dispatch_routes_fs_list_and_sorts_entries() {
        let dir = TestDir::new();
        dir.write("b.txt", "b");
        dir.write("a.txt", "a");
        fs::create_dir(dir.0.join("sub")).unwrap();

        let result = dispatch("fs_list", &json!({ "path": dir.0.to_string_lossy() }))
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
    async fn dispatch_returns_none_for_unknown_tool() {
        assert!(dispatch("not_a_builtin", &json!({})).await.is_none());
    }
}
