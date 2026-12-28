use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use crate::tui::sanitize::sanitize;
use crate::tui::sink::errln;

pub(crate) const MAX_FILE_BYTES: usize = 8192;
pub(crate) const MAX_BLOCK_CHARS: usize = 24000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextKind {
    AgentsMd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextScope {
    Global,
    Ancestor,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContextSource {
    pub path: PathBuf,
    pub kind: ContextKind,
    pub scope: ContextScope,
    pub bytes: usize,
    pub content: String,
    pub truncated: bool,
}

#[derive(Debug, Default)]
pub(crate) struct LoadedContext {
    pub sources: Vec<ContextSource>,
    pub total_chars: usize,
    pub truncated: bool,
}

/// Repository root: first ancestor of `cwd` (including `cwd`) containing `.git`,
/// or `cwd` itself when there is none.
pub(crate) fn project_root(cwd: &Path) -> PathBuf {
    for dir in cwd.ancestors() {
        if dir.join(".git").exists() {
            return dir.to_path_buf();
        }
    }
    cwd.to_path_buf()
}

pub(crate) fn load_agents_md(cwd: &Path, home: &Path, global_path: &Path) -> LoadedContext {
    let mut warnings = Vec::new();
    let mut sources = discover_agents_md(cwd, home, global_path, &mut warnings);
    for warning in &warnings {
        errln!("warning: {warning}");
    }
    let mut total_chars = sources.iter().map(|s| s.content.chars().count()).sum();
    let mut truncated = false;
    cap_total(&mut sources, &mut total_chars, &mut truncated);
    LoadedContext {
        sources,
        total_chars,
        truncated,
    }
}

fn discover_agents_md(
    cwd: &Path,
    home: &Path,
    global_path: &Path,
    warnings: &mut Vec<String>,
) -> Vec<ContextSource> {
    let mut candidates: Vec<(PathBuf, ContextScope)> = Vec::new();
    if global_path.exists() {
        candidates.push((global_path.to_path_buf(), ContextScope::Global));
    }
    for (path, scope) in agents_md_paths(cwd, home) {
        if path != global_path && path.exists() {
            candidates.push((path, scope));
        }
    }
    let mut sources = Vec::new();
    for (path, scope) in candidates {
        match load_source(&path, ContextKind::AgentsMd, scope) {
            Ok(source) => sources.push(source),
            Err(err) => warnings.push(err),
        }
    }
    sources
}

/// `AGENTS.md` of `cwd` and its ancestors up to `home` (inclusive), ordered
/// from the most general to `cwd`.
fn agents_md_paths(cwd: &Path, home: &Path) -> Vec<(PathBuf, ContextScope)> {
    let mut dirs = Vec::new();
    let mut current = cwd;
    loop {
        dirs.push(current.to_path_buf());
        if current == home {
            break;
        }
        match current.parent() {
            Some(parent) => current = parent,
            None => break,
        }
    }
    dirs.iter()
        .rev()
        .map(|dir| (dir.join("AGENTS.md"), ContextScope::Ancestor))
        .collect()
}

fn load_source(
    path: &Path,
    kind: ContextKind,
    scope: ContextScope,
) -> Result<ContextSource, String> {
    let read_err = |err: std::io::Error| format!("failed to read {}: {err}", path.display());
    let mut file = File::open(path).map_err(read_err)?;
    let mut raw = Vec::new();
    file.by_ref()
        .take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(read_err)?;
    let mut truncated = raw.len() > MAX_FILE_BYTES;
    raw.truncate(MAX_FILE_BYTES);
    let text = String::from_utf8_lossy(&raw);
    let mut content = sanitize(&text);
    if content.len() > MAX_FILE_BYTES {
        content = truncate_utf8(&content, MAX_FILE_BYTES).to_string();
        truncated = true;
    }
    let bytes = fs::metadata(path)
        .map(|m| m.len() as usize)
        .unwrap_or(raw.len());
    Ok(ContextSource {
        path: path.to_path_buf(),
        kind,
        scope,
        bytes,
        content,
        truncated,
    })
}

fn cap_total(sources: &mut [ContextSource], total_chars: &mut usize, truncated: &mut bool) {
    let mut used = 0;
    for source in sources.iter_mut() {
        let chars = source.content.chars().count();
        if used + chars <= MAX_BLOCK_CHARS {
            used += chars;
            continue;
        }
        let keep = MAX_BLOCK_CHARS.saturating_sub(used);
        source.content = source.content.chars().take(keep).collect();
        source.truncated = true;
        *truncated = true;
        used = MAX_BLOCK_CHARS;
    }
    *total_chars = used;
}

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use uuid::Uuid;

    struct TempTree {
        root: PathBuf,
    }

    impl TempTree {
        fn new() -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let root = std::env::temp_dir().join(format!(
                "aichat-ctx-{}-{n}-{}",
                std::process::id(),
                Uuid::new_v4()
            ));
            fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn dir(&self, rel: &str) -> PathBuf {
            let path = self.root.join(rel);
            fs::create_dir_all(&path).unwrap();
            path
        }

        fn file(&self, rel: &str, content: &[u8]) -> PathBuf {
            let path = self.root.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&path, content).unwrap();
            path
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn project_root_finds_nearest_git() {
        let tree = TempTree::new();
        tree.dir("repo/.git");
        let nested = tree.dir("repo/a/b");
        assert_eq!(project_root(&nested), tree.dir("repo"));
    }

    #[test]
    fn project_root_accepts_git_file() {
        let tree = TempTree::new();
        tree.file("repo/.git", b"gitdir: elsewhere\n");
        let cwd = tree.dir("repo/src");
        assert_eq!(project_root(&cwd), tree.dir("repo"));
    }

    #[test]
    fn project_root_without_git_is_cwd() {
        let tree = TempTree::new();
        let cwd = tree.dir("plain/sub");
        assert_eq!(project_root(&cwd), cwd);
    }

    #[test]
    fn agents_md_order_is_global_then_general_to_specific() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let cwd = tree.dir("home/proj/sub");
        let global = tree.file("config/AGENTS.md", b"global");
        tree.file("home/AGENTS.md", b"home");
        tree.file("home/proj/AGENTS.md", b"proj");
        tree.file("home/proj/sub/AGENTS.md", b"cwd");

        let ctx = load_agents_md(&cwd, &home, &global);

        let contents: Vec<&str> = ctx.sources.iter().map(|s| s.content.as_str()).collect();
        assert_eq!(contents, vec!["global", "home", "proj", "cwd"]);
        assert_eq!(ctx.sources[0].scope, ContextScope::Global);
        assert!(ctx.sources[1..]
            .iter()
            .all(|s| s.scope == ContextScope::Ancestor));
        assert_eq!(ctx.total_chars, "globalhomeprojcwd".len());
        assert!(!ctx.truncated);
    }

    #[test]
    fn agents_md_stops_at_home() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let cwd = tree.dir("home/proj");
        let global = tree.root.join("missing-global.md");
        tree.file("AGENTS.md", b"above-home");
        tree.file("home/proj/AGENTS.md", b"proj");

        let ctx = load_agents_md(&cwd, &home, &global);

        assert_eq!(ctx.sources.len(), 1);
        assert_eq!(ctx.sources[0].content, "proj");
    }

    #[test]
    fn agents_md_missing_files_are_skipped_silently() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let cwd = tree.dir("home/proj");
        let global = tree.root.join("nope/AGENTS.md");

        let ctx = load_agents_md(&cwd, &home, &global);

        assert!(ctx.sources.is_empty());
        assert_eq!(ctx.total_chars, 0);
    }

    #[test]
    fn agents_md_sanitizes_control_and_ansi() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let cwd = tree.dir("home/proj");
        tree.file(
            "home/proj/AGENTS.md",
            b"\x1b[31mred\x1b[0m\x00\x07 keep\n\tindent",
        );
        let ctx = load_agents_md(&cwd, &home, &tree.root.join("none"));

        assert_eq!(ctx.sources[0].content, "red keep\n\tindent");
        assert_eq!(ctx.sources[0].bytes, 27);
    }

    #[test]
    fn agents_md_file_is_capped_at_8192_bytes() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let cwd = tree.dir("home/proj");
        let big = "x".repeat(20 * 1024);
        tree.file("home/proj/AGENTS.md", big.as_bytes());

        let ctx = load_agents_md(&cwd, &home, &tree.root.join("none"));

        let source = &ctx.sources[0];
        assert_eq!(source.content.len(), MAX_FILE_BYTES);
        assert_eq!(source.bytes, 20 * 1024);
        assert!(source.truncated);
    }

    #[test]
    fn agents_md_cap_keeps_utf8_boundary() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let cwd = tree.dir("home/proj");
        let mut text = "a".repeat(MAX_FILE_BYTES - 1);
        text.push('é');
        tree.file("home/proj/AGENTS.md", text.as_bytes());

        let ctx = load_agents_md(&cwd, &home, &tree.root.join("none"));

        let source = &ctx.sources[0];
        assert!(source.content.is_char_boundary(source.content.len()));
        assert!(source.content.len() <= MAX_FILE_BYTES);
        assert!(source.truncated);
    }

    #[test]
    fn agents_md_total_is_capped_at_24000_chars() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let cwd = tree.dir("home/proj/a/b");
        let global = tree.file("config/AGENTS.md", &vec![b'g'; 4000]);
        tree.file("home/AGENTS.md", &vec![b'h'; 8000]);
        tree.file("home/proj/AGENTS.md", &vec![b'p'; 8000]);
        tree.file("home/proj/a/AGENTS.md", &vec![b'a'; 8000]);
        tree.file("home/proj/a/b/AGENTS.md", &vec![b'b'; 8000]);

        let ctx = load_agents_md(&cwd, &home, &global);

        assert_eq!(ctx.total_chars, MAX_BLOCK_CHARS);
        let total: usize = ctx.sources.iter().map(|s| s.content.chars().count()).sum();
        assert_eq!(total, MAX_BLOCK_CHARS);
        assert!(ctx.truncated);
        assert!(ctx.sources[3].truncated);
        assert_eq!(ctx.sources[3].content.chars().count(), 4000);
        assert!(ctx.sources[4].content.is_empty());
    }

    #[test]
    fn unreadable_context_file_warns_and_skips_it() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let cwd = tree.dir("home/proj");
        tree.dir("home/proj/AGENTS.md");
        tree.file("home/AGENTS.md", b"home");

        let mut warnings = Vec::new();
        let sources = discover_agents_md(&cwd, &home, &tree.root.join("none"), &mut warnings);

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].content, "home");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("AGENTS.md"), "got: {}", warnings[0]);
    }
}
