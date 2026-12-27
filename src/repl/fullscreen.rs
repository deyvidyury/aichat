use super::{run_repl_command, status_info, Repl};

use crate::render::render_error;
use crate::tool::exec::kill_all;
use crate::tui::editor::EditorEvent;
use crate::tui::fullscreen::{
    is_expand_key, is_toggle_key, render, SuspendHub, TerminalSession, ViewState,
};
use crate::tui::sink::{self, outln};
use crate::tui::status::ScreenMode;

use anyhow::{anyhow, Result};
use crossterm::event::{Event, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use futures_util::StreamExt;
use tokio::sync::mpsc;

pub(super) enum FullscreenExit {
    /// Ctrl+T: back to the inline screen.
    Inline,
    /// Ctrl+D, Ctrl+C on empty input or ".exit": leave the REPL.
    Exit,
}

fn is_abort_key(key: KeyEvent) -> bool {
    key.kind == KeyEventKind::Press
        && (key.code == KeyCode::Esc
            || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)))
}

/// Output goes straight to the terminal while a suspended fullscreen UI waits
/// for the approval prompt; dropping restores capture.
struct SuspendGuard;

impl SuspendGuard {
    fn new() -> Self {
        sink::set_suspended(true);
        Self
    }
}

impl Drop for SuspendGuard {
    fn drop(&mut self) {
        sink::set_suspended(false);
    }
}

impl Repl {
    /// Runs the fullscreen UI until the user leaves it. All output produced
    /// while fullscreen is active is captured into the transcript instead of
    /// going to the terminal.
    pub(super) async fn run_fullscreen(&mut self) -> Result<FullscreenExit> {
        crate::tui::block::reset_expansion();
        sink::begin_capture();
        let result = self.fullscreen_loop().await;
        sink::end_capture();
        result
    }

    async fn fullscreen_loop(&mut self) -> Result<FullscreenExit> {
        let (_hub, mut suspend_rx) = SuspendHub::attach();
        let mut session = TerminalSession::enter()?;
        let mut events = EventStream::new();
        let (done_tx, mut done_rx) = mpsc::unbounded_channel::<Result<bool>>();
        let mut running = false;
        let mut scroll_back = 0usize;
        loop {
            let page = self.draw_fullscreen(&mut session, &mut scroll_back)?;
            tokio::select! {
                Some(request) = suspend_rx.recv() => {
                    drop(events);
                    drop(session);
                    let suspender = SuspendGuard::new();
                    let _ = request.suspended.send(());
                    let _ = request.resumed.await;
                    drop(suspender);
                    session = TerminalSession::enter()?;
                    events = EventStream::new();
                }
                maybe_event = events.next() => {
                    let event = match maybe_event {
                        Some(Ok(event)) => event,
                        Some(Err(err)) => return Err(err.into()),
                        None => return Err(anyhow!("terminal event stream ended")),
                    };
                    match event {
                        Event::Key(key) if running => {
                            if is_abort_key(key) && !self.abort_signal.aborted() {
                                self.abort_signal.set_ctrlc();
                                kill_all().await;
                            }
                        }
                        Event::Key(key) if is_toggle_key(key) => {
                            return Ok(FullscreenExit::Inline);
                        }
                        Event::Key(key) if is_expand_key(key) => {
                            crate::tui::block::toggle_expansion();
                        }
                        Event::Key(key) => match key.code {
                            KeyCode::PageUp => scroll_back += page,
                            KeyCode::PageDown => scroll_back = scroll_back.saturating_sub(page),
                            _ => match self.editor.handle_key(key, &mut self.completer) {
                                EditorEvent::Continue => {}
                                EditorEvent::Submit(line) => {
                                    self.abort_signal.reset();
                                    let config = self.config.clone();
                                    let signal = self.abort_signal.clone();
                                    let done_tx = done_tx.clone();
                                    running = true;
                                    tokio::spawn(async move {
                                        let ret = run_repl_command(&config, signal, &line).await;
                                        let _ = done_tx.send(ret);
                                    });
                                }
                                EditorEvent::Interrupt => self.abort_signal.set_ctrlc(),
                                EditorEvent::Exit => return Ok(FullscreenExit::Exit),
                            },
                        },
                        Event::Paste(text) if !running => {
                            self.editor.handle_paste(&text);
                        }
                        _ => {}
                    }
                }
                _ = sink::redraw().notified() => {}
                Some(ret) = done_rx.recv() => {
                    running = false;
                    match ret {
                        Ok(true) => return Ok(FullscreenExit::Exit),
                        Ok(false) => {}
                        Err(err) => {
                            render_error(err);
                            outln!();
                        }
                    }
                }
            }
        }
    }

    fn draw_fullscreen(
        &mut self,
        session: &mut TerminalSession,
        scroll_back: &mut usize,
    ) -> Result<usize> {
        let info = status_info(&self.config, ScreenMode::Fullscreen);
        let width = session.terminal().size()?.width as usize;
        let mut view = ViewState::build(&self.editor, &self.config, &info, *scroll_back, width);
        session.terminal().draw(|frame| render(frame, &mut view))?;
        *scroll_back = view.scroll_back;
        Ok(view.transcript_height.max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abort_key_accepts_esc_and_ctrl_c() {
        assert!(is_abort_key(KeyEvent::new(
            KeyCode::Esc,
            KeyModifiers::NONE
        )));
        assert!(is_abort_key(KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL
        )));
        assert!(!is_abort_key(KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::NONE
        )));
    }
}
