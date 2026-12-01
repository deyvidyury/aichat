use std::sync::LazyLock;

use crate::function::{FunctionDeclaration, JsonSchema};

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
    use super::*;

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
}
