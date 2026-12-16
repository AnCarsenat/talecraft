//! Text providers. Every supported server speaks the OpenAI chat format, so one client
//! covers local servers and hosted APIs alike; the mock is for tests.

use crate::anthropic::AnthropicClient;
use crate::chat::{ChatRequest, ChatResponse};
use crate::config::Kind;
use crate::config::{Config, Profile};
use crate::live::Live;
use crate::mock::MockProvider;
use crate::openai::OpenAiCompat;

/// A configured text provider.
#[derive(Debug, Clone)]
pub enum Provider {
    /// An OpenAI-compatible server (Ollama, LM Studio, llama.cpp, KoboldCpp, OpenAI,
    /// OpenRouter, ...).
    OpenAi(OpenAiCompat),
    /// Anthropic's Messages API.
    Anthropic(AnthropicClient),
    /// Your installed Claude Code, run headless.
    ClaudeCode(crate::claude_code::ClaudeCodeClient),
    /// Scripted replies, for tests.
    Mock(MockProvider),
}

/// The readable part of an error body: `error.message` (Anthropic and OpenAI
/// style), else `message`, else the start of the raw text.
pub(crate) fn error_body(text: &str) -> String {
    let parsed: Option<serde_json::Value> = serde_json::from_str(text).ok();
    let message = parsed.as_ref().and_then(|v| {
        v.pointer("/error/message")
            .or_else(|| v.get("message"))
            .or_else(|| v.get("error").filter(|e| e.is_string()))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    });
    message.unwrap_or_else(|| text.chars().take(300).collect())
}

/// Why a call failed.
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    /// Nothing answered at the URL.
    #[error("could not reach {url}: {detail}. Is the server running?")]
    Unreachable {
        /// Where it looked.
        url: String,
        /// The underlying error.
        detail: String,
    },
    /// The server answered with an error status.
    #[error("{url} answered {status}: {body}{hint}")]
    Http {
        /// Where it called.
        url: String,
        /// HTTP status.
        status: u16,
        /// The start of the error body.
        body: String,
        /// A hint, e.g. which variable holds the key.
        hint: String,
    },
    /// The model declined to continue (a safety classifier stopped it).
    #[error(
        "the model declined to continue this scene ({category}). Try steering the story elsewhere with @, or /undo."
    )]
    Refused {
        /// The refusal category reported by the API, or `unspecified`.
        category: String,
    },
    /// The player stopped the turn ([`Live::stop`]).
    #[error("stopped")]
    Stopped,
    /// The reply was not in the expected format.
    #[error("unexpected reply from {url}: {detail}")]
    BadReply {
        /// Where it called.
        url: String,
        /// What was wrong.
        detail: String,
    },
}

impl Provider {
    /// Builds the provider for a profile from the config (`None`: the default profile).
    /// `env` looks up environment variables (keys are only ever read, never stored).
    pub fn from_config(
        config: &Config,
        profile: Option<&str>,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Provider, String> {
        let profile = config.profile(profile)?;
        Self::from_profile(&profile, env)
    }

    /// Builds the provider for one profile.
    pub fn from_profile(
        profile: &Profile,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Provider, String> {
        if profile.spec.provider == crate::config::Kind::Mock {
            return Ok(Provider::Mock(MockProvider::new(Vec::new())));
        }
        if profile.base_url().is_empty() {
            return Err(format!(
                "profile `{}`: provider `{}` needs a `base_url`",
                profile.name,
                profile.spec.provider.as_str()
            ));
        }
        if profile.spec.provider == Kind::ClaudeCode {
            return crate::claude_code::ClaudeCodeClient::new(profile).map(Provider::ClaudeCode);
        }
        if profile.spec.provider == Kind::Anthropic {
            return AnthropicClient::new(profile, &env).map(Provider::Anthropic);
        }
        let key = match profile.api_key_env() {
            None => None,
            Some(var) => match env(var) {
                Some(key) if !key.trim().is_empty() => Some(key),
                _ => {
                    return Err(format!(
                        "profile `{}` needs an API key: run `talecraft key set {var}` (stored \
                         encrypted in your system keyring) or set the environment variable {var} \
                         (keys are never stored in files)",
                        profile.name
                    ));
                }
            },
        };
        OpenAiCompat::new(profile, key).map(Provider::OpenAi)
    }

    /// Sends one chat request.
    pub async fn chat(&self, request: &ChatRequest) -> Result<ChatResponse, ProviderError> {
        self.chat_live(request, &Live::default()).await
    }

    /// Sends one chat request, and if someone follows `live`, streams the text there as
    /// it is written. The returned reply is whole either way.
    pub async fn chat_live(
        &self,
        request: &ChatRequest,
        live: &Live,
    ) -> Result<ChatResponse, ProviderError> {
        live.clear();
        match self {
            Provider::OpenAi(client) => client.chat(request, live).await,
            Provider::Anthropic(client) => client.chat(request, live).await,
            Provider::ClaudeCode(client) => client.chat(request, live).await,
            Provider::Mock(mock) => {
                let reply = mock.chat(request);
                live.push(&reply.text);
                Ok(reply)
            }
        }
    }

    /// A short label for status bars, e.g. `ollama · qwen3:14b`.
    pub fn label(&self) -> String {
        match self {
            Provider::OpenAi(client) => client.label(),
            Provider::Anthropic(client) => client.label(),
            Provider::ClaudeCode(client) => client.label(),
            Provider::Mock(_) => "mock".to_owned(),
        }
    }
}
