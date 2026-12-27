use super::{poll_abort_signal, wait_abort_signal, AbortSignal, IS_STDOUT_TERMINAL};

use crate::tui::sanitize::sanitize;
use crate::tui::sink;

use anyhow::{bail, Result};
use crossterm::{cursor, queue, style, terminal};
use std::{
    future::Future,
    io::{stdout, Write},
    time::{Duration, Instant},
};
use tokio::{
    sync::{
        mpsc::{self, UnboundedReceiver},
        oneshot,
    },
    time::{interval, MissedTickBehavior},
};

const SPINNER_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
/// One frame per 80 ms while a phase is active.
const FRAME_INTERVAL: Duration = Duration::from_millis(80);

fn format_spinner_line(index: usize, message: &str, elapsed: Duration) -> String {
    let message = sanitize(message).replace(['\n', '\t'], " ");
    if message.is_empty() {
        return String::new();
    }
    let frame = SPINNER_FRAMES[index % SPINNER_FRAMES.len()];
    format!("{frame} {message} {}s", elapsed.as_secs())
}

#[derive(Debug, Default)]
struct SpinnerInner {
    index: usize,
    message: String,
    started: Option<Instant>,
}

impl SpinnerInner {
    fn step(&mut self) -> Result<()> {
        if !*IS_STDOUT_TERMINAL || self.message.is_empty() {
            return Ok(());
        }
        let elapsed = self
            .started
            .map(|started| started.elapsed())
            .unwrap_or_default();
        let line = format_spinner_line(self.index, &self.message, elapsed);
        if sink::capturing() {
            self.index += 1;
            sink::set_spinner(Some(line));
            return Ok(());
        }
        let mut writer = stdout();
        queue!(
            writer,
            cursor::MoveToColumn(0),
            style::Print(line),
            cursor::Hide
        )?;
        writer.flush()?;
        self.index += 1;
        Ok(())
    }

    fn set_message(&mut self, message: String) -> Result<()> {
        self.clear_message()?;
        if !message.is_empty() {
            self.message = message;
            self.started = Some(Instant::now());
            self.index = 0;
        }
        Ok(())
    }

    fn clear_message(&mut self) -> Result<()> {
        if !*IS_STDOUT_TERMINAL || self.message.is_empty() {
            return Ok(());
        }
        self.message.clear();
        self.started = None;
        if sink::capturing() {
            sink::set_spinner(None);
            return Ok(());
        }
        let mut writer = stdout();
        queue!(
            writer,
            cursor::MoveToColumn(0),
            terminal::Clear(terminal::ClearType::FromCursorDown),
            cursor::Show
        )?;
        writer.flush()?;
        Ok(())
    }
}

#[derive(Clone)]
pub struct Spinner(mpsc::UnboundedSender<SpinnerEvent>);

impl Spinner {
    pub fn create(message: &str) -> (Self, UnboundedReceiver<SpinnerEvent>) {
        let (tx, spinner_rx) = mpsc::unbounded_channel();
        let spinner = Spinner(tx);
        let _ = spinner.set_message(message.to_string());
        (spinner, spinner_rx)
    }

    pub fn set_message(&self, message: String) -> Result<()> {
        self.0.send(SpinnerEvent::SetMessage(message))?;
        std::thread::sleep(Duration::from_millis(10));
        Ok(())
    }

    pub fn stop(&self) {
        let _ = self.0.send(SpinnerEvent::Stop);
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub enum SpinnerEvent {
    SetMessage(String),
    Stop,
}

pub fn spawn_spinner(message: &str) -> Spinner {
    let (spinner, mut spinner_rx) = Spinner::create(message);
    tokio::spawn(async move {
        let mut spinner = SpinnerInner::default();
        loop {
            // No timer while there is no active phase.
            match spinner_rx.recv().await {
                Some(SpinnerEvent::SetMessage(message)) => spinner.set_message(message)?,
                Some(SpinnerEvent::Stop) | None => break,
            }
            if spinner.message.is_empty() {
                continue;
            }
            let mut interval = interval(FRAME_INTERVAL);
            interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    evt = spinner_rx.recv() => {
                        match evt {
                            Some(SpinnerEvent::SetMessage(message)) => {
                                spinner.set_message(message)?;
                                if spinner.message.is_empty() {
                                    break;
                                }
                            }
                            Some(SpinnerEvent::Stop) | None => {
                                spinner.clear_message()?;
                                return Ok::<(), anyhow::Error>(());
                            }
                        }
                    }
                    _ = interval.tick() => {
                        spinner.step()?;
                    }
                }
            }
        }
        spinner.clear_message()?;
        Ok::<(), anyhow::Error>(())
    });
    spinner
}

pub async fn abortable_run_with_spinner<F, T>(
    task: F,
    message: &str,
    abort_signal: AbortSignal,
) -> Result<T>
where
    F: Future<Output = Result<T>>,
{
    let (_, spinner_rx) = Spinner::create(message);
    abortable_run_with_spinner_rx(task, spinner_rx, abort_signal).await
}

pub async fn abortable_run_with_spinner_rx<F, T>(
    task: F,
    spinner_rx: UnboundedReceiver<SpinnerEvent>,
    abort_signal: AbortSignal,
) -> Result<T>
where
    F: Future<Output = Result<T>>,
{
    if *IS_STDOUT_TERMINAL {
        let (done_tx, done_rx) = oneshot::channel();
        let run_task = async {
            tokio::select! {
                ret = task => {
                    let _ = done_tx.send(());
                    ret
                }
                _ = tokio::signal::ctrl_c() => {
                    abort_signal.set_ctrlc();
                    let _ = done_tx.send(());
                    bail!("Aborted!")
                },
                _ = wait_abort_signal(&abort_signal) => {
                    let _ = done_tx.send(());
                    bail!("Aborted.");
                },
            }
        };
        let (task_ret, spinner_ret) = tokio::join!(
            run_task,
            run_abortable_spinner(spinner_rx, done_rx, abort_signal.clone())
        );
        spinner_ret?;
        task_ret
    } else {
        task.await
    }
}

async fn run_abortable_spinner(
    mut spinner_rx: UnboundedReceiver<SpinnerEvent>,
    mut done_rx: oneshot::Receiver<()>,
    abort_signal: AbortSignal,
) -> Result<()> {
    let mut spinner = SpinnerInner::default();
    loop {
        if abort_signal.aborted() {
            break;
        }

        tokio::time::sleep(FRAME_INTERVAL).await;

        match done_rx.try_recv() {
            Ok(_) | Err(oneshot::error::TryRecvError::Closed) => {
                break;
            }
            _ => {}
        }

        match spinner_rx.try_recv() {
            Ok(SpinnerEvent::SetMessage(message)) => {
                spinner.set_message(message)?;
            }
            Ok(SpinnerEvent::Stop) => {
                spinner.clear_message()?;
            }
            Err(_) => {}
        }

        if poll_abort_signal(&abort_signal)? {
            break;
        }

        spinner.step()?;
    }

    spinner.clear_message()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn formats_frame_message_and_elapsed_seconds() {
        let line = format_spinner_line(0, "Waiting for model", Duration::from_millis(1400));
        assert_eq!(line, "⠋ Waiting for model 1s");
    }

    #[test]
    fn frames_cycle_and_wrap() {
        let elapsed = Duration::ZERO;
        assert_eq!(
            format_spinner_line(1, "Running fs_read", elapsed),
            "⠙ Running fs_read 0s"
        );
        assert_eq!(
            format_spinner_line(SPINNER_FRAMES.len(), "Running fs_read", elapsed),
            format_spinner_line(0, "Running fs_read", elapsed)
        );
    }

    #[test]
    fn empty_message_draws_nothing() {
        assert_eq!(format_spinner_line(0, "", Duration::from_secs(3)), "");
    }

    #[test]
    fn spinner_line_sanitizes_and_flattens_message() {
        let line = format_spinner_line(0, "Running evil\x1b[2J\nname", Duration::from_secs(1));
        assert_eq!(line, "⠋ Running evil name 1s");
    }

    #[test]
    fn elapsed_uses_whole_seconds() {
        assert_eq!(
            format_spinner_line(2, "Generating", Duration::from_millis(999)),
            "⠹ Generating 0s"
        );
        assert_eq!(
            format_spinner_line(2, "Generating", Duration::from_secs(65)),
            "⠹ Generating 65s"
        );
    }
}
