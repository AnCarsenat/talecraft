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

use serde::{Deserialize, Serialize};

/// The whole config file.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The profile to use when none is named.
    pub default: Option<String>,
    /// Text generation profiles, by name.
    #[serde(default)]
    pub text: BTreeMap<String, ProfileSpec>,
    /// Image generation (`[image]`), off when missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<crate::images::ImageSpec>,
    /// MCP servers whose tools the narrator may use, by name (SPEC §16).
    #[serde(default)]
    pub mcp: BTreeMap<String, talecraft_mcp::ServerSpec>,
}

/// One text profile, as written in the file.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileSpec {
    /// Which kind of server.
    pub provider: Kind,
    /// The model name, as the server knows it.
    pub model: String,
    /// Overrides the preset's URL (required for `openai_compat`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// Overrides the preset's key variable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    /// Sampling temperature.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    /// Reply length limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    /// Request timeout (default 300 s: local models can be slow).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
    /// Anthropic only: reasoning effort, `low` to `max` (default `medium`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Anthropic only: server-side refusal fallbacks for the models that support
    /// them (default on).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallbacks: Option<bool>,
    /// OpenAI-compatible servers: how tools are offered. `native` (the API's tool
    /// calling), `text` (described in the prompt, calls parsed from the reply, for
    /// models without tool calling), or `auto` (the default: native, switching to text
    /// when the server says the model doesn't support tools).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<String>,
    /// `claude_code` only: the Claude Code program (default `claude` on your PATH).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

impl ProfileSpec {
    /// A profile for `model` on `provider`, every other setting left to its default.
    pub fn new(provider: Kind, model: impl Into<String>) -> Self {
        ProfileSpec {
            provider,
            model: model.into(),
            base_url: None,
            api_key_env: None,
            temperature: None,
            max_tokens: None,
            timeout_secs: None,
            effort: None,
            fallbacks: None,
            tools: None,
            command: None,
        }
    }
}

/// The kinds of text servers Talecraft knows. All speak the OpenAI chat format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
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
    /// Google's Gemini API (its OpenAI-compatible endpoint).
    Gemini,
    /// Groq.
    Groq,
    /// Any other OpenAI-compatible server (`base_url` required).
    OpenaiCompat,
    /// Anthropic's Messages API (native, not OpenAI-compatible).
    Anthropic,
    /// Your installed Claude Code, run headless (`claude -p`): uses your Claude
    /// Code login and plan instead of an API key.
    ClaudeCode,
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
            Kind::Gemini => Some("https://generativelanguage.googleapis.com/v1beta/openai"),
            Kind::Groq => Some("https://api.groq.com/openai/v1"),
            Kind::OpenaiCompat => None,
            Kind::Anthropic => Some("https://api.anthropic.com/v1"),
            Kind::ClaudeCode => Some("claude-code://"),
            Kind::Mock => Some("mock://"),
        }
    }

    /// The environment variable holding the key, for hosted services.
    pub fn default_key_env(self) -> Option<&'static str> {
        match self {
            Kind::Openai => Some("OPENAI_API_KEY"),
            Kind::Openrouter => Some("OPENROUTER_API_KEY"),
            Kind::Gemini => Some("GEMINI_API_KEY"),
            Kind::Groq => Some("GROQ_API_KEY"),
            Kind::Anthropic => Some("ANTHROPIC_API_KEY"),
            _ => None,
        }
    }

    /// Hosted services with a preset, in the order setup offers them.
    pub fn hosted() -> [Kind; 5] {
        [
            Kind::Anthropic,
            Kind::Openrouter,
            Kind::Openai,
            Kind::Gemini,
            Kind::Groq,
        ]
    }

    /// The service's name for people, e.g. `OpenRouter`.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Ollama => "Ollama",
            Kind::Lmstudio => "LM Studio",
            Kind::Llamacpp => "llama.cpp",
            Kind::Koboldcpp => "KoboldCpp",
            Kind::Openai => "OpenAI",
            Kind::Openrouter => "OpenRouter",
            Kind::Gemini => "Google Gemini",
            Kind::Groq => "Groq",
            Kind::OpenaiCompat => "OpenAI-compatible server",
            Kind::Anthropic => "Anthropic (Claude)",
            Kind::ClaudeCode => "Claude Code (your plan)",
            Kind::Mock => "Mock",
        }
    }

    /// Where to get a key, for hosted services.
    pub fn key_url(self) -> Option<&'static str> {
        match self {
            Kind::Anthropic => Some("https://console.anthropic.com/settings/keys"),
            Kind::Openrouter => Some("https://openrouter.ai/keys"),
            Kind::Openai => Some("https://platform.openai.com/api-keys"),
            Kind::Gemini => Some("https://aistudio.google.com/apikey"),
            Kind::Groq => Some("https://console.groq.com/keys"),
            _ => None,
        }
    }

    /// Parses a config name (`openrouter`), also accepting `-` for `_`.
    pub fn parse(name: &str) -> Option<Kind> {
        let name = name.trim().to_ascii_lowercase().replace('-', "_");
        [
            Kind::Ollama,
            Kind::Lmstudio,
            Kind::Llamacpp,
            Kind::Koboldcpp,
            Kind::Openai,
            Kind::Openrouter,
            Kind::Gemini,
            Kind::Groq,
            Kind::OpenaiCompat,
            Kind::Anthropic,
            Kind::ClaudeCode,
            Kind::Mock,
        ]
        .into_iter()
        .find(|k| k.as_str() == name)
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
            Kind::Gemini => "gemini",
            Kind::Groq => "groq",
            Kind::OpenaiCompat => "openai_compat",
            Kind::Anthropic => "anthropic",
            Kind::ClaudeCode => "claude_code",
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
        if let Some(folder) = talecraft_core::library::one_folder() {
            return Some(folder.join("config.toml"));
        }
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("talecraft").join("config.toml"))
    }

    /// Writes (or replaces) the profile `name` in the config file at `path`, keeping
    /// the other profiles, and makes it the default if asked. Creates the file and its
    /// folder. Comments in the file are not kept.
    pub fn write_profile(
        path: &std::path::Path,
        name: &str,
        spec: &ProfileSpec,
        make_default: bool,
    ) -> Result<(), String> {
        let mut table: toml::Table = match std::fs::read_to_string(path) {
            Ok(text) => {
                toml::from_str(&text).map_err(|e| format!("{}: {}", path.display(), e.message()))?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => toml::Table::new(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let profile = toml::Value::try_from(spec)
            .map_err(|e| format!("could not encode the profile: {e}"))?;
        let text = table
            .entry("text")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let toml::Value::Table(text) = text else {
            return Err(format!(
                "{}: `text` must be a table of profiles",
                path.display()
            ));
        };
        text.insert(name.to_owned(), profile);
        if make_default {
            table.insert("default".to_owned(), toml::Value::String(name.to_owned()));
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let out =
            toml::to_string(&table).map_err(|e| format!("could not write the config: {e}"))?;
        std::fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Adds or replaces (`Some`) or removes (`None`) the MCP server `name` in the
    /// config file at `path`, keeping everything else. Comments are not kept.
    pub fn write_mcp(
        path: &std::path::Path,
        name: &str,
        spec: Option<&talecraft_mcp::ServerSpec>,
    ) -> Result<(), String> {
        let mut table: toml::Table = match std::fs::read_to_string(path) {
            Ok(text) => {
                toml::from_str(&text).map_err(|e| format!("{}: {}", path.display(), e.message()))?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => toml::Table::new(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let servers = table
            .entry("mcp")
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        let toml::Value::Table(servers) = servers else {
            return Err(format!(
                "{}: `mcp` must be a table of servers",
                path.display()
            ));
        };
        match spec {
            Some(spec) => {
                let value = toml::Value::try_from(spec)
                    .map_err(|e| format!("could not encode the server: {e}"))?;
                servers.insert(name.to_owned(), value);
            }
            None => {
                if servers.remove(name).is_none() {
                    return Err(format!(
                        "no MCP server named `{name}` in {}",
                        path.display()
                    ));
                }
                if servers.is_empty() {
                    table.remove("mcp");
                }
            }
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let out =
            toml::to_string(&table).map_err(|e| format!("could not write the config: {e}"))?;
        std::fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// With no text profiles, adds a `claude` profile (native Anthropic, Opus 5.5)
    /// when an Anthropic key or token is available (`has_key` checks the environment
    /// and the keyring), so a stored key is enough to play. Your own profiles always
    /// win: with any profile configured, nothing changes.
    pub fn with_key_fallback(mut self, has_key: impl Fn(&str) -> bool) -> Self {
        if self.text.is_empty() && (has_key("ANTHROPIC_API_KEY") || has_key("ANTHROPIC_AUTH_TOKEN"))
        {
            self.text.insert(
                "claude".to_owned(),
                ProfileSpec::new(Kind::Anthropic, "claude-opus-5-5"),
            );
        }
        self
    }

    /// Sets (`Some`) or removes (`None`) the `[image]` section of the config file at
    /// `path`, keeping everything else. Comments are not kept.
    pub fn write_image(
        path: &std::path::Path,
        spec: Option<&crate::images::ImageSpec>,
    ) -> Result<(), String> {
        let mut table: toml::Table = match std::fs::read_to_string(path) {
            Ok(text) => {
                toml::from_str(&text).map_err(|e| format!("{}: {}", path.display(), e.message()))?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => toml::Table::new(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        match spec {
            Some(spec) => {
                let value = toml::Value::try_from(spec)
                    .map_err(|e| format!("could not encode the image settings: {e}"))?;
                table.insert("image".to_owned(), value);
            }
            None => {
                table.remove("image");
            }
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let out =
            toml::to_string(&table).map_err(|e| format!("could not write the config: {e}"))?;
        std::fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))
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
