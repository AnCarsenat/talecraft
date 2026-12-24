//! Image generation (SPEC §16, M11):
//! - `pollinations`: pollinations.ai. Without a key it is free, slow and plain (one small
//!   model, one picture every 45 seconds); with one ([`POLLINATIONS_KEY`]) it uses their
//!   current service and its better models, paid per picture. Prompts are sent to them.
//! - `automatic1111`: a local AUTOMATIC1111 / Forge server (`--api`), free and private.
//!
//! Images are cached on disk by provider, model, size and prompt, so a scene is drawn
//! once.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The `[image]` section of the config.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ImageSpec {
    /// `pollinations` or `automatic1111`.
    pub provider: String,
    /// Overrides the provider's URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// A model name, when the provider has several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Width in pixels (default 768).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Where the game screen shows images: `box` (above the story, the default) or
    /// `inline` (in the story, where they came up).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show: Option<String>,
    /// Height in pixels (default 512).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

impl ImageSpec {
    /// A spec for `provider` with its defaults.
    pub fn new(provider: &str) -> Self {
        ImageSpec {
            provider: provider.to_owned(),
            base_url: None,
            model: None,
            width: None,
            show: None,
            height: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Pollinations,
    Automatic1111,
}

impl ImageSpec {
    /// Whether images go into the story instead of a box above it.
    pub fn inline(&self) -> bool {
        self.show.as_deref() == Some("inline")
    }
}

/// An image generator with a disk cache.
#[derive(Debug, Clone)]
pub struct Images {
    kind: Kind,
    base: String,
    model: Option<String>,
    width: u32,
    height: u32,
    cache: PathBuf,
    http: reqwest::Client,
    /// A Pollinations key: then their current service, which needs one.
    key: Option<String>,
    /// Whether the size was set in the config.
    sized: bool,
}

/// The name the Pollinations key is kept under (env var or the key store).
pub const POLLINATIONS_KEY: &str = "POLLINATIONS_API_KEY";
const POLLINATIONS_FREE: &str = "https://image.pollinations.ai";
const POLLINATIONS_PAID: &str = "https://gen.pollinations.ai";

/// The providers Talecraft knows, for messages.
pub const PROVIDERS: &str = "pollinations (free, online) or automatic1111 (free, local)";

impl Images {
    /// A generator for `spec`, caching images in `cache`.
    pub fn new(spec: &ImageSpec, cache: &Path) -> Result<Self, String> {
        let (kind, default_base) = match spec.provider.trim() {
            "pollinations" => (Kind::Pollinations, POLLINATIONS_FREE),
            "automatic1111" | "a1111" | "forge" => (Kind::Automatic1111, "http://127.0.0.1:7860"),
            other => return Err(format!("unknown image provider `{other}`: use {PROVIDERS}")),
        };
        let http = crate::http::client()
            .timeout(Duration::from_secs(180))
            .build()
            .map_err(|e| format!("could not set up HTTP: {e}"))?;
        Ok(Images {
            kind,
            base: spec
                .base_url
                .clone()
                .unwrap_or_else(|| default_base.to_owned())
                .trim_end_matches('/')
                .to_owned(),
            model: spec.model.clone(),
            width: spec.width.unwrap_or(768).clamp(64, 2048),
            height: spec.height.unwrap_or(512).clamp(64, 2048),
            cache: cache.to_path_buf(),
            http,
            key: None,
            sized: spec.width.is_some() || spec.height.is_some(),
        })
    }

    /// Uses this key, if it is one and the provider takes keys (Pollinations).
    pub fn with_key(mut self, key: Option<String>) -> Self {
        let key = key.filter(|key| !key.trim().is_empty());
        if self.kind != Kind::Pollinations || key.is_none() {
            return self;
        }
        if self.base == POLLINATIONS_FREE {
            POLLINATIONS_PAID.clone_into(&mut self.base);
        }
        if !self.sized {
            (self.width, self.height) = (1152, 768);
        }
        self.key = key;
        self
    }

    /// What it is, for people: `pollinations, free`, `pollinations with your key (flux)`.
    pub fn describe(&self) -> String {
        let model = self
            .model
            .as_deref()
            .map(|m| format!(" ({m})"))
            .unwrap_or_default();
        match (self.kind, &self.key) {
            (Kind::Pollinations, Some(_)) => format!("pollinations with your key{model}"),
            (Kind::Pollinations, None) => {
                "pollinations, free (one plain picture every 45 seconds)".to_owned()
            }
            _ => format!("{}{model}", self.label()),
        }
    }

    /// The provider's name, e.g. `pollinations`.
    pub fn label(&self) -> &'static str {
        match self.kind {
            Kind::Pollinations => "pollinations",
            Kind::Automatic1111 => "automatic1111",
        }
    }

    /// Draws `prompt`, or takes it from the cache. Returns the image file.
    pub async fn generate(&self, prompt: &str) -> Result<PathBuf, String> {
        let prompt = prompt.trim();
        if prompt.is_empty() {
            return Err("nothing to draw: the prompt is empty".to_owned());
        }
        let key = format!(
            "{}{}|{}|{}x{}|{prompt}",
            self.label(),
            if self.key.is_some() { "+" } else { "" },
            self.model.as_deref().unwrap_or(""),
            self.width,
            self.height
        );
        let stem = format!("{:016x}", fnv1a(key.as_bytes()));
        for ext in ["jpg", "png", "webp"] {
            let cached = self.cache.join(format!("{stem}.{ext}"));
            if cached.is_file() {
                return Ok(cached);
            }
        }
        let bytes = match self.kind {
            Kind::Pollinations => self.pollinations(prompt, &stem).await?,
            Kind::Automatic1111 => self.automatic1111(prompt).await?,
        };
        let ext = sniff(&bytes).ok_or_else(|| {
            format!(
                "{} sent something that is not an image: {}",
                self.label(),
                String::from_utf8_lossy(&bytes[..bytes.len().min(120)])
            )
        })?;
        std::fs::create_dir_all(&self.cache)
            .map_err(|e| format!("{}: {e}", self.cache.display()))?;
        let file = self.cache.join(format!("{stem}.{ext}"));
        std::fs::write(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        Ok(file)
    }

    async fn pollinations(&self, prompt: &str, stem: &str) -> Result<Vec<u8>, String> {
        let path = if self.key.is_some() {
            "image"
        } else {
            "prompt"
        };
        let mut url = reqwest::Url::parse(&format!("{}/{path}/", self.base))
            .map_err(|e| format!("bad image URL {}: {e}", self.base))?;
        url.path_segments_mut()
            .map_err(|()| format!("bad image URL {}", self.base))?
            .pop_if_empty()
            .push(prompt);
        // A seed from the prompt: the same scene gives the same picture.
        let seed = (u64::from_str_radix(stem, 16).unwrap_or(0) % 1_000_000).to_string();
        let (width, height) = (self.width.to_string(), self.height.to_string());
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("width", &width)
                .append_pair("height", &height)
                .append_pair("nologo", "true")
                .append_pair("seed", &seed);
            if let Some(model) = &self.model {
                query.append_pair("model", model);
            }
        }
        let mut request = self.http.get(url);
        if let Some(key) = &self.key {
            // In a header: a key in the address would end up in logs.
            request = request.bearer_auth(key);
        }
        let response = request
            .send()
            .await
            .map_err(|e| format!("could not reach pollinations: {e}"))?;
        let status = response.status().as_u16();
        read(response, "pollinations")
            .await
            .map_err(|e| match status {
                401 | 403 if self.key.is_some() => {
                    format!("pollinations refused the key ({POLLINATIONS_KEY}): {e}")
                }
                402 => format!("the Pollinations balance is used up: {e}"),
                429 if self.key.is_none() => "pollinations draws one picture every 45 seconds \
                 without a key; try again in a moment"
                    .to_owned(),
                _ => e,
            })
    }

    async fn automatic1111(&self, prompt: &str) -> Result<Vec<u8>, String> {
        let mut body = json!({
            "prompt": prompt,
            "width": self.width,
            "height": self.height,
            "steps": 20,
        });
        if let Some(model) = &self.model {
            body["override_settings"] = json!({ "sd_model_checkpoint": model });
        }
        let url = format!("{}/sdapi/v1/txt2img", self.base);
        let response = self.http.post(&url).json(&body).send().await.map_err(|e| {
            format!("could not reach {url}: {e}. Is AUTOMATIC1111/Forge running with --api?")
        })?;
        let bytes = read(response, "automatic1111").await?;
        let json: Value =
            serde_json::from_slice(&bytes).map_err(|e| format!("automatic1111: not JSON: {e}"))?;
        let image = json
            .pointer("/images/0")
            .and_then(Value::as_str)
            .ok_or("automatic1111 sent no image")?;
        base64::engine::general_purpose::STANDARD
            .decode(image)
            .map_err(|e| format!("automatic1111: bad image data: {e}"))
    }
}

async fn read(response: reqwest::Response, who: &str) -> Result<Vec<u8>, String> {
    let status = response.status();
    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("{who}: {e}"))?
        .to_vec();
    if !status.is_success() {
        return Err(format!(
            "{who} answered {}: {}",
            status.as_u16(),
            crate::provider::error_body(&String::from_utf8_lossy(&bytes))
        ));
    }
    Ok(bytes)
}

/// The file extension for image bytes, if they are an image.
fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// FNV-1a: a stable hash for cache file names (std's hasher may change between builds).
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}
