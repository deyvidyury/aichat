mod markdown;
mod stream;

pub use self::markdown::{MarkdownRender, RenderOptions};
use self::stream::{capture_stream, markdown_stream, raw_stream};

use crate::tui::sanitize::sanitize;
use crate::tui::sink::{self, errln};
use crate::utils::{error_text, pretty_error, AbortSignal, IS_STDOUT_TERMINAL};
use crate::{client::SseEvent, config::GlobalConfig};

use anyhow::Result;
use tokio::sync::mpsc::UnboundedReceiver;

pub async fn render_stream(
    rx: UnboundedReceiver<SseEvent>,
    config: &GlobalConfig,
    abort_signal: AbortSignal,
) -> Result<()> {
    let ret = if sink::capturing() {
        capture_stream(rx, &abort_signal).await
    } else if *IS_STDOUT_TERMINAL && config.read().highlight {
        let render_options = config.read().render_options()?;
        let mut render = MarkdownRender::init(render_options)?;
        markdown_stream(rx, &mut render, &abort_signal).await
    } else {
        raw_stream(rx, &abort_signal).await
    };
    ret.map_err(|err| err.context("Failed to reader stream"))
}

pub fn render_error(err: anyhow::Error) {
    errln!("{}", error_text(&sanitize(&pretty_error(&err))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_error_sanitizes_external_text() {
        let _lock = sink::tests_support::TEST_LOCK.blocking_lock();
        sink::begin_capture();
        render_error(anyhow::anyhow!("bad \x1b[2Jthing"));
        let (transcript, _) = sink::snapshot();
        sink::end_capture();
        let plain = sanitize(&transcript);
        assert_eq!(plain, "Error: bad thing\n");
        if !*IS_STDOUT_TERMINAL {
            assert_eq!(
                transcript, "Error: bad thing\n",
                "pipe output must be plain"
            );
        }
    }
}
