use crate::config::GlobalConfig;
use crate::tui::editor::{char_width, frame, Editor};
use crate::tui::sanitize::sanitize;
use crate::tui::sink;
use crate::tui::status::{status_line, ScreenMode, StatusInfo};

use anyhow::Result;
use crossterm::cursor::Show;
use crossterm::event::{
    DisableBracketedPaste, EnableBracketedPaste, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use ratatui::{Frame, Terminal};
use std::io::{self, Stdout};
use std::sync::{LazyLock, Mutex};
use tokio::sync::{mpsc, oneshot};

/// Screen state owned by the REPL.
pub(crate) struct TuiState {
    pub(crate) screen: ScreenMode,
}

impl Default for TuiState {
    fn default() -> Self {
        Self {
            screen: ScreenMode::Inline,
        }
    }
}

/// Ctrl+T toggles between the inline and fullscreen screens.
pub(crate) fn is_toggle_key(key: KeyEvent) -> bool {
    key.kind == KeyEventKind::Press
        && key.modifiers.contains(KeyModifiers::CONTROL)
        && matches!(key.code, KeyCode::Char('t') | KeyCode::Char('T'))
}

/// Ctrl+O expands the last tool block.
pub(crate) fn is_expand_key(key: KeyEvent) -> bool {
    key.kind == KeyEventKind::Press
        && key.modifiers.contains(KeyModifiers::CONTROL)
        && matches!(key.code, KeyCode::Char('o') | KeyCode::Char('O'))
}

/// Ask from a command task to hand the terminal back while it reads keys
/// itself (the approval prompt).
pub(crate) struct SuspendRequest {
    pub(crate) suspended: oneshot::Sender<()>,
    pub(crate) resumed: oneshot::Receiver<()>,
}

static SUSPEND_TX: LazyLock<Mutex<Option<mpsc::UnboundedSender<SuspendRequest>>>> =
    LazyLock::new(|| Mutex::new(None));

/// Keeps the fullscreen UI paused until dropped.
pub(crate) struct Paused {
    _resumed: Option<oneshot::Sender<()>>,
}

impl Paused {
    fn inactive() -> Self {
        Self { _resumed: None }
    }
}

/// Asks the fullscreen UI to leave the terminal to the caller; returns
/// immediately when no fullscreen UI is attached (inline mode). Drop resumes.
pub(crate) async fn pause() -> Paused {
    let request = SUSPEND_TX.lock().ok().and_then(|tx| tx.clone()).map(|tx| {
        let (suspended_tx, suspended_rx) = oneshot::channel();
        let (resumed_tx, resumed_rx) = oneshot::channel();
        let sent = tx
            .send(SuspendRequest {
                suspended: suspended_tx,
                resumed: resumed_rx,
            })
            .is_ok();
        (sent, suspended_rx, resumed_tx)
    });
    match request {
        Some((true, suspended_rx, resumed_tx)) => {
            let _ = suspended_rx.await;
            Paused {
                _resumed: Some(resumed_tx),
            }
        }
        _ => Paused::inactive(),
    }
}

/// Connected to the UI loop while fullscreen is active; detaches on drop.
pub(crate) struct SuspendHub;

impl SuspendHub {
    pub(crate) fn attach() -> (Self, mpsc::UnboundedReceiver<SuspendRequest>) {
        let (tx, rx) = mpsc::unbounded_channel();
        if let Ok(mut slot) = SUSPEND_TX.lock() {
            *slot = Some(tx);
        }
        (Self, rx)
    }
}

impl Drop for SuspendHub {
    fn drop(&mut self) {
        if let Ok(mut slot) = SUSPEND_TX.lock() {
            *slot = None;
        }
    }
}

/// Alternate-screen session for the fullscreen UI. Entering turns raw mode
/// on; dropping always restores the terminal, on every exit path.
pub(crate) struct TerminalSession {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalSession {
    pub(crate) fn enter() -> Result<Self> {
        enable_raw_mode()?;
        if let Err(err) = execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste) {
            let _ = disable_raw_mode();
            return Err(err.into());
        }
        let mut terminal = match Terminal::new(CrosstermBackend::new(io::stdout())) {
            Ok(terminal) => terminal,
            Err(err) => {
                restore_terminal();
                return Err(err.into());
            }
        };
        if let Err(err) = terminal.clear() {
            restore_terminal();
            return Err(err.into());
        }
        Ok(Self { terminal })
    }

    pub(crate) fn terminal(&mut self) -> &mut Terminal<CrosstermBackend<Stdout>> {
        &mut self.terminal
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        restore_terminal();
    }
}

fn restore_terminal() {
    let _ = execute!(
        io::stdout(),
        Show,
        DisableBracketedPaste,
        LeaveAlternateScreen
    );
    let _ = disable_raw_mode();
}

/// Everything the fullscreen frame shows, recomputed from live state.
#[derive(Debug)]
pub(crate) struct ViewState {
    pub(crate) transcript: String,
    pub(crate) spinner: Option<String>,
    pub(crate) input_rows: Vec<String>,
    pub(crate) cursor_row: usize,
    pub(crate) cursor_col: usize,
    pub(crate) status: Option<String>,
    /// Fixed todos panel rows; empty hides the panel.
    pub(crate) todos: Vec<String>,
    /// Live shell output rows (last lines of the running command).
    pub(crate) live: Vec<String>,
    /// Lines scrolled up from the bottom of the transcript (0 follows the tail).
    pub(crate) scroll_back: usize,
    /// Transcript rows of the last draw; the step for PageUp/PageDown.
    pub(crate) transcript_height: usize,
}

impl ViewState {
    pub(crate) fn build(
        editor: &Editor,
        config: &GlobalConfig,
        info: &StatusInfo,
        scroll_back: usize,
        width: usize,
    ) -> Self {
        let (left, right) = {
            let guard = config.read();
            (guard.render_prompt_left(), guard.render_prompt_right())
        };
        let input = frame(editor, &left, &right, width);
        let (transcript, spinner) = sink::snapshot();
        let transcript = crate::tui::block::expand_transcript(&transcript);
        Self {
            transcript: sanitize(&transcript),
            spinner,
            input_rows: input.rows.iter().map(|row| sanitize(row)).collect(),
            cursor_row: input.cursor_row,
            cursor_col: input.cursor_col,
            status: status_line(info, width, true).map(|line| sanitize(&line)),
            todos: crate::tui::todos::panel_lines(width),
            live: sink::live_lines(),
            scroll_back,
            transcript_height: 0,
        }
    }
}

struct Heights {
    transcript: usize,
    live: usize,
    spinner: usize,
    todos: usize,
    input: usize,
    status: usize,
}

fn layout_heights(
    height: usize,
    input_rows: usize,
    has_spinner: bool,
    todo_rows: usize,
    live_rows: usize,
) -> Heights {
    let status = usize::from(height > 0);
    let mut rest = height - status;
    let input = input_rows.min(rest);
    rest -= input;
    let spinner = usize::from(has_spinner && rest > 0);
    rest -= spinner;
    let todos = todo_rows.min(rest);
    rest -= todos;
    let live = live_rows.min(rest);
    rest -= live;
    Heights {
        transcript: rest,
        live,
        spinner,
        todos,
        input,
        status,
    }
}

/// Hard-wraps sanitized text into display rows of at most `width` columns,
/// never splitting a multibyte character.
fn wrap_rows(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rows = Vec::new();
    for line in text.split('\n') {
        let mut row = String::new();
        let mut col = 0;
        for c in line.chars() {
            let w = char_width(c);
            if col > 0 && col + w > width {
                rows.push(std::mem::take(&mut row));
                col = 0;
            }
            row.push(c);
            col += w;
        }
        rows.push(row);
    }
    rows
}

/// Draws transcript (scrolled), live shell output, spinner, input with cursor
/// and status line.
pub(crate) fn render(frame: &mut Frame, view: &mut ViewState) {
    let area = frame.area();
    let heights = layout_heights(
        area.height as usize,
        view.input_rows.len(),
        view.spinner.is_some(),
        view.todos.len(),
        view.live.len(),
    );
    view.transcript_height = heights.transcript;

    let mut y = area.y;
    if heights.transcript > 0 {
        let rect = Rect::new(area.x, y, area.width, heights.transcript as u16);
        let rows = wrap_rows(&view.transcript, rect.width as usize);
        let max_scroll = rows.len().saturating_sub(heights.transcript);
        view.scroll_back = view.scroll_back.min(max_scroll);
        let scroll = (max_scroll - view.scroll_back).min(u16::MAX as usize) as u16;
        let paragraph = Paragraph::new(rows.join("\n"));
        frame.render_widget(paragraph.scroll((scroll, 0)), rect);
        y += heights.transcript as u16;
    } else {
        view.scroll_back = 0;
    }
    for i in 0..heights.live {
        let row = view.live.get(i).map(String::as_str).unwrap_or("");
        let rect = Rect::new(area.x, y + i as u16, area.width, 1);
        frame.render_widget(Line::raw(row), rect);
    }
    y += heights.live as u16;
    if heights.spinner > 0 {
        let rect = Rect::new(area.x, y, area.width, 1);
        frame.render_widget(Line::raw(view.spinner.as_deref().unwrap_or_default()), rect);
        y += 1;
    }
    for i in 0..heights.todos {
        let row = view.todos.get(i).map(String::as_str).unwrap_or("");
        let rect = Rect::new(area.x, y + i as u16, area.width, 1);
        frame.render_widget(Line::raw(row), rect);
    }
    y += heights.todos as u16;
    for i in 0..heights.input {
        let row = view.input_rows.get(i).map(String::as_str).unwrap_or("");
        let rect = Rect::new(area.x, y + i as u16, area.width, 1);
        frame.render_widget(Line::raw(row), rect);
    }
    if view.cursor_row < heights.input {
        let col = view.cursor_col.min(area.width.saturating_sub(1) as usize) as u16;
        frame.set_cursor_position((area.x + col, y + view.cursor_row as u16));
    }
    y += heights.input as u16;
    if heights.status > 0 {
        let rect = Rect::new(area.x, y, area.width, 1);
        frame.render_widget(Line::raw(view.status.as_deref().unwrap_or_default()), rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use ratatui::backend::TestBackend;

    fn view(transcript: &str, input_rows: &[&str]) -> ViewState {
        ViewState {
            transcript: transcript.to_string(),
            spinner: None,
            input_rows: input_rows.iter().map(|row| row.to_string()).collect(),
            cursor_row: 0,
            cursor_col: 0,
            status: Some("deepseek-chat · auto".to_string()),
            todos: Vec::new(),
            live: Vec::new(),
            scroll_back: 0,
            transcript_height: 0,
        }
    }

    fn draw(view: &mut ViewState, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| render(frame, view)).unwrap();
        let buffer = terminal.backend().buffer();
        buffer
            .content()
            .chunks(width as usize)
            .map(|row| {
                let line: String = row.iter().map(|cell| cell.symbol()).collect();
                line.trim_end().to_string()
            })
            .collect()
    }

    #[test]
    fn render_puts_transcript_input_and_status_in_place() {
        let mut state = view("hello\nworld", &["> hi"]);
        state.cursor_col = 4;
        let rows = draw(&mut state, 40, 10);
        assert_eq!(rows[0], "hello");
        assert_eq!(rows[1], "world");
        assert_eq!(rows[8], "> hi");
        assert_eq!(rows[9], "deepseek-chat · auto");
        assert_eq!(state.transcript_height, 8);
    }

    #[test]
    fn render_sets_cursor_on_the_input_row() {
        let mut state = view("", &["> hi"]);
        state.cursor_col = 4;
        let mut terminal = Terminal::new(TestBackend::new(40, 6)).unwrap();
        terminal.draw(|frame| render(frame, &mut state)).unwrap();
        let backend = terminal.backend();
        assert_eq!(backend.cursor_position(), (4, 4).into());
    }

    #[test]
    fn render_follows_the_transcript_tail_by_default() {
        let transcript = numbered_lines(20);
        let mut state = view(&transcript, &["> "]);
        let rows = draw(&mut state, 30, 5);
        assert_eq!(state.transcript_height, 3);
        assert_eq!(rows[0], "line 18");
        assert_eq!(rows[1], "line 19");
        assert_eq!(rows[2], "line 20");
    }

    #[test]
    fn render_scroll_back_shows_older_lines_and_clamps() {
        let transcript = numbered_lines(20);
        let mut state = view(&transcript, &["> "]);
        state.scroll_back = 2;
        let rows = draw(&mut state, 30, 5);
        assert_eq!(rows[0], "line 16");
        assert_eq!(rows[2], "line 18");

        state.scroll_back = 999;
        draw(&mut state, 30, 5);
        assert_eq!(state.scroll_back, 17);
    }

    #[test]
    fn render_shows_spinner_above_input() {
        let mut state = view("answer", &["> "]);
        state.spinner = Some("⠋ Waiting for model 0s".to_string());
        let rows = draw(&mut state, 30, 6);
        assert_eq!(state.transcript_height, 3);
        assert_eq!(rows[0], "answer");
        assert_eq!(rows[3], "⠋ Waiting for model 0s");
        assert_eq!(rows[4], ">");
        assert_eq!(rows[5], "deepseek-chat · auto");
    }

    #[test]
    fn render_shows_live_shell_lines_below_the_transcript() {
        let mut state = view("answer", &["> "]);
        state.live = vec!["one".to_string(), "two".to_string()];
        let rows = draw(&mut state, 30, 8);
        assert_eq!(state.transcript_height, 4);
        assert_eq!(rows[0], "answer");
        assert_eq!(rows[4], "one");
        assert_eq!(rows[5], "two");
        assert_eq!(rows[6], ">");
        assert_eq!(rows[7], "deepseek-chat · auto");
    }

    #[test]
    fn render_shows_todos_panel_above_input() {
        let mut state = view("answer", &["> "]);
        state.todos = vec![
            "todos (1/2 done)".to_string(),
            "  ✓ read spec".to_string(),
            "  · run tests".to_string(),
        ];
        let rows = draw(&mut state, 40, 8);
        assert_eq!(state.transcript_height, 3);
        assert_eq!(rows[0], "answer");
        assert_eq!(rows[3], "todos (1/2 done)");
        assert_eq!(rows[4], "  ✓ read spec");
        assert_eq!(rows[5], "  · run tests");
        assert_eq!(rows[6], ">");
        assert_eq!(rows[7], "deepseek-chat · auto");
    }

    #[test]
    fn render_clamps_todos_panel_to_free_rows() {
        let mut state = view("", &["> "]);
        state.todos = vec!["todos".to_string(); 10];
        let rows = draw(&mut state, 40, 5);
        assert_eq!(state.transcript_height, 0);
        assert_eq!(rows[0], "todos");
        assert_eq!(rows[2], "todos");
        assert_eq!(rows[3], ">");
        assert_eq!(rows[4], "deepseek-chat · auto");
    }

    #[test]
    fn render_survives_tiny_terminals() {
        let mut state = view("hello\nworld", &["> a", "> b", "> c"]);
        let rows = draw(&mut state, 10, 1);
        assert_eq!(rows, vec!["deepseek-c"]);
        let rows = draw(&mut state, 20, 2);
        assert_eq!(rows[0], "> a");
        assert_eq!(rows[1], "deepseek-chat · auto");
    }

    #[test]
    fn wrap_rows_hard_wraps_and_keeps_multibyte_chars() {
        assert_eq!(wrap_rows("açãoção", 4), vec!["ação", "ção"]);
        assert_eq!(wrap_rows("ab\ncd", 10), vec!["ab", "cd"]);
        assert_eq!(wrap_rows("abcd", 2), vec!["ab", "cd"]);
    }

    fn numbered_lines(count: usize) -> String {
        (1..=count)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    static SUSPEND_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[tokio::test]
    async fn pause_without_fullscreen_returns_immediately() {
        let _lock = SUSPEND_TEST_LOCK.lock().await;
        let paused = pause().await;
        drop(paused);
    }

    #[tokio::test]
    async fn pause_handshakes_with_the_attached_ui() {
        let _lock = SUSPEND_TEST_LOCK.lock().await;
        let (_hub, mut rx) = SuspendHub::attach();
        let waiter = tokio::spawn(async { pause().await });
        let request = rx.recv().await.expect("suspend request");
        let _ = request.suspended.send(());
        let paused = tokio::time::timeout(std::time::Duration::from_secs(1), waiter)
            .await
            .expect("pause must return after the UI suspends")
            .unwrap();
        drop(paused);
        // The resumed channel only wakes the UI; a closed sender is a wake too.
        let _ = tokio::time::timeout(std::time::Duration::from_secs(1), request.resumed)
            .await
            .expect("dropping Paused must wake the UI");
    }
}
