//! Running the narrator's tools by hand (`!tool`): to test a scenario, or to make
//! something happen without asking the model. It works without a model, too.

use serde_json::{Map, Value, json};
use talecraft_core::game::Game;

use crate::agent::{self, Narrator};
use crate::chat::{ToolCall, ToolSpec};

/// Every tool that can be run by hand: the scenario's and the mechanics' own first,
/// then the narrator's built-in ones, then those of MCP servers.
pub fn tools(game: &Game, narrator: Option<&Narrator>) -> Vec<ToolSpec> {
    let mut list = agent::scenario_tools(game);
    list.extend(agent::built_in_tools(game));
    list.extend(narrator.map(Narrator::mcp_tools).unwrap_or_default());
    list
}

/// Runs one tool with arguments as typed (see [`parse_args`]). What it changes is one
/// undoable turn, and the narrator is told about it. `Err` holds the tool's refusal, or
/// what was wrong with the arguments.
pub async fn run(
    game: &mut Game,
    mut narrator: Option<&mut Narrator>,
    player: &str,
    name: &str,
    typed: &str,
) -> Result<String, String> {
    let spec = tools(game, narrator.as_deref())
        .into_iter()
        .find(|t| t.name == name)
        .ok_or_else(|| format!("There is no tool `{name}`. `!tool` lists them."))?;
    let args = parse_args(&spec, typed)?;
    let mcp = narrator.as_deref().and_then(|n| n.mcp_hub(name));
    let mut changes = Vec::new();
    let result = match mcp {
        Some(hub) => hub.call(name, &args).await?,
        None => {
            let call = ToolCall {
                id: "by-hand".to_owned(),
                name: name.to_owned(),
                arguments: args.to_string(),
            };
            let docs = narrator.as_deref().map(Narrator::readable_docs);
            let text =
                agent::run_by_hand(game, docs.unwrap_or_default(), player, &call, &mut changes);
            if let Some(error) = text.strip_prefix("error: ") {
                return Err(error.to_owned());
            }
            text
        }
    };
    if !changes.is_empty() {
        let line = format!("!{name} {typed}");
        let logged = game.record_turn(player, line.trim_end(), &result, changes);
        if let Some(narrator) = &mut narrator {
            let turn = narrator.next_turn();
            narrator.remember(turn, logged, player, line.trim_end(), &result);
        }
    }
    Ok(result)
}

/// How to call a tool, e.g. `raise_alarm reason=<string>`.
pub fn usage(spec: &ToolSpec) -> String {
    let mut usage = spec.name.clone();
    for (name, kind, required) in parameters(spec) {
        let kind = kind.unwrap_or("json");
        usage.push_str(&if required {
            format!(" {name}=<{kind}>")
        } else {
            format!(" [{name}=<{kind}>]")
        });
    }
    usage
}

/// A tool's parameters: name, JSON type, and whether it's required. Required first.
fn parameters(spec: &ToolSpec) -> Vec<(&str, Option<&str>, bool)> {
    let required = |name: &str| {
        let list = spec.parameters.get("required").and_then(Value::as_array);
        list.is_some_and(|list| list.iter().any(|r| r == name))
    };
    let properties = spec.parameters.get("properties").and_then(Value::as_object);
    let mut list: Vec<(&str, Option<&str>, bool)> = properties
        .into_iter()
        .flatten()
        .map(|(name, p)| {
            let kind = p.get("type").and_then(Value::as_str);
            (name.as_str(), kind, required(name))
        })
        .collect();
    list.sort_by_key(|(_, _, required)| !required);
    list
}

/// Arguments as people type them: a JSON object, `name=value` pairs (quotes around
/// values with spaces), or, for a tool that needs one thing, just that thing.
pub fn parse_args(spec: &ToolSpec, typed: &str) -> Result<Value, String> {
    let typed = typed.trim();
    let explain = |problem: String| format!("{problem}. Usage: !{}", usage(spec));
    if typed.starts_with('{') {
        return serde_json::from_str(typed).map_err(|e| explain(format!("Not valid JSON: {e}")));
    }
    let parameters = parameters(spec);
    let convert = |name: &str, text: &str| -> Result<Value, String> {
        let kind = parameters
            .iter()
            .find(|(n, _, _)| *n == name)
            .map(|(_, kind, _)| kind.unwrap_or("json"));
        let parsed = match kind {
            None => return Err(explain(format!("There is no `{name}`"))),
            Some("string") => return Ok(json!(text)),
            Some("integer") => text.parse::<i64>().ok().map(|n| json!(n)),
            Some("number") => text.parse::<f64>().ok().map(|n| json!(n)),
            Some("boolean") => match text {
                "true" | "yes" | "on" => Some(json!(true)),
                "false" | "no" | "off" => Some(json!(false)),
                _ => None,
            },
            Some(_) => serde_json::from_str(text).ok(),
        };
        let kind = kind.unwrap_or("json");
        parsed.ok_or_else(|| explain(format!("`{name}` should be {kind}, not `{text}`")))
    };

    let words = split_quoted(typed);
    let is_pair = |word: &String| {
        word.split_once('=')
            .is_some_and(|(name, _)| parameters.iter().any(|(n, _, _)| *n == name))
    };
    let mut args = Map::new();
    if words.iter().any(is_pair) {
        for word in &words {
            let Some((name, value)) = word.split_once('=') else {
                let problem = format!("`{word}` should be name=value (quote values with spaces)");
                return Err(explain(problem));
            };
            args.insert(name.to_owned(), convert(name, value)?);
        }
    } else if !typed.is_empty() {
        let needed: Vec<_> = parameters.iter().filter(|(_, _, r)| *r).collect();
        match (needed.as_slice(), parameters.as_slice()) {
            ([(name, _, _)], _) | ([], [(name, _, _)]) => {
                let text = match words.as_slice() {
                    [one] => one.as_str(),
                    _ => typed,
                };
                args.insert((*name).to_owned(), convert(name, text)?);
            }
            _ => return Err(explain("Say which argument is which".to_owned())),
        }
    }
    if let Some((name, _, _)) = parameters
        .iter()
        .find(|(name, _, required)| *required && !args.contains_key(*name))
    {
        return Err(explain(format!("It needs `{name}`")));
    }
    Ok(Value::Object(args))
}

/// Splits on spaces outside double quotes, and drops the quotes.
fn split_quoted(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}
