//! Lists a provider's models, for model selection (`talecraft models`, setup).

use std::time::Duration;

use serde_json::Value;

use crate::config::Kind;

/// One model a provider offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    /// The id to put in a profile's `model`.
    pub id: String,
    /// Costs nothing to use (OpenRouter's `:free` models, prompt and completion at 0).
    pub free: bool,
    /// Context window in tokens, when the provider says.
    pub context: Option<u64>,
}

/// Asks the provider at `base_url` for its models. Free ones come first, then by id.
pub async fn list_models(
    kind: Kind,
    base_url: &str,
    key: Option<&str>,
) -> Result<Vec<ModelInfo>, String> {
    if kind == Kind::ClaudeCode {
        // Claude Code takes model aliases; nothing to ask over the network.
        return Ok(crate::claude_code::MODELS
            .iter()
            .map(|id| ModelInfo {
                id: (*id).to_owned(),
                free: false,
                context: None,
            })
            .collect());
    }
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("could not set up HTTP: {e}"))?;
    let url = format!("{}/models", base_url.trim_end_matches('/'));
    // Anthropic pages its list (20 by default); ask for all of them at once.
    let request_url = if kind == Kind::Anthropic {
        format!("{url}?limit=1000")
    } else {
        url.clone()
    };
    let mut call = http.get(&request_url);
    if kind == Kind::Anthropic {
        call = call.header("anthropic-version", crate::anthropic::API_VERSION);
        if let Some(key) = key {
            call = if key.starts_with("sk-ant-oat") {
                call.bearer_auth(key)
            } else {
                call.header("x-api-key", key)
            };
        }
    } else if let Some(key) = key {
        call = call.bearer_auth(key);
    }
    let response = call
        .send()
        .await
        .map_err(|e| format!("could not reach {url}: {e}"))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "{url} answered {}: {}",
            status.as_u16(),
            crate::provider::error_body(&text)
        ));
    }
    let json: Value =
        serde_json::from_str(&text).map_err(|e| format!("unexpected reply from {url}: {e}"))?;
    let mut models: Vec<ModelInfo> = json
        .get("data")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(model_info).collect())
        .unwrap_or_default();
    models.sort_by(|a, b| b.free.cmp(&a.free).then_with(|| a.id.cmp(&b.id)));
    Ok(models)
}

fn model_info(item: &Value) -> Option<ModelInfo> {
    let id = item.get("id").and_then(Value::as_str)?;
    let id = id.strip_prefix("models/").unwrap_or(id).to_owned();
    let price = |field: &str| {
        item.pointer(&format!("/pricing/{field}"))
            .and_then(Value::as_str)
            .and_then(|p| p.parse::<f64>().ok())
    };
    let free =
        id.ends_with(":free") || (price("prompt") == Some(0.0) && price("completion") == Some(0.0));
    let context = item.get("context_length").and_then(Value::as_u64);
    Some(ModelInfo { id, free, context })
}
