mod frontmatter;
mod glob;

use std::{
    collections::HashMap,
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
};

use crate::client::{Message, MessageContent, MessageContentPart, MessageRole};
use crate::config::Config;
use crate::tui::sanitize::sanitize;
use crate::tui::sink::errln;
use frontmatter::parse_frontmatter;

pub(crate) const MAX_FILE_BYTES: usize = 8192;
pub(crate) const MAX_BLOCK_CHARS: usize = 24000;
pub(crate) const MAX_SKILL_DESCRIPTION_CHARS: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextKind {
    AgentsMd,
    Instructions,
    SkillMd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextScope {
    Global,
    Ancestor,
    Project,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SkillMeta {
    pub name: String,
    pub description: String,
    pub scope: ContextScope,
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct LoadedContext {
    pub sources: Vec<ContextSource>,
    pub skills: Vec<SkillMeta>,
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
    let sources = discover_agents_md(cwd, home, global_path, &mut warnings);
    for warning in &warnings {
        errln!("warning: {warning}");
    }
    finish(sources)
}

fn finish(mut sources: Vec<ContextSource>) -> LoadedContext {
    let mut total_chars = sources.iter().map(|s| s.content.chars().count()).sum();
    let mut truncated = false;
    cap_total(&mut sources, &mut total_chars, &mut truncated);
    LoadedContext {
        sources,
        skills: Vec::new(),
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

pub(crate) fn load_instructions(
    cwd: &Path,
    project_root: &Path,
    global_path: &Path,
    files: &[PathBuf],
) -> LoadedContext {
    let mut warnings = Vec::new();
    let sources = discover_instructions(cwd, project_root, global_path, files, &mut warnings);
    for warning in &warnings {
        errln!("warning: {warning}");
    }
    finish(sources)
}

fn discover_instructions(
    cwd: &Path,
    root: &Path,
    global_path: &Path,
    files: &[PathBuf],
    warnings: &mut Vec<String>,
) -> Vec<ContextSource> {
    let targets = instruction_targets(cwd, root, files);
    let mut sources = Vec::new();

    if global_path.exists() {
        push_instruction(
            global_path,
            ContextScope::Global,
            None,
            &mut sources,
            warnings,
        );
    }

    let copilot = root.join(".github").join("copilot-instructions.md");
    if copilot != global_path && copilot.exists() {
        push_instruction(
            &copilot,
            ContextScope::Project,
            None,
            &mut sources,
            warnings,
        );
    }

    let dir = root.join(".github").join("instructions");
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return sources,
        Err(err) => {
            warnings.push(format!("failed to read {}: {err}", dir.display()));
            return sources;
        }
    };
    let mut instruction_files = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => {
                let name = entry.file_name();
                if let Some(name) = name.to_str() {
                    if name.ends_with(".instructions.md") {
                        instruction_files.push(entry.path());
                    }
                }
            }
            Err(err) => warnings.push(format!("failed to read {}: {err}", dir.display())),
        }
    }
    instruction_files.sort();
    for path in instruction_files {
        if path == global_path || !path.exists() {
            continue;
        }
        push_instruction(
            &path,
            ContextScope::Project,
            Some(&targets),
            &mut sources,
            warnings,
        );
    }
    sources
}

fn push_instruction(
    path: &Path,
    scope: ContextScope,
    apply_to_targets: Option<&[String]>,
    sources: &mut Vec<ContextSource>,
    warnings: &mut Vec<String>,
) {
    match load_instruction_file(path, scope) {
        Ok((source, meta)) => {
            if let Some(targets) = apply_to_targets {
                if let Some(apply_to) = meta.get("applyTo") {
                    if !glob::matches_apply_to(apply_to, targets) {
                        return;
                    }
                }
            }
            sources.push(source);
        }
        Err(err) => warnings.push(err),
    }
}

fn load_instruction_file(
    path: &Path,
    scope: ContextScope,
) -> Result<(ContextSource, HashMap<String, String>), String> {
    let mut source = load_source(path, ContextKind::Instructions, scope)?;
    let (meta, body) = parse_frontmatter(&source.content)
        .map_err(|err| format!("invalid frontmatter in {}: {err}", path.display()))?;
    source.content = body.to_string();
    Ok((source, meta))
}

/// Paths matched against `applyTo`: `cwd` relative to the project root (as a
/// directory, trailing `/`; `.` at the root) and each `--file` path inside the
/// project root.
fn instruction_targets(cwd: &Path, root: &Path, files: &[PathBuf]) -> Vec<String> {
    let mut targets = Vec::new();
    let cwd_rel = relative_to_root(cwd, root).unwrap_or_default();
    if cwd_rel.is_empty() {
        targets.push(".".to_string());
    } else {
        targets.push(format!("{cwd_rel}/"));
    }
    for file in files {
        if file.to_string_lossy().contains("://") {
            continue;
        }
        let abs = if file.is_absolute() {
            file.clone()
        } else {
            cwd.join(file)
        };
        if let Some(rel) = relative_to_root(&abs, root) {
            if !rel.is_empty() && !targets.contains(&rel) {
                targets.push(rel);
            }
        }
    }
    targets
}

fn relative_to_root(path: &Path, root: &Path) -> Option<String> {
    let path = normalize_path(path);
    let root = normalize_path(root);
    let rel = path.strip_prefix(&root).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub(crate) fn load_skills(home: &Path, project_root: &Path) -> LoadedContext {
    let mut warnings = Vec::new();
    let mut skills = discover_skills(home, project_root, &mut warnings);
    for warning in &warnings {
        errln!("warning: {warning}");
    }
    skills.sort_by(|a, b| {
        let a_project = a.scope == ContextScope::Project;
        let b_project = b.scope == ContextScope::Project;
        b_project.cmp(&a_project).then_with(|| a.name.cmp(&b.name))
    });
    LoadedContext {
        skills,
        ..LoadedContext::default()
    }
}

fn discover_skills(home: &Path, project_root: &Path, warnings: &mut Vec<String>) -> Vec<SkillMeta> {
    let global_dirs = [
        home.join(".agents").join("skills"),
        home.join(".copilot").join("skills"),
    ];
    let project_dirs = [
        project_root.join(".agents").join("skills"),
        project_root.join(".github").join("skills"),
    ];
    let mut map = HashMap::new();
    for (dirs, scope) in [
        (&global_dirs, ContextScope::Global),
        (&project_dirs, ContextScope::Project),
    ] {
        for base in dirs {
            collect_skills(base, scope, &mut map, warnings);
        }
    }
    map.into_values().collect()
}

fn collect_skills(
    base: &Path,
    scope: ContextScope,
    map: &mut HashMap<String, SkillMeta>,
    warnings: &mut Vec<String>,
) {
    let entries = match fs::read_dir(base) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        Err(err) => {
            warnings.push(format!("failed to read {}: {err}", base.display()));
            return;
        }
    };
    let mut dirs = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                }
            }
            Err(err) => warnings.push(format!("failed to read {}: {err}", base.display())),
        }
    }
    dirs.sort();
    for dir in dirs {
        let skill_md = dir.join("SKILL.md");
        if !skill_md.exists() {
            continue;
        }
        match load_skill(&skill_md, scope, &dir) {
            Ok(skill) => {
                let replace = match map.get(&skill.name) {
                    None => true,
                    Some(existing) => {
                        scope == ContextScope::Project && existing.scope != ContextScope::Project
                    }
                };
                if replace {
                    map.insert(skill.name.clone(), skill);
                }
            }
            Err(err) => warnings.push(err),
        }
    }
}

fn load_skill(skill_md: &Path, scope: ContextScope, dir: &Path) -> Result<SkillMeta, String> {
    let source = load_source(skill_md, ContextKind::SkillMd, scope)?;
    let (meta, _body) = parse_frontmatter(&source.content)
        .map_err(|err| format!("invalid frontmatter in {}: {err}", skill_md.display()))?;
    let name = meta.get("name").map(|s| s.trim()).unwrap_or("");
    let description = meta.get("description").map(|s| s.trim()).unwrap_or("");
    if name.is_empty() || description.is_empty() {
        return Err(format!(
            "ignored {}: missing name or description",
            skill_md.display()
        ));
    }
    Ok(SkillMeta {
        name: name.to_string(),
        description: truncate_chars(description, MAX_SKILL_DESCRIPTION_CHARS),
        scope,
        dir: dir.to_path_buf(),
    })
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn scope_label(scope: ContextScope) -> &'static str {
    match scope {
        ContextScope::Project => "project",
        ContextScope::Global => "global",
        ContextScope::Ancestor => "ancestor",
    }
}

impl SkillMeta {
    /// Loads the skill body and lists files under `references/` and `scripts/`,
    /// with paths relative to the skill directory.
    pub(crate) fn load(&self) -> Result<(String, Vec<String>), String> {
        let path = self.dir.join("SKILL.md");
        let source = load_source(&path, ContextKind::SkillMd, self.scope)?;
        let (_, body) = parse_frontmatter(&source.content)
            .map_err(|err| format!("invalid frontmatter in {}: {err}", path.display()))?;
        let mut content = body.trim().to_string();
        if source.truncated {
            content.push_str("\n[truncated]");
        }
        let mut files = Vec::new();
        for sub in ["references", "scripts"] {
            collect_skill_files(&self.dir.join(sub), sub, &mut files);
        }
        Ok((content, files))
    }
}

fn collect_skill_files(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(|entry| entry.ok()).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let rel = format!("{prefix}/{name}");
        if file_type.is_dir() {
            collect_skill_files(&entry.path(), &rel, out);
        } else {
            out.push(rel);
        }
    }
}

pub(crate) fn load_context(
    cwd: &Path,
    home: &Path,
    project_root: &Path,
    global_agents_md: &Path,
    global_instructions: &Path,
    files: &[PathBuf],
) -> LoadedContext {
    let agents = load_agents_md(cwd, home, global_agents_md);
    let instructions = load_instructions(cwd, project_root, global_instructions, files);
    let skills = load_skills(home, project_root);
    let pre_truncated = agents.truncated || instructions.truncated;
    let mut sources = agents.sources;
    sources.extend(instructions.sources);
    let mut total_chars = sources.iter().map(|s| s.content.chars().count()).sum();
    let mut truncated = false;
    cap_total(&mut sources, &mut total_chars, &mut truncated);
    LoadedContext {
        sources,
        skills: skills.skills,
        total_chars,
        truncated: truncated || pre_truncated,
    }
}

pub(crate) fn load_current(files: &[PathBuf]) -> LoadedContext {
    let cwd = std::env::current_dir().unwrap_or_default();
    let home = dirs::home_dir().unwrap_or_else(|| cwd.clone());
    let project_root = project_root(&cwd);
    load_context(
        &cwd,
        &home,
        &project_root,
        &Config::local_path("AGENTS.md"),
        &Config::local_path("instructions.md"),
        files,
    )
}

const BLOCK_PREFACE: &str = "# Session context\n\nAutomatically loaded local context from AGENTS.md, instructions and skills. Follow it alongside the role prompt.\n";
const TRUNCATION_NOTICE: &str = "\n[... context truncated at 24000 chars]\n";

impl LoadedContext {
    pub(crate) fn is_empty(&self) -> bool {
        self.sources.is_empty() && self.skills.is_empty()
    }

    pub(crate) fn find_skill(&self, name: &str) -> Option<&SkillMeta> {
        self.skills.iter().find(|skill| skill.name == name)
    }

    /// Compact welcome-header line with per-kind counts; omitted when empty.
    pub(crate) fn summary_line(&self) -> Option<String> {
        let agents = self
            .sources
            .iter()
            .filter(|source| source.kind == ContextKind::AgentsMd)
            .count();
        let instructions = self
            .sources
            .iter()
            .filter(|source| source.kind == ContextKind::Instructions)
            .count();
        let skills = self.skills.len();
        let mut parts = Vec::new();
        if agents > 0 {
            parts.push(format!("{agents} AGENTS.md"));
        }
        if instructions > 0 {
            parts.push(format!("{instructions} instructions"));
        }
        if skills > 0 {
            parts.push(format!("{skills} skills"));
        }
        if parts.is_empty() {
            None
        } else {
            Some(format!("context: {}", parts.join(", ")))
        }
    }

    /// `.context` REPL output: each source with path and size, then skills.
    pub(crate) fn render_overview(&self) -> String {
        if self.is_empty() {
            return "context: none loaded".to_string();
        }
        let mut out = String::new();
        for source in &self.sources {
            let label = match source.kind {
                ContextKind::AgentsMd => "AGENTS.md",
                ContextKind::Instructions => "Instructions",
                ContextKind::SkillMd => "SKILL.md",
            };
            let scope = scope_label(source.scope);
            let path = sanitize(&source.path.display().to_string());
            out.push_str(&format!("{label} [{scope}]: {path} ({} B", source.bytes));
            if source.truncated {
                out.push_str(", truncated");
            }
            out.push_str(")\n");
        }
        for skill in &self.skills {
            let scope = scope_label(skill.scope);
            out.push_str(&format!(
                "skill: {} [{}] {}\n",
                sanitize(&skill.name),
                scope,
                truncate_chars(&skill.description, 100)
            ));
        }
        out.push_str(&format!(
            "total: {} chars{}",
            self.total_chars,
            if self.truncated { " (truncated)" } else { "" }
        ));
        out
    }

    pub(crate) fn render_block(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut out = String::from(BLOCK_PREFACE);
        for source in &self.sources {
            let label = match source.kind {
                ContextKind::AgentsMd => "AGENTS.md",
                ContextKind::Instructions => "Instructions",
                ContextKind::SkillMd => "SKILL.md",
            };
            out.push_str("\n## ");
            out.push_str(label);
            out.push_str(": ");
            out.push_str(&source.path.display().to_string());
            out.push_str("\n\n");
            out.push_str(&source.content);
            if !source.content.ends_with('\n') {
                out.push('\n');
            }
            if source.truncated {
                out.push_str("[truncated]\n");
            }
        }
        if !self.skills.is_empty() {
            out.push_str("\n## Skills available\n\n");
            for skill in &self.skills {
                let scope = match skill.scope {
                    ContextScope::Project => "project",
                    _ => "global",
                };
                out.push_str("- ");
                out.push_str(&skill.name);
                out.push_str(" [");
                out.push_str(scope);
                out.push_str("]: ");
                out.push_str(&skill.description);
                out.push('\n');
            }
            out.push_str(
                "\nUse the `skill` tool with {\"name\": \"<skill>\"} to load a skill's full instructions.\n",
            );
        }
        cap_block(&mut out);
        out
    }

    pub(crate) fn apply(&self, messages: &mut Vec<Message>) {
        apply_block(messages, &self.render_block());
    }
}

fn cap_block(out: &mut String) {
    if out.chars().count() <= MAX_BLOCK_CHARS {
        return;
    }
    let keep = MAX_BLOCK_CHARS - TRUNCATION_NOTICE.chars().count();
    let mut cut: String = out.chars().take(keep).collect();
    cut.push_str(TRUNCATION_NOTICE);
    *out = cut;
}

fn apply_block(messages: &mut Vec<Message>, block: &str) {
    if block.is_empty() {
        return;
    }
    if let Some(first) = messages.first_mut() {
        if first.role.is_system() {
            match &mut first.content {
                MessageContent::Text(text) => {
                    if !text.is_empty() {
                        text.push_str("\n\n");
                    }
                    text.push_str(block);
                    return;
                }
                MessageContent::Array(parts) => {
                    parts.push(MessageContentPart::Text {
                        text: block.to_string(),
                    });
                    return;
                }
                MessageContent::ToolCalls(_) => {}
            }
        }
    }
    messages.insert(
        0,
        Message::new(MessageRole::System, MessageContent::Text(block.to_string())),
    );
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

    #[test]
    fn instructions_are_global_then_copilot_then_sorted() {
        let tree = TempTree::new();
        tree.dir("proj/.git");
        let root = tree.dir("proj");
        let cwd = tree.dir("proj/src");
        let global = tree.file("config/instructions.md", b"global rules");
        tree.file(
            "proj/.github/copilot-instructions.md",
            b"---\ndescription: x\n---\ncopilot rules",
        );
        tree.file("proj/.github/instructions/b.instructions.md", b"b rules");
        tree.file("proj/.github/instructions/a.instructions.md", b"a rules");
        tree.file("proj/.github/instructions/ignored.md", b"not instructions");

        let ctx = load_instructions(&cwd, &root, &global, &[]);

        let contents: Vec<&str> = ctx.sources.iter().map(|s| s.content.as_str()).collect();
        assert_eq!(
            contents,
            vec!["global rules", "copilot rules", "a rules", "b rules"]
        );
        assert_eq!(ctx.sources[0].scope, ContextScope::Global);
        assert!(ctx.sources[1..]
            .iter()
            .all(|s| s.scope == ContextScope::Project));
        assert!(ctx
            .sources
            .iter()
            .all(|s| s.kind == ContextKind::Instructions));
    }

    #[test]
    fn apply_to_matches_cwd_and_file_paths_inside_project() {
        let tree = TempTree::new();
        tree.dir("proj/.git");
        let root = tree.dir("proj");
        let cwd = tree.dir("proj/src");
        let global = tree.root.join("no-global");
        tree.file(
            "proj/.github/instructions/src.instructions.md",
            b"---\napplyTo: \"src/**\"\n---\nsrc rules",
        );
        tree.file(
            "proj/.github/instructions/docs.instructions.md",
            b"---\napplyTo: \"docs/**\"\n---\ndocs rules",
        );
        tree.file(
            "proj/.github/instructions/always.instructions.md",
            b"always rules",
        );
        let outside = tree.file("outside/src/x.rs", b"x");

        let ctx = load_instructions(&cwd, &root, &global, &[]);
        let contents: Vec<&str> = ctx.sources.iter().map(|s| s.content.as_str()).collect();
        assert_eq!(contents, vec!["always rules", "src rules"]);

        let ctx = load_instructions(&root, &root, &global, &[PathBuf::from("docs/readme.md")]);
        let contents: Vec<&str> = ctx.sources.iter().map(|s| s.content.as_str()).collect();
        assert_eq!(contents, vec!["always rules", "docs rules"]);

        let ctx = load_instructions(&root, &root, &global, &[outside]);
        let contents: Vec<&str> = ctx.sources.iter().map(|s| s.content.as_str()).collect();
        assert_eq!(contents, vec!["always rules"]);
    }

    #[test]
    fn apply_to_supports_comma_list_and_zero_dir_glob() {
        let tree = TempTree::new();
        tree.dir("proj/.git");
        let root = tree.dir("proj");
        tree.file(
            "proj/.github/instructions/ts.instructions.md",
            b"---\napplyTo: \"**/*.ts, docs/**\"\n---\nts rules",
        );
        let global = tree.root.join("no-global");

        let ctx = load_instructions(&root, &root, &global, &[PathBuf::from("main.ts")]);
        assert_eq!(ctx.sources.len(), 1);

        let ctx = load_instructions(&root, &root, &global, &[PathBuf::from("src/a.ts")]);
        assert_eq!(ctx.sources.len(), 1);

        let ctx = load_instructions(&root, &root, &global, &[PathBuf::from("src/a.rs")]);
        assert!(ctx.sources.is_empty());
    }

    #[test]
    fn invalid_instruction_frontmatter_warns_and_skips_file() {
        let tree = TempTree::new();
        tree.dir("proj/.git");
        let root = tree.dir("proj");
        tree.file(
            "proj/.github/copilot-instructions.md",
            b"---\nnot a key\n---\ncopilot",
        );
        tree.file("proj/.github/instructions/good.instructions.md", b"ok");

        let mut warnings = Vec::new();
        let sources =
            discover_instructions(&root, &root, &tree.root.join("none"), &[], &mut warnings);

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].content, "ok");
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].contains("copilot-instructions.md"),
            "got: {}",
            warnings[0]
        );
    }

    #[test]
    fn unreadable_instructions_entry_warns_and_continues() {
        let tree = TempTree::new();
        tree.dir("proj/.git");
        let root = tree.dir("proj");
        tree.dir("proj/.github/instructions/bad.instructions.md");
        tree.file("proj/.github/instructions/good.instructions.md", b"ok");

        let mut warnings = Vec::new();
        let sources =
            discover_instructions(&root, &root, &tree.root.join("none"), &[], &mut warnings);

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].content, "ok");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("bad.instructions.md"));
    }

    fn skill_md(name: &str, description: &str, body: &str) -> String {
        format!("---\nname: {name}\ndescription: {description}\n---\n{body}")
    }

    #[test]
    fn skills_are_discovered_in_four_dirs_and_sorted() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let root = tree.dir("proj");
        tree.file(
            "home/.agents/skills/zeta/SKILL.md",
            skill_md("zeta", "global zeta", "body").as_bytes(),
        );
        tree.file(
            "home/.copilot/skills/alpha/SKILL.md",
            skill_md("alpha", "global alpha", "body").as_bytes(),
        );
        tree.file(
            "proj/.agents/skills/beta/SKILL.md",
            skill_md("beta", "project beta", "body").as_bytes(),
        );
        tree.file(
            "proj/.github/skills/gamma/SKILL.md",
            skill_md("gamma", "project gamma", "body").as_bytes(),
        );
        tree.file("proj/.agents/skills/notes/README.md", b"not a skill");

        let ctx = load_skills(&home, &root);

        let names: Vec<&str> = ctx.skills.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["beta", "gamma", "alpha", "zeta"]);
        assert_eq!(ctx.skills[0].scope, ContextScope::Project);
        assert_eq!(ctx.skills[2].scope, ContextScope::Global);
        assert_eq!(ctx.skills[0].dir, tree.dir("proj/.agents/skills/beta"));
        assert_eq!(ctx.skills[2].dir, tree.dir("home/.copilot/skills/alpha"));
    }

    #[test]
    fn project_skill_wins_over_global_with_same_name() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let root = tree.dir("proj");
        tree.file(
            "home/.agents/skills/shared/SKILL.md",
            skill_md("shared", "from global", "global body").as_bytes(),
        );
        tree.file(
            "proj/.github/skills/shared/SKILL.md",
            skill_md("shared", "from project", "project body").as_bytes(),
        );

        let ctx = load_skills(&home, &root);

        assert_eq!(ctx.skills.len(), 1);
        assert_eq!(ctx.skills[0].description, "from project");
        assert_eq!(ctx.skills[0].scope, ContextScope::Project);
    }

    #[test]
    fn skill_description_is_capped_at_500_chars() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let root = tree.dir("proj");
        let long = "x".repeat(600);
        tree.file(
            "home/.agents/skills/long/SKILL.md",
            skill_md("long", &long, "body").as_bytes(),
        );

        let ctx = load_skills(&home, &root);

        let description = &ctx.skills[0].description;
        assert_eq!(description.chars().count(), MAX_SKILL_DESCRIPTION_CHARS);
        assert!(description.ends_with('…'));
    }

    #[test]
    fn invalid_skills_are_warned_and_skipped() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let root = tree.dir("proj");
        tree.file("home/.agents/skills/bad/SKILL.md", b"---\nno colon\n---\n");
        tree.file(
            "home/.agents/skills/noname/SKILL.md",
            b"---\ndescription: only description\n---\n",
        );
        tree.file(
            "home/.agents/skills/nodesc/SKILL.md",
            b"---\nname: nodesc\n---\n",
        );
        tree.dir("home/.agents/skills/unreadable/SKILL.md");
        tree.file(
            "home/.agents/skills/good/SKILL.md",
            skill_md("good", "works", "body").as_bytes(),
        );

        let mut warnings = Vec::new();
        let skills = discover_skills(&home, &root, &mut warnings);

        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].name, "good");
        assert_eq!(warnings.len(), 4);
    }

    #[test]
    fn skills_without_roots_are_empty() {
        let tree = TempTree::new();
        let home = tree.dir("home");
        let root = tree.dir("proj");

        let ctx = load_skills(&home, &root);

        assert!(ctx.skills.is_empty());
        assert!(ctx.sources.is_empty());
    }

    fn project_context(tree: &TempTree) -> (PathBuf, PathBuf, PathBuf) {
        tree.dir("proj/.git");
        let home = tree.dir("home");
        let root = tree.dir("proj");
        (root, home, tree.root.join("config"))
    }

    #[test]
    fn block_lists_sources_and_skills_and_applies_after_role_prompt() {
        let tree = TempTree::new();
        let (root, home, cfg) = project_context(&tree);
        tree.file("proj/AGENTS.md", b"agents rules");
        tree.file("proj/.github/copilot-instructions.md", b"copilot rules");
        tree.file(
            "home/.agents/skills/demo/SKILL.md",
            skill_md("demo", "does demo things", "body").as_bytes(),
        );
        let loaded = load_context(
            &root,
            &home,
            &root,
            &cfg.join("AGENTS.md"),
            &cfg.join("instructions.md"),
            &[],
        );
        let block = loaded.render_block();
        assert!(block.contains("# Session context"));
        assert!(block.contains("agents rules"));
        assert!(block.contains("copilot rules"));
        assert!(block.contains("## AGENTS.md: "));
        assert!(block.contains("## Instructions: "));
        assert!(block.contains("- demo [global]: does demo things"));
        assert!(block.contains("`skill` tool"));

        let mut messages = vec![Message::new(
            MessageRole::System,
            MessageContent::Text("ROLE PROMPT".into()),
        )];
        loaded.apply(&mut messages);
        assert_eq!(messages.len(), 1);
        let text = messages[0].content.to_text();
        assert!(text.starts_with("ROLE PROMPT\n\n# Session context"));
        assert!(text.contains("agents rules"));

        let mut empty = Vec::new();
        loaded.apply(&mut empty);
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].role, MessageRole::System);
        assert!(empty[0].content.to_text().contains("agents rules"));
    }

    #[test]
    fn block_caps_at_24000_chars_with_notice() {
        let tree = TempTree::new();
        let (root, home, cfg) = project_context(&tree);
        let big = "x".repeat(8000);
        tree.file("AGENTS.md", big.as_bytes());
        tree.file("config/AGENTS.md", big.as_bytes());
        tree.file("proj/AGENTS.md", big.as_bytes());
        let loaded = load_context(
            &root,
            &home,
            &root,
            &cfg.join("AGENTS.md"),
            &cfg.join("instructions.md"),
            &[],
        );
        let block = loaded.render_block();
        assert_eq!(block.chars().count(), MAX_BLOCK_CHARS);
        assert!(block.ends_with("context truncated at 24000 chars]\n"));
    }

    #[test]
    fn file_truncation_notice_is_inside_block() {
        let tree = TempTree::new();
        let (root, home, cfg) = project_context(&tree);
        let big = "y".repeat(20 * 1024);
        tree.file("proj/AGENTS.md", big.as_bytes());
        let loaded = load_context(
            &root,
            &home,
            &root,
            &cfg.join("AGENTS.md"),
            &cfg.join("instructions.md"),
            &[],
        );
        let block = loaded.render_block();
        assert!(block.contains("[truncated]"));
    }

    #[test]
    fn prepare_completion_data_includes_context_but_build_messages_does_not() {
        use crate::client::Model;
        use crate::config::{Config, Role};
        use parking_lot::RwLock;
        use std::sync::Arc;

        let tree = TempTree::new();
        let (root, home, cfg) = project_context(&tree);
        tree.file("proj/AGENTS.md", b"agents rules");
        let loaded = load_context(
            &root,
            &home,
            &root,
            &cfg.join("AGENTS.md"),
            &cfg.join("instructions.md"),
            &[],
        );
        let config = Config {
            context: loaded,
            ..Default::default()
        };
        let global = Arc::new(RwLock::new(config));
        let role = Role::new("r", "BASE PROMPT");
        let input = crate::config::Input::from_str(&global, "hello", Some(role));

        let plain = input.build_messages().unwrap();
        let plain_text: String = plain.iter().map(|m| m.content.to_text()).collect();
        assert!(!plain_text.contains("# Session context"));
        assert!(!plain_text.contains("agents rules"));

        let data = input
            .prepare_completion_data(&Model::default(), false)
            .unwrap();
        let system = data.messages[0].content.to_text();
        assert!(system.starts_with("BASE PROMPT\n\n# Session context"));
        assert!(system.contains("agents rules"));
        assert_eq!(data.messages[1].content.to_text(), "hello");
    }

    #[test]
    fn prepare_completion_data_skips_context_when_context_load_is_off() {
        use crate::client::Model;
        use crate::config::{Config, Role};
        use parking_lot::RwLock;
        use std::sync::Arc;

        let tree = TempTree::new();
        let (root, home, cfg) = project_context(&tree);
        tree.file("proj/AGENTS.md", b"agents rules");
        let loaded = load_context(
            &root,
            &home,
            &root,
            &cfg.join("AGENTS.md"),
            &cfg.join("instructions.md"),
            &[],
        );
        let config = Config {
            context: loaded,
            context_load: false,
            ..Default::default()
        };
        let global = Arc::new(RwLock::new(config));
        let role = Role::new("r", "BASE PROMPT");
        let input = crate::config::Input::from_str(&global, "hello", Some(role));

        let data = input
            .prepare_completion_data(&Model::default(), false)
            .unwrap();
        let system = data.messages[0].content.to_text();
        assert_eq!(system, "BASE PROMPT");
        assert_eq!(data.messages[1].content.to_text(), "hello");
    }

    #[test]
    fn summary_line_counts_sources_and_skills() {
        let tree = TempTree::new();
        let (root, home, cfg) = project_context(&tree);
        tree.file("proj/AGENTS.md", b"agents rules");
        tree.file("proj/.github/copilot-instructions.md", b"copilot rules");
        tree.file(
            "home/.agents/skills/demo/SKILL.md",
            skill_md("demo", "does demo things", "body").as_bytes(),
        );
        let loaded = load_context(
            &root,
            &home,
            &root,
            &cfg.join("AGENTS.md"),
            &cfg.join("instructions.md"),
            &[],
        );
        assert_eq!(
            loaded.summary_line().as_deref(),
            Some("context: 1 AGENTS.md, 1 instructions, 1 skills")
        );
        assert_eq!(LoadedContext::default().summary_line(), None);
    }

    #[test]
    fn overview_lists_sources_with_path_and_bytes_and_short_skill_description() {
        let tree = TempTree::new();
        let (root, home, cfg) = project_context(&tree);
        tree.file("proj/AGENTS.md", b"agents rules");
        let long = "x".repeat(200);
        tree.file(
            "proj/.github/skills/long/SKILL.md",
            skill_md("long", &long, "body").as_bytes(),
        );
        let loaded = load_context(
            &root,
            &home,
            &root,
            &cfg.join("AGENTS.md"),
            &cfg.join("instructions.md"),
            &[],
        );
        let overview = loaded.render_overview();
        let agents_path = sanitize(&root.join("AGENTS.md").display().to_string());
        assert!(
            overview.contains(&format!("AGENTS.md [ancestor]: {agents_path} (12 B)")),
            "got:\n{overview}"
        );
        assert!(
            overview.contains(&format!("skill: long [project] {}", "x".repeat(99))),
            "got:\n{overview}"
        );
        assert!(
            overview.contains("…"),
            "short description must be cut with …"
        );
        assert!(overview.contains("total: "), "got:\n{overview}");

        assert_eq!(
            LoadedContext::default().render_overview(),
            "context: none loaded"
        );
    }
}
