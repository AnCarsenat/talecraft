//! Arguments of the narrator's tools, as people type them: in `!tool` and in
//! walkthroughs.

use serde_json::{Map, Value, json};

use crate::world::ToolDef;

/// How to call a tool, e.g. `raise_alarm reason=<string>`.
pub fn usage(spec: &ToolDef) -> String {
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
fn parameters(spec: &ToolDef) -> Vec<(&str, Option<&str>, bool)> {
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
pub fn parse(spec: &ToolDef, typed: &str) -> Result<Value, String> {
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
