//! Following a turn while it is written: the narration so far, and a way to stop it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A handle on the turn being played. Clones share it: the narrator writes, and the
/// frontend reads [`Live::text`] as often as it redraws.
#[derive(Debug, Clone, Default)]
pub struct Live(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    /// Narration from this turn's earlier replies, before its tool calls.
    kept: Mutex<String>,
    /// What the model wrote in the current reply, as it came.
    raw: Mutex<String>,
    stop: AtomicBool,
    /// Whether anyone is watching: only then do providers stream.
    followed: AtomicBool,
}

impl Live {
    /// The narration so far, ready to show: without say/do tags and tool calls.
    pub fn text(&self) -> String {
        let raw = self.raw();
        let parts = [lock(&self.0.kept).trim().to_owned(), visible(&raw)];
        let parts: Vec<String> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        parts.join("\n\n")
    }

    /// Stops the turn. What it did is taken back.
    pub fn stop(&self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }

    /// Whether to stream.
    pub fn followed(&self) -> bool {
        self.0.followed.load(Ordering::Relaxed)
    }

    pub(crate) fn follow(&self) {
        self.0.followed.store(true, Ordering::Relaxed);
    }

    /// More text of the current reply.
    pub(crate) fn push(&self, text: &str) {
        self.raw().push_str(text);
    }

    /// The next reply starts. The narration of the one before stays.
    pub(crate) fn clear(&self) {
        let before = self.text();
        *lock(&self.0.kept) = before;
        self.raw().clear();
    }

    /// A new turn starts.
    pub(crate) fn begin(&self) {
        self.raw().clear();
        lock(&self.0.kept).clear();
        self.0.stop.store(false, Ordering::Relaxed);
    }

    /// Returns once [`Live::stop`] was called.
    pub(crate) async fn stopped(&self) {
        while !self.0.stop.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }

    fn raw(&self) -> std::sync::MutexGuard<'_, String> {
        lock(&self.0.raw)
    }
}

fn lock(text: &Mutex<String>) -> std::sync::MutexGuard<'_, String> {
    text.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The part of an unfinished reply that is narration. What may still turn out to be a
/// tag or a tool call is held back.
fn visible(raw: &str) -> String {
    let raw = crate::text_tools::without_made_up(raw);
    shown(&raw).to_owned()
}

fn shown(raw: &str) -> &str {
    const CALL: &str = "<tool_call>";
    const RESULT: &str = "<tool_";
    let mut text = raw.trim_start();
    while text.starts_with('[') {
        let Some(end) = text.find(']') else {
            // `[do` so far; anything longer is just narration in brackets.
            return if text.len() < "[both]".len() {
                ""
            } else {
                text
            };
        };
        if !["[say", "[do", "[both"]
            .iter()
            .any(|tag| text[..end].eq_ignore_ascii_case(tag))
        {
            break;
        }
        text = text[end + 1..].trim_start();
    }
    if let Some(start) = text.find(CALL) {
        return text[..start].trim_end();
    }
    // Held back while it may still turn out to be a tag (a call, or a made-up result).
    let begun = (1..CALL.len())
        .rev()
        .find(|n| {
            text.ends_with(&CALL[..*n]) || (*n <= RESULT.len() && text.ends_with(&RESULT[..*n]))
        })
        .unwrap_or(0);
    &text[..text.len() - begun]
}

#[cfg(test)]
mod tests {
    use super::{Live, visible};

    #[test]
    fn narration_before_a_tool_call_stays_while_the_next_reply_comes() {
        let live = Live::default();
        live.push("[do] You run. <tool_call>{}</tool_call>");
        live.clear();
        assert_eq!(live.text(), "You run.");
        live.push("You fall.");
        assert_eq!(live.text(), "You run.\n\nYou fall.");
        live.begin();
        assert_eq!(live.text(), "");
    }

    #[test]
    fn only_narration_is_shown() {
        for (raw, shown) in [
            ("", ""),
            ("[", ""),
            ("[do", ""),
            ("[DO] You run.", "You run."),
            ("[do] [do] You run.", "You run."),
            ("[the wind howls", "[the wind howls"),
            ("[sic] You run.", "[sic] You run."),
            ("You run. <", "You run. "),
            ("You run. <tool_c", "You run. "),
            ("You run. <tool_call>{\"name\"", "You run."),
            ("<tool_call>{}</tool_call>", ""),
            ("2 < 3 is true", "2 < 3 is true"),
            ("\u{201c}Halt!\u{201d}", "\u{201c}Halt!\u{201d}"),
            ("<tool_result name=\"x\">\nlocal a", ""),
            (
                "<tool_result name=\"x\">a</tool_result>\n\nYou wait.",
                "You wait.",
            ),
            ("[\u{e9}t\u{e9}", "[\u{e9}t\u{e9}"),
        ] {
            assert_eq!(visible(raw), shown, "{raw}");
        }
    }
}
