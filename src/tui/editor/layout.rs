use super::{Editor, Menu};

use crate::tui::sanitize::sanitize;
use crate::tui::status::fit_width;

use nu_ansi_term::Style;
use textwrap::core::display_width;

/// Everything one redraw prints: the input rows followed by the completion
/// menu rows, plus where the cursor goes inside the input rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Frame {
    pub(crate) rows: Vec<String>,
    pub(crate) cursor_row: usize,
    pub(crate) cursor_col: usize,
}

pub(crate) fn frame(editor: &Editor, left: &str, right: &str, width: usize) -> Frame {
    let indicator = match editor.search_term() {
        Some(term) => format!(
            "({}reverse-search: {term}) ",
            if editor.search_failed() {
                "failing "
            } else {
                ""
            }
        ),
        None => String::new(),
    };
    let prefix = format!("{left}{indicator}");
    let mut frame = layout(&prefix, right, editor.buffer(), editor.cursor(), width);
    frame.rows.extend(menu_rows(editor.menu(), width));
    frame
}

fn menu_rows(menu: Option<&Menu>, width: usize) -> Vec<String> {
    let Some(menu) = menu else {
        return vec![];
    };
    let max = width.saturating_sub(1);
    menu.candidates()
        .iter()
        .enumerate()
        .map(|(i, candidate)| {
            let mut text = inline(&sanitize(&candidate.value));
            if let Some(description) = &candidate.description {
                text.push_str("  ");
                text.push_str(&inline(&sanitize(description)));
            }
            let text = fit_width(&text, max);
            if i == menu.selected() {
                Style::new().reverse().paint(text).to_string()
            } else {
                text
            }
        })
        .collect()
}

fn inline(text: &str) -> String {
    text.replace(['\n', '\t'], " ")
}

pub(crate) fn char_width(c: char) -> usize {
    let mut buf = [0u8; 4];
    display_width(c.encode_utf8(&mut buf))
}

/// Lays out `prefix`, `text` and the right prompt into rows of at most
/// `width` columns. One column is kept free so the terminal never auto-wraps,
/// and the right prompt is right-aligned on the first row.
pub(crate) fn layout(prefix: &str, right: &str, text: &str, cursor: usize, width: usize) -> Frame {
    let max_cols = width.saturating_sub(1).max(1);
    let right_width = display_width(&sanitize(right));
    let (right, right_width) = if right_width > 0 && right_width < max_cols {
        (right, right_width)
    } else {
        ("", 0)
    };
    let first_limit = max_cols - right_width;

    let mut rows = vec![prefix.to_string()];
    let mut row_widths = vec![display_width(&sanitize(prefix))];
    let mut col = row_widths[0];
    let mut cursor_pos = None;
    for (i, ch) in text.char_indices() {
        if i == cursor {
            cursor_pos = Some((rows.len() - 1, col));
        }
        if ch == '\n' {
            rows.push(String::new());
            row_widths.push(0);
            col = 0;
            continue;
        }
        let w = char_width(ch);
        let limit = if rows.len() == 1 {
            first_limit
        } else {
            max_cols
        };
        if col > 0 && col + w > limit {
            rows.push(String::new());
            row_widths.push(0);
            col = 0;
        }
        rows.last_mut().unwrap().push(ch);
        *row_widths.last_mut().unwrap() += w;
        col += w;
    }
    let (cursor_row, cursor_col) = cursor_pos.unwrap_or((rows.len() - 1, col));
    if !right.is_empty() {
        let pad = first_limit.saturating_sub(row_widths[0]);
        rows[0].push_str(&" ".repeat(pad));
        rows[0].push_str(right);
    }
    Frame {
        rows,
        cursor_row,
        cursor_col,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::editor::{Completer, Completion, Editor, KeybindingMode};

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use pretty_assertions::assert_eq;

    struct NoCompletions;

    impl Completer for NoCompletions {
        fn complete(&mut self, _line: &str, _cursor: usize) -> Vec<Completion> {
            vec![]
        }
    }

    struct FixedCompletions(Vec<Completion>);

    impl Completer for FixedCompletions {
        fn complete(&mut self, _line: &str, _cursor: usize) -> Vec<Completion> {
            self.0.clone()
        }
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn layout_keeps_single_line_and_places_cursor_at_end() {
        let frame = layout("> ", "", "hello", 5, 20);
        assert_eq!(frame.rows, vec!["> hello"]);
        assert_eq!((frame.cursor_row, frame.cursor_col), (0, 7));
    }

    #[test]
    fn layout_places_cursor_inside_the_line() {
        let frame = layout("> ", "", "hello", 2, 20);
        assert_eq!((frame.cursor_row, frame.cursor_col), (0, 4));
    }

    #[test]
    fn layout_wraps_long_line_without_reaching_last_column() {
        // width 10 keeps the last column free: nine columns of content per row.
        let frame = layout("> ", "", "abcdefghij", 10, 10);
        assert_eq!(frame.rows, vec!["> abcdefg", "hij"]);
        assert_eq!((frame.cursor_row, frame.cursor_col), (1, 3));
    }

    #[test]
    fn layout_maps_cursor_across_wrapped_rows() {
        let frame = layout("> ", "", "abcdefghij", 4, 10);
        assert_eq!((frame.cursor_row, frame.cursor_col), (0, 6));
    }

    #[test]
    fn layout_breaks_lines_at_newlines() {
        let frame = layout("> ", "", "ab\ncd", 4, 20);
        assert_eq!(frame.rows, vec!["> ab", "cd"]);
        assert_eq!((frame.cursor_row, frame.cursor_col), (1, 1));
    }

    #[test]
    fn layout_puts_cursor_on_empty_line_after_trailing_newline() {
        let frame = layout("> ", "", "ab\n", 3, 20);
        assert_eq!(frame.rows, vec!["> ab", ""]);
        assert_eq!((frame.cursor_row, frame.cursor_col), (1, 0));
    }

    #[test]
    fn layout_sanitizes_ansi_in_prefix_width() {
        let prefix = "\x1b[32m>\x1b[0m ";
        let frame = layout(prefix, "", "abc", 3, 20);
        assert_eq!(frame.cursor_col, 5);
    }

    #[test]
    fn layout_right_aligns_right_prompt_on_first_row() {
        let frame = layout("> ", "42", "hi", 2, 10);
        assert_eq!(frame.rows, vec!["> hi   42"]);
        assert_eq!(frame.cursor_col, 4);
    }

    #[test]
    fn layout_drops_right_prompt_when_it_does_not_fit() {
        let frame = layout("> ", "very long right prompt", "hi", 2, 10);
        assert_eq!(frame.rows, vec!["> hi"]);
    }

    #[test]
    fn layout_does_not_split_multibyte_chars() {
        let frame = layout("> ", "", "açãoção", 0, 7);
        assert_eq!(frame.rows, vec!["> ação", "ção"]);
    }

    #[test]
    fn frame_shows_completion_menu_with_selected_candidate_reversed() {
        let mut editor = Editor::new(KeybindingMode::Emacs);
        editor.handle_key(key(KeyCode::Char('.')), &mut NoCompletions);
        let completer = vec![
            Completion {
                value: ".help ".to_string(),
                description: Some("Show help".to_string()),
                start: 0,
                end: 1,
            },
            Completion {
                value: ".info ".to_string(),
                description: None,
                start: 0,
                end: 1,
            },
        ];
        let mut completer = FixedCompletions(completer);
        editor.handle_key(key(KeyCode::Tab), &mut completer);
        let frame = frame(&editor, "> ", "", 40);
        assert_eq!(frame.rows[0], "> .help ");
        assert_eq!(frame.rows[1], "\u{1b}[7m.help   Show help\u{1b}[0m");
        assert_eq!(frame.cursor_row, 0);
        assert_eq!(frame.cursor_col, 8);
        assert_eq!(frame.rows[2], ".info ");
    }
}
