//! The director adds mechanics while playing, through the narrator's `mechanic` tool.

use serde_json::json;
use talecraft_ai::agent::{Narrator, SCRIPTING};
use talecraft_ai::chat::ChatResponse;
use talecraft_ai::mock::MockProvider;
use talecraft_ai::provider::Provider;
use talecraft_core::doc::Doc;
use talecraft_core::game::{Game, Reply};
use talecraft_core::input::Input;
use talecraft_core::state::State;
use talecraft_script::{LuaHost, rules};

fn setup(replies: Vec<ChatResponse>) -> (Game, Narrator, MockProvider) {
    let map = "---\ndata:\n  start: gate\n  rooms:\n    gate: { name: Gate, exits: { e: road }, items: [cloth] }\n    road: { name: Road, exits: { w: gate } }\n  items:\n    cloth: { name: cloth }\n---\n";
    let docs = vec![
        Doc::parse("map.md", map)
            .unwrap_or_else(|e| panic!("{e}"))
            .0,
    ];
    let state = State::seed(&docs).unwrap_or_else(|e| panic!("{e:?}"));
    let mut game = Game::with_scripts(state, Box::new(LuaHost), rules::files()[..2].to_vec());
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    let mock = MockProvider::new(replies);
    let narrator = Narrator::new(Provider::Mock(mock.clone()), "Gate", &docs);
    (game, narrator, mock)
}

fn say(game: &mut Game, line: &str) -> String {
    match game.submit("ana", line) {
        Reply::Text(t) | Reply::Ask(t) => t,
        other => format!("{other:?}"),
    }
}

fn direct(text: &str) -> Input {
    Input::Direct {
        agent: None,
        text: text.into(),
    }
}

/// The example the model learns from, as Lua.
fn example() -> &'static str {
    let start = SCRIPTING
        .find("```lua\n")
        .unwrap_or_else(|| panic!("no example"))
        + 7;
    let end = SCRIPTING[start..]
        .find("```")
        .unwrap_or_else(|| panic!("no end"));
    &SCRIPTING[start..start + end]
}

#[tokio::test]
async fn the_director_adds_a_mechanic_the_game_then_enforces() {
    let write = |source: &str| {
        ChatResponse::tool_call(
            "c",
            "mechanic",
            json!({ "action": "write", "name": "health", "source": source }),
        )
    };
    let (mut game, mut narrator, mock) = setup(vec![
        write("tc.comand {}"), // a typo: refused, and fixed
        write(example()),
        ChatResponse::text("You now have 10 health."),
        ChatResponse::text("The guard glares."),
    ]);
    let turn = narrator
        .turn(&mut game, "ana", &direct("add health and a guard"))
        .await
        .unwrap();
    let requests = mock.requests();
    let reply = |i: usize| requests[i].messages.last().unwrap().content.clone();
    assert!(
        reply(1).starts_with("error:") && reply(1).contains("comand"),
        "{}",
        reply(1)
    );
    assert!(
        reply(2).contains("/bandage") && reply(2).contains("hurt_player"),
        "{}",
        reply(2)
    );
    assert_eq!(turn.narration, "You now have 10 health.");

    assert!(
        game.panels("ana")
            .iter()
            .any(|p| p.title == "Health" && p.lines == ["10/10"])
    );
    for way in ["/go east", "/go e", "/e"] {
        assert_eq!(say(&mut game, way), "The guard lowers his spear.", "{way}");
    }
    say(&mut game, "/take cloth");
    assert_eq!(say(&mut game, "/heal"), "You wrap the wound.");
    assert_eq!(
        say(&mut game, "/bandage"),
        "You have nothing to bandage them with."
    );

    // The narrator can use the mechanic's tool from the next turn on; only the
    // director gets the tool that writes them.
    narrator
        .turn(
            &mut game,
            "ana",
            &Input::InStory {
                text: "I wait".into(),
            },
        )
        .await
        .unwrap();
    let tools: Vec<String> = mock.requests()[3]
        .tools
        .iter()
        .map(|t| t.name.clone())
        .collect();
    assert!(tools.contains(&"hurt_player".to_owned()), "{tools:?}");
    assert!(!tools.contains(&"mechanic".to_owned()), "{tools:?}");

    for _ in 0..4 {
        say(&mut game, "/undo");
    }
    assert!(!game.panels("ana").iter().any(|p| p.title == "Health"));
    assert!(say(&mut game, "/e").starts_with("Road"));
}

#[tokio::test]
async fn mechanics_are_listed_read_and_removed() {
    let act = |action: &str, name: &str| {
        ChatResponse::tool_call("c", "mechanic", json!({ "action": action, "name": name }))
    };
    let (mut game, mut narrator, mock) = setup(vec![
        act("list", ""),
        act("read", "health"),
        act("remove", "health"),
        act("remove", "nope"),
        act("dance", ""),
        ChatResponse::text("Gone."),
    ]);
    game.write_mechanic("ana", "health", example()).unwrap();
    narrator
        .turn(&mut game, "ana", &direct("no more health"))
        .await
        .unwrap();
    let requests = mock.requests();
    let reply = |i: usize| requests[i].messages.last().unwrap().content.clone();
    assert_eq!(reply(1), "health\ninventory\nrooms");
    assert!(reply(2).contains("tc.panel"));
    assert!(reply(3).starts_with("ok:"));
    assert!(reply(4).starts_with("error: there is no mechanic `nope`"));
    assert!(reply(5).contains("list, read, write, standard or remove"));
    assert_eq!(game.list_mechanics().len(), 2, "only the scenario's own");
}

#[tokio::test]
async fn the_director_can_add_standard_rules() {
    let act = |name: &str| {
        let args = json!({ "action": "standard", "name": name });
        ChatResponse::tool_call("c", "mechanic", args)
    };
    let replies = vec![act("rooms"), act("nope"), act("time")];
    let (mut game, mut narrator, mock) = setup([replies, vec![ChatResponse::text("Ok.")]].concat());
    assert!(say(&mut game, "/wait").contains("no /wait command"));
    narrator
        .turn(&mut game, "ana", &direct("time should matter"))
        .await
        .unwrap();
    let requests = mock.requests();
    let reply = |i: usize| requests[i].messages.last().unwrap().content.clone();
    assert!(reply(1).contains("a mechanic `rooms` already"));
    assert!(reply(2).contains("rooms, inventory, light or time"));
    assert!(reply(3).starts_with("ok: `time` is in play"));
    assert_eq!(say(&mut game, "/wait"), "Time passes.");
    say(&mut game, "/undo");
    say(&mut game, "/undo");
    assert!(say(&mut game, "/wait").contains("no /wait command"));
}

#[tokio::test]
async fn a_provider_failure_takes_the_new_mechanic_back() {
    // The tool call works, then the model is gone: the turn never happened.
    let server = wiremock::MockServer::start().await;
    let call = json!({ "choices": [{ "message": { "role": "assistant", "content": null, "tool_calls": [{
        "id": "c", "type": "function", "function": { "name": "mechanic",
        "arguments": json!({ "action": "write", "name": "health", "source": example() }).to_string() }
    }]}}]});
    wiremock::Mock::given(wiremock::matchers::any())
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(call))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    wiremock::Mock::given(wiremock::matchers::any())
        .respond_with(wiremock::ResponseTemplate::new(400).set_body_string("bad"))
        .mount(&server)
        .await;
    let mut spec =
        talecraft_ai::config::ProfileSpec::new(talecraft_ai::config::Kind::OpenaiCompat, "m");
    spec.base_url = Some(server.uri());
    let mut config = talecraft_ai::config::Config::default();
    config.text.insert("t".into(), spec);
    let provider = Provider::from_config(&config, Some("t"), |_| None).unwrap();

    let (mut game, mut narrator, _) = setup(Vec::new());
    narrator.set_provider(provider);
    assert!(
        narrator
            .turn(&mut game, "ana", &direct("add health"))
            .await
            .is_err()
    );
    assert_eq!(game.list_mechanics().len(), 2);
    assert!(say(&mut game, "/e").starts_with("Road"));
}
