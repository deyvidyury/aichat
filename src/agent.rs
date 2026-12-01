use crate::{
    client::{call_chat_completions, call_chat_completions_streaming},
    config::{GlobalConfig, Input},
    function::ToolResult,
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

        let Some(next) = advance_step(step, max_steps, &tool_results)? else {
            return Ok(());
        };
        step = next;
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

/// Advances the turn one step. `None` ends the turn (no tool results); a step
/// past `max_steps` is reported as a clear error.
fn advance_step(
    step: usize,
    max_steps: usize,
    tool_results: &[ToolResult],
) -> Result<Option<usize>> {
    if tool_results.is_empty() {
        return Ok(None);
    }
    let next = step + 1;
    ensure_within_step_limit(next, max_steps)?;
    Ok(Some(next))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use parking_lot::RwLock;
    use serde_json::json;

    use crate::config::Config;
    use crate::function::ToolCall;
    use crate::utils::create_abort_signal;

    fn global_config() -> GlobalConfig {
        Arc::new(RwLock::new(Config::default()))
    }

    fn tool_result() -> ToolResult {
        ToolResult::new(
            ToolCall::new("shell".to_string(), json!({"command": "echo hi"}), None),
            json!({"exit_code": 0, "stdout": "hi", "stderr": ""}),
        )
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
        assert_eq!(
            err.to_string(),
            "Maximum number of tool steps reached (16)."
        );
    }

    #[test]
    fn advance_step_ends_when_no_tool_results() {
        assert_eq!(advance_step(3, 16, &[]).unwrap(), None);
    }

    #[test]
    fn advance_step_increments_within_limit() {
        let results = [tool_result()];
        assert_eq!(advance_step(0, 16, &results).unwrap(), Some(1));
        assert_eq!(advance_step(15, 16, &results).unwrap(), Some(16));
    }

    #[test]
    fn advance_step_errors_beyond_limit() {
        let results = [tool_result()];
        let err = advance_step(16, 16, &results).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Maximum number of tool steps reached (16)."
        );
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
