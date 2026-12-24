//! What the game's pictures show, and how they look (SPEC §16). Every picture goes through
//! here: a short art direction is kept per game (one style, and how each person and place
//! looks), so that the pictures look like one game, and the prompt is written the way a small
//! image model can follow.

use serde_json::Value;
use talecraft_core::game::Game;
use talecraft_core::log::Art;

use crate::agent::Narrator;
use crate::chat::{ChatRequest, Message, Usage};

/// How much of the scenario the art director reads, in characters.
const SCENARIO: usize = 3_000;
/// Looks kept at most, and the longest one.
const LOOKS: usize = 40;
const LOOK: usize = 220;
/// The longest prompt sent to the image model, in characters.
const PROMPT: usize = 900;

const DIRECTOR: &str = "You direct the pictures of a game told in text. A small image model \
makes them, and it only follows short, concrete descriptions. Reply with one JSON object only:\n\
{\"style\": \"...\", \"looks\": {\"Name\": \"...\"}, \"shows\": [\"Name\"], \"picture\": \"...\"}\n\
- style: only if the game has none yet. One line that suits this game and that all its pictures \
will share: medium and technique, line, palette, light. Prefer what small models draw well \
(gouache, ink and watercolour, flat vector, pixel art, woodcut, cel animation) unless the game \
calls for something else. Name no artist.\n\
- looks: for each person, creature or recurring place in this picture that has no look yet, 10 \
to 25 words of what is seen: apparent age, build, face, hair, clothes and one telling detail; for \
a place, shapes, materials and colours. Take it from the game, or make up what fits; it is kept \
from then on. People in a romance are clearly adults.\n\
- shows: the names of those in this picture, at most two.\n\
- picture: at most 35 words. One clear subject, what it does, where, the light and the framing; \
people close enough to see their faces. No names, no text or letters, no interface, nothing that \
can't be seen. Something anyone could look at.";

/// What is to be drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// The most telling moment of these messages, the last weighing most.
    Moment(Vec<String>),
    /// Where the player is now.
    Scene,
    /// What the narrator asked for, and who it said is in it.
    Narrator {
        /// The picture, in its words.
        picture: String,
        /// Names of those in it.
        shows: Vec<String>,
    },
    /// What the player typed: drawn as it is, in the game's style.
    Exact(String),
}

/// A picture to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// What the image model gets: the style, the picture, how those in it look.
    pub prompt: String,
    /// What it shows, for people: the alt text.
    pub caption: String,
}

impl Narrator {
    /// Works out a picture, and keeps the game's art direction up to date. The narrator's
    /// model is asked only when the picture needs choices made: a style, a look, or what
    /// of a moment to show. `None`: the player stopped it.
    pub async fn picture(
        &mut self,
        game: &mut Game,
        player: &str,
        wanted: Wanted,
    ) -> (Option<Picture>, Usage) {
        let ready = |art: &Art, shows: &[String]| {
            !art.style.is_empty() && shows.iter().all(|name| look_of(art, name).is_some())
        };
        match &wanted {
            Wanted::Exact(text) => return (Some(compose(game.art(), text, &[])), Usage::default()),
            Wanted::Narrator { picture, shows } if ready(game.art(), shows) => {
                return (Some(compose(game.art(), picture, shows)), Usage::default());
            }
            _ => {}
        }
        let request = self.direction(game, player, &wanted);
        let reply = self.ask_aside(&request).await;
        let (text, usage) = match reply {
            Ok(reply) => (reply.text, reply.usage),
            Err(crate::provider::ProviderError::Stopped) => return (None, Usage::default()),
            Err(_) => (String::new(), Usage::default()),
        };
        let answer = crate::text_tools::read_json(strip_fence(&text)).unwrap_or(Value::Null);
        let art = game.art_mut();
        if art.style.is_empty()
            && let Some(style) = answer.get("style").and_then(Value::as_str)
        {
            art.style = clip(style.trim(), LOOK);
        }
        if let Some(looks) = answer.get("looks").and_then(Value::as_object) {
            for (name, look) in looks {
                let look = look.as_str().map(str::trim).unwrap_or_default();
                if !look.is_empty() && look_of(art, name).is_none() && art.looks.len() < LOOKS {
                    art.looks.insert(name.trim().to_owned(), clip(look, LOOK));
                }
            }
        }
        let shows: Vec<String> = match answer.get("shows").and_then(Value::as_array) {
            Some(names) => names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            None => match &wanted {
                Wanted::Narrator { shows, .. } => shows.clone(),
                _ => Vec::new(),
            },
        };
        let written = answer.get("picture").and_then(Value::as_str).map(str::trim);
        let picture = match (written.filter(|p| !p.is_empty()), &wanted) {
            (Some(picture), _) => picture.to_owned(),
            (None, Wanted::Narrator { picture, .. }) => picture.clone(),
            // No answer: the last thing that happened has to do.
            (None, Wanted::Moment(messages)) => {
                clip(&messages.last().cloned().unwrap_or_default(), 400)
            }
            (None, _) => clip(&game.situation(player), 400),
        };
        (Some(compose(game.art(), &picture, &shows)), usage)
    }

    fn direction(&self, game: &Game, player: &str, wanted: &Wanted) -> ChatRequest {
        let art = game.art();
        let style = if art.style.is_empty() {
            "(none yet: choose one)".to_owned()
        } else {
            art.style.clone()
        };
        let looks: Vec<String> = art
            .looks
            .iter()
            .map(|(name, look)| format!("- {name}: {look}"))
            .collect();
        let looks = if looks.is_empty() {
            "(none yet)".to_owned()
        } else {
            looks.join("\n")
        };
        let draw = match wanted {
            Wanted::Moment(messages) if !messages.is_empty() => format!(
                "the most telling moment of this, weighing the end most:\n{}",
                messages.join("\n\n")
            ),
            Wanted::Narrator { picture, .. } => format!("what the narrator wants shown: {picture}"),
            Wanted::Exact(text) => format!("this: {text}"),
            _ => "the place and moment under [Now]".to_owned(),
        };
        let scenario: String = self.scenario_text().chars().take(SCENARIO).collect();
        ChatRequest {
            messages: vec![
                Message::system(DIRECTOR),
                Message::user(format!(
                    "[The game] {}\n{scenario}\n\n[Its pictures so far]\nStyle: {style}\nLooks:\n{looks}\n\n\
                     [Draw] {draw}\n\n[Now]\n{}",
                    game.title().unwrap_or(self.title()),
                    game.situation(player)
                )),
            ],
            ..Default::default()
        }
    }
}

/// The prompt for the image model: the style first, then the picture, then how those in
/// it look.
fn compose(art: &Art, picture: &str, shows: &[String]) -> Picture {
    let caption = picture.trim().trim_end_matches('.').to_owned();
    let mut parts = Vec::new();
    if !art.style.is_empty() {
        parts.push(art.style.trim().trim_end_matches('.').to_owned());
    }
    parts.push(caption.clone());
    for name in shows.iter().take(2) {
        if let Some(look) = look_of(art, name) {
            parts.push(look.trim().trim_end_matches('.').to_owned());
        }
    }
    Picture {
        prompt: clip(&parts.join(". "), PROMPT),
        caption,
    }
}

/// How someone looks, by their name in any case.
fn look_of<'a>(art: &'a Art, name: &str) -> Option<&'a String> {
    let name = name.trim().to_lowercase();
    art.looks
        .iter()
        .find(|(known, _)| known.to_lowercase() == name)
        .map(|(_, look)| look)
}

fn clip(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// A JSON object inside ```json fences, as models like to write it.
fn strip_fence(text: &str) -> &str {
    let text = text.trim();
    let text = text
        .strip_prefix("```json")
        .or_else(|| text.strip_prefix("```"))
        .unwrap_or(text);
    let text = text.trim_end().strip_suffix("```").unwrap_or(text);
    match (text.find('{'), text.rfind('}')) {
        (Some(start), Some(end)) if start < end => &text[start..=end],
        _ => text,
    }
}
