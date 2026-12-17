//! API keys: the environment first, then the OS keyring; never a file.

use talecraft_ai::keys::{KeyStore, MemoryStore, lookup_with};

#[test]
fn the_environment_wins_then_the_keyring() {
    let store = MemoryStore::default();
    store.set("ANTHROPIC_API_KEY", "from-keyring").unwrap();
    let no_env = |_: &str| None;
    let env = |var: &str| (var == "ANTHROPIC_API_KEY").then(|| "from-env".to_owned());

    assert_eq!(
        lookup_with(env, &store, "ANTHROPIC_API_KEY").as_deref(),
        Some("from-env")
    );
    assert_eq!(
        lookup_with(no_env, &store, "ANTHROPIC_API_KEY").as_deref(),
        Some("from-keyring")
    );
    assert_eq!(lookup_with(no_env, &store, "OPENAI_API_KEY"), None);
    let blank = |_: &str| Some("  ".to_owned());
    assert_eq!(
        lookup_with(blank, &store, "ANTHROPIC_API_KEY").as_deref(),
        Some("from-keyring"),
        "a blank variable doesn't count"
    );
}

#[test]
fn keys_can_be_removed() {
    let store = MemoryStore::default();
    store.set("OPENAI_API_KEY", "sk-1").unwrap();
    store.remove("OPENAI_API_KEY").unwrap();
    assert_eq!(store.get("OPENAI_API_KEY"), None);
}

#[test]
fn a_phones_keys_are_in_a_file_only_the_app_can_read() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("keys.json");
    let store = talecraft_ai::keys::PrivateFile(file.clone());
    assert_eq!(store.get("OPENAI_API_KEY"), None);
    store.set("OPENAI_API_KEY", "not-a-real-key").unwrap();
    store.set("GROQ_API_KEY", "another").unwrap();
    store.remove("GROQ_API_KEY").unwrap();
    let again = talecraft_ai::keys::PrivateFile(file.clone());
    assert_eq!(
        again.get("OPENAI_API_KEY").as_deref(),
        Some("not-a-real-key")
    );
    assert_eq!(again.get("GROQ_API_KEY"), None);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
