//! Talecraft Godot 4 frontend as a GDExtension (gdext). It links the Rust core into
//! Godot; GDScript only lays out nodes and forwards input (SPEC §19).

use godot::prelude::*;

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

/// The Rust core, as seen from GDScript: `TalecraftCore.new()`.
#[derive(GodotClass)]
#[class(init, base = RefCounted)]
pub struct TalecraftCore {
    base: Base<RefCounted>,
}

#[godot_api]
impl TalecraftCore {
    /// The core engine's version.
    #[func]
    fn version(&self) -> GString {
        talecraft_core::VERSION.into()
    }

    /// Handles one line from the input line and returns the reply to show. An empty
    /// reply to `/quit` tells the client to quit.
    ///
    /// Placeholder until the core's input handling lands (TODO M1/M2): everything goes
    /// through the core, so the client never interprets input itself.
    #[func]
    fn submit(&self, text: GString) -> GString {
        use talecraft_core::input::{Input, parse};
        match parse(&text.to_string()) {
            Input::Empty => GString::new(),
            Input::Command { name, .. } if name == "quit" => GString::new(),
            _ => GString::from(
                format!(
                    "Talecraft {}: the game is not playable yet. This build shows the Godot \
                     client running the Rust core. Type /quit to exit.",
                    talecraft_core::VERSION
                )
                .as_str(),
            ),
        }
    }
}
