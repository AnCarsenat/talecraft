//! What a typed line means (SPEC §8).
//!
//! Everything goes through one input line. The first character decides:
//!
//! | Prefix | Meaning |
//! |---|---|
//! | *(none)* | say or do something in the story ([`classify`] tells which) |
//! | `/` | a command (`/take lamp`) |
//! | `@` | direct the main agent (`@ make it rain`) or a named sub-agent (`@director ...`) |
//! | `?` | ask an out-of-story question |
//! | `~` | write narration yourself |
//! | `#` | out-of-character table chat |
//! | `\` | escape: the rest is said literally |
//!
//! Frontends send the raw line; the core parses it, so every frontend behaves the same.

/// A parsed input line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// Nothing but whitespace.
    Empty,
    /// Said or done in the story (no prefix). Whether it is speech or action is decided
    /// from context: see [`classify`].
    InStory {
        /// The text, trimmed.
        text: String,
    },
    /// `/name args`: a deterministic command.
    Command {
        /// Lowercased command name, without the slash. Empty for a bare `/`.
        name: String,
        /// Everything after the name, trimmed.
        args: String,
    },
    /// `@ text` (the main agent) or `@agent text` (a specified sub-agent).
    Direct {
        /// The named agent, lowercased, or `None` for the main agent.
        agent: Option<String>,
        /// The instruction.
        text: String,
    },
    /// `? text`: a question that changes nothing.
    Ask {
        /// The question.
        text: String,
    },
    /// `/continue [how]`: the narrator goes on by itself.
    Continue {
        /// What the player wants from it; may be empty.
        text: String,
    },
    /// `~ text`: narration written by the player.
    Narrate {
        /// The narration.
        text: String,
    },
    /// `# text`: chat with the other players, never sent to agents.
    TableChat {
        /// The message.
        text: String,
    },
    /// `!name args`: a developer command (usage, logs, state, folders). Never part of
    /// the story and never sent to agents.
    Dev {
        /// Lowercased command name, without the `!`. Empty for a bare `!`.
        name: String,
        /// Everything after the name, trimmed.
        args: String,
    },
}

/// Parses one input line.
pub fn parse(line: &str) -> Input {
    let line = line.trim();
    let mut chars = line.chars();
    let Some(first) = chars.next() else {
        return Input::Empty;
    };
    let rest = chars.as_str();
    match first {
        '\\' => Input::InStory {
            text: rest.trim().to_owned(),
        },
        '/' => {
            let (name, args) = split_word(rest);
            Input::Command {
                name: name.to_lowercase(),
                args: args.to_owned(),
            }
        }
        '@' => {
            if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                Input::Direct {
                    agent: None,
                    text: rest.trim().to_owned(),
                }
            } else {
                let (agent, text) = split_word(rest);
                Input::Direct {
                    agent: Some(agent.to_lowercase()),
                    text: text.to_owned(),
                }
            }
        }
        '?' => Input::Ask {
            text: rest.trim().to_owned(),
        },
        '~' => Input::Narrate {
            text: rest.trim().to_owned(),
        },
        '#' => Input::TableChat {
            text: rest.trim().to_owned(),
        },
        '!' => {
            let (name, args) = split_word(rest.trim_start());
            Input::Dev {
                name: name.to_lowercase(),
                args: args.to_owned(),
            }
        }
        _ => Input::InStory {
            text: line.to_owned(),
        },
    }
}

/// `"take brass key"` becomes `("take", "brass key")`.
fn split_word(text: &str) -> (&str, &str) {
    match text.split_once(char::is_whitespace) {
        Some((word, rest)) => (word, rest.trim()),
        None => (text, ""),
    }
}

/// Whether in-story input is speech, action, or both (SPEC §8.0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SayDo {
    /// Your character says it.
    Say,
    /// Your character does it.
    Do,
    /// Quoted parts are said; the rest is done.
    Both,
    /// The cheap rules can't tell; the main agent decides in the same model call.
    Unsure,
}

/// Verbs after "I"/"we" that usually introduce speech ("I think we should go").
const SPEECH_VERBS: [&str; 12] = [
    "think", "believe", "guess", "suppose", "know", "mean", "want", "need", "agree", "disagree",
    "promise", "swear",
];

/// The cheap say/do rules, in order (SPEC §8.0):
/// 1. quoted text is said (with unquoted words too: both);
/// 2. a first-person action ("I cower", "we run") is done;
/// 3. a reply right after a question is said;
/// 4. anything else is [`SayDo::Unsure`], for the main agent to decide.
///
/// `last_narration` is the narration the player is answering.
pub fn classify(text: &str, last_narration: &str) -> SayDo {
    let (quoted, unquoted) = split_quotes(text);
    if quoted {
        return if unquoted.chars().any(char::is_alphanumeric) {
            SayDo::Both
        } else {
            SayDo::Say
        };
    }

    let lower = text.trim().to_lowercase();
    let mut words = lower.split_whitespace();
    if let (Some(first), Some(second)) = (words.next(), words.next())
        && (first == "i" || first == "we")
    {
        let verb = second.trim_matches(|c: char| !c.is_alphanumeric());
        if verb != "am" && verb != "are" && !SPEECH_VERBS.contains(&verb) {
            return SayDo::Do;
        }
    }

    if asks_a_question(last_narration) {
        return SayDo::Say;
    }
    SayDo::Unsure
}

/// Returns whether the text has a quoted part, and the text outside quotes.
fn split_quotes(text: &str) -> (bool, String) {
    let mut quoted = false;
    let mut inside = false;
    let mut outside = String::new();
    for c in text.chars() {
        match c {
            '"' => {
                inside = !inside;
                quoted = true;
            }
            '“' => {
                inside = true;
                quoted = true;
            }
            '”' => inside = false,
            _ if !inside => outside.push(c),
            _ => {}
        }
    }
    (quoted, outside)
}

/// Whether the end of the narration asks something (a `?` in its last ~200 characters).
fn asks_a_question(narration: &str) -> bool {
    let tail: String = narration.trim_end().chars().rev().take(200).collect();
    tail.contains('?')
}

/// What Enter will do with the text typed so far, for the hint at the end of the
/// input line (UI.md §3).
pub fn hint(text: &str) -> &'static str {
    let text = text.trim_start();
    match text.chars().next() {
        None => "say or do something · / command · @ narrator · ? ask",
        Some('/') => "command",
        Some('@') => {
            if text[1..].starts_with(char::is_whitespace) || text.len() == 1 {
                "talk to the narrator"
            } else {
                "talk to an agent"
            }
        }
        Some('?') => "ask (changes nothing)",
        Some('~') => "narrate",
        Some('#') => "table chat",
        Some('!') => "developer command",
        Some('\\') => "say/do (escaped)",
        Some(_) => "say/do",
    }
}
