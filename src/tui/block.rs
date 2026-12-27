use crate::tool::RiskClass;
use crate::tui::sink::outln;
use crate::utils::{color_text, dimmed_text, warning_text, IS_STDOUT_TERMINAL};

use nu_ansi_term::Color;
use serde_json::Value;
use std::time::Duration;

/// Max chars of the JSON arguments shown on a tool call status line.
const MAX_TOOL_CALL_ARGS_CHARS: usize = 120;
/// Max preview lines shown under a failed tool result.
const MAX_RESULT_PREVIEW_LINES: usize = 3;
/// Max chars per preview line.
const MAX_RESULT_PREVIEW_CHARS: usize = 100;

fn is_risky_class(class: RiskClass) -> bool {
    matches!(
        class,
        RiskClass::Mutating | RiskClass::Shell | RiskClass::Unknown
    )
}

fn truncate_display(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut truncated: String = text.chars().take(max).collect();
        truncated.push('…');
        truncated
    }
}

/// Formats the status line for a tool call, or `None` when there is no
/// terminal to draw it on (pipe mode stays silent).
fn tool_call_line(name: &str, args: &str, class: RiskClass, tty: bool) -> Option<String> {
    if !tty {
        return None;
    }
    let args = truncate_display(args, MAX_TOOL_CALL_ARGS_CHARS);
    let head = format!("  → {name} \"{args}\"");
    let label = format!("[{}]", class.label());
    let label = if is_risky_class(class) {
        warning_text(&label)
    } else {
        dimmed_text(&label)
    };
    Some(format!("{} {}", dimmed_text(&head), label))
}

/// Prints the status line for a tool call before it runs (TTY only).
pub(crate) fn print_tool_call(name: &str, args: &str, class: RiskClass) {
    if let Some(line) = tool_call_line(name, args, class, *IS_STDOUT_TERMINAL) {
        outln!("{line}");
    }
}

struct ToolResultSummary {
    ok: bool,
    denied: bool,
    meta: String,
    preview: Option<Vec<String>>,
}

fn output_text(output: &Value) -> String {
    if let Some(stderr) = output.get("stderr").and_then(Value::as_str) {
        if !stderr.is_empty() {
            return stderr.to_string();
        }
    }
    if let Some(stdout) = output.get("stdout").and_then(Value::as_str) {
        return stdout.to_string();
    }
    if let Some(text) = output.as_str() {
        return text.to_string();
    }
    output.to_string()
}

fn line_count_label(lines: usize) -> String {
    if lines == 1 {
        "1 line".to_string()
    } else {
        format!("{lines} lines")
    }
}

fn summarize_tool_result(output: &Value) -> ToolResultSummary {
    if output.is_null() {
        return ToolResultSummary {
            ok: true,
            denied: false,
            meta: "DONE".to_string(),
            preview: None,
        };
    }
    if let Some(error) = output.get("error").and_then(Value::as_str) {
        return ToolResultSummary {
            ok: false,
            denied: error == "denied by user",
            meta: error.to_string(),
            preview: None,
        };
    }

    let text = output_text(output);
    let exit_code = output.get("exit_code").and_then(Value::as_i64);
    let lines = text.lines().count();
    let mut meta = vec![];
    if let Some(code) = exit_code {
        meta.push(format!("exit {code}"));
    }
    meta.push(line_count_label(lines));

    let ok = exit_code.is_none_or(|code| code == 0);
    let preview = if ok {
        None
    } else {
        let preview: Vec<String> = text
            .lines()
            .take(MAX_RESULT_PREVIEW_LINES)
            .map(|line| truncate_display(line, MAX_RESULT_PREVIEW_CHARS))
            .collect();
        (!preview.is_empty()).then_some(preview)
    };

    ToolResultSummary {
        ok,
        denied: false,
        meta: meta.join(", "),
        preview,
    }
}

/// Formats the status lines for a tool result, or `None` when there is no
/// terminal to draw on (pipe mode stays silent).
fn tool_result_lines(
    name: &str,
    output: &Value,
    duration: Duration,
    tty: bool,
) -> Option<Vec<String>> {
    if !tty {
        return None;
    }
    let summary = summarize_tool_result(output);
    let symbol = if summary.ok {
        color_text("✓", Color::Green)
    } else {
        color_text("✗", Color::Red)
    };
    let meta = if summary.denied {
        summary.meta.clone()
    } else {
        format!("{:.2}s, {}", duration.as_secs_f64(), summary.meta)
    };
    let mut lines = vec![format!(
        "  {symbol} {name} {}",
        dimmed_text(&format!("({meta})"))
    )];
    if let Some(preview) = &summary.preview {
        for line in preview {
            lines.push(dimmed_text(&format!("    {line}")));
        }
    }
    Some(lines)
}

/// Prints the status line for a tool result after it runs (TTY only).
pub(crate) fn print_tool_result(name: &str, output: &Value, duration: Duration) {
    let Some(lines) = tool_result_lines(name, output, duration, *IS_STDOUT_TERMINAL) else {
        return;
    };
    for line in lines {
        outln!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::sanitize::sanitize;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn summarize_detects_denied() {
        let summary = summarize_tool_result(&json!({"error": "denied by user"}));
        assert!(!summary.ok);
        assert!(summary.denied);
        assert_eq!(summary.meta, "denied by user");
        assert!(summary.preview.is_none());
    }

    #[test]
    fn summarize_shell_success_counts_stdout_lines() {
        let summary = summarize_tool_result(&json!({
            "exit_code": 0,
            "stdout": "a\nb\n",
            "stderr": ""
        }));
        assert!(summary.ok);
        assert!(!summary.denied);
        assert!(summary.meta.contains("exit 0"), "got: {}", summary.meta);
        assert!(summary.meta.contains("2 lines"), "got: {}", summary.meta);
        assert!(summary.preview.is_none());
    }

    #[test]
    fn summarize_shell_failure_previews_stderr() {
        let summary = summarize_tool_result(&json!({
            "exit_code": 127,
            "stdout": "",
            "stderr": "sh: lsx: command not found\n"
        }));
        assert!(!summary.ok);
        assert!(summary.meta.contains("exit 127"), "got: {}", summary.meta);
        assert!(summary.meta.contains("1 line"), "got: {}", summary.meta);
        assert_eq!(
            summary.preview.unwrap(),
            vec!["sh: lsx: command not found".to_string()]
        );
    }

    #[test]
    fn summarize_string_output_counts_lines() {
        let summary = summarize_tool_result(&json!("hello\nworld"));
        assert!(summary.ok);
        assert_eq!(summary.meta, "2 lines");
        assert!(summary.preview.is_none());
    }

    #[test]
    fn summarize_null_is_done() {
        let summary = summarize_tool_result(&Value::Null);
        assert!(summary.ok);
        assert_eq!(summary.meta, "DONE");
    }

    #[test]
    fn line_count_label_singular_and_plural() {
        assert_eq!(line_count_label(1), "1 line");
        assert_eq!(line_count_label(12), "12 lines");
    }

    #[test]
    fn tool_call_line_is_silent_in_pipe() {
        assert!(tool_call_line("shell", r#"{"command":"ls"}"#, RiskClass::Shell, false).is_none());
    }

    #[test]
    fn tool_call_line_has_two_space_indent_and_current_tokens() {
        let line = tool_call_line("shell", r#"{"command":"ls"}"#, RiskClass::Shell, true).unwrap();
        assert_eq!(sanitize(&line), r#"  → shell "{"command":"ls"}" [Shell]"#);
    }

    #[test]
    fn tool_call_line_truncates_args_with_ellipsis() {
        let args = "x".repeat(200);
        let line = tool_call_line("fs_write", &args, RiskClass::Mutating, true).unwrap();
        let plain = sanitize(&line);
        assert!(plain.ends_with("…\" [Mutating]"), "got: {plain}");
        assert_eq!(plain.matches('x').count(), MAX_TOOL_CALL_ARGS_CHARS);
    }

    #[test]
    fn tool_result_lines_are_silent_in_pipe() {
        let output = json!({"exit_code": 0, "stdout": "hi", "stderr": ""});
        assert!(tool_result_lines("shell", &output, Duration::from_secs(1), false).is_none());
    }

    #[test]
    fn tool_result_lines_render_success_block() {
        let output = json!({"exit_code": 0, "stdout": "a\nb\n", "stderr": ""});
        let lines = tool_result_lines("shell", &output, Duration::from_millis(420), true).unwrap();
        let plain: Vec<String> = lines.iter().map(|line| sanitize(line)).collect();
        assert_eq!(plain, vec!["  ✓ shell (0.42s, exit 0, 2 lines)"]);
    }

    #[test]
    fn tool_result_lines_render_failure_with_preview() {
        let output =
            json!({"exit_code": 127, "stdout": "", "stderr": "sh: lsx: command not found\n"});
        let lines = tool_result_lines("shell", &output, Duration::from_millis(80), true).unwrap();
        let plain: Vec<String> = lines.iter().map(|line| sanitize(line)).collect();
        assert_eq!(
            plain,
            vec![
                "  ✗ shell (0.08s, exit 127, 1 line)",
                "    sh: lsx: command not found",
            ]
        );
    }

    #[test]
    fn tool_result_lines_render_denied_without_duration() {
        let output = json!({"error": "denied by user"});
        let lines = tool_result_lines("shell", &output, Duration::from_secs(1), true).unwrap();
        let plain: Vec<String> = lines.iter().map(|line| sanitize(line)).collect();
        assert_eq!(plain, vec!["  ✗ shell (denied by user)"]);
    }
}
