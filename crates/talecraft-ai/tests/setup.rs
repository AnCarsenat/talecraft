//! First-run setup (UI.md §4.1): detect local model servers, write a profile.

use serde_json::json;
use talecraft_ai::config::{Config, Kind, ProfileSpec};
use talecraft_ai::detect::{Candidate, detect};
use tempfile::TempDir;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn detects_ollama_and_openai_compatible_servers_with_their_models() {
    let ollama = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/tags"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({ "models": [{ "name": "qwen3:14b" }, { "name": "llama3.1:8b" }] }),
        ))
        .mount(&ollama)
        .await;
    let lmstudio = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "data": [{ "id": "mistral-small" }] })),
        )
        .mount(&lmstudio)
        .await;

    let found = detect(&[
        Candidate {
            kind: Kind::Ollama,
            base: ollama.uri(),
        },
        Candidate {
            kind: Kind::Lmstudio,
            base: lmstudio.uri(),
        },
        Candidate {
            kind: Kind::Llamacpp,
            base: "http://127.0.0.1:9".into(),
        },
    ])
    .await;

    assert_eq!(found.len(), 2, "the unreachable one is skipped: {found:?}");
    assert_eq!(found[0].kind, Kind::Ollama);
    assert_eq!(found[0].models, vec!["qwen3:14b", "llama3.1:8b"]);
    assert_eq!(found[0].base_url, format!("{}/v1", ollama.uri()));
    assert_eq!(found[1].models, vec!["mistral-small"]);
}

#[test]
fn writing_a_profile_keeps_the_others_and_sets_the_default() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("talecraft/config.toml");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        "[text.cloud]\nprovider = \"openrouter\"\nmodel = \"some/model\"\n",
    )
    .unwrap();

    let spec = ProfileSpec {
        provider: Kind::Ollama,
        model: "qwen3:14b".into(),
        base_url: None,
        api_key_env: None,
        temperature: None,
        max_tokens: None,
        timeout_secs: None,
        effort: None,
        fallbacks: None,
    };
    Config::write_profile(&path, "local", &spec, true).unwrap();

    let config = Config::load(&path).unwrap();
    assert_eq!(config.default.as_deref(), Some("local"));
    assert_eq!(config.profile(None).unwrap().spec.model, "qwen3:14b");
    assert_eq!(
        config.profile(Some("cloud")).unwrap().spec.model,
        "some/model",
        "other profiles stay"
    );
}

#[test]
fn writing_creates_the_file_and_its_folder() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("new/talecraft/config.toml");
    let spec = ProfileSpec {
        provider: Kind::Mock,
        model: "stand-in".into(),
        base_url: None,
        api_key_env: None,
        temperature: None,
        max_tokens: None,
        timeout_secs: None,
        effort: None,
        fallbacks: None,
    };
    Config::write_profile(&path, "demo", &spec, true).unwrap();
    assert_eq!(
        Config::load(&path).unwrap().profile(None).unwrap().name,
        "demo"
    );
}

#[test]
fn mcp_servers_are_added_and_removed_in_the_config() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("talecraft/config.toml");
    let spec = talecraft_mcp::ServerSpec {
        command: Some("npx".into()),
        args: vec!["-y".into(), "@scope/server".into()],
        url: None,
    };
    Config::write_mcp(&path, "fs", Some(&spec)).unwrap();
    let profile = ProfileSpec {
        provider: Kind::Ollama,
        model: "qwen3:14b".into(),
        base_url: None,
        api_key_env: None,
        temperature: None,
        max_tokens: None,
        timeout_secs: None,
        effort: None,
        fallbacks: None,
    };
    Config::write_profile(&path, "local", &profile, true).unwrap();
    let config = Config::load(&path).unwrap();
    assert_eq!(config.mcp.get("fs"), Some(&spec));
    assert!(config.text.contains_key("local"), "other sections are kept");

    Config::write_mcp(&path, "fs", None).unwrap();
    let config = Config::load(&path).unwrap();
    assert!(config.mcp.is_empty());
    assert!(config.text.contains_key("local"));
    assert!(
        Config::write_mcp(&path, "fs", None)
            .unwrap_err()
            .contains("no MCP server named `fs`")
    );
}

#[test]
fn a_stored_anthropic_key_alone_gives_a_claude_narrator() {
    let has = |names: &'static [&'static str]| move |var: &str| names.contains(&var);

    let config = Config::default().with_key_fallback(has(&["ANTHROPIC_API_KEY"]));
    let profile = config.profile(None).unwrap();
    assert_eq!(profile.name, "claude");
    assert_eq!(profile.spec.provider, Kind::Anthropic);
    assert_eq!(profile.spec.model, "claude-opus-5-5");

    let config = Config::default().with_key_fallback(has(&["ANTHROPIC_AUTH_TOKEN"]));
    assert_eq!(config.profile(None).unwrap().name, "claude");

    let config = Config::default().with_key_fallback(has(&[]));
    assert!(config.text.is_empty(), "no key, no narrator");

    let mut mine = Config::default();
    mine.text.insert(
        "local".into(),
        ProfileSpec {
            provider: Kind::Ollama,
            model: "qwen3:14b".into(),
            base_url: None,
            api_key_env: None,
            temperature: None,
            max_tokens: None,
            timeout_secs: None,
            effort: None,
            fallbacks: None,
        },
    );
    let config = mine.with_key_fallback(has(&["ANTHROPIC_API_KEY"]));
    assert_eq!(
        config.text.keys().collect::<Vec<_>>(),
        vec!["local"],
        "your profiles win"
    );
}
