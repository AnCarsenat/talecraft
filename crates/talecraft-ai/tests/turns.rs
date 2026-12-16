//! Turn hooks and the narrator: time passes once per story turn.

use serde_json::json;
use talecraft_ai::agent::Narrator;
use talecraft_ai::chat::ChatResponse;
use talecraft_ai::mock::MockProvider;
use talecraft_ai::provider::Provider;
use talecraft_core::game::Game;
use talecraft_core::input::Input;
use talecraft_core::state::State;
use talecraft_core::world::{CommandResult, CommandSpec, Ctx, Mechanic, Mechanics};

/// Counts turns and says so.
struct Clock;

impl Mechanic for Clock {
    fn name(&self) -> &'static str {
        "clock"
    }
    fn commands(&self) -> Vec<CommandSpec> {
        Vec::new()
    }
    fn run(&self, _: &mut Ctx<'_>, _: &str, _: &str) -> CommandResult {
        CommandResult::Unknown
    }
    fn on_turn(&self, ctx: &mut Ctx<'_>) -> Vec<String> {
        let hour = ctx
            .state
            .get("/world/flags/hour")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
            + 1;
        let _ = ctx.set("/world/flags/hour", json!(hour));
        vec![format!("The bell strikes {hour}.")]
    }
}

#[tokio::test]
async fn story_turns_take_time_and_direction_and_questions_do_not() {
    let mock = MockProvider::new(vec![
        ChatResponse::text("You hum."),
        ChatResponse::text("Noted."),
        ChatResponse::text("It is early."),
        ChatResponse::text("You hum again."),
    ]);
    let mut narrator = Narrator::new(Provider::Mock(mock.clone()), "Bells", &[]);
    let mut game = Game::with_mechanics(State::new(), Mechanics::with(vec![Box::new(Clock)], None));
    let story = Input::InStory {
        text: "I hum".into(),
    };
    let turn = narrator.turn(&mut game, "ana", &story).await.unwrap();
    assert_eq!(turn.narration, "You hum.");
    assert_eq!(turn.events, vec!["The bell strikes 1."]);

    let direct = Input::Direct {
        agent: None,
        text: "more bells".into(),
    };
    assert!(
        narrator
            .turn(&mut game, "ana", &direct)
            .await
            .unwrap()
            .events
            .is_empty()
    );
    let ask = Input::Ask {
        text: "what time is it".into(),
    };
    assert!(
        narrator
            .turn(&mut game, "ana", &ask)
            .await
            .unwrap()
            .events
            .is_empty()
    );
    assert_eq!(game.state().get("/world/flags/hour"), Some(&json!(1)));

    narrator.turn(&mut game, "ana", &story).await.unwrap();
    let last = mock.requests()[3].messages.clone();
    assert!(
        last.iter()
            .any(|m| m.content.contains("The bell strikes 1.")),
        "the narrator remembers what happened"
    );
    game.submit("ana", "/undo");
    assert_eq!(
        game.state().get("/world/flags/hour"),
        Some(&json!(1)),
        "one undo, one turn"
    );
}
