use crate::config::StateFlags;

/// Provisional crow mascot (text art).
const MASCOT: &str = r#"    ___
   /   \____
  | o  o    \
   \   __   /
    `-'  `-'"#;

/// Welcome header shown once at the start of the REPL. Suppressed when stdout
/// is not a terminal, in agent mode and with RAG active.
pub(crate) fn welcome_header(tty: bool, state: StateFlags) -> Option<String> {
    if !tty || state.intersects(StateFlags::AGENT | StateFlags::RAG) {
        return None;
    }
    let name = env!("CARGO_CRATE_NAME");
    let version = env!("CARGO_PKG_VERSION");
    Some(format!(
        "{MASCOT}\nWelcome to {name} {version}\n  Ctrl+T fullscreen · Ctrl+O expand last tool · Esc interrupt\nType \".help\" for additional help."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn header_shows_mascot_name_tips_and_help_hint() {
        let header = welcome_header(true, StateFlags::empty()).unwrap();
        assert!(header.contains(env!("CARGO_CRATE_NAME")));
        assert!(header.contains(env!("CARGO_PKG_VERSION")));
        assert!(header.contains("Ctrl+T"));
        assert!(header.contains("Ctrl+O"));
        assert!(header.contains("Esc"));
        assert!(header.contains(".help"));
        assert!(header.contains("`-'"), "missing mascot:\n{header}");
    }

    #[test]
    fn header_is_suppressed_in_pipe() {
        assert_eq!(welcome_header(false, StateFlags::empty()), None);
    }

    #[test]
    fn header_is_suppressed_in_agent_and_rag() {
        assert_eq!(welcome_header(true, StateFlags::AGENT), None);
        assert_eq!(welcome_header(true, StateFlags::RAG), None);
        assert_eq!(
            welcome_header(true, StateFlags::AGENT | StateFlags::RAG),
            None
        );
        assert!(welcome_header(true, StateFlags::ROLE | StateFlags::SESSION).is_some());
    }
}
