use super::RiskClass;

/// How tool calls are gated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(test), expect(dead_code))]
pub(crate) enum ApprovalMode {
    /// Prompt on every tool call.
    Ask,
    /// Prompt only on risky classes; `ReadOnly` and `Network` run free.
    Auto,
    /// Never prompt.
    Yolo,
}

/// Outcome of a permission decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(test), expect(dead_code))]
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
#[cfg_attr(not(test), expect(dead_code))]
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
}
