//! What the narrator remembers of the story (SPEC §14): the last turns word for word, and
//! notes of what came before. The notes are kept in the game's log, at the turn they reach
//! up to: they are saved with the game, and belong to their branch.

use talecraft_core::game::Game;
use talecraft_core::log::Turn;

use crate::agent::{Narrator, Past};
use crate::chat::{ChatRequest, Message, Usage};
use crate::live::Live;

/// Turns that are always kept word for word.
const RECENT: usize = 12;
/// With this many turns since the last notes, the older ones become notes. Doing it for
/// many at once keeps the start of the conversation the same for a while, which is what
/// prompt caches need.
const MOST: usize = 24;
/// The most that is read for new notes at once, in characters. A longer story (an old
/// save) is caught up with over several turns.
const READ: usize = 24_000;
/// The longest notes that are kept, in characters.
const NOTES: usize = 6_000;
/// Turns to wait before asking again when no notes came back.
const PAUSE: usize = 4;

const NOTES_PROMPT: &str = "You keep the notes of a game that is played as a conversation, so \
that it can go on when its beginning is no longer at hand. You get the notes so far and what \
happened next. Reply with the new notes only: at most 300 words, in the language of the game. \
Keep what may matter later: what the game is and what was agreed about it, who is who and how \
they stand with each other, promises, plans, open questions, names and facts made up on the way, \
and how it is told. Where the two differ, what happened next is right, and what the player says \
about the game (lines starting with @) always is. Add nothing of your own.";

const RECAP_PROMPT: &str = "Someone comes back to a game they play as a conversation. Remind them \
what happened so far, to them, in the voice of the game and its language: at most 120 words, the \
last things in most detail, ending where it stands. Only what they know already, no advice, \
and nothing new.";

impl Narrator {
    /// Rebuilds the narrator's memory from a game's log (after a load).
    pub fn restore_history(&mut self, game: &Game, player: &str) {
        self.history.clear();
        self.noted = game.log().summary().map(|(turn, _)| turn.id);
        let start = first_kept(game);
        for logged in game.log().current_branch().into_iter().skip(start) {
            let who = if logged.player.is_empty() {
                player
            } else {
                &logged.player
            };
            let turn = self.next_turn();
            self.remember(turn, logged.id, who, &logged.input, &logged.output);
        }
    }

    /// Drops what was taken back (`/undo`, `/rewind`) since the last turn: it never
    /// happened, so it must not come up again.
    pub(crate) fn forget_undone(&mut self, game: &Game, player: &str) {
        let branch = game.log().current_branch();
        let before = self.history.len();
        self.history
            .retain(|past| branch.iter().any(|turn| turn.id == past.logged));
        let emptied = self.history.is_empty() && before > 0;
        // The notes may be gone with it, and what they covered is needed again.
        let noted = game.log().summary().map(|(turn, _)| turn.id);
        if emptied || noted != self.noted {
            self.restore_history(game, player);
        }
    }

    pub(crate) fn remember(
        &mut self,
        turn: u64,
        logged: usize,
        player: &str,
        typed: &str,
        narration: &str,
    ) {
        self.history.push(Past {
            turn,
            logged,
            input: format!("{player}: {typed}"),
            narration: narration.to_owned(),
            events: Vec::new(),
        });
        let excess = self.history.len().saturating_sub(MOST);
        self.history.drain(..excess);
    }

    /// Turns older turns into notes when there are many. If that doesn't work out, the
    /// story goes on without, and it is tried again some turns later.
    pub(crate) async fn take_notes(&mut self, game: &mut Game) -> Usage {
        let branch = game.log().current_branch();
        let length = branch.len();
        let since = noted_up_to(game);
        if length - since < MOST || length < self.notes_after {
            return Usage::default();
        }
        let mut read = String::new();
        let mut last = None;
        for turn in &branch[since..length - RECENT] {
            let text = told(turn);
            if last.is_some() && read.len() + text.len() > READ {
                break;
            }
            read.extend(text.chars().take(READ));
            last = Some(turn.id);
        }
        let so_far = game
            .log()
            .summary()
            .map_or("(none yet)", |(_, notes)| notes);
        let request = ChatRequest {
            messages: vec![
                Message::system(NOTES_PROMPT),
                Message::user(format!(
                    "[Notes so far]\n{so_far}\n\n[What happened next]\n{}",
                    read.trim_end()
                )),
            ],
            ..Default::default()
        };
        let reply = self.ask(&request, &Live::default()).await;
        let (notes, usage) = match reply {
            Ok(reply) => (reply.text.trim().to_owned(), reply.usage),
            Err(_) => (String::new(), Usage::default()),
        };
        let Some(last) = last.filter(|_| !notes.is_empty()) else {
            self.notes_after = length + PAUSE;
            return usage;
        };
        game.summarize(last, notes.chars().take(NOTES).collect());
        self.noted = Some(last);
        let start = first_kept(game);
        let branch = game.log().current_branch();
        self.history
            .retain(|past| branch[start..].iter().any(|turn| turn.id == past.logged));
        usage
    }

    /// Reminds the player of the story so far. `None` when there is none yet.
    pub async fn recap(&mut self, game: &Game) -> Option<(String, Usage)> {
        let branch = game.log().current_branch();
        let since = noted_up_to(game).max(branch.len().saturating_sub(MOST));
        let recent: String = branch[since..].iter().map(|turn| told(turn)).collect();
        let notes = game.log().summary().map(|(_, notes)| notes);
        if recent.is_empty() && notes.is_none() {
            return None;
        }
        let request = ChatRequest {
            messages: vec![
                Message::system(RECAP_PROMPT),
                Message::user(format!(
                    "[Earlier]\n{}\n\n[Last]\n{}",
                    notes.unwrap_or("(nothing)"),
                    recent.trim_end()
                )),
            ],
            ..Default::default()
        };
        let reply = self.ask_aside(&request).await;
        let (text, usage) = match reply {
            Ok(reply) => (reply.text.trim().to_owned(), reply.usage),
            Err(_) => (String::new(), Usage::default()),
        };
        if text.is_empty() {
            return plain_recap(game).map(|text| (text, usage));
        }
        Some((text, usage))
    }
}

/// The story so far without a narrator to tell it: the notes there are, and the last turn.
pub fn plain_recap(game: &Game) -> Option<String> {
    let notes = game.log().summary().map(|(_, notes)| notes.to_owned());
    let last = game.last_messages(2).join("\n\n");
    let parts = notes.into_iter().chain((!last.is_empty()).then_some(last));
    let parts: Vec<String> = parts.collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// How many turns of the branch the notes cover.
fn noted_up_to(game: &Game) -> usize {
    let branch = game.log().current_branch();
    let noted = branch.iter().rposition(|turn| turn.summary.is_some());
    noted.map_or(0, |at| at + 1)
}

/// Where in the branch the turns start that are kept word for word: after the notes, but
/// never too few turns or too many.
fn first_kept(game: &Game) -> usize {
    let length = game.log().current_branch().len();
    noted_up_to(game)
        .min(length.saturating_sub(RECENT))
        .max(length.saturating_sub(MOST))
}

/// A turn as it is read for notes. `!` lines are not part of the story.
fn told(turn: &Turn) -> String {
    if turn.input.starts_with('!') {
        return String::new();
    }
    format!("{}: {}\n{}\n\n", turn.player, turn.input, turn.output)
}
