use std::collections::HashSet;

use anyhow::Result;
use serde::Deserialize;

use crate::tui::sanitize::sanitize;
use crate::utils::read_single_key;

use super::RiskClass;

/// How tool calls are gated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApprovalMode {
    /// Prompt on every tool call.
    Ask,
    /// Prompt only on risky classes; `ReadOnly` and `Network` run free.
    Auto,
    /// Never prompt.
    Yolo,
}

impl std::str::FromStr for ApprovalMode {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "ask" => Ok(ApprovalMode::Ask),
            "auto" => Ok(ApprovalMode::Auto),
            "yolo" => Ok(ApprovalMode::Yolo),
            _ => Err(anyhow::anyhow!(
                "Invalid approval mode '{s}' (expected 'ask', 'auto' or 'yolo')"
            )),
        }
    }
}

/// Outcome of a permission decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    Allow,
    Ask,
    /// Produced by the interactive prompt (and by the non-TTY degradation of
    /// `Ask`), never by [`decide`]. Wired by the dispatch task after 2.13.
    Deny,
}

/// Pure permission gate: maps a mode and a tool's risk class to a decision.
///
/// A session-allowlisted call is always allowed, regardless of mode or class.
/// The policy table (see `context/architecture.md`) is:
///
/// | class    | ask | auto | yolo |
/// |----------|-----|------|------|
/// | ReadOnly | Ask | Allow| Allow|
/// | Network  | Ask | Allow| Allow|
/// | Mutating | Ask | Ask  | Allow|
/// | Shell    | Ask | Ask  | Allow|
/// | Unknown  | Ask | Ask  | Allow|
pub(crate) fn decide(mode: ApprovalMode, class: RiskClass, allowlisted: bool) -> Decision {
    if allowlisted {
        return Decision::Allow;
    }
    match mode {
        ApprovalMode::Yolo => Decision::Allow,
        ApprovalMode::Ask => Decision::Ask,
        ApprovalMode::Auto => match class {
            RiskClass::ReadOnly | RiskClass::Network => Decision::Allow,
            RiskClass::Mutating | RiskClass::Shell | RiskClass::Unknown => Decision::Ask,
        },
    }
}

/// Max chars of the JSON arguments shown in the approval prompt.
const MAX_PROMPT_ARGS_CHARS: usize = 200;

/// Maps a single approval key to its decision, recording `a` (always) into the
/// session allowlist.
fn apply_prompt_key(key: char, allowlist: &mut HashSet<String>, name: &str) -> Decision {
    match key {
        'a' => {
            allowlist.insert(name.to_string());
            Decision::Allow
        }
        'y' => Decision::Allow,
        _ => Decision::Deny,
    }
}

fn approval_prompt_text(name: &str, args: &str, class: RiskClass) -> String {
    let name = sanitize(name);
    let args = sanitize(args);
    let args = if args.chars().count() > MAX_PROMPT_ARGS_CHARS {
        let mut preview: String = args.chars().take(MAX_PROMPT_ARGS_CHARS).collect();
        preview.push_str("...");
        preview
    } else {
        args
    };
    format!(
        "⚙ {name}: {args} [{label}]\n  y = allow once · a = always this tool (session) · n = deny ",
        label = class.label()
    )
}

/// Interactive approval prompt: shows the tool, truncated arguments and risk
/// class, then reads `y`/`a`/`n`. `a` allowlists the tool for the session.
pub(crate) fn prompt_approval(
    name: &str,
    args: &str,
    class: RiskClass,
    allowlist: &mut HashSet<String>,
) -> Result<Decision> {
    let prompt = approval_prompt_text(name, args, class);
    let key = read_single_key(&['y', 'a', 'n'], 'n', &prompt)?;
    Ok(apply_prompt_key(key, allowlist, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSES: [RiskClass; 5] = [
        RiskClass::ReadOnly,
        RiskClass::Network,
        RiskClass::Mutating,
        RiskClass::Shell,
        RiskClass::Unknown,
    ];

    const MODES: [ApprovalMode; 3] = [ApprovalMode::Ask, ApprovalMode::Auto, ApprovalMode::Yolo];

    #[test]
    fn yolo_always_allows() {
        for class in CLASSES {
            assert_eq!(decide(ApprovalMode::Yolo, class, false), Decision::Allow);
        }
    }

    #[test]
    fn ask_always_asks() {
        for class in CLASSES {
            assert_eq!(decide(ApprovalMode::Ask, class, false), Decision::Ask);
        }
    }

    #[test]
    fn auto_allows_only_readonly_and_network() {
        for class in CLASSES {
            let expected = match class {
                RiskClass::ReadOnly | RiskClass::Network => Decision::Allow,
                RiskClass::Mutating | RiskClass::Shell | RiskClass::Unknown => Decision::Ask,
            };
            assert_eq!(decide(ApprovalMode::Auto, class, false), expected);
        }
    }

    #[test]
    fn allowlist_overrides_every_mode_and_class() {
        for mode in MODES {
            for class in CLASSES {
                assert_eq!(decide(mode, class, true), Decision::Allow);
            }
        }
    }

    #[test]
    fn decide_never_returns_deny() {
        for mode in MODES {
            for class in CLASSES {
                for allowlisted in [false, true] {
                    assert_ne!(decide(mode, class, allowlisted), Decision::Deny);
                }
            }
        }
    }

    #[test]
    fn apply_always_records_and_allows() {
        let mut allowlist = HashSet::new();
        assert_eq!(
            apply_prompt_key('a', &mut allowlist, "shell"),
            Decision::Allow
        );
        assert!(allowlist.contains("shell"));
    }

    #[test]
    fn apply_allow_and_deny_do_not_record() {
        let mut allowlist = HashSet::new();
        assert_eq!(
            apply_prompt_key('y', &mut allowlist, "shell"),
            Decision::Allow
        );
        assert_eq!(
            apply_prompt_key('n', &mut allowlist, "shell"),
            Decision::Deny
        );
        assert!(allowlist.is_empty());
    }

    #[test]
    fn approval_prompt_text_truncates_args_and_shows_class() {
        let text = approval_prompt_text("shell", &"x".repeat(500), RiskClass::Shell);
        assert!(text.contains("shell"));
        assert!(text.contains("[Shell]"));
        assert!(text.contains("a = always this tool (session)"));
        assert!(text.len() < 500, "long args must be truncated: {text}");
    }

    #[test]
    fn approval_prompt_text_keeps_short_args_whole() {
        let text = approval_prompt_text("fs_read", "{\"path\":\"a.txt\"}", RiskClass::ReadOnly);
        assert!(text.contains("{\"path\":\"a.txt\"}"));
        assert!(text.contains("[ReadOnly]"));
    }

    #[test]
    fn approval_prompt_text_sanitizes_name_and_args() {
        let text = approval_prompt_text("shell\x1b[2J", "evil\x1b]0;title\x07", RiskClass::Shell);
        assert!(!text.contains('\x1b'), "escape leaked: {text:?}");
        assert!(text.contains("⚙ shell: evil [Shell]"), "got: {text}");
    }

    #[test]
    fn approval_prompt_text_truncates_sanitized_args() {
        let text = approval_prompt_text(
            "shell",
            &format!("\x1b[31m{}", "x".repeat(500)),
            RiskClass::Shell,
        );
        assert_eq!(text.matches('x').count(), MAX_PROMPT_ARGS_CHARS);
        assert!(text.contains("... ["), "got: {text}");
    }

    #[test]
    fn approval_mode_parses_from_lowercase() {
        assert_eq!("ask".parse::<ApprovalMode>().unwrap(), ApprovalMode::Ask);
        assert_eq!("auto".parse::<ApprovalMode>().unwrap(), ApprovalMode::Auto);
        assert_eq!("yolo".parse::<ApprovalMode>().unwrap(), ApprovalMode::Yolo);
    }

    #[test]
    fn approval_mode_rejects_unknown_value() {
        assert!("yoloo".parse::<ApprovalMode>().is_err());
    }
}
