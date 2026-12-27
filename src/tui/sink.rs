use std::io::{self, Write};
use std::sync::{LazyLock, Mutex};

use crossterm::{cursor, queue, style, terminal};
use textwrap::core::display_width;
use tokio::sync::Notify;

use crate::tui::sanitize::sanitize;
use crate::tui::status::fit_width;
use crate::utils::IS_STDOUT_TERMINAL;

#[derive(Default)]
struct State {
    capture: bool,
    suspended: bool,
    transcript: String,
    spinner: Option<String>,
    live: Vec<String>,
    /// Inline live block rows as last painted, and the width they were
    /// truncated for; needed to clear correctly after a terminal resize.
    painted_live: Vec<String>,
    painted_width: usize,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));
static REDRAW: LazyLock<Notify> = LazyLock::new(Notify::new);

/// True while output is being captured into the fullscreen transcript.
/// False while the fullscreen UI is suspended (approval prompt talks to the
/// terminal directly).
pub(crate) fn capturing() -> bool {
    STATE
        .lock()
        .map(|state| state.capture && !state.suspended)
        .unwrap_or(false)
}

/// Sends everything written through `out!`, `outln!` and `errln!` to the
/// transcript instead of the terminal.
pub(crate) fn begin_capture() {
    if let Ok(mut state) = STATE.lock() {
        state.capture = true;
        state.suspended = false;
        state.transcript.clear();
    }
    redraw().notify_one();
}

pub(crate) fn end_capture() {
    if let Ok(mut state) = STATE.lock() {
        state.capture = false;
        state.suspended = false;
        state.spinner = None;
        state.live.clear();
        state.painted_live.clear();
        state.painted_width = 0;
    }
}

/// While suspended the terminal belongs to whoever asked for it: output goes
/// straight to the terminal and the transcript is kept as is.
pub(crate) fn set_suspended(suspended: bool) {
    if let Ok(mut state) = STATE.lock() {
        state.suspended = suspended;
    }
}

/// Byte length of the captured transcript so far.
pub(crate) fn transcript_len() -> usize {
    STATE
        .lock()
        .map(|state| state.transcript.len())
        .unwrap_or(0)
}

/// Everything captured so far and the active spinner line, if any.
pub(crate) fn snapshot() -> (String, Option<String>) {
    STATE
        .lock()
        .map(|state| (state.transcript.clone(), state.spinner.clone()))
        .unwrap_or_default()
}

/// Wakes the fullscreen draw loop when captured output changes.
pub(crate) fn redraw() -> &'static Notify {
    &REDRAW
}

/// Sets or clears the spinner line drawn by the fullscreen UI.
pub(crate) fn set_spinner(line: Option<String>) {
    if let Ok(mut state) = STATE.lock() {
        state.spinner = line;
    }
    redraw().notify_one();
}

/// Replaces the live shell output block (last lines of a running command).
/// While capturing it wakes the fullscreen draw loop; inline it repaints in
/// place, TTY only.
pub(crate) fn set_live(lines: Vec<String>) {
    let lines: Vec<String> = lines
        .iter()
        .map(|line| sanitize(line).replace('\t', "    "))
        .collect();
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    state.live = lines;
    let capturing = state.capture && !state.suspended;
    #[cfg(test)]
    crate::tui::sink::LIVE_FLUSHES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if capturing {
        drop(state);
        redraw().notify_one();
    } else {
        paint_live(&mut state);
    }
}

/// Lines of the live shell block currently shown.
pub(crate) fn live_lines() -> Vec<String> {
    STATE
        .lock()
        .map(|state| state.live.clone())
        .unwrap_or_default()
}

/// Erases the live block; the tool result summary takes its place.
pub(crate) fn clear_live() {
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    state.live.clear();
    let capturing = state.capture && !state.suspended;
    if capturing {
        drop(state);
        redraw().notify_one();
    } else {
        paint_live(&mut state);
    }
}

/// Rows the previously painted live block occupies at `width` columns. After
/// a resize the terminal may have reflowed those rows, so recompute from the
/// painted text instead of trusting the old line count.
fn painted_rows(painted: &[String], painted_width: usize, width: usize) -> usize {
    if painted.is_empty() {
        return 0;
    }
    if painted_width == width {
        return painted.len();
    }
    let width = width.max(1);
    painted
        .iter()
        .map(|row| display_width(row).max(1).div_ceil(width))
        .sum()
}

fn paint_live(state: &mut State) {
    if !*IS_STDOUT_TERMINAL {
        return;
    }
    let width = terminal::size().map(|(w, _)| w as usize).unwrap_or(80);
    let mut out = io::stdout();
    let rows_up = painted_rows(&state.painted_live, state.painted_width, width);
    if rows_up > 0 {
        let _ = queue!(
            out,
            cursor::MoveToColumn(0),
            cursor::MoveUp(rows_up.min(u16::MAX as usize) as u16),
            terminal::Clear(terminal::ClearType::FromCursorDown)
        );
    }
    let mut painted = Vec::with_capacity(state.live.len());
    for line in &state.live {
        // Two columns of indent plus one free column: printing at the last
        // column can auto-wrap and desync the row count.
        let row = format!("  {}", fit_width(line, width.saturating_sub(3)));
        let _ = queue!(out, style::Print(format!("{row}\r\n")));
        painted.push(row);
    }
    let _ = out.flush();
    state.painted_live = painted;
    state.painted_width = width;
}

#[cfg(test)]
pub(crate) static LIVE_FLUSHES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

fn output(text: &str, stderr: bool) {
    if capturing() {
        if let Ok(mut state) = STATE.lock() {
            state.transcript.push_str(text);
        }
        redraw().notify_one();
        return;
    }
    if stderr {
        let _ = io::stderr().write_all(text.as_bytes());
    } else {
        let mut out = io::stdout();
        let _ = out.write_all(text.as_bytes());
        let _ = out.flush();
    }
}

pub(crate) fn print_raw(text: &str) {
    output(text, false);
}

pub(crate) fn print_line(text: &str) {
    output(&format!("{text}\n"), false);
}

pub(crate) fn print_err_line(text: &str) {
    output(&format!("{text}\n"), true);
}

macro_rules! out {
    ($($arg:tt)*) => { $crate::tui::sink::print_raw(&format!($($arg)*)) };
}

macro_rules! outln {
    () => { $crate::tui::sink::print_line("") };
    ($($arg:tt)*) => { $crate::tui::sink::print_line(&format!($($arg)*)) };
}

macro_rules! errln {
    ($($arg:tt)*) => { $crate::tui::sink::print_err_line(&format!($($arg)*)) };
}

pub(crate) use {errln, out, outln};

#[cfg(test)]
pub(crate) mod tests_support {
    /// Serializes tests that swap the global capture state across modules.
    pub(crate) static TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
}

#[cfg(test)]
mod tests {
    use super::tests_support::TEST_LOCK;
    use super::*;
    use pretty_assertions::assert_eq;

    struct Capture;

    impl Capture {
        fn start() -> Self {
            begin_capture();
            Self
        }
    }

    impl Drop for Capture {
        fn drop(&mut self) {
            end_capture();
        }
    }

    #[test]
    fn capture_collects_print_macros_into_transcript() {
        let _lock = TEST_LOCK.blocking_lock();
        let _capture = Capture::start();
        assert!(capturing());
        out!("a");
        outln!("b");
        outln!();
        errln!("c");
        let (transcript, _) = snapshot();
        assert!(transcript.ends_with("ab\n\nc\n"), "got: {transcript:?}");
    }

    #[test]
    fn end_capture_restores_direct_output() {
        let _lock = TEST_LOCK.blocking_lock();
        drop(Capture::start());
        assert!(!capturing());
    }

    #[test]
    fn begin_capture_clears_previous_transcript() {
        let _lock = TEST_LOCK.blocking_lock();
        let _capture = Capture::start();
        out!("old");
        begin_capture();
        out!("new");
        let (transcript, _) = snapshot();
        assert_eq!(transcript, "new");
    }

    #[test]
    fn spinner_line_is_part_of_the_snapshot() {
        let _lock = TEST_LOCK.blocking_lock();
        let _capture = Capture::start();
        set_spinner(Some("⠋ Waiting 0s".to_string()));
        assert_eq!(snapshot().1.as_deref(), Some("⠋ Waiting 0s"));
        set_spinner(None);
        assert_eq!(snapshot().1, None);
    }

    #[test]
    fn live_lines_are_sanitized_and_cleared() {
        let _lock = TEST_LOCK.blocking_lock();
        let _capture = Capture::start();
        set_live(vec![
            "a\x1b[31mred\x1b[0m".to_string(),
            "\tindent".to_string(),
        ]);
        assert_eq!(
            live_lines(),
            vec!["ared".to_string(), "    indent".to_string()]
        );
        clear_live();
        assert!(live_lines().is_empty());
    }

    #[test]
    fn painted_rows_accounts_for_reflow_after_resize() {
        let painted = vec!["  aaaa".to_string(), "  bbbb".to_string()];
        assert_eq!(painted_rows(&painted, 20, 20), 2);
        assert_eq!(painted_rows(&painted, 20, 6), 2);
        assert_eq!(painted_rows(&painted, 20, 4), 4);
        assert_eq!(painted_rows(&painted, 20, 2), 6);
        assert_eq!(painted_rows(&[], 20, 6), 0);
    }

    #[test]
    fn suspending_pauses_capture_and_keeps_the_transcript() {
        let _lock = TEST_LOCK.blocking_lock();
        let _capture = Capture::start();
        out!("kept");
        set_suspended(true);
        assert!(!capturing());
        set_suspended(false);
        assert!(capturing());
        let (transcript, _) = snapshot();
        assert_eq!(transcript, "kept");
    }

    #[tokio::test]
    async fn captured_output_wakes_the_redraw_waiter() {
        {
            let _lock = TEST_LOCK.lock().await;
            let _capture = Capture::start();
            out!("x");
        }
        tokio::time::timeout(std::time::Duration::from_secs(1), redraw().notified())
            .await
            .expect("captured output must wake the draw loop");
    }
}
