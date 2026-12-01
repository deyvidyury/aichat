mod markdown;
mod stream;

pub use self::markdown::{MarkdownRender, RenderOptions};
use self::stream::{markdown_stream, raw_stream};

use crate::tool::RiskClass;
use crate::utils::{
    dimmed_text, error_text, pretty_error, warning_text, AbortSignal, IS_STDOUT_TERMINAL,
};
use crate::{client::SseEvent, config::GlobalConfig};

use anyhow::Result;
use tokio::sync::mpsc::UnboundedReceiver;

pub async fn render_stream(
    rx: UnboundedReceiver<SseEvent>,
    config: &GlobalConfig,
    abort_signal: AbortSignal,
) -> Result<()> {
    let ret = if *IS_STDOUT_TERMINAL && config.read().highlight {
        let render_options = config.read().render_options()?;
        let mut render = MarkdownRender::init(render_options)?;
        markdown_stream(rx, &mut render, &abort_signal).await
    } else {
        raw_stream(rx, &abort_signal).await
    };
    ret.map_err(|err| err.context("Failed to reader stream"))
}

pub fn render_error(err: anyhow::Error) {
    eprintln!("{}", error_text(&pretty_error(&err)));
}

/// Max chars of the JSON arguments shown on a tool call status line.
const MAX_TOOL_CALL_ARGS_CHARS: usize = 120;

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

/// Prints the status line for a tool call before it runs.
pub fn print_tool_call(name: &str, args: &str, class: RiskClass) {
    if *IS_STDOUT_TERMINAL {
        let args = truncate_display(args, MAX_TOOL_CALL_ARGS_CHARS);
        let head = format!("  → {name} \"{args}\"");
        let label = format!("[{}]", class.label());
        let label = if is_risky_class(class) {
            warning_text(&label)
        } else {
            dimmed_text(&label)
        };
        println!("{} {}", dimmed_text(&head), label);
    } else {
        println!("tool: {name} ({})", class.label());
    }
}
