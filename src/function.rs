use crate::{
    config::{Agent, Config, GlobalConfig},
    tool::{
        builtin::dispatch,
        classify,
        exec::run_child,
        permission::{decide, prompt_approval, Decision},
        truncate_tool_output, RiskClass,
    },
    tui::{
        block::{print_tool_call, print_tool_result},
        sink::errln,
    },
    utils::*,
};

use anyhow::{anyhow, bail, Context, Result};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

#[cfg(windows)]
const PATH_SEP: &str = ";";
#[cfg(not(windows))]
const PATH_SEP: &str = ":";

pub async fn eval_tool_calls(
    config: &GlobalConfig,
    mut calls: Vec<ToolCall>,
    abort_signal: &AbortSignal,
) -> Result<Vec<ToolResult>> {
    let mut output = vec![];
    if calls.is_empty() {
        return Ok(output);
    }
    calls = ToolCall::dedup(calls);
    if calls.is_empty() {
        bail!("The request was aborted because an infinite loop of function calls was detected.")
    }
    let mut is_all_null = true;
    for call in calls {
        let start = Instant::now();
        let mut result = call.eval(config, abort_signal).await?;
        print_tool_result(&call.name, &result, start.elapsed());
        if result.is_null() {
            result = json!("DONE");
        } else {
            is_all_null = false;
        }
        output.push(ToolResult::new(call, result));
    }
    if is_all_null {
        output = vec![];
    }
    Ok(output)
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ToolResult {
    pub call: ToolCall,
    pub output: Value,
}

impl ToolResult {
    pub fn new(call: ToolCall, output: Value) -> Self {
        Self { call, output }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Functions {
    declarations: Vec<FunctionDeclaration>,
}

impl Functions {
    pub fn init(declarations_path: &Path) -> Result<Self> {
        let declarations: Vec<FunctionDeclaration> = if declarations_path.exists() {
            let ctx = || {
                format!(
                    "Failed to load functions at {}",
                    declarations_path.display()
                )
            };
            let content = fs::read_to_string(declarations_path).with_context(ctx)?;
            serde_json::from_str(&content).with_context(ctx)?
        } else {
            vec![]
        };

        Ok(Self { declarations })
    }

    pub fn find(&self, name: &str) -> Option<&FunctionDeclaration> {
        self.declarations.iter().find(|v| v.name == name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.declarations.iter().any(|v| v.name == name)
    }

    pub fn declarations(&self) -> &[FunctionDeclaration] {
        &self.declarations
    }

    pub fn is_empty(&self) -> bool {
        self.declarations.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FunctionDeclaration {
    pub name: String,
    pub description: String,
    pub parameters: JsonSchema,
    #[serde(skip_serializing, default)]
    pub agent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonSchema {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<IndexMap<String, JsonSchema>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Box<JsonSchema>>,
    #[serde(rename = "anyOf", skip_serializing_if = "Option::is_none")]
    pub any_of: Option<Vec<JsonSchema>>,
    #[serde(rename = "enum", skip_serializing_if = "Option::is_none")]
    pub enum_value: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required: Option<Vec<String>>,
}

impl JsonSchema {
    pub fn is_empty_properties(&self) -> bool {
        match &self.properties {
            Some(v) => v.is_empty(),
            None => true,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ToolCall {
    pub name: String,
    pub arguments: Value,
    pub id: Option<String>,
}

type CallConfig = (String, String, Vec<String>, HashMap<String, String>);

impl ToolCall {
    pub fn dedup(calls: Vec<Self>) -> Vec<Self> {
        let mut new_calls = vec![];
        let mut seen_ids = HashSet::new();

        for call in calls.into_iter().rev() {
            if let Some(id) = &call.id {
                if !seen_ids.contains(id) {
                    seen_ids.insert(id.clone());
                    new_calls.push(call);
                }
            } else {
                new_calls.push(call);
            }
        }

        new_calls.reverse();
        new_calls
    }

    pub fn new(name: String, arguments: Value, id: Option<String>) -> Self {
        Self {
            name,
            arguments,
            id,
        }
    }

    pub async fn eval(&self, config: &GlobalConfig, abort_signal: &AbortSignal) -> Result<Value> {
        if abort_signal.aborted() {
            bail!("Aborted.");
        }
        let json_data = self.normalize_arguments()?;
        let class = classify(&self.name);
        print_tool_call(&self.name, &json_data.to_string(), class);
        let decision =
            resolve_permission(config, &self.name, &json_data.to_string(), class).await?;
        if decision == Decision::Deny {
            return Ok(json!({"error": "denied by user"}));
        }

        let spinner = if *IS_STDOUT_TERMINAL && !class.spawns_child() {
            Some(spawn_spinner(&format!("Running {}", self.name)))
        } else {
            None
        };
        let result = match dispatch(&self.name, &json_data, config).await {
            Some(Ok(result)) => truncate_value(result, config.read().max_tool_output),
            Some(Err(err)) => Err(err),
            None => self.eval_external(config, abort_signal, json_data).await,
        };
        if let Some(spinner) = spinner {
            spinner.stop();
        }
        result
    }

    fn normalize_arguments(&self) -> Result<Value> {
        if self.arguments.is_object() {
            Ok(self.arguments.clone())
        } else if let Some(arguments) = self.arguments.as_str() {
            serde_json::from_str(arguments).map_err(|_| {
                anyhow!(
                    "The call '{}' has invalid arguments: {arguments}",
                    self.name
                )
            })
        } else {
            bail!(
                "The call '{}' has invalid arguments: {}",
                self.name,
                self.arguments
            );
        }
    }

    async fn eval_external(
        &self,
        config: &GlobalConfig,
        abort_signal: &AbortSignal,
        json_data: Value,
    ) -> Result<Value> {
        let (_, cmd_name, mut cmd_args, envs) = match &config.read().agent {
            Some(agent) => self.extract_call_config_from_agent(config, agent)?,
            None => self.extract_call_config_from_config(config)?,
        };

        cmd_args.push(json_data.to_string());

        let output =
            match run_llm_function_abortable(cmd_name, cmd_args, envs, abort_signal).await? {
                Some(contents) => serde_json::from_str(&contents)
                    .ok()
                    .unwrap_or_else(|| json!({"output": contents})),
                None => Value::Null,
            };

        truncate_value(output, config.read().max_tool_output)
    }

    fn extract_call_config_from_agent(
        &self,
        config: &GlobalConfig,
        agent: &Agent,
    ) -> Result<CallConfig> {
        let function_name = self.name.clone();
        match agent.functions().find(&function_name) {
            Some(function) => {
                let agent_name = agent.name().to_string();
                if function.agent {
                    Ok((
                        format!("{agent_name}-{function_name}"),
                        agent_name,
                        vec![function_name],
                        agent.variable_envs(),
                    ))
                } else {
                    Ok((
                        function_name.clone(),
                        function_name,
                        vec![],
                        Default::default(),
                    ))
                }
            }
            None => self.extract_call_config_from_config(config),
        }
    }

    fn extract_call_config_from_config(&self, config: &GlobalConfig) -> Result<CallConfig> {
        let function_name = self.name.clone();
        match config.read().functions.contains(&function_name) {
            true => Ok((
                function_name.clone(),
                function_name,
                vec![],
                Default::default(),
            )),
            false => bail!("Unexpected call: {function_name} {}", self.arguments),
        }
    }
}

fn non_tty_deny_message(name: &str) -> String {
    format!(
        "Tool '{name}' requires approval, but there is no interactive terminal; \
         call denied. Re-run with --approval-mode yolo to allow it."
    )
}

async fn resolve_permission(
    config: &GlobalConfig,
    name: &str,
    args: &str,
    class: RiskClass,
) -> Result<Decision> {
    let (mode, allowlisted) = {
        let config = config.read();
        (
            config.approval_mode,
            config.approval_allowlist.contains(name),
        )
    };
    match decide(mode, class, allowlisted) {
        Decision::Ask if *IS_STDOUT_TERMINAL => {
            // A fullscreen UI hands the terminal back (alternate screen off,
            // raw off) while the prompt reads keys; inline is a no-op.
            let paused = crate::tui::fullscreen::pause().await;
            let decision = {
                let mut config = config.write();
                prompt_approval(name, args, class, &mut config.approval_allowlist)
            };
            drop(paused);
            decision
        }
        Decision::Ask => {
            errln!("{}", non_tty_deny_message(name));
            Ok(Decision::Deny)
        }
        decision => Ok(decision),
    }
}

fn truncate_value(value: Value, max: usize) -> Result<Value> {
    let text = value.to_string();
    let truncated = truncate_tool_output(&text, max)?;
    if truncated == text {
        Ok(value)
    } else {
        Ok(json!(truncated))
    }
}

fn prepare_tool_run(
    cmd_name: String,
    cmd_args: &[String],
    mut envs: HashMap<String, String>,
) -> Result<(String, HashMap<String, String>, PathBuf)> {
    let mut bin_dirs: Vec<PathBuf> = vec![];
    if cmd_args.len() > 1 {
        let dir = Config::agent_functions_dir(&cmd_name).join("bin");
        if dir.exists() {
            bin_dirs.push(dir);
        }
    }
    bin_dirs.push(Config::functions_bin_dir());
    let current_path = std::env::var("PATH").context("No PATH environment variable")?;
    let prepend_path = bin_dirs
        .iter()
        .map(|v| format!("{}{PATH_SEP}", v.display()))
        .collect::<Vec<_>>()
        .join("");
    envs.insert("PATH".into(), format!("{prepend_path}{current_path}"));

    let temp_file = temp_file("-eval-", "");
    envs.insert("LLM_OUTPUT".into(), temp_file.display().to_string());

    #[cfg(windows)]
    let cmd_name = polyfill_cmd_name(&cmd_name, &bin_dirs);
    Ok((cmd_name, envs, temp_file))
}

fn read_tool_output(temp_file: &Path) -> Result<Option<String>> {
    if !temp_file.exists() {
        return Ok(None);
    }
    let contents = fs::read_to_string(temp_file).context("Failed to retrieve tool call output")?;
    Ok(if contents.is_empty() {
        None
    } else {
        Some(contents)
    })
}

pub fn run_llm_function(
    cmd_name: String,
    cmd_args: Vec<String>,
    envs: HashMap<String, String>,
) -> Result<Option<String>> {
    let (cmd_name, envs, temp_file) = prepare_tool_run(cmd_name, &cmd_args, envs)?;
    let exit_code = run_command(&cmd_name, &cmd_args, Some(envs))
        .map_err(|err| anyhow!("Unable to run {cmd_name}, {err}"))?;
    if exit_code != 0 {
        bail!("Tool call exit with {exit_code}");
    }
    read_tool_output(&temp_file)
}

pub async fn run_llm_function_abortable(
    cmd_name: String,
    cmd_args: Vec<String>,
    envs: HashMap<String, String>,
    abort_signal: &AbortSignal,
) -> Result<Option<String>> {
    if abort_signal.aborted() {
        bail!("Aborted.");
    }
    let (cmd_name, envs, temp_file) = prepare_tool_run(cmd_name, &cmd_args, envs)?;
    let exit_status = run_child(&cmd_name, &cmd_args, Some(envs))
        .await
        .map_err(|err| anyhow!("Unable to run {cmd_name}, {err}"))?;
    if abort_signal.aborted() {
        bail!("Aborted.");
    }
    if !exit_status.success() {
        bail!("Tool call exit with {exit_status}");
    }
    read_tool_output(&temp_file)
}

#[cfg(windows)]
fn polyfill_cmd_name<T: AsRef<Path>>(cmd_name: &str, bin_dir: &[T]) -> String {
    let cmd_name = cmd_name.to_string();
    if let Ok(exts) = std::env::var("PATHEXT") {
        for name in exts.split(';').map(|ext| format!("{cmd_name}{ext}")) {
            for dir in bin_dir {
                let path = dir.as_ref().join(&name);
                if path.exists() {
                    return name.to_string();
                }
            }
        }
    }
    cmd_name
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use parking_lot::RwLock;

    fn global_config() -> GlobalConfig {
        Arc::new(RwLock::new(Config::default()))
    }

    #[tokio::test]
    async fn eval_tool_calls_bails_when_aborted() {
        let config = global_config();
        let abort = create_abort_signal();
        abort.set_ctrlc();
        let call = ToolCall::new("unused".to_string(), Value::Null, None);
        let err = eval_tool_calls(&config, vec![call], &abort)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("Aborted"), "got: {err}");
    }

    #[tokio::test]
    async fn eval_tool_calls_returns_empty_for_no_calls() {
        let config = global_config();
        let abort = create_abort_signal();
        let results = eval_tool_calls(&config, vec![], &abort).await.unwrap();
        assert!(results.is_empty());
    }

    #[tokio::test]
    async fn run_llm_function_abortable_bails_when_aborted() {
        let abort = create_abort_signal();
        abort.set_ctrlc();
        let err = run_llm_function_abortable("unused".to_string(), vec![], HashMap::new(), &abort)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("Aborted"), "got: {err}");
    }

    #[tokio::test]
    async fn eval_dispatches_builtin_through_gate() {
        let config = global_config();
        let abort = create_abort_signal();
        let call = ToolCall::new("fs_stat".to_string(), json!({"path": "."}), None);
        let result = call.eval(&config, &abort).await.unwrap();
        assert_eq!(result["type"], json!("dir"));
    }

    #[tokio::test]
    async fn eval_denies_risky_builtin_in_non_tty_auto_mode() {
        if *IS_STDOUT_TERMINAL {
            // The interactive prompt path is validated by hand; attached to a
            // terminal the prompt would block instead of degrading to deny.
            return;
        }
        let config = global_config();
        let abort = create_abort_signal();
        let call = ToolCall::new("shell".to_string(), json!({"command": "echo hi"}), None);
        let result = call.eval(&config, &abort).await.unwrap();
        assert_eq!(result, json!({"error": "denied by user"}));
    }

    #[test]
    fn non_tty_deny_message_names_tool_and_hints_yolo() {
        let message = non_tty_deny_message("shell");
        assert!(message.contains("shell"), "got: {message}");
        assert!(message.contains("--approval-mode yolo"), "got: {message}");
    }

    #[test]
    fn prepare_tool_run_sets_output_envs() {
        let (cmd, envs, out) =
            prepare_tool_run("faketool".to_string(), &[], HashMap::new()).unwrap();
        assert_eq!(cmd, "faketool");
        assert_eq!(
            envs.get("LLM_OUTPUT").map(String::as_str),
            out.to_str(),
            "LLM_OUTPUT must point at the temp file"
        );
        assert!(envs.contains_key("PATH"), "PATH must be set");
    }

    #[test]
    fn read_tool_output_reads_file() {
        let path = temp_file("-test-", "");
        assert_eq!(read_tool_output(&path).unwrap(), None, "missing file");
        fs::write(&path, "abc").unwrap();
        assert_eq!(read_tool_output(&path).unwrap().as_deref(), Some("abc"));
        fs::write(&path, "").unwrap();
        assert_eq!(read_tool_output(&path).unwrap(), None, "empty file");
        fs::remove_file(&path).ok();
    }

    #[test]
    fn truncate_value_keeps_structured_value_when_small() {
        let value = json!({"exit_code": 0, "stdout": "ok"});
        assert_eq!(truncate_value(value.clone(), 1000).unwrap(), value);
    }

    #[test]
    fn truncate_value_returns_truncated_string_when_large() {
        let value = json!("x".repeat(5000));
        let full = value.to_string();
        let result = truncate_value(value, 100).unwrap();
        let text = result.as_str().expect("truncated value is a string");
        assert!(text.contains("truncated"), "got: {text}");
        let path = text
            .lines()
            .find_map(|line| {
                line.strip_prefix("[full output saved to ")
                    .and_then(|line| line.strip_suffix(']'))
            })
            .expect("missing full-output citation");
        assert_eq!(fs::read_to_string(path).unwrap(), full);
        fs::remove_file(path).unwrap();
    }
}
