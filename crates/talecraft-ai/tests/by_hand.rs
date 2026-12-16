//! `!tool`: the narrator's tools, run by a person.

use serde_json::json;
use talecraft_ai::agent::Narrator;
use talecraft_ai::by_hand::{parse_args, run, tools, usage};
use talecraft_ai::chat::{ChatResponse, ToolSpec};
use talecraft_ai::mock::MockProvider;
use talecraft_ai::provider::Provider;
use talecraft_core::game::{Game, Reply};
use talecraft_core::input::Input;
use talecraft_core::state::State;
use talecraft_script::LuaHost;

const ALARM: &str = r#"tc.tool { name = "raise_alarm", description = "Ring the bells.", params = { reason = "string" },
  run = function(ctx, p)
    if ctx.get("/world/flags/alarm") then return ctx.fail("It rings already.") end
    ctx.set("/world/flags/alarm", p.reason); return "Bells ring: " .. p.reason end }"#;

fn game() -> Game {
    let files = vec![("scripts/alarm.lua".to_owned(), ALARM.to_owned())];
    let mut game = Game::with_scripts(State::new(), Box::new(LuaHost), files);
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    game
}

fn spec(parameters: serde_json::Value) -> ToolSpec {
    ToolSpec {
        name: "t".into(),
        description: String::new(),
        parameters,
    }
}

#[test]
fn arguments_are_typed_the_easy_way() {
    let one =
        spec(json!({ "properties": { "reason": { "type": "string" } }, "required": ["reason"] }));
    for typed in [
        "the glass broke",
        "\"the glass broke\"",
        "reason=\"the glass broke\"",
        r#"{"reason": "the glass broke"}"#,
    ] {
        assert_eq!(
            parse_args(&one, typed),
            Ok(json!({ "reason": "the glass broke" })),
            "{typed}"
        );
    }
    assert!(parse_args(&one, "").unwrap_err().contains("needs `reason`"));

    let many = spec(json!({ "properties": {
        "who": { "type": "string" }, "amount": { "type": "integer" }, "loud": { "type": "boolean" },
        "extra": {}
    }, "required": ["who", "amount"] }));
    assert_eq!(
        usage(&many),
        "t amount=<integer> who=<string> [extra=<json>] [loud=<boolean>]"
    );
    assert_eq!(
        parse_args(&many, "who=\"Old Tom\" amount=-3 loud=yes extra=[1,2]"),
        Ok(json!({ "who": "Old Tom", "amount": -3, "loud": true, "extra": [1, 2] }))
    );
    for (typed, problem) in [
        ("who=Tom amount=lots", "`amount` should be integer"),
        ("who=Tom", "needs `amount`"),
        ("who=Tom amount=1 size=2", "no `size`"),
        ("Tom 3", "which argument is which"),
        ("{bad", "JSON"),
    ] {
        let error = parse_args(&many, typed).unwrap_err();
        assert!(
            error.contains(problem) && error.contains("Usage: !t "),
            "{typed}: {error}"
        );
    }
}

#[tokio::test]
async fn a_tool_run_by_hand_is_an_undoable_turn_the_narrator_hears_of() {
    let mock = MockProvider::new(vec![ChatResponse::text("Guards run.")]);
    let mut narrator = Narrator::new(Provider::Mock(mock.clone()), "Heist", &[]);
    let mut game = game();
    let text = run(
        &mut game,
        Some(&mut narrator),
        "ana",
        "raise_alarm",
        "smoke",
    )
    .await;
    assert_eq!(text, Ok("Bells ring: smoke".to_owned()));
    assert_eq!(
        game.state().get("/world/flags/alarm"),
        Some(&json!("smoke"))
    );
    let again = run(&mut game, Some(&mut narrator), "ana", "raise_alarm", "fire").await;
    assert_eq!(again, Ok("It rings already.".to_owned()));

    let input = Input::InStory {
        text: "I hide".into(),
    };
    narrator.turn(&mut game, "ana", &input).await.unwrap();
    let sent = &mock.requests()[0].messages;
    assert!(
        sent.iter().any(|m| m.content.contains("Bells ring: smoke")),
        "told"
    );

    game.submit("ana", "/undo");
    assert!(
        matches!(game.submit("ana", "/undo"), Reply::Text(t) if t == "Undone: !raise_alarm smoke")
    );
    assert_eq!(game.state().get("/world/flags/alarm"), None);
}

#[tokio::test]
async fn built_in_tools_work_without_a_model() {
    let mut game = game();
    let names: Vec<String> = tools(&game, None).into_iter().map(|t| t.name).collect();
    for name in [
        "raise_alarm",
        "skill_check",
        "edit_state",
        "mechanic",
        "get_state",
    ] {
        assert!(names.contains(&name.to_owned()), "{name}: {names:?}");
    }
    assert!(!names.contains(&"offer_choices".to_owned()));

    let ops = r#"{"ops":[{"op":"set","path":"/world/flags/rich","value":true}]}"#;
    run(&mut game, None, "ana", "edit_state", ops)
        .await
        .unwrap();
    assert_eq!(
        run(&mut game, None, "ana", "get_state", "/world/flags/rich").await,
        Ok("true".into())
    );
    let check = run(
        &mut game,
        None,
        "ana",
        "skill_check",
        "skill=Sneak chance=50",
    )
    .await
    .unwrap();
    assert!(check.contains("Sneak 50%"), "{check}");
    assert_eq!(
        run(&mut game, None, "ana", "mechanic", "list").await,
        Ok("alarm".into())
    );
    assert!(
        run(&mut game, None, "ana", "nope", "")
            .await
            .unwrap_err()
            .contains("no tool `nope`")
    );
    assert!(
        run(&mut game, None, "ana", "get_state", "/meta")
            .await
            .is_err()
    );
}
