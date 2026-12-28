use crate::config::StateFlags;

/// Provisional crow mascot (text art).
const MASCOT: &str = r#"    ___
   /   \____
  | o  o    \
   \   __   /
    `-'  `-'"#;

/// Welcome header shown once at the start of the REPL. Suppressed when stdout
/// is not a terminal, in agent mode and with RAG active.
pub(crate) fn welcome_header(
    tty: bool,
    state: StateFlags,
    context_summary: Option<&str>,
) -> Option<String> {
    if !tty || state.intersects(StateFlags::AGENT | StateFlags::RAG) {
        return None;
    }
    let name = env!("CARGO_CRATE_NAME");
    let version = env!("CARGO_PKG_VERSION");
    let mut header = format!("{MASCOT}\nWelcome to {name} {version}\n");
    if let Some(summary) = context_summary {
        header.push_str(summary);
        header.push('\n');
    }
    header.push_str(
        "  Ctrl+T fullscreen · Ctrl+O expand last tool · Esc interrupt\nType \".help\" for additional help.",
    );
    Some(header)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn header_shows_mascot_name_tips_and_help_hint() {
        let header = welcome_header(true, StateFlags::empty(), None).unwrap();
        assert!(header.contains(env!("CARGO_CRATE_NAME")));
        assert!(header.contains(env!("CARGO_PKG_VERSION")));
        assert!(header.contains("Ctrl+T"));
        assert!(header.contains("Ctrl+O"));
        assert!(header.contains("Esc"));
        assert!(header.contains(".help"));
        assert!(header.contains("`-'"), "missing mascot:\n{header}");
        assert!(!header.contains("context:"), "got:\n{header}");
    }

    #[test]
    fn header_shows_context_line_when_present() {
        let header = welcome_header(
            true,
            StateFlags::empty(),
            Some("context: 2 AGENTS.md, 1 instructions, 45 skills"),
        )
        .unwrap();
        assert!(
            header.contains("\ncontext: 2 AGENTS.md, 1 instructions, 45 skills\n"),
            "got:\n{header}"
        );
    }

    #[test]
    fn header_is_suppressed_in_pipe() {
        assert_eq!(welcome_header(false, StateFlags::empty(), None), None);
    }

    #[test]
    fn header_is_suppressed_in_agent_and_rag() {
        assert_eq!(welcome_header(true, StateFlags::AGENT, None), None);
        assert_eq!(welcome_header(true, StateFlags::RAG, None), None);
        assert_eq!(
            welcome_header(true, StateFlags::AGENT | StateFlags::RAG, None),
            None
        );
        assert!(welcome_header(true, StateFlags::ROLE | StateFlags::SESSION, None).is_some());
    }
}
