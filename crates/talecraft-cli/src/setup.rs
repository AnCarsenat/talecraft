//! `talecraft setup`: choose a narrator in a few steps (provider, key, model) and
//! write it as the default profile.

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::ExitCode;

use talecraft_ai::config::{Config, Kind, ProfileSpec};
use talecraft_ai::detect::{detect, local_candidates};
use talecraft_ai::keys::{KeyStore, OsKeyring, lookup};
use talecraft_ai::models::{ModelInfo, list_models};

/// How many models the picker shows at once.
const PAGE: usize = 15;

/// A provider the user can pick.
struct Choice {
    kind: Kind,
    base_url: String,
    note: String,
}

/// The key for a provider: its variable, then (for Anthropic) a login token.
fn find_key(kind: Kind) -> Option<String> {
    kind.default_key_env().and_then(lookup).or_else(|| {
        (kind == Kind::Anthropic)
            .then(|| lookup("ANTHROPIC_AUTH_TOKEN"))
            .flatten()
    })
}

/// Reads one line; `None` at the end of input.
fn read_line(input: &mut impl BufRead) -> Option<String> {
    let mut line = String::new();
    match input.read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim().to_owned()),
    }
}

/// Picks a model: a number chooses from the list shown, text filters it, Enter takes
/// the first one shown, `q` cancels. `recommended` (if listed) is shown first.
pub fn pick_model(
    models: &[ModelInfo],
    recommended: Option<&str>,
    input: &mut impl BufRead,
    out: &mut impl Write,
) -> Option<String> {
    let mut order: Vec<&ModelInfo> = models.iter().collect();
    if let Some(pos) = recommended.and_then(|r| order.iter().position(|m| m.id == r)) {
        let model = order.remove(pos);
        order.insert(0, model);
    }
    let mut filter = String::new();
    loop {
        let shown: Vec<&ModelInfo> = order
            .iter()
            .copied()
            .filter(|m| m.id.to_lowercase().contains(&filter.to_lowercase()))
            .collect();
        if shown.is_empty() {
            let _ = writeln!(out, "No model matches `{filter}`.");
        }
        for (i, model) in shown.iter().take(PAGE).enumerate() {
            let mut notes = Vec::new();
            if Some(model.id.as_str()) == recommended {
                notes.push("recommended".to_owned());
            }
            if model.free {
                notes.push("free".to_owned());
            }
            if let Some(context) = model.context {
                notes.push(format!("{}k context", context / 1000));
            }
            let notes = if notes.is_empty() {
                String::new()
            } else {
                format!("  ({})", notes.join(", "))
            };
            let _ = writeln!(out, "  {:>2}. {}{notes}", i + 1, model.id);
        }
        if shown.len() > PAGE {
            let _ = writeln!(
                out,
                "  ... and {} more: type part of a name to narrow the list.",
                shown.len() - PAGE
            );
        }
        let _ = write!(
            out,
            "Model number, text to filter, Enter for the first, q to cancel: "
        );
        let _ = out.flush();
        let line = read_line(input)?;
        match line.as_str() {
            "q" | "Q" => return None,
            "" if !shown.is_empty() => return Some(shown[0].id.clone()),
            "" => filter.clear(),
            text => match text.parse::<usize>() {
                Ok(n) if (1..=shown.len().min(PAGE)).contains(&n) => {
                    return Some(shown[n - 1].id.clone());
                }
                Ok(_) => {
                    let _ = writeln!(out, "Pick a number from the list.");
                }
                Err(_) => filter = text.to_owned(),
            },
        }
    }
}

/// Whether `program` is on the PATH.
pub fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}

/// The model to suggest first.
fn recommended(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Anthropic => Some("claude-opus-5-5"),
        Kind::ClaudeCode => Some("default"),
        _ => None,
    }
}

/// Runs the setup. `provider`, `model` and `base_url` skip their questions.
pub fn run(
    config_path: &Path,
    provider: Option<String>,
    model: Option<String>,
    base_url: Option<String>,
) -> ExitCode {
    match setup(config_path, provider, model, base_url) {
        Ok(summary) => {
            println!("{summary}\nRun `talecraft` to play.");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// Sets up one provider from the TUI (which has stepped aside): the key if missing,
/// then the model. Returns a line for the menu's status.
pub fn for_provider(config_path: &Path, kind: Kind) -> String {
    println!("Setting up {}. Type q to cancel.\n", kind.label());
    match setup(config_path, Some(kind.as_str().to_owned()), None, None) {
        Ok(summary) => summary,
        Err(e) => e.trim_start_matches("error: ").to_owned(),
    }
}

fn setup(
    config_path: &Path,
    provider: Option<String>,
    model: Option<String>,
    base_url: Option<String>,
) -> Result<String, String> {
    let runtime = talecraft_session::runtime()?;
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut out = io::stdout();

    // 1. The provider.
    let choice = match provider {
        Some(name) => {
            let kind = Kind::parse(&name).ok_or_else(|| {
                let known: Vec<&str> = Kind::hosted().iter().map(|k| k.as_str()).collect();
                format!(
                    "error: unknown provider `{name}` (try {}, ollama, lmstudio)",
                    known.join(", ")
                )
            })?;
            Choice {
                kind,
                base_url: kind.default_base_url().unwrap_or_default().to_owned(),
                note: String::new(),
            }
        }
        None => {
            let mut choices: Vec<Choice> = runtime
                .block_on(detect(&local_candidates()))
                .into_iter()
                .map(|found| Choice {
                    kind: found.kind,
                    note: if found.models.is_empty() {
                        "on this computer, no models yet".to_owned()
                    } else {
                        "on this computer, free and private".to_owned()
                    },
                    base_url: found.base_url,
                })
                .collect();
            if on_path("claude") {
                choices.push(Choice {
                    kind: Kind::ClaudeCode,
                    base_url: Kind::ClaudeCode
                        .default_base_url()
                        .unwrap_or_default()
                        .to_owned(),
                    note: "your Claude Code login and plan, no API key".to_owned(),
                });
            }
            for kind in Kind::hosted() {
                choices.push(Choice {
                    kind,
                    base_url: kind.default_base_url().unwrap_or_default().to_owned(),
                    note: if find_key(kind).is_some() {
                        "key stored".to_owned()
                    } else {
                        "needs a key".to_owned()
                    },
                });
            }
            println!("Who should narrate?");
            for (i, c) in choices.iter().enumerate() {
                println!("  {:>2}. {:<24} {}", i + 1, c.kind.label(), c.note);
            }
            if !choices
                .iter()
                .any(|c| c.base_url.starts_with("http://localhost"))
            {
                println!("  (No local model server found. Ollama is free: https://ollama.com)");
            }
            loop {
                print!("Number: ");
                let _ = out.flush();
                let line = read_line(&mut input).ok_or("Setup cancelled.")?;
                match line.parse::<usize>() {
                    Ok(n) if (1..=choices.len()).contains(&n) => break choices.swap_remove(n - 1),
                    _ if line == "q" => return Err("Setup cancelled.".to_owned()),
                    _ => println!("Pick a number from 1 to {}.", choices.len()),
                }
            }
        }
    };
    let kind = choice.kind;
    let base = base_url.clone().unwrap_or(choice.base_url);
    if base.is_empty() {
        return Err(format!("error: {} needs --base-url", kind.label()));
    }

    // 2. The key: checked against the provider before it's stored.
    let mut key = find_key(kind);
    let mut new_key = None;
    if key.is_none()
        && let Some(var) = kind.default_key_env()
    {
        println!(
            "{} needs an API key. Get one at {}",
            kind.label(),
            kind.key_url().unwrap_or("the provider's site")
        );
        let typed = crate::read_secret(&format!("[talecraft] key for {var}: "))
            .map_err(|e| format!("error: {e}"))?;
        if typed.is_empty() {
            return Err("Setup cancelled: no key given.".to_owned());
        }
        key = Some(typed.clone());
        new_key = Some((var, typed));
    }
    println!("Asking {} for its models...", kind.label());
    let models = runtime
        .block_on(list_models(kind, &base, key.as_deref()))
        .map_err(|e| format!("error: {e}\nNothing was saved."))?;
    if let Some((var, value)) = new_key {
        match OsKeyring.set(var, &value) {
            Ok(()) => println!("Key works. Stored {var} in your system keyring."),
            Err(e) => println!(
                "Key works, but it could not be stored ({e}). Set {var} in your environment instead."
            ),
        }
    }

    // 3. The model.
    let model = match model {
        Some(model) => {
            if !models.is_empty() && !models.iter().any(|m| m.id == model) {
                println!(
                    "Note: {} did not list `{model}`; using it anyway.",
                    kind.label()
                );
            }
            model
        }
        None if models.is_empty() => {
            return Err(format!(
                "error: {} has no models yet{}",
                kind.label(),
                if kind == Kind::Ollama {
                    " (try `ollama pull qwen3:8b`)"
                } else {
                    ""
                }
            ));
        }
        None => {
            println!("Which model?");
            pick_model(&models, recommended(kind), &mut input, &mut out)
                .ok_or("Setup cancelled.")?
        }
    };

    // 4. The profile, as the default.
    let spec = ProfileSpec {
        base_url: (Some(base.as_str()) != kind.default_base_url()).then_some(base),
        ..ProfileSpec::new(kind, model.clone())
    };
    let name = kind.as_str();
    Config::write_profile(config_path, name, &spec, true)?;
    Ok(format!(
        "Narrator set: {} · {model} (profile `{name}` in {}).",
        kind.label(),
        config_path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn models(ids: &[&str]) -> Vec<ModelInfo> {
        ids.iter()
            .map(|id| ModelInfo {
                id: (*id).to_owned(),
                free: id.ends_with(":free"),
                context: None,
            })
            .collect()
    }

    fn pick(
        list: &[ModelInfo],
        recommended: Option<&str>,
        typed: &str,
    ) -> (Option<String>, String) {
        let mut out = Vec::new();
        let picked = pick_model(list, recommended, &mut typed.as_bytes(), &mut out);
        (picked, String::from_utf8(out).unwrap_or_default())
    }

    #[test]
    fn enter_takes_the_recommended_model_first() {
        let list = models(&["claude-haiku-5-5", "claude-opus-5-5", "claude-sonnet-5-5"]);
        let (picked, out) = pick(&list, Some("claude-opus-5-5"), "\n");
        assert_eq!(picked.as_deref(), Some("claude-opus-5-5"));
        assert!(out.contains(" 1. claude-opus-5-5  (recommended)"), "{out}");
    }

    #[test]
    fn text_filters_then_a_number_picks() {
        let list = models(&["a/big", "b/small:free", "c/small"]);
        let (picked, out) = pick(&list, None, "small\n2\n");
        assert_eq!(picked.as_deref(), Some("c/small"));
        assert!(out.contains("b/small:free  (free)"), "{out}");
    }

    #[test]
    fn long_lists_are_paged_and_q_cancels() {
        let ids: Vec<String> = (0..40).map(|i| format!("m{i:02}")).collect();
        let list = models(&ids.iter().map(String::as_str).collect::<Vec<_>>());
        let (picked, out) = pick(&list, None, "99\nq\n");
        assert_eq!(picked, None);
        assert!(
            out.contains("and 25 more") && out.contains("Pick a number"),
            "{out}"
        );
        let (picked, _) = pick(&list, None, "");
        assert_eq!(picked, None, "end of input cancels");
    }
}
