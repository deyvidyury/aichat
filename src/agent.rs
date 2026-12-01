use crate::{
    client::{call_chat_completions, call_chat_completions_streaming},
    config::{GlobalConfig, Input},
    utils::AbortSignal,
};

use anyhow::{bail, Result};

/// Runs an agent turn: chat completions looped until the model stops calling
/// tools, the turn is aborted, or `max_tool_steps` is exceeded.
///
/// This is the structural seam that replaces the duplicated recursion in
/// `main.rs::start_directive` and `repl::ask`. Each step performs one
/// completion plus tool evaluation and merges the results back into the input
/// for the next step. The abort signal is checked before each step and after
/// each response, so a Ctrl+C between tool calls ends the turn cleanly.
#[cfg_attr(not(test), expect(dead_code))]
pub async fn agent_turn(
    config: &GlobalConfig,
    mut input: Input,
    extract_code: bool,
    abort_signal: AbortSignal,
) -> Result<()> {
    ensure_not_aborted(&abort_signal)?;
    if input.is_empty() {
        return Ok(());
    }

    let client = input.create_client()?;
    let max_steps = config.read().max_tool_steps;
    let mut step = 0;
    loop {
        ensure_not_aborted(&abort_signal)?;
        config.write().before_chat_completion(&input)?;
        let (output, tool_results) = if !input.stream() || extract_code {
            call_chat_completions(
                &input,
                true,
                extract_code,
                client.as_ref(),
                abort_signal.clone(),
            )
            .await?
        } else {
            call_chat_completions_streaming(&input, client.as_ref(), abort_signal.clone()).await?
        };
        config
            .write()
            .after_chat_completion(&input, &output, &tool_results)?;
        ensure_not_aborted(&abort_signal)?;

        if tool_results.is_empty() {
            return Ok(());
        }
        step += 1;
        ensure_within_step_limit(step, max_steps)?;
        input = input.merge_tool_results(output, tool_results);
    }
}

fn ensure_not_aborted(abort_signal: &AbortSignal) -> Result<()> {
    if abort_signal.aborted() {
        bail!("Aborted.");
    }
    Ok(())
}

fn ensure_within_step_limit(step: usize, max_steps: usize) -> Result<()> {
    if step > max_steps {
        bail!("Maximum number of tool steps reached ({max_steps}).");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use parking_lot::RwLock;

    use crate::config::Config;
    use crate::utils::create_abort_signal;

    fn global_config() -> GlobalConfig {
        Arc::new(RwLock::new(Config::default()))
    }

    #[tokio::test]
    async fn agent_turn_returns_ok_for_empty_input() {
        let config = global_config();
        let abort = create_abort_signal();
        let input = Input::from_str(&config, "", None);
        agent_turn(&config, input, false, abort).await.unwrap();
    }

    #[tokio::test]
    async fn agent_turn_bails_when_aborted() {
        let config = global_config();
        let abort = create_abort_signal();
        abort.set_ctrlc();
        let input = Input::from_str(&config, "hi", None);
        let err = agent_turn(&config, input, false, abort).await.unwrap_err();
        assert!(err.to_string().contains("Aborted"), "got: {err}");
    }

    #[test]
    fn step_limit_allows_up_to_max_steps() {
        assert!(ensure_within_step_limit(1, 16).is_ok());
        assert!(ensure_within_step_limit(16, 16).is_ok());
    }

    #[test]
    fn step_limit_errors_beyond_max_steps() {
        let err = ensure_within_step_limit(17, 16).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("tool steps"), "got: {msg}");
        assert!(msg.contains("16"), "got: {msg}");
    }

    #[test]
    fn ensure_not_aborted_errors_only_when_aborted() {
        let signal = create_abort_signal();
        assert!(ensure_not_aborted(&signal).is_ok(), "not aborted yet");

        signal.set_ctrlc();
        let err = ensure_not_aborted(&signal).unwrap_err();
        assert!(err.to_string().contains("Aborted"), "got: {err}");
    }
}
