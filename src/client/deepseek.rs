use super::openai::*;
use super::*;

use anyhow::Result;
use serde::Deserialize;

const API_BASE: &str = "https://api.deepseek.com";

#[derive(Debug, Clone, Deserialize, Default)]
pub struct DeepSeekConfig {
    pub name: Option<String>,
    pub api_key: Option<String>,
    pub api_base: Option<String>,
    #[serde(default)]
    pub models: Vec<ModelData>,
    pub patch: Option<RequestPatch>,
    pub extra: Option<ExtraConfig>,
}

impl DeepSeekClient {
    config_get_fn!(api_key, get_api_key);
    config_get_fn!(api_base, get_api_base);

    pub const PROMPTS: [PromptAction<'static>; 1] = [("api_key", "API Key", None)];
}

impl_client_trait!(
    DeepSeekClient,
    (
        prepare_chat_completions,
        openai_chat_completions,
        openai_chat_completions_streaming
    ),
    (noop_prepare_embeddings, noop_embeddings),
    (noop_prepare_rerank, noop_rerank),
);

fn prepare_chat_completions(
    self_: &DeepSeekClient,
    data: ChatCompletionsData,
) -> Result<RequestData> {
    let api_key = self_.get_api_key()?;
    let api_base = self_
        .get_api_base()
        .unwrap_or_else(|_| API_BASE.to_string());

    let url = format!("{}/chat/completions", api_base.trim_end_matches('/'));

    let body = openai_build_chat_completions_body(data, &self_.model);

    let mut request_data = RequestData::new(url, body);

    request_data.bearer_auth(api_key);

    Ok(request_data)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use parking_lot::RwLock;
    use serde_json::json;

    use crate::config::Config;

    fn client(model: &str) -> DeepSeekClient {
        DeepSeekClient {
            global_config: Arc::new(RwLock::new(Config::default())),
            config: DeepSeekConfig {
                api_key: Some("sk-test".into()),
                ..Default::default()
            },
            model: Model::new("deepseek", model),
        }
    }

    #[test]
    fn prepare_chat_completions_uses_default_api_base_and_bearer() {
        let client = client("deepseek-chat");
        let data = ChatCompletionsData {
            messages: vec![],
            temperature: None,
            top_p: None,
            functions: None,
            stream: false,
        };
        let request = prepare_chat_completions(&client, data).unwrap();

        assert_eq!(
            request.url,
            "https://api.deepseek.com/chat/completions",
            "api_base should default to the DeepSeek endpoint"
        );
        assert!(
            request
                .headers
                .get("authorization")
                .is_some_and(|v| v.starts_with("Bearer ")),
            "authorization header should carry a Bearer token"
        );
        assert_eq!(request.body["model"], json!("deepseek-chat"));
    }
}
