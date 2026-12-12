//! Finding model servers on this computer (UI.md §4.1). Nothing is sent anywhere
//! else: each default local port gets one quick `GET` for its model list.

use std::time::Duration;

use serde_json::Value;

use crate::config::Kind;

/// A place a server may be listening (`base` without `/v1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Which kind of server it would be.
    pub kind: Kind,
    /// e.g. `http://localhost:11434`.
    pub base: String,
}

/// A server that answered, with its models.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    /// Which kind it is.
    pub kind: Kind,
    /// The OpenAI-compatible URL to use (`.../v1`).
    pub base_url: String,
    /// The models it offers.
    pub models: Vec<String>,
}

/// The default local ports: Ollama, LM Studio, llama.cpp, KoboldCpp.
pub fn local_candidates() -> Vec<Candidate> {
    [
        (Kind::Ollama, "http://localhost:11434"),
        (Kind::Lmstudio, "http://localhost:1234"),
        (Kind::Llamacpp, "http://localhost:8080"),
        (Kind::Koboldcpp, "http://localhost:5001"),
    ]
    .into_iter()
    .map(|(kind, base)| Candidate {
        kind,
        base: base.to_owned(),
    })
    .collect()
}

/// Asks each candidate for its models, quickly. Silent ones are skipped.
pub async fn detect(candidates: &[Candidate]) -> Vec<Detected> {
    let Ok(http) = reqwest::Client::builder()
        .timeout(Duration::from_millis(800))
        .build()
    else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for candidate in candidates {
        let base = candidate.base.trim_end_matches('/');
        let (url, list, field) = match candidate.kind {
            Kind::Ollama => (format!("{base}/api/tags"), "models", "name"),
            _ => (format!("{base}/v1/models"), "data", "id"),
        };
        let Ok(response) = http.get(&url).send().await else {
            continue;
        };
        if !response.status().is_success() {
            continue;
        }
        let Ok(json) = response.json::<Value>().await else {
            continue;
        };
        let models = json
            .get(list)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|m| m.get(field).and_then(Value::as_str))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        found.push(Detected {
            kind: candidate.kind,
            base_url: format!("{base}/v1"),
            models,
        });
    }
    found
}
