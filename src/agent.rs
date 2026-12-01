use crate::{
    client::{call_chat_completions, call_chat_completions_streaming},
    config::{GlobalConfig, Input},
    utils::AbortSignal,
};

use anyhow::{bail, Result};

/// Runs a single agent step: one chat completion plus tool evaluation.
///
/// This is the structural seam that replaces the duplicated recursion in
/// `main.rs::start_directive` and `repl::ask`. The multi-step loop, step limit
/// and abort-between-steps arrive in later tasks; for now it performs exactly
/// one completion and returns without feeding tool results back.
#[cfg_attr(not(test), expect(dead_code))]
pub async fn agent_turn(
    config: &GlobalConfig,
    input: Input,
    extract_code: bool,
    abort_signal: AbortSignal,
) -> Result<()> {
    ensure_not_aborted(&abort_signal)?;
    if input.is_empty() {
        return Ok(());
    }

    let client = input.create_client()?;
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

    Ok(())
}

fn ensure_not_aborted(abort_signal: &AbortSignal) -> Result<()> {
    if abort_signal.aborted() {
        bail!("Aborted.");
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
}
