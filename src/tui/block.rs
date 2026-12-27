use crate::tool::RiskClass;
use crate::tui::sanitize::sanitize;
use crate::tui::sink::{self, outln};
use crate::utils::{color_text, dimmed_text, warning_text, IS_STDOUT_TERMINAL};

use nu_ansi_term::Color;
use serde_json::Value;
use std::fs;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

/// Max chars of the JSON arguments shown on a tool call status line.
const MAX_TOOL_CALL_ARGS_CHARS: usize = 120;
/// Max preview lines shown under a failed tool result.
const MAX_RESULT_PREVIEW_LINES: usize = 3;
/// Max chars per preview line.
const MAX_RESULT_PREVIEW_CHARS: usize = 100;
/// Citation appended by `truncate_tool_output` when the full output is archived.
const SAVED_OUTPUT_PREFIX: &str = "[full output saved to ";

/// Last tool result, kept for Ctrl+O expansion.
struct LastBlock {
    full: String,
    /// End of the block in the captured fullscreen transcript, when it was
    /// printed while capturing.
    end_offset: Option<usize>,
    expanded: bool,
}

static LAST_BLOCK: LazyLock<Mutex<Option<LastBlock>>> = LazyLock::new(|| Mutex::new(None));

fn remember_block(full: String, end_offset: Option<usize>) {
    if let Ok(mut slot) = LAST_BLOCK.lock() {
        *slot = Some(LastBlock {
            full,
            end_offset,
            expanded: false,
        });
    }
}

/// Full text of the last tool result, for reprinting it in inline mode.
pub(crate) fn last_block_text() -> Option<String> {
    LAST_BLOCK
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(|block| block.full.clone()))
}

/// Expands or collapses the last block in the fullscreen transcript.
pub(crate) fn toggle_expansion() {
    if let Ok(mut slot) = LAST_BLOCK.lock() {
        if let Some(block) = slot.as_mut() {
            block.expanded = !block.expanded;
        }
    }
}

/// The fullscreen transcript starts over, so the block position and the
/// expanded state no longer apply; the full text stays for inline Ctrl+O.
pub(crate) fn reset_expansion() {
    if let Ok(mut slot) = LAST_BLOCK.lock() {
        if let Some(block) = slot.as_mut() {
            block.expanded = false;
            block.end_offset = None;
        }
    }
}

/// Adds the full output of the last block right after it when expanded.
pub(crate) fn expand_transcript(transcript: &str) -> String {
    let expanded = LAST_BLOCK.lock().ok().and_then(|slot| {
        slot.as_ref()
            .filter(|block| block.expanded)
            .map(|block| (block.end_offset, block.full.clone()))
    });
    let Some((end_offset, full)) = expanded else {
        return transcript.to_string();
    };
    let mut at = end_offset.unwrap_or(transcript.len()).min(transcript.len());
    while !transcript.is_char_boundary(at) {
        at -= 1;
    }
    let full = full.trim_end_matches('\n');
    let mut out = String::with_capacity(transcript.len() + full.len() + 1);
    out.push_str(&transcript[..at]);
    out.push_str(full);
    out.push('\n');
    out.push_str(&transcript[at..]);
    out
}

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
    let name = sanitize(name);
    let args = truncate_display(&sanitize(args), MAX_TOOL_CALL_ARGS_CHARS);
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
            meta: sanitize(error),
            preview: None,
        };
    }

    let text = sanitize(&output_text(output));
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
    let name = sanitize(name);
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

/// Reads the archived output cited by a truncation notice, recovering the
/// plain text from the stored JSON value.
fn archived_output(text: &str) -> Option<String> {
    let path = text.lines().rev().find_map(|line| {
        line.trim()
            .strip_prefix(SAVED_OUTPUT_PREFIX)
            .and_then(|line| line.strip_suffix(']'))
    })?;
    let contents = fs::read_to_string(path).ok()?;
    Some(
        serde_json::from_str::<Value>(&contents)
            .map(|value| output_text(&value))
            .unwrap_or(contents),
    )
}

fn full_output_text(output: &Value) -> String {
    let text = output_text(output);
    archived_output(&text).unwrap_or(text)
}

/// Prints the status line for a tool result after it runs (TTY only).
pub(crate) fn print_tool_result(name: &str, output: &Value, duration: Duration) {
    let todo_changed = name == "todo_write" && crate::tui::todos::take_dirty();
    let Some(lines) = tool_result_lines(name, output, duration, *IS_STDOUT_TERMINAL) else {
        return;
    };
    for line in lines {
        outln!("{line}");
    }
    // Fullscreen draws the fixed panel instead of a transcript block.
    if todo_changed && !sink::capturing() {
        crate::tui::todos::print_inline();
    }
    let end_offset = sink::capturing().then(sink::transcript_len);
    remember_block(full_output_text(output), end_offset);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::sanitize::sanitize;
    use crate::utils::temp_file;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    static BLOCK_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn clear_block() {
        if let Ok(mut slot) = LAST_BLOCK.lock() {
            *slot = None;
        }
    }

    #[test]
    fn full_output_text_reads_archived_file() {
        let path = temp_file("-block-test-", ".txt");
        fs::write(
            &path,
            r#"{"exit_code":0,"stdout":"full line\n","stderr":""}"#,
        )
        .unwrap();
        let output = json!(format!("head\n[full output saved to {}]", path.display()));
        assert_eq!(full_output_text(&output), "full line\n");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn full_output_text_keeps_plain_output_and_missing_archive() {
        assert_eq!(full_output_text(&json!("plain")), "plain");
        let output = json!("head\n[full output saved to /no/such/file]");
        assert_eq!(
            full_output_text(&output),
            "head\n[full output saved to /no/such/file]"
        );
    }

    #[test]
    fn expand_transcript_inserts_full_output_at_block_end_when_expanded() {
        let _lock = BLOCK_TEST_LOCK.lock().unwrap();
        let transcript = "head\nnow\n tail";
        remember_block("full\nline\n".to_string(), Some(5));
        assert_eq!(expand_transcript(transcript), transcript);
        toggle_expansion();
        assert_eq!(
            expand_transcript(transcript),
            "head\nfull\nline\nnow\n tail"
        );
        toggle_expansion();
        assert_eq!(expand_transcript(transcript), transcript);
        clear_block();
    }

    #[test]
    fn reset_expansion_keeps_full_text_for_inline() {
        let _lock = BLOCK_TEST_LOCK.lock().unwrap();
        remember_block("full\nline\n".to_string(), Some(5));
        toggle_expansion();
        reset_expansion();
        assert_eq!(expand_transcript("head\nnow"), "head\nnow");
        assert_eq!(last_block_text().as_deref(), Some("full\nline\n"));
        clear_block();
    }

    #[test]
    fn toggle_and_expand_without_block_are_noops() {
        let _lock = BLOCK_TEST_LOCK.lock().unwrap();
        clear_block();
        toggle_expansion();
        reset_expansion();
        assert_eq!(last_block_text(), None);
        assert_eq!(expand_transcript("kept"), "kept");
    }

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
    fn tool_call_line_sanitizes_name_and_args() {
        let line = tool_call_line(
            "shell\x1b[2J",
            "\x1b[31m{\"command\":\"ls\"}\x1b[0m",
            RiskClass::Shell,
            true,
        )
        .unwrap();
        assert_eq!(sanitize(&line), r#"  → shell "{"command":"ls"}" [Shell]"#);
    }

    #[test]
    fn tool_call_line_truncates_sanitized_args_not_escapes() {
        let args = format!("\x1b[31m{}\x1b[0m", "x".repeat(200));
        let line = tool_call_line("fs_write", &args, RiskClass::Mutating, true).unwrap();
        let plain = sanitize(&line);
        assert!(plain.ends_with("…\" [Mutating]"), "got: {plain}");
        assert_eq!(plain.matches('x').count(), MAX_TOOL_CALL_ARGS_CHARS);
    }

    #[test]
    fn tool_result_lines_sanitize_name_and_preview() {
        let output = json!({
            "exit_code": 1,
            "stdout": "",
            "stderr": "\x1b[2Jbad\x1b[0m\n"
        });
        let lines = tool_result_lines(
            "shell\x1b]0;title\x07",
            &output,
            Duration::from_millis(80),
            true,
        )
        .unwrap();
        let plain: Vec<String> = lines.iter().map(|line| sanitize(line)).collect();
        assert_eq!(plain, vec!["  ✗ shell (0.08s, exit 1, 1 line)", "    bad"]);
    }

    #[test]
    fn tool_result_lines_sanitize_error_meta() {
        let output = json!({ "error": "bad \x1b[2Jinput" });
        let lines = tool_result_lines("fs_read", &output, Duration::from_secs(1), true).unwrap();
        let plain: Vec<String> = lines.iter().map(|line| sanitize(line)).collect();
        assert_eq!(plain, vec!["  ✗ fs_read (1.00s, bad input)"]);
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
