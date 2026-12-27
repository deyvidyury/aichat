use std::io::{self, Write};
use std::sync::{LazyLock, Mutex};

use tokio::sync::Notify;

#[derive(Default)]
struct State {
    capture: bool,
    suspended: bool,
    transcript: String,
    spinner: Option<String>,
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
