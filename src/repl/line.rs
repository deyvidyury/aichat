use super::completer::ReplCompleter;

use crate::config::GlobalConfig;
use crate::tui::editor::{Editor, EditorEvent, Menu};
use crate::tui::sanitize::sanitize;
use crate::tui::status::fit_width;

use anyhow::Result;
use crossterm::cursor::{MoveToColumn, MoveToNextLine, MoveUp, SetCursorStyle};
use crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste, Event};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, Clear, ClearType};
use crossterm::{execute, queue};
use nu_ansi_term::Style;
use std::io::{self, Write};
use textwrap::core::display_width;

/// Reads one line with the REPL editor. Raw mode is enabled only while the
/// line is being edited; the guard restores the terminal on every exit path.
pub(super) fn read_line(
    editor: &mut Editor,
    completer: &mut ReplCompleter,
    config: &GlobalConfig,
) -> Result<EditorEvent> {
    let _raw = RawMode::enable()?;
    let mut ui = LineUi::default();
    let left = config.read().render_prompt_left();
    let right = config.read().render_prompt_right();
    let mut out = io::stdout();
    ui.draw(&mut out, editor, &left, &right)?;
    loop {
        match event::read()? {
            Event::Key(key) => match editor.handle_key(key, completer) {
                EditorEvent::Continue => ui.draw(&mut out, editor, &left, &right)?,
                ev @ (EditorEvent::Submit(_) | EditorEvent::Interrupt | EditorEvent::Exit) => {
                    if matches!(ev, EditorEvent::Submit(_)) {
                        ui.commit(&mut out)?;
                    } else {
                        ui.draw(&mut out, editor, &left, &right)?;
                        ui.commit(&mut out)?;
                    }
                    return Ok(ev);
                }
            },
            Event::Paste(text) => {
                editor.handle_paste(&text);
                ui.draw(&mut out, editor, &left, &right)?;
            }
            Event::Resize(..) => ui.draw(&mut out, editor, &left, &right)?,
            _ => {}
        }
    }
}

struct RawMode;

impl RawMode {
    fn enable() -> Result<Self> {
        enable_raw_mode()?;
        let guard = Self;
        execute!(io::stdout(), EnableBracketedPaste)?;
        Ok(guard)
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableBracketedPaste,
            SetCursorStyle::DefaultUserShape
        );
        let _ = disable_raw_mode();
    }
}

/// Screen state of the line being edited: how many rows the last draw left
/// occupied and on which of them the cursor sits.
#[derive(Default)]
struct LineUi {
    rows: usize,
    cursor_row: usize,
}

impl LineUi {
    fn draw<W: Write>(
        &mut self,
        out: &mut W,
        editor: &Editor,
        left: &str,
        right: &str,
    ) -> Result<()> {
        let frame = frame(editor, left, right, terminal_width());
        queue!(out, MoveToColumn(0))?;
        cursor_up(out, self.cursor_row)?;
        queue!(out, Clear(ClearType::FromCursorDown))?;
        for (i, row) in frame.rows.iter().enumerate() {
            if i > 0 {
                write!(out, "\r\n")?;
            }
            out.write_all(row.as_bytes())?;
        }
        cursor_up(out, frame.rows.len() - 1 - frame.cursor_row)?;
        let cursor_style = if editor.is_vi_normal() {
            SetCursorStyle::SteadyBlock
        } else {
            SetCursorStyle::DefaultUserShape
        };
        queue!(out, MoveToColumn(frame.cursor_col as u16), cursor_style)?;
        out.flush()?;
        self.rows = frame.rows.len();
        self.cursor_row = frame.cursor_row;
        Ok(())
    }

    /// Leaves the drawn line on screen and moves below it.
    fn commit<W: Write>(&mut self, out: &mut W) -> Result<()> {
        queue!(out, MoveToNextLine((self.rows - self.cursor_row) as u16))?;
        out.flush()?;
        self.rows = 0;
        self.cursor_row = 0;
        Ok(())
    }
}

fn cursor_up<W: Write>(out: &mut W, n: usize) -> io::Result<()> {
    // `MoveUp(0)` is not portable: some terminals treat it as `MoveUp(1)`.
    if n > 0 {
        queue!(out, MoveUp(n.min(u16::MAX as usize) as u16))?;
    }
    Ok(())
}

fn terminal_width() -> usize {
    crossterm::terminal::size()
        .map(|(w, _)| w as usize)
        .unwrap_or(80)
}

/// Everything one redraw prints: the input rows followed by the completion
/// menu rows, plus where the cursor goes inside the input rows.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Frame {
    rows: Vec<String>,
    cursor_row: usize,
    cursor_col: usize,
}

fn frame(editor: &Editor, left: &str, right: &str, width: usize) -> Frame {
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

fn char_width(c: char) -> usize {
    let mut buf = [0u8; 4];
    display_width(c.encode_utf8(&mut buf))
}

/// Lays out `prefix`, `text` and the right prompt into rows of at most
/// `width` columns. One column is kept free so the terminal never auto-wraps,
/// and the right prompt is right-aligned on the first row.
fn layout(prefix: &str, right: &str, text: &str, cursor: usize, width: usize) -> Frame {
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
    use crate::tui::editor::{Completer, Completion};

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use pretty_assertions::assert_eq;

    struct NoCompletions;

    impl Completer for NoCompletions {
        fn complete(&mut self, _line: &str, _cursor: usize) -> Vec<Completion> {
            vec![]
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
        let mut editor = Editor::new(crate::tui::editor::KeybindingMode::Emacs);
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

    struct FixedCompletions(Vec<Completion>);

    impl Completer for FixedCompletions {
        fn complete(&mut self, _line: &str, _cursor: usize) -> Vec<Completion> {
            self.0.clone()
        }
    }
}
