//! Talecraft Godot 4 frontend as a GDExtension (gdext). It links the Rust core into
//! Godot; GDScript only lays out nodes and forwards input (SPEC §19).

use godot::prelude::*;
use talecraft_session::PlayOptions;
use talecraft_session::worker::Worker;

/// The extension entry point. The `allow` is scoped to this module: gdext requires an
/// `unsafe impl` here, and the workspace otherwise denies unsafe code.
#[allow(unsafe_code)]
mod entry {
    use godot::prelude::*;

    /// Registers the extension's classes with Godot.
    struct TalecraftExtension;

    // SAFETY: gdext requires this `unsafe impl` as the GDExtension entry point. It only
    // registers the classes of this crate; it does not touch raw pointers itself.
    #[gdextension]
    unsafe impl ExtensionLibrary for TalecraftExtension {}
}

/// The Rust core, as seen from GDScript: `TalecraftCore.new()`, then [`start`], and
/// [`poll`] every frame. Asks and events are JSON (`talecraft_session::worker`). The game
/// runs on a thread of its own, so nothing here waits.
///
/// [`start`]: TalecraftCore::start
/// [`poll`]: TalecraftCore::poll
#[derive(GodotClass)]
#[class(init, base = RefCounted)]
pub struct TalecraftCore {
    worker: Option<Worker>,
    base: Base<RefCounted>,
}

#[godot_api]
impl TalecraftCore {
    /// The core engine's version.
    #[func]
    fn version(&self) -> GString {
        talecraft_core::VERSION.into()
    }

    /// Starts the game's thread. `folder` holds everything (scenarios, saves, settings):
    /// the app's own storage on a phone; empty for the same folders as the terminal
    /// client. Returns what went wrong, or nothing.
    #[func]
    fn start(&mut self, folder: GString) -> GString {
        let folder = folder.to_string();
        if !folder.is_empty() {
            talecraft_core::library::keep_everything_in(folder.into());
        }
        let options = PlayOptions {
            profile: None,
            config: None,
            show_tools: false,
        };
        match Worker::start(options) {
            Ok(worker) => {
                self.worker = Some(worker);
                GString::new()
            }
            Err(e) => GString::from(e.as_str()),
        }
    }

    /// Asks for something, as JSON: `{"do": "say", "line": "I hum"}`. Returns what is
    /// wrong with it, or nothing. The answer comes from [`TalecraftCore::poll`].
    #[func]
    fn ask(&self, json: GString) -> GString {
        let Some(worker) = &self.worker else {
            return "the core is not started".into();
        };
        match serde_json::from_str(&json.to_string()) {
            Ok(ask) => {
                worker.ask(ask);
                GString::new()
            }
            Err(e) => GString::from(e.to_string().as_str()),
        }
    }

    /// The next event as JSON, or nothing. Never waits.
    #[func]
    fn poll(&self) -> GString {
        let event = self.worker.as_ref().and_then(Worker::poll);
        let json = event.and_then(|event| serde_json::to_string(&event).ok());
        json.map_or_else(GString::new, |json| GString::from(json.as_str()))
    }

    /// Ends the game, saving it, before the window closes. Asking anything after starts
    /// nothing.
    #[func]
    fn close(&mut self) {
        self.worker = None;
    }

    /// Stops the narrator: the turn it is writing never happened.
    #[func]
    fn stop(&self) {
        if let Some(worker) = &self.worker {
            worker.stop();
        }
    }

    /// What a line being typed will do, e.g. `/ command`: for the hint beside it.
    #[func]
    fn hint(&self, text: GString) -> GString {
        talecraft_core::input::hint(&text.to_string()).into()
    }
}
