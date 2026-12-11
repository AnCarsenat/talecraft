//! Provider profiles from `~/.config/talecraft/config.toml` (SPEC §15).
//!
//! ```toml
//! default = "local"            # optional: which profile to use
//!
//! [text.local]
//! provider = "ollama"          # ollama | lmstudio | llamacpp | koboldcpp | openai |
//! model = "qwen3:14b"          # openrouter | openai_compat | anthropic | mock
//!
//! [text.cloud]
//! provider = "openrouter"
//! model = "anthropic/claude-sonnet-5.5"
//! # base_url, api_key_env, temperature, max_tokens, timeout_secs are optional
//! ```
//!
//! Keys are read from environment variables named by `api_key_env` (or the preset's
//! default). They are never written to the config, saves or logs.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;

/// The whole config file.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The profile to use when none is named.
    pub default: Option<String>,
    /// Text generation profiles, by name.
    #[serde(default)]
    pub text: BTreeMap<String, ProfileSpec>,
}

/// One text profile, as written in the file.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileSpec {
    /// Which kind of server.
    pub provider: Kind,
    /// The model name, as the server knows it.
    pub model: String,
    /// Overrides the preset's URL (required for `openai_compat`).
    pub base_url: Option<String>,
    /// Overrides the preset's key variable.
    pub api_key_env: Option<String>,
    /// Sampling temperature.
    pub temperature: Option<f32>,
    /// Reply length limit.
    pub max_tokens: Option<u32>,
    /// Request timeout (default 300 s: local models can be slow).
    pub timeout_secs: Option<u64>,
    /// Anthropic only: reasoning effort, `low` to `max` (default `medium`).
    pub effort: Option<String>,
    /// Anthropic only: server-side refusal fallbacks for the models that support
    /// them (default on).
    pub fallbacks: Option<bool>,
}

/// The kinds of text servers Talecraft knows. All speak the OpenAI chat format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Ollama on this machine.
    Ollama,
    /// LM Studio on this machine.
    Lmstudio,
    /// llama.cpp's server on this machine.
    Llamacpp,
    /// KoboldCpp on this machine.
    Koboldcpp,
    /// OpenAI's API.
    Openai,
    /// OpenRouter.
    Openrouter,
    /// Any other OpenAI-compatible server (`base_url` required).
    OpenaiCompat,
    /// Anthropic's Messages API (native, not OpenAI-compatible).
    Anthropic,
    /// No model: a mock narrator that answers `(mock narrator)`. For tests and demos.
    Mock,
}

impl Kind {
    /// The preset URL, if any.
    pub fn default_base_url(self) -> Option<&'static str> {
        match self {
            Kind::Ollama => Some("http://localhost:11434/v1"),
            Kind::Lmstudio => Some("http://localhost:1234/v1"),
            Kind::Llamacpp => Some("http://localhost:8080/v1"),
            Kind::Koboldcpp => Some("http://localhost:5001/v1"),
            Kind::Openai => Some("https://api.openai.com/v1"),
            Kind::Openrouter => Some("https://openrouter.ai/api/v1"),
            Kind::OpenaiCompat => None,
            Kind::Anthropic => Some("https://api.anthropic.com/v1"),
            Kind::Mock => Some("mock://"),
        }
    }

    /// The environment variable holding the key, for hosted services.
    pub fn default_key_env(self) -> Option<&'static str> {
        match self {
            Kind::Openai => Some("OPENAI_API_KEY"),
            Kind::Openrouter => Some("OPENROUTER_API_KEY"),
            Kind::Anthropic => Some("ANTHROPIC_API_KEY"),
            _ => None,
        }
    }

    /// The name used in the config file.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Ollama => "ollama",
            Kind::Lmstudio => "lmstudio",
            Kind::Llamacpp => "llamacpp",
            Kind::Koboldcpp => "koboldcpp",
            Kind::Openai => "openai",
            Kind::Openrouter => "openrouter",
            Kind::OpenaiCompat => "openai_compat",
            Kind::Anthropic => "anthropic",
            Kind::Mock => "mock",
        }
    }
}

/// A profile chosen from the config, with its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// Its name in the config.
    pub name: String,
    /// Its settings.
    pub spec: ProfileSpec,
}

impl Profile {
    /// The server URL: the override, or the preset (empty when neither exists).
    pub fn base_url(&self) -> &str {
        self.spec
            .base_url
            .as_deref()
            .or(self.spec.provider.default_base_url())
            .unwrap_or("")
    }

    /// The environment variable holding the key, if this profile needs one.
    pub fn api_key_env(&self) -> Option<&str> {
        self.spec
            .api_key_env
            .as_deref()
            .or(self.spec.provider.default_key_env())
    }
}

impl Config {
    /// Parses config text.
    pub fn parse(text: &str) -> Result<Config, String> {
        toml::from_str(text).map_err(|e| format!("config: {}", e.message().trim()))
    }

    /// `$XDG_CONFIG_HOME/talecraft/config.toml`, or `~/.config/talecraft/config.toml`.
    pub fn default_path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("talecraft").join("config.toml"))
    }

    /// Loads the config file at `path`. A missing file is an empty config.
    pub fn load(path: &std::path::Path) -> Result<Config, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// The named profile, or the default one: `default = "..."`, else a profile called
    /// `default`, else the only profile.
    pub fn profile(&self, name: Option<&str>) -> Result<Profile, String> {
        let chosen = match name.or(self.default.as_deref()) {
            Some(name) => name.to_owned(),
            None if self.text.contains_key("default") => "default".to_owned(),
            None if self.text.len() == 1 => self.text.keys().next().cloned().unwrap_or_default(),
            None if self.text.is_empty() => {
                return Err(
                    "no text profile configured: add a [text.<name>] section to the config"
                        .to_owned(),
                );
            }
            None => {
                return Err(format!(
                    "several text profiles ({}): set `default = \"<name>\"` or pick one",
                    self.text.keys().cloned().collect::<Vec<_>>().join(", ")
                ));
            }
        };
        let spec = self.text.get(&chosen).cloned().ok_or_else(|| {
            format!(
                "no text profile `{chosen}` (have: {})",
                self.text.keys().cloned().collect::<Vec<_>>().join(", ")
            )
        })?;
        Ok(Profile { name: chosen, spec })
    }
}
