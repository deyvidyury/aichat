use std::fs;

use anyhow::{Context, Result};

use crate::utils::temp_file;

pub(crate) mod builtin;
pub(crate) mod exec;
pub(crate) mod permission;

pub(crate) use builtin::declarations;

/// Risk class of a tool. Drives the permission gate: `auto` only auto-allows
/// `ReadOnly` and `Network`; `Mutating`, `Shell` and `Unknown` still prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RiskClass {
    ReadOnly,
    Mutating,
    Shell,
    Network,
    Unknown,
}

impl RiskClass {
    /// Human-readable label shown in approval prompts and status lines.
    pub(crate) fn label(self) -> &'static str {
        match self {
            RiskClass::ReadOnly => "ReadOnly",
            RiskClass::Mutating => "Mutating",
            RiskClass::Shell => "Shell",
            RiskClass::Network => "Network",
            RiskClass::Unknown => "Unknown",
        }
    }

    /// Whether executing a tool of this class spawns a child process that may
    /// write to the terminal (so a spinner must not be drawn while it runs).
    pub(crate) fn spawns_child(self) -> bool {
        matches!(self, RiskClass::Shell | RiskClass::Unknown)
    }
}

/// Static metadata for one built-in tool. This is the single registry used by
/// both classification (`classify`) and, later, declaration and dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ToolSpec {
    pub name: &'static str,
    pub class: RiskClass,
}

const BUILTIN_TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "fs_read",
        class: RiskClass::ReadOnly,
    },
    ToolSpec {
        name: "fs_list",
        class: RiskClass::ReadOnly,
    },
    ToolSpec {
        name: "fs_search",
        class: RiskClass::ReadOnly,
    },
    ToolSpec {
        name: "fs_stat",
        class: RiskClass::ReadOnly,
    },
    ToolSpec {
        name: "fs_write",
        class: RiskClass::Mutating,
    },
    ToolSpec {
        name: "fs_edit",
        class: RiskClass::Mutating,
    },
    ToolSpec {
        name: "fs_rm",
        class: RiskClass::Mutating,
    },
    ToolSpec {
        name: "shell",
        class: RiskClass::Shell,
    },
    ToolSpec {
        name: "http_fetch",
        class: RiskClass::Network,
    },
    ToolSpec {
        name: "todo_write",
        class: RiskClass::ReadOnly,
    },
    ToolSpec {
        name: "skill",
        class: RiskClass::ReadOnly,
    },
];

pub(crate) fn classify(name: &str) -> RiskClass {
    BUILTIN_TOOLS
        .iter()
        .find(|spec| spec.name == name)
        .map(|spec| spec.class)
        .unwrap_or(RiskClass::Unknown)
}

/// Truncates `output` to at most `max` characters, keeping the head and tail
/// with a marker in between. Returns `None` when no truncation is needed.
pub(crate) fn truncate_output(output: &str, max: usize) -> Option<String> {
    let total = output.chars().count();
    if total <= max {
        return None;
    }
    let head_chars = max / 2;
    let tail_chars = max - head_chars;
    let head: String = output.chars().take(head_chars).collect();
    let tail: String = output
        .chars()
        .rev()
        .take(tail_chars)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    Some(format!(
        "{head}\n...[truncated {} chars]...\n{tail}",
        total - max
    ))
}

/// Applies `truncate_output`; when truncation happens, archives the full
/// output to a temp file and cites it in the returned string.
pub(crate) fn truncate_tool_output(output: &str, max: usize) -> Result<String> {
    let Some(truncated) = truncate_output(output, max) else {
        return Ok(output.to_string());
    };
    let path = temp_file("-tool-output-", ".txt");
    fs::write(&path, output)
        .with_context(|| format!("Failed to save tool output to '{}'", path.display()))?;
    Ok(format!(
        "{truncated}\n\n[full output saved to {}]",
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_known_builtins() {
        assert_eq!(classify("fs_read"), RiskClass::ReadOnly);
        assert_eq!(classify("fs_list"), RiskClass::ReadOnly);
        assert_eq!(classify("fs_search"), RiskClass::ReadOnly);
        assert_eq!(classify("fs_stat"), RiskClass::ReadOnly);
        assert_eq!(classify("fs_write"), RiskClass::Mutating);
        assert_eq!(classify("fs_edit"), RiskClass::Mutating);
        assert_eq!(classify("fs_rm"), RiskClass::Mutating);
        assert_eq!(classify("shell"), RiskClass::Shell);
        assert_eq!(classify("http_fetch"), RiskClass::Network);
        assert_eq!(classify("todo_write"), RiskClass::ReadOnly);
        assert_eq!(classify("skill"), RiskClass::ReadOnly);
    }

    #[test]
    fn auto_mode_allows_todo_write_and_ask_prompts() {
        use crate::tool::permission::{decide, ApprovalMode, Decision};
        let class = classify("todo_write");
        assert_eq!(decide(ApprovalMode::Auto, class, false), Decision::Allow);
        assert_eq!(decide(ApprovalMode::Ask, class, false), Decision::Ask);
    }

    #[test]
    fn skill_passes_readonly_gate_in_auto_and_prompts_in_ask() {
        use crate::tool::permission::{decide, ApprovalMode, Decision};
        let class = classify("skill");
        assert_eq!(decide(ApprovalMode::Auto, class, false), Decision::Allow);
        assert_eq!(decide(ApprovalMode::Ask, class, false), Decision::Ask);
        assert_eq!(decide(ApprovalMode::Yolo, class, false), Decision::Allow);
    }

    #[test]
    fn classify_unknown_is_unknown() {
        assert_eq!(classify("my_external_tool"), RiskClass::Unknown);
    }

    #[test]
    fn spawns_child_only_for_shell_and_unknown() {
        assert!(!RiskClass::ReadOnly.spawns_child());
        assert!(!RiskClass::Mutating.spawns_child());
        assert!(RiskClass::Shell.spawns_child());
        assert!(!RiskClass::Network.spawns_child());
        assert!(RiskClass::Unknown.spawns_child());
    }

    #[test]
    fn truncate_output_returns_none_when_at_or_under_max() {
        assert_eq!(truncate_output("hello", 10), None);
        assert_eq!(truncate_output("hello", 5), None);
    }

    #[test]
    fn truncate_output_keeps_head_and_tail() {
        let truncated = truncate_output("abcdefghij", 6).unwrap();
        assert!(truncated.starts_with("abc"), "got: {truncated}");
        assert!(truncated.ends_with("hij"), "got: {truncated}");
        assert!(truncated.contains("truncated 4 chars"), "got: {truncated}");
    }

    #[test]
    fn truncate_tool_output_returns_full_when_under_max() {
        assert_eq!(truncate_tool_output("hello", 100).unwrap(), "hello");
    }

    #[test]
    fn truncate_tool_output_archives_full_output() {
        let output = "x".repeat(1000);
        let result = truncate_tool_output(&output, 100).unwrap();
        let path = result
            .lines()
            .find_map(|line| {
                line.strip_prefix("[full output saved to ")
                    .and_then(|line| line.strip_suffix(']'))
            })
            .expect("missing full-output citation");
        let archived = fs::read_to_string(path).unwrap();
        assert_eq!(archived, output);
        fs::remove_file(path).unwrap();
    }
}
