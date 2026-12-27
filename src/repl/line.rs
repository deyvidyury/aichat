use super::completer::ReplCompleter;

use crate::config::GlobalConfig;
use crate::tui::block::last_block_text;
use crate::tui::editor::{frame, Editor, EditorEvent};
use crate::tui::fullscreen::{is_expand_key, is_toggle_key};
use crate::tui::sanitize::sanitize;

use anyhow::Result;
use crossterm::cursor::{MoveToColumn, MoveToNextLine, MoveUp, SetCursorStyle};
use crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste, Event};
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, Clear, ClearType};
use crossterm::{execute, queue};
use std::io::{self, Write};

/// What reading a line with the inline editor produced.
pub(super) enum LineOutcome {
    Event(EditorEvent),
    /// Ctrl+T: move to the fullscreen UI, keeping the typed buffer.
    Fullscreen,
}

/// Reads one line with the REPL editor. Raw mode is enabled only while the
/// line is being edited; the guard restores the terminal on every exit path.
pub(super) fn read_line(
    editor: &mut Editor,
    completer: &mut ReplCompleter,
    config: &GlobalConfig,
) -> Result<LineOutcome> {
    let _raw = RawMode::enable()?;
    let mut ui = LineUi::default();
    let left = config.read().render_prompt_left();
    let right = config.read().render_prompt_right();
    let mut out = io::stdout();
    ui.draw(&mut out, editor, &left, &right)?;
    loop {
        match event::read()? {
            Event::Key(key) if is_toggle_key(key) => {
                ui.clear(&mut out)?;
                return Ok(LineOutcome::Fullscreen);
            }
            Event::Key(key) if is_expand_key(key) => {
                if let Some(full) = last_block_text() {
                    ui.clear(&mut out)?;
                    print_block(&mut out, &full)?;
                    ui.draw(&mut out, editor, &left, &right)?;
                }
            }
            Event::Key(key) => match editor.handle_key(key, completer) {
                EditorEvent::Continue => ui.draw(&mut out, editor, &left, &right)?,
                ev @ (EditorEvent::Submit(_) | EditorEvent::Interrupt | EditorEvent::Exit) => {
                    if matches!(ev, EditorEvent::Submit(_)) {
                        ui.commit(&mut out)?;
                    } else {
                        ui.draw(&mut out, editor, &left, &right)?;
                        ui.commit(&mut out)?;
                    }
                    return Ok(LineOutcome::Event(ev));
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

    /// Erases the drawn line so the buffer can move to the fullscreen screen.
    fn clear<W: Write>(&mut self, out: &mut W) -> Result<()> {
        queue!(out, MoveToColumn(0))?;
        cursor_up(out, self.cursor_row)?;
        queue!(out, Clear(ClearType::FromCursorDown))?;
        out.flush()?;
        self.rows = 0;
        self.cursor_row = 0;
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

/// Prints the full output of the last tool block above the prompt.
fn print_block<W: Write>(out: &mut W, text: &str) -> io::Result<()> {
    let text = sanitize(text);
    for line in text.trim_end_matches('\n').lines() {
        write!(out, "{line}\r\n")?;
    }
    out.flush()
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
