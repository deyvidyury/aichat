pub(crate) mod builtin;
pub(crate) mod exec;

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
];

#[cfg_attr(not(test), expect(dead_code))]
pub(crate) fn classify(name: &str) -> RiskClass {
    BUILTIN_TOOLS
        .iter()
        .find(|spec| spec.name == name)
        .map(|spec| spec.class)
        .unwrap_or(RiskClass::Unknown)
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
    }

    #[test]
    fn classify_unknown_is_unknown() {
        assert_eq!(classify("my_external_tool"), RiskClass::Unknown);
    }
}
