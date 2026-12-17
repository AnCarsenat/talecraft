//! The main agent's turn loop (SPEC §10.2), driven by the mock provider.

use serde_json::json;
use talecraft_ai::agent::{Narrator, TurnKind};
use talecraft_ai::chat::{ChatResponse, Role};
use talecraft_ai::mock::MockProvider;
use talecraft_ai::provider::Provider;
use talecraft_core::doc::Doc;
use talecraft_core::game::Game;
use talecraft_core::input::{Input, SayDo};
use talecraft_core::state::State;

/// The standard rules, as a scenario has them in its `scripts/`.
fn rules() -> talecraft_core::world::Mechanics {
    let files = talecraft_script::rules::files();
    talecraft_script::Scripts::load(files).into_mechanics()
}

const MAP: &str = r#"---
data:
  start: mouth
  rooms:
    mouth: { name: Cave mouth, exits: { n: hall }, items: [lamp] }
    hall: { name: The hall, exits: { s: mouth } }
  items:
    lamp: { name: brass lamp, light: true }
---
# The cave
A cold cave above a sleeping village.
"#;

fn setup(replies: Vec<ChatResponse>) -> (Game, Narrator, MockProvider) {
    let docs = vec![
        Doc::parse("map.md", MAP)
            .unwrap_or_else(|e| panic!("{e}"))
            .0,
        Doc::parse("story.md", "# Story\nTone: dry humour.\n")
            .unwrap_or_else(|e| panic!("{e}"))
            .0,
    ];
    let state = State::seed(&docs).unwrap_or_else(|e| panic!("{e:?}"));
    let mut game = Game::with_mechanics(state, rules());
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    let mock = MockProvider::new(replies);
    let narrator = Narrator::new(Provider::Mock(mock.clone()), "The Lamp", &docs);
    (game, narrator, mock)
}

fn story(text: &str) -> Input {
    Input::InStory { text: text.into() }
}

#[tokio::test]
async fn the_agent_changes_the_world_through_commands_and_narrates() {
    let (mut game, mut narrator, _) = setup(vec![
        ChatResponse::tool_call("c1", "run_command", json!({ "command": "/take lamp" })),
        ChatResponse::text("You lift the lamp. It's warmer than it should be."),
    ]);

    let turn = narrator
        .turn(&mut game, "ana", &story("I take the lamp"))
        .await
        .unwrap();

    assert_eq!(
        turn.narration,
        "You lift the lamp. It's warmer than it should be."
    );
    assert_eq!(turn.tool_lines, vec!["⚙ /take lamp → Taken: brass lamp."]);
    assert_eq!(turn.say_do, Some(SayDo::Do));
    assert_eq!(
        game.state().get("/players/ana/inventory"),
        Some(&json!(["lamp"]))
    );
}

#[tokio::test]
async fn a_story_turn_is_one_undo_step() {
    let (mut game, mut narrator, _) = setup(vec![
        ChatResponse::tool_call("c1", "run_command", json!({ "command": "/take lamp" })),
        ChatResponse::tool_call("c2", "run_command", json!({ "command": "/n" })),
        ChatResponse::text("You take the lamp and stride north."),
    ]);
    let before = game.state().to_json();
    narrator
        .turn(&mut game, "ana", &story("I grab the lamp and head north"))
        .await
        .unwrap();

    let turns = game.log().current_branch();
    assert_eq!(turns.len(), 1, "one story turn, not one per command");
    assert_eq!(turns[0].input, "I grab the lamp and head north");
    assert_eq!(turns[0].output, "You take the lamp and stride north.");

    assert!(
        matches!(game.submit("ana", "/undo"), talecraft_core::game::Reply::Text(t) if t.starts_with("Undone"))
    );
    assert_eq!(game.state().to_json(), before);
}

#[tokio::test]
async fn tool_problems_are_reported_back_to_the_model() {
    let (mut game, mut narrator, mock) = setup(vec![
        ChatResponse::tool_call("c1", "fly", json!({})),
        ChatResponse::tool_call("c2", "run_command", json!("not an object")),
        ChatResponse::tool_call("c3", "run_command", json!({ "command": "/undo" })),
        ChatResponse::tool_call("c4", "run_command", json!({ "command": "take lamp" })),
        ChatResponse::text("Nothing much happens."),
    ]);
    narrator
        .turn(&mut game, "ana", &story("I try things"))
        .await
        .unwrap();

    let results: Vec<String> = mock.requests()[4]
        .messages
        .iter()
        .filter(|m| m.role == Role::Tool)
        .map(|m| m.content.clone())
        .collect();
    assert_eq!(results.len(), 4);
    assert!(results[0].contains("unknown tool `fly`"), "{}", results[0]);
    assert!(results[1].contains("arguments"), "{}", results[1]);
    assert!(results[2].contains("not available"), "{}", results[2]);
    assert!(results[3].contains("must start with /"), "{}", results[3]);
    assert_eq!(game.state().get("/players/ana/inventory"), Some(&json!([])));
}

#[tokio::test]
async fn the_budget_forces_a_final_narration_without_tools() {
    let looping: Vec<ChatResponse> = (0..20)
        .map(|i| {
            ChatResponse::tool_call(
                format!("c{i}"),
                "run_command",
                json!({ "command": "/look" }),
            )
        })
        .collect();
    let (mut game, mut narrator, mock) = setup(looping);

    let turn = narrator
        .turn(&mut game, "ana", &story("I look around a lot"))
        .await
        .unwrap();

    let requests = mock.requests();
    assert_eq!(requests.len(), 9, "8 calls with tools, then one without");
    assert!(requests[8].tools.is_empty());
    assert!(!turn.narration.is_empty());
}

#[tokio::test]
async fn context_holds_the_scenario_the_situation_and_the_tools() {
    let (mut game, mut narrator, mock) = setup(vec![ChatResponse::text("ok")]);
    narrator
        .turn(&mut game, "ana", &story("hello?"))
        .await
        .unwrap();

    let request = &mock.requests()[0];
    let system = &request.messages[0];
    assert_eq!(system.role, Role::System);
    assert!(system.content.contains("The Lamp"), "title");
    assert!(
        system
            .content
            .contains("A cold cave above a sleeping village."),
        "doc text"
    );
    assert!(system.content.contains("Tone: dry humour."), "doc text");
    let user = request.messages.last().unwrap();
    assert!(
        user.content.contains("Cave mouth"),
        "the current room: {}",
        user.content
    );
    assert!(user.content.contains("hello?"));
    let tools: Vec<&str> = request.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        tools,
        vec![
            "run_command",
            "skill_check",
            "offer_choices",
            "get_state",
            "doc_search",
            "doc_read"
        ]
    );
}

#[tokio::test]
async fn when_unsure_the_model_tags_say_or_do_and_the_tag_is_removed() {
    let (mut game, mut narrator, mock) = setup(vec![ChatResponse::text(
        "[say] Your voice echoes back, late.",
    )]);
    let turn = narrator
        .turn(&mut game, "ana", &story("hello?"))
        .await
        .unwrap();

    assert_eq!(turn.say_do, Some(SayDo::Say));
    assert_eq!(turn.narration, "Your voice echoes back, late.");
    let user = mock.requests()[0].messages.last().unwrap().content.clone();
    assert!(user.contains("[say]"), "the model is asked to tag: {user}");
}

#[tokio::test]
async fn questions_get_read_only_tools_and_change_nothing() {
    let (mut game, mut narrator, mock) = setup(vec![
        ChatResponse::tool_call("c1", "run_command", json!({ "command": "/take lamp" })),
        ChatResponse::text("There's a lamp here, and a way north."),
    ]);
    let turn = narrator
        .turn(
            &mut game,
            "ana",
            &Input::Ask {
                text: "what's here?".into(),
            },
        )
        .await
        .unwrap();

    assert_eq!(turn.kind, TurnKind::Answer);
    let tools: Vec<String> = mock.requests()[0]
        .tools
        .iter()
        .map(|t| t.name.clone())
        .collect();
    assert_eq!(
        tools,
        vec!["get_state", "doc_search", "doc_read"],
        "read-only tools"
    );
    assert_eq!(game.state().get("/players/ana/inventory"), Some(&json!([])));
    assert!(game.log().is_empty(), "questions are not story turns");
}

#[tokio::test]
async fn history_carries_earlier_turns() {
    let (mut game, mut narrator, mock) = setup(vec![
        ChatResponse::text("First."),
        ChatResponse::text("Second."),
    ]);
    narrator
        .turn(&mut game, "ana", &story("one"))
        .await
        .unwrap();
    narrator
        .turn(&mut game, "ana", &story("two"))
        .await
        .unwrap();

    let second = &mock.requests()[1].messages;
    assert!(
        second
            .iter()
            .any(|m| m.role == Role::Assistant && m.content == "First.")
    );
}

#[tokio::test]
async fn after_a_load_the_narrator_remembers_the_logged_turns() {
    let (mut game, mut narrator, _) = setup(vec![ChatResponse::text("You hum.")]);
    narrator
        .turn(&mut game, "ana", &story("I hum"))
        .await
        .unwrap();

    let (_, mut fresh, mock) = setup(vec![ChatResponse::text("ok")]);
    fresh.restore_history(&game, "ana");
    fresh
        .turn(&mut game, "ana", &story("I stop"))
        .await
        .unwrap();

    let messages = &mock.requests()[0].messages;
    assert!(
        messages
            .iter()
            .any(|m| m.role == Role::Assistant && m.content == "You hum."),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|m| m.role == Role::User && m.content == "ana: I hum")
    );
}

fn lore_setup(replies: Vec<ChatResponse>) -> (Game, Narrator, MockProvider) {
    let docs = vec![
        Doc::parse("map.md", MAP).unwrap_or_else(|e| panic!("{e}")).0,
        Doc::parse("characters/vex.md", "---\nkeys: [vex, smuggler]\n---\n# Vex\nVex owes you a favour and hates the guard captain.\n")
            .unwrap_or_else(|e| panic!("{e}")).0,
        Doc::parse("history.md", "---\nload: on_demand\n---\n# The old war\nThe lighthouse burned in the war of the two tides.\n")
            .unwrap_or_else(|e| panic!("{e}")).0,
        Doc::parse("notes.md", "---\nkind: notes\n---\nAuthor-only: the twist is that Vex is the captain's sister.\n")
            .unwrap_or_else(|e| panic!("{e}")).0,
    ];
    let state = State::seed(&docs).unwrap_or_else(|e| panic!("{e:?}"));
    let mut game = Game::with_mechanics(state, rules());
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    let mock = MockProvider::new(replies);
    let narrator = Narrator::new(Provider::Mock(mock.clone()), "The Lamp", &docs);
    (game, narrator, mock)
}

fn last_user(mock: &MockProvider, request: usize) -> String {
    mock.requests()[request]
        .messages
        .last()
        .map(|m| m.content.clone())
        .unwrap_or_default()
}

#[tokio::test]
async fn keyed_lore_comes_in_only_when_its_keys_come_up() {
    let (mut game, mut narrator, mock) = lore_setup(vec![
        ChatResponse::text("Quiet."),
        ChatResponse::text("A smuggler, yes."),
    ]);
    narrator
        .turn(&mut game, "ana", &story("I look around"))
        .await
        .unwrap();
    narrator
        .turn(&mut game, "ana", &story("I ask the barman about Vex"))
        .await
        .unwrap();

    assert!(!last_user(&mock, 0).contains("hates the guard captain"));
    let second = last_user(&mock, 1);
    assert!(
        second.contains("[Lore]") && second.contains("hates the guard captain"),
        "{second}"
    );
    let system = &mock.requests()[1].messages[0].content;
    assert!(
        !system.contains("hates the guard captain"),
        "lore stays out of the stable system prompt"
    );
}

#[tokio::test]
async fn on_demand_docs_are_listed_and_read_with_doc_read() {
    let (mut game, mut narrator, mock) = lore_setup(vec![
        ChatResponse::tool_call("c1", "doc_read", json!({ "path": "history.md" })),
        ChatResponse::tool_call("c2", "doc_read", json!({ "path": "notes.md" })),
        ChatResponse::tool_call("c3", "doc_read", json!({ "path": "nope.md" })),
        ChatResponse::text("The tides remember."),
    ]);
    narrator
        .turn(&mut game, "ana", &story("I study the scorch marks"))
        .await
        .unwrap();

    let requests = mock.requests();
    let system = &requests[0].messages[0].content;
    assert!(
        system.contains("history.md") && system.contains("The old war"),
        "listed by title"
    );
    assert!(
        !system.contains("war of the two tides"),
        "not loaded until read"
    );
    assert!(
        !system.contains("Vex is the captain's sister"),
        "notes are never sent"
    );
    let results: Vec<String> = requests[3]
        .messages
        .iter()
        .filter(|m| m.role == Role::Tool)
        .map(|m| m.content.clone())
        .collect();
    assert!(
        results[0].contains("war of the two tides"),
        "{}",
        results[0]
    );
    assert!(
        results[1].starts_with("error:"),
        "notes are author-only: {}",
        results[1]
    );
    assert!(results[2].starts_with("error:"), "{}", results[2]);
}

#[tokio::test]
async fn doc_search_finds_docs_by_their_words() {
    let (mut game, mut narrator, mock) = lore_setup(vec![
        ChatResponse::tool_call("c1", "doc_search", json!({ "query": "lighthouse war" })),
        ChatResponse::text("ok"),
    ]);
    narrator
        .turn(&mut game, "ana", &story("what happened here?"))
        .await
        .unwrap();
    let result = mock.requests()[1]
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Tool)
        .map(|m| m.content.clone())
        .unwrap();
    assert!(result.contains("history.md"), "{result}");
    assert!(!result.contains("notes.md"), "{result}");
}

#[tokio::test]
async fn the_context_preview_shows_every_layer() {
    let (mut game, mut narrator, _) = lore_setup(vec![ChatResponse::text("ok")]);
    narrator
        .turn(&mut game, "ana", &story("I ask about the smuggler"))
        .await
        .unwrap();
    let preview = narrator.preview(&mut game, "ana");
    for layer in ["system", "scenario", "lore", "recent", "situation", "tools"] {
        assert!(
            preview.contains(&format!("[{layer}]")),
            "missing {layer} in:\n{preview}"
        );
    }
    assert!(
        preview.contains("characters/vex.md"),
        "the triggered lore is named: {preview}"
    );
    assert!(preview.contains("tokens"), "{preview}");
}

/// A mechanic that offers the narrator one tool, as a script would.
struct Bell;

impl talecraft_core::world::Mechanic for Bell {
    fn name(&self) -> &'static str {
        "bell"
    }
    fn commands(&self) -> Vec<talecraft_core::world::CommandSpec> {
        Vec::new()
    }
    fn run(
        &self,
        _: &mut talecraft_core::world::Ctx<'_>,
        _: &str,
        _: &str,
    ) -> talecraft_core::world::CommandResult {
        talecraft_core::world::CommandResult::Unknown
    }
    fn tools(&self) -> Vec<talecraft_core::world::ToolDef> {
        vec![talecraft_core::world::ToolDef {
            name: "ring_bell".into(),
            description: "Ring the bell.".into(),
            parameters: json!({ "type": "object", "properties": {} }),
        }]
    }
    fn call_tool(
        &self,
        ctx: &mut talecraft_core::world::Ctx<'_>,
        _name: &str,
        _args: &serde_json::Value,
    ) -> talecraft_core::world::CommandResult {
        if let Err(e) = ctx.set("/world/flags/rung", json!(true)) {
            return ctx.fail(e.to_string());
        }
        ctx.done("Dong.")
    }
}

#[tokio::test]
async fn scenario_tools_are_offered_to_the_narrator_and_undo_with_the_turn() {
    let docs = vec![
        Doc::parse("map.md", MAP)
            .unwrap_or_else(|e| panic!("{e}"))
            .0,
    ];
    let state = State::seed(&docs).unwrap_or_else(|e| panic!("{e:?}"));
    let mechanics = rules().and(Box::new(Bell));
    let mut game = Game::with_mechanics(state, mechanics);
    game.join("ana").unwrap();
    let mock = MockProvider::new(vec![
        ChatResponse::tool_call("c1", "ring_bell", json!({})),
        ChatResponse::text("The bell answers."),
    ]);
    let mut narrator = Narrator::new(Provider::Mock(mock.clone()), "t", &docs);

    let turn = narrator
        .turn(&mut game, "ana", &story("I pull the bell rope"))
        .await
        .unwrap();

    let names: Vec<String> = mock.requests()[0]
        .tools
        .iter()
        .map(|t| t.name.clone())
        .collect();
    assert!(names.contains(&"ring_bell".to_owned()), "{names:?}");
    assert_eq!(turn.tool_lines, vec!["⚙ ring_bell → Dong."]);
    assert_eq!(game.state().get("/world/flags/rung"), Some(&json!(true)));
    game.submit("ana", "/undo");
    assert_eq!(
        game.state().get("/world/flags/rung"),
        None,
        "a tool's changes undo with the story turn"
    );
}

fn agent_setup(replies: Vec<ChatResponse>, speaks: &str) -> (Game, Narrator, MockProvider) {
    let docs = vec![
        Doc::parse("map.md", MAP).unwrap_or_else(|e| panic!("{e}")).0,
        Doc::parse(
            "agents/vex.md",
            &format!("---\nkind: agent\nname: vex\ndescription: Plays Vex whenever she speaks. Use it for every Vex line.\nspeaks: {speaks}\nsees: [characters/vex.md]\n---\nYou are Vex. Short, clipped sentences. You don't know the vault code.\n"),
        )
        .unwrap_or_else(|e| panic!("{e}")).0,
        Doc::parse("characters/vex.md", "# Vex\nA smuggler with a scar.\n").unwrap_or_else(|e| panic!("{e}")).0,
        Doc::parse("vault.md", "# The vault\nThe code is 7-4-1.\n").unwrap_or_else(|e| panic!("{e}")).0,
    ];
    let state = State::seed(&docs).unwrap_or_else(|e| panic!("{e:?}"));
    let mut game = Game::with_mechanics(state, rules());
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    let mock = MockProvider::new(replies);
    let narrator = Narrator::new(Provider::Mock(mock.clone()), "Heist", &docs);
    (game, narrator, mock)
}

#[tokio::test]
async fn agent_docs_become_sub_agents_the_main_agent_can_run() {
    let (mut game, mut narrator, mock) = agent_setup(
        vec![
            ChatResponse::tool_call(
                "c1",
                "agent_run",
                json!({ "name": "vex", "task": "Ana asks Vex for the vault code. Answer as Vex." }),
            ),
            ChatResponse::text("\"Don't know it. Wouldn't tell you.\""),
            ChatResponse::text("Vex shrugs and looks away."),
        ],
        "via_main",
    );
    let turn = narrator
        .turn(&mut game, "ana", &story("\"What's the vault code, Vex?\""))
        .await
        .unwrap();

    let requests = mock.requests();
    assert_eq!(requests.len(), 3, "main, sub-agent, main");
    let agent_tool = requests[0]
        .tools
        .iter()
        .find(|t| t.name == "agent_run")
        .expect("agent_run offered");
    assert!(
        agent_tool
            .description
            .contains("vex: Plays Vex whenever she speaks"),
        "{}",
        agent_tool.description
    );

    let sub = &requests[1];
    assert!(
        sub.messages[0].content.contains("You are Vex"),
        "the agent doc is its instructions"
    );
    assert!(
        sub.messages
            .iter()
            .any(|m| m.content.contains("A smuggler with a scar.")),
        "it sees its docs"
    );
    assert!(
        sub.messages
            .iter()
            .any(|m| m.content.contains("Ana asks Vex for the vault code")),
        "and the task"
    );
    let everything: String = sub.messages.iter().map(|m| m.content.clone()).collect();
    assert!(
        !everything.contains("7-4-1"),
        "isolation: it can't see docs not in `sees`"
    );
    assert!(
        !everything.contains("narrator and game master"),
        "isolation: not the main instructions"
    );
    assert!(
        sub.tools
            .iter()
            .all(|t| t.name != "run_command" && t.name != "agent_run"),
        "sub-agents can't change the world"
    );

    let result = requests[2]
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Tool)
        .unwrap();
    assert!(
        result.content.contains("Wouldn't tell you"),
        "the result goes back to the main agent"
    );
    assert_eq!(turn.narration, "Vex shrugs and looks away.");
    assert!(
        turn.voices.is_empty(),
        "via_main agents don't speak in the transcript"
    );
}

#[tokio::test]
async fn direct_agents_speak_in_the_transcript_under_their_name() {
    let (mut game, mut narrator, _) = agent_setup(
        vec![
            ChatResponse::tool_call(
                "c1",
                "agent_run",
                json!({ "name": "vex", "task": "Greet Ana." }),
            ),
            ChatResponse::text("\"You're late.\""),
            ChatResponse::text("The docks creak."),
        ],
        "direct",
    );
    let turn = narrator
        .turn(&mut game, "ana", &story("I find Vex"))
        .await
        .unwrap();
    assert_eq!(
        turn.voices,
        vec![("vex".to_owned(), "\"You're late.\"".to_owned())]
    );
}

#[tokio::test]
async fn unknown_agents_and_the_per_turn_budget() {
    let mut replies = vec![ChatResponse::tool_call(
        "c0",
        "agent_run",
        json!({ "name": "nobody", "task": "x" }),
    )];
    for i in 1..=4 {
        replies.push(ChatResponse::tool_call(
            format!("c{i}"),
            "agent_run",
            json!({ "name": "vex", "task": "x" }),
        ));
        if i <= 3 {
            replies.push(ChatResponse::text("Mm."));
        }
    }
    replies.push(ChatResponse::text("Done."));
    let (mut game, mut narrator, mock) = agent_setup(replies, "via_main");
    narrator
        .turn(&mut game, "ana", &story("I talk and talk"))
        .await
        .unwrap();

    let results: Vec<String> = mock
        .requests()
        .last()
        .unwrap()
        .messages
        .iter()
        .filter(|m| m.role == Role::Tool)
        .map(|m| m.content.clone())
        .collect();
    assert!(
        results[0].contains("no sub-agent `nobody`") && results[0].contains("vex"),
        "{results:?}"
    );
    assert!(
        results[4].contains("budget"),
        "the 4th run in a turn is refused: {results:?}"
    );
}

#[tokio::test]
async fn without_agent_docs_there_is_no_agent_run_tool() {
    let (mut game, mut narrator, mock) = setup(vec![ChatResponse::text("ok")]);
    narrator.turn(&mut game, "ana", &story("hi")).await.unwrap();
    assert!(
        mock.requests()[0]
            .tools
            .iter()
            .all(|t| t.name != "agent_run")
    );
}

#[tokio::test]
async fn the_narrator_rolls_visible_skill_checks() {
    let (mut game, mut narrator, mock) = setup(vec![
        ChatResponse::tool_call(
            "c1",
            "skill_check",
            json!({ "skill": "Sneak", "chance": 65 }),
        ),
        ChatResponse::text("You slip past."),
    ]);
    let turn = narrator
        .turn(&mut game, "ana", &story("I sneak past the guard"))
        .await
        .unwrap();

    assert!(
        mock.requests()[0]
            .tools
            .iter()
            .any(|t| t.name == "skill_check")
    );
    assert_eq!(turn.checks.len(), 1);
    assert!(
        turn.checks[0].starts_with("🎲 Sneak 65%: rolled "),
        "{:?}",
        turn.checks
    );
    let result = mock.requests()[1]
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Tool)
        .unwrap()
        .content
        .clone();
    assert!(
        result.contains("success") || result.contains("failure"),
        "{result}"
    );
    assert!(
        game.state().get("/world/rng").is_some(),
        "the roll used the game's RNG"
    );
    game.submit("ana", "/undo");
    assert!(
        game.state().get("/world/rng").is_none(),
        "and undo rewinds it"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn mcp_tools_are_offered_and_called() {
    let spec = talecraft_mcp::ServerSpec {
        command: Some("python3".into()),
        args: vec![
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../talecraft-mcp/tests/fixtures/dice_server.py"
            )
            .into(),
        ],
        url: None,
    };
    let (hub, errors) = talecraft_mcp::Hub::connect(vec![("dice".into(), spec)]).await;
    assert!(errors.is_empty(), "{errors:?}");
    let (mut game, narrator, mock) = setup(vec![
        ChatResponse::tool_call("c1", "mcp_dice_roll_d6", json!({ "times": 1 })),
        ChatResponse::text("The die says four."),
    ]);
    let mut narrator = narrator.with_mcp(hub);
    let turn = narrator
        .turn(&mut game, "ana", &story("I roll the bone die"))
        .await
        .unwrap();
    assert!(
        mock.requests()[0]
            .tools
            .iter()
            .any(|t| t.name == "mcp_dice_roll_d6")
    );
    assert_eq!(turn.tool_lines, vec!["⚙ mcp_dice_roll_d6 → rolled 4"]);
    let result = mock.requests()[1]
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Tool)
        .unwrap()
        .content
        .clone();
    assert_eq!(result, "rolled 4");
}

#[tokio::test]
async fn the_director_can_change_anything_and_undo_takes_it_back() {
    let (mut game, mut narrator, mock) = setup(vec![
        ChatResponse::tool_call(
            "c1",
            "edit_state",
            json!({ "ops": [
                { "op": "set", "path": "/world/items/gun", "value": { "name": "revolver" } },
                { "op": "append", "path": "/players/ana/inventory", "value": "gun" },
            ]}),
        ),
        ChatResponse::text(
            "A note first: this breaks the cave's quiet tone. A revolver is in your hand.",
        ),
        ChatResponse::text("You keep walking."),
    ]);
    let direct = Input::Direct {
        agent: None,
        text: "give me a gun".into(),
    };
    let turn = narrator.turn(&mut game, "ana", &direct).await.unwrap();
    assert!(turn.narration.contains("revolver"));

    let first = &mock.requests()[0];
    assert!(
        first.tools.iter().any(|t| t.name == "edit_state"),
        "offered to the director"
    );
    let prompt = &first.messages.last().unwrap().content;
    assert!(
        prompt.contains("director") && prompt.contains("final"),
        "{prompt}"
    );
    let inventory = game.state().get("/players/ana/inventory").unwrap().clone();
    assert!(
        inventory.as_array().unwrap().iter().any(|i| i == "gun"),
        "{inventory}"
    );
    assert_eq!(
        game.state().get("/world/items/gun/name").unwrap(),
        "revolver"
    );

    // A story turn doesn't get the director's tool.
    narrator
        .turn(&mut game, "ana", &story("walk on"))
        .await
        .unwrap();
    assert!(
        !mock.requests()[2]
            .tools
            .iter()
            .any(|t| t.name == "edit_state")
    );

    // Undo the story turn, then the director's turn: the gun is gone.
    game.submit("ana", "/undo");
    game.submit("ana", "/undo");
    assert!(game.state().get("/world/items/gun").is_none());
}

#[tokio::test]
async fn the_director_cannot_touch_paths_outside_the_world() {
    let (mut game, mut narrator, mock) = setup(vec![
        ChatResponse::tool_call(
            "c1",
            "edit_state",
            json!({ "ops": [{ "op": "set", "path": "/meta/x", "value": 1 }] }),
        ),
        ChatResponse::text("Done."),
    ]);
    let direct = Input::Direct {
        agent: None,
        text: "hack".into(),
    };
    narrator.turn(&mut game, "ana", &direct).await.unwrap();
    let result = mock.requests()[1]
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Tool)
        .unwrap()
        .content
        .clone();
    assert!(
        result.contains("/world") && result.starts_with("error"),
        "{result}"
    );
    assert!(game.state().get("/meta/x").is_none());
}

#[tokio::test]
async fn the_director_cannot_replace_a_whole_collection() {
    let (mut game, mut narrator, mock) = setup(vec![
        ChatResponse::tool_call(
            "c1",
            "edit_state",
            json!({ "ops": [{ "op": "set", "path": "/world/items", "value": { "gun": { "name": "revolver" } } }] }),
        ),
        ChatResponse::text("Done."),
    ]);
    let items_before = game.state().get("/world/items").cloned();
    let direct = Input::Direct {
        agent: None,
        text: "give me a gun".into(),
    };
    narrator.turn(&mut game, "ana", &direct).await.unwrap();
    let result = mock.requests()[1]
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Tool)
        .unwrap()
        .content
        .clone();
    assert!(
        result.starts_with("error") && result.contains("/world/items/<id>"),
        "{result}"
    );
    assert_eq!(
        game.state().get("/world/items").cloned(),
        items_before,
        "nothing replaced"
    );
}

#[tokio::test]
async fn switching_the_provider_keeps_the_story_so_far() {
    let (mut game, mut narrator, _first) =
        setup(vec![ChatResponse::text("You stand in the hall.")]);
    narrator
        .turn(&mut game, "ana", &story("look"))
        .await
        .unwrap();
    let second = MockProvider::new(vec![ChatResponse::text("Still the hall.")]);
    narrator.set_provider(Provider::Mock(second.clone()));
    narrator
        .turn(&mut game, "ana", &story("look again"))
        .await
        .unwrap();
    let sent = &second.requests()[0].messages;
    assert!(
        sent.iter()
            .any(|m| m.content.contains("You stand in the hall.")),
        "history carried over"
    );
}

#[tokio::test]
async fn the_narrator_offers_numbered_choices_and_must_in_directed_mode() {
    let (mut game, mut narrator, mock) = setup(vec![
        ChatResponse::tool_call(
            "c1",
            "offer_choices",
            json!({ "choices": ["Light the lamp", "Feel along the wall", "Call out"] }),
        ),
        ChatResponse::text("The dark waits."),
        ChatResponse::text("You light it."),
    ]);
    let turn = narrator
        .turn(&mut game, "ana", &story("look"))
        .await
        .unwrap();
    assert_eq!(
        turn.choices,
        vec!["Light the lamp", "Feel along the wall", "Call out"]
    );
    assert!(
        mock.requests()[0]
            .tools
            .iter()
            .any(|t| t.name == "offer_choices")
    );
    let prompt = mock.requests()[0].messages.last().unwrap().content.clone();
    assert!(
        !prompt.contains("Directed story"),
        "free play doesn't require choices"
    );

    game.submit("ana", "/choices on");
    narrator
        .turn(&mut game, "ana", &story("Light the lamp"))
        .await
        .unwrap();
    let prompt = mock.requests()[2].messages.last().unwrap().content.clone();
    assert!(
        prompt.contains("Directed story") && prompt.contains("offer_choices"),
        "{prompt}"
    );
}

#[tokio::test]
async fn reloaded_docs_reach_the_narrator_and_the_story_is_kept() {
    let (mut game, mut narrator, mock) =
        setup(vec![ChatResponse::text("One."), ChatResponse::text("Two.")]);
    narrator
        .turn(&mut game, "ana", &story("look"))
        .await
        .unwrap();
    let docs = vec![
        Doc::parse("story.md", "# Story\nTone: gothic horror now.\n")
            .unwrap_or_else(|e| panic!("{e}"))
            .0,
    ];
    narrator.reload("The Lamp", &docs);
    narrator
        .turn(&mut game, "ana", &story("look"))
        .await
        .unwrap();
    let second = &mock.requests()[1];
    assert!(
        second.messages[0].content.contains("gothic horror"),
        "new docs in the system prompt"
    );
    assert!(
        second.messages.iter().any(|m| m.content.contains("One.")),
        "history kept"
    );
}

#[tokio::test]
async fn narration_written_beside_tool_calls_is_kept() {
    let with_choices = ChatResponse {
        text: "Odile lowers the blade an inch. \"Say that again.\"".into(),
        ..ChatResponse::tool_call(
            "c1",
            "offer_choices",
            json!({ "choices": ["Say it again", "Step back"] }),
        )
    };
    let (mut game, mut narrator, _mock) = setup(vec![
        with_choices,
        ChatResponse::text("The wind waits with her."),
    ]);
    let turn = narrator
        .turn(&mut game, "ana", &story("I matter because I am here"))
        .await
        .unwrap();
    assert!(
        turn.narration.contains("Odile lowers the blade"),
        "{}",
        turn.narration
    );
    assert!(
        turn.narration.contains("The wind waits with her."),
        "{}",
        turn.narration
    );
    assert!(
        turn.narration.find("Odile").unwrap() < turn.narration.find("wind").unwrap(),
        "in order"
    );
    assert_eq!(turn.choices, vec!["Say it again", "Step back"]);
}

#[tokio::test]
async fn the_narrator_illustrates_scenes_when_images_are_on() {
    use wiremock::matchers::method;
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![0xFF, 0xD8, 0xFF, 0xE0]))
        .mount(&server)
        .await;
    let cache = tempfile::tempdir().unwrap();
    let mut spec = talecraft_ai::images::ImageSpec::new("pollinations");
    spec.base_url = Some(server.uri());
    let images = talecraft_ai::images::Images::new(&spec, cache.path()).unwrap();

    let (mut game, narrator, mock) = setup(vec![
        ChatResponse::tool_call(
            "c1",
            "illustrate",
            json!({ "prompt": "a long low hall, lamplight" }),
        ),
        ChatResponse::text("The hall stretches away."),
        ChatResponse::text("Plain turn."),
    ]);
    let (mut game2, plain, plain_mock) = setup(vec![ChatResponse::text("x")]);
    let mut narrator = narrator.with_images(images);
    let turn = narrator
        .turn(&mut game, "ana", &story("look"))
        .await
        .unwrap();
    assert_eq!(turn.images.len(), 1);
    assert_eq!(turn.images[0].1, "a long low hall, lamplight");
    assert!(turn.images[0].0.is_file());
    assert!(
        mock.requests()[0]
            .tools
            .iter()
            .any(|t| t.name == "illustrate")
    );

    let mut plain = plain;
    plain.turn(&mut game2, "ana", &story("look")).await.unwrap();
    assert!(
        !plain_mock.requests()[0]
            .tools
            .iter()
            .any(|t| t.name == "illustrate"),
        "no images, no tool"
    );
}

#[tokio::test]
async fn say_do_tags_never_reach_the_player() {
    let part = |text: &str| ChatResponse {
        text: text.into(),
        ..ChatResponse::tool_call("c1", "offer_choices", json!({ "choices": ["a", "b"] }))
    };
    let (mut game, mut narrator, _mock) = setup(vec![
        part("[do]"),
        part("[do] You step up."),
        ChatResponse::text("[do]\n\nShe waits."),
    ]);
    let turn = narrator
        .turn(&mut game, "ana", &story("north"))
        .await
        .unwrap();
    assert_eq!(turn.narration, "You step up.\n\nShe waits.");
}

#[tokio::test]
async fn narration_may_start_with_any_character() {
    // The tags are 4 to 6 bytes long: these have a wider character across that edge.
    for text in ["“I’m here,” she says.", "A — no.", "«Où ?»", "…", "é"] {
        let (mut game, mut narrator, _mock) = setup(vec![ChatResponse::text(text)]);
        let turn = narrator
            .turn(&mut game, "ana", &story("hello"))
            .await
            .unwrap();
        assert_eq!(turn.narration, text);
    }
}

#[tokio::test]
async fn a_turn_can_be_told_again() {
    let (mut game, mut narrator, mock) = setup(vec![
        ChatResponse::text("The cave is quiet."),
        ChatResponse::tool_call("c1", "run_command", json!({ "command": "/take lamp" })),
        ChatResponse::text("You grab the lamp and run."),
        ChatResponse::tool_call("c2", "run_command", json!({ "command": "/take lamp" })),
        ChatResponse::text("You lift the lamp, slowly."),
        ChatResponse::text("It burns."),
    ]);
    let listen = story("I listen");
    narrator.turn(&mut game, "ana", &listen).await.unwrap();
    let take = story("I take the lamp");
    narrator.turn(&mut game, "ana", &take).await.unwrap();

    let turn = narrator.retry(&mut game, "slower").await.unwrap();
    assert_eq!(turn.narration, "You lift the lamp, slowly.");
    assert_eq!(
        turn.tool_lines,
        ["⚙ /take lamp → Taken: brass lamp."],
        "the lamp was back in the cave"
    );
    let branch = game.log().current_branch();
    let told: Vec<&str> = branch.iter().map(|t| t.output.as_str()).collect();
    assert_eq!(told, ["The cave is quiet.", "You lift the lamp, slowly."]);
    let inventory = game.state().get("/players/ana/inventory");
    assert_eq!(inventory, Some(&json!(["lamp"])), "once");

    let requests = mock.requests();
    let asked = &requests[3].messages;
    assert_eq!(
        asked.iter().filter(|m| m.content.contains("run.")).count(),
        1,
        "the old version is only in the note, not in the story so far"
    );
    let last = &asked.last().unwrap().content;
    assert!(last.contains("I take the lamp") && last.contains("What they want different: slower"));

    narrator
        .turn(&mut game, "ana", &story("I look at it"))
        .await
        .unwrap();
    let requests = mock.requests();
    let history = &requests.last().unwrap().messages;
    assert!(history.iter().any(|m| m.content.contains("slowly")));
    assert!(!history.iter().any(|m| m.content.contains("and run")));
}

#[tokio::test]
async fn a_failed_retry_leaves_the_turn_as_it_was() {
    let (mut game, mut narrator, _) = setup(vec![
        ChatResponse::tool_call("c1", "run_command", json!({ "command": "/take lamp" })),
        ChatResponse::text("You take it."),
    ]);
    let take = story("I take the lamp");
    narrator.turn(&mut game, "ana", &take).await.unwrap();
    let before = game.state().to_json();

    let mut spec =
        talecraft_ai::config::ProfileSpec::new(talecraft_ai::config::Kind::OpenaiCompat, "m");
    spec.base_url = Some("http://127.0.0.1:9".into());
    let mut config = talecraft_ai::config::Config::default();
    config.text.insert("gone".into(), spec);
    narrator.set_provider(Provider::from_config(&config, Some("gone"), |_| None).unwrap());
    assert!(narrator.retry(&mut game, "").await.is_err());
    assert_eq!(game.state().to_json(), before);
    assert_eq!(game.log().head().unwrap().output, "You take it.");

    game.submit("ana", "/undo");
    let nothing = narrator.retry(&mut game, "").await.unwrap_err();
    assert!(nothing.to_string().contains("no story turn"), "{nothing}");
}

#[tokio::test]
async fn a_picture_is_described_from_its_context() {
    use talecraft_core::game::Subject;
    let (mut game, mut narrator, mock) = setup(vec![
        ChatResponse::text("A bat leaves."),
        ChatResponse::text("  A startled bat over a singing woman, ink.  "),
        ChatResponse::text("A cave mouth, ink."),
        ChatResponse::text("You go on."),
    ]);
    let sing = story("I sing");
    narrator.turn(&mut game, "ana", &sing).await.unwrap();
    let (prompt, _) = narrator
        .describe_picture(&game, "ana", &Subject::Last(6))
        .await;
    assert_eq!(prompt, "A startled bat over a singing woman, ink.");
    let asked = mock.requests()[1].messages[1].content.clone();
    assert!(asked.contains("ana: I sing") && asked.contains("A bat leaves."));
    assert!(asked.contains("Cave mouth"), "and where it was: {asked}");

    let (prompt, _) = narrator
        .describe_picture(&game, "ana", &Subject::Scene)
        .await;
    assert_eq!(prompt, "A cave mouth, ink.");
    let asked = mock.requests()[2].messages[1].content.clone();
    assert!(!asked.contains("I sing"), "only the place: {asked}");
    assert!(
        asked.contains("startled bat"),
        "in the style of the one before"
    );

    // What the player says is drawn as it is, without asking anyone.
    let door = Subject::Prompt("a red door".into());
    let (prompt, _) = narrator.describe_picture(&game, "ana", &door).await;
    assert_eq!((prompt.as_str(), mock.requests().len()), ("a red door", 3));
    // None of it is part of the story.
    assert_eq!(game.log().len(), 1);
    narrator.turn(&mut game, "ana", &story("on")).await.unwrap();
    let history = &mock.requests()[3].messages;
    assert!(!history.iter().any(|m| m.content.contains("singing woman")));
}

#[tokio::test]
async fn without_an_answer_the_last_message_is_drawn() {
    use talecraft_core::game::Subject;
    let (mut game, mut narrator, _) = setup(vec![ChatResponse::text("A bat leaves.")]);
    narrator
        .turn(&mut game, "ana", &story("I sing"))
        .await
        .unwrap();
    let mut spec =
        talecraft_ai::config::ProfileSpec::new(talecraft_ai::config::Kind::OpenaiCompat, "m");
    spec.base_url = Some("http://127.0.0.1:9".into());
    let mut config = talecraft_ai::config::Config::default();
    config.text.insert("gone".into(), spec);
    narrator.set_provider(Provider::from_config(&config, Some("gone"), |_| None).unwrap());
    let (prompt, _) = narrator
        .describe_picture(&game, "ana", &Subject::Last(6))
        .await;
    assert!(prompt.ends_with("A bat leaves."), "{prompt}");
}

#[tokio::test]
async fn the_story_goes_on_by_itself_with_the_players_note_in_mind() {
    let (mut game, mut narrator, mock) = setup(vec![
        ChatResponse::text("The wind drops."),
        ChatResponse::text("A cave."),
        ChatResponse::text("It is quiet."),
    ]);
    game.submit("ana", "/steer more weather");
    let go_on = Input::Continue {
        text: "until dawn".into(),
    };
    let turn = narrator.turn(&mut game, "ana", &go_on).await.unwrap();
    assert_eq!(turn.kind, TurnKind::Continuation);
    assert_eq!(game.log().head().unwrap().input, "/continue until dawn");
    assert!(narrator.preview(&mut game, "ana").contains("[steer]"));

    let ask = Input::Ask {
        text: "where am I".into(),
    };
    narrator.turn(&mut game, "ana", &ask).await.unwrap();
    game.submit("ana", "/steer off");
    let go_on = Input::Continue {
        text: String::new(),
    };
    narrator.turn(&mut game, "ana", &go_on).await.unwrap();
    assert_eq!(game.log().head().unwrap().input, "/continue");

    let sent: Vec<String> = mock
        .requests()
        .iter()
        .map(|r| r.messages[r.messages.len() - 1].content.clone())
        .collect();
    assert!(sent[0].contains("They want: until dawn") && sent[0].contains("more weather"));
    assert!(
        !sent[1].contains("more weather"),
        "a question is a question"
    );
    assert!(!sent[2].contains("They want") && !sent[2].contains("keep in mind"));
}

#[tokio::test]
async fn a_call_that_cannot_be_read_is_asked_for_again() {
    use talecraft_ai::chat::ToolCall;
    let mut broken = ChatResponse::tool_call("c1", "run_command", json!({}));
    broken.tool_calls[0].arguments = "{\"command\": \"/take lamp".into();
    broken.tool_calls.push(ToolCall {
        id: "c2".into(),
        name: ToolCall::UNREADABLE.into(),
        arguments: "{oops}".into(),
    });
    let (mut game, mut narrator, mock) = setup(vec![
        broken,
        ChatResponse::tool_call("c3", "run_command", json!({ "command": "/take lamp" })),
        ChatResponse::text("You have it."),
    ]);
    let turn = narrator
        .turn(&mut game, "ana", &story("I take the lamp"))
        .await
        .unwrap();
    assert_eq!(turn.narration, "You have it.");
    assert_eq!(turn.tool_lines.len(), 3);
    assert!(turn.tool_lines[0].contains("could not be read"));
    assert_eq!(turn.tool_lines[2], "⚙ /take lamp → Taken: brass lamp.");
    let sent = &mock.requests()[1].messages;
    let problems: Vec<_> = sent.iter().filter(|m| m.is_error).collect();
    assert_eq!(problems.len(), 2);
    assert!(
        problems[0]
            .content
            .contains("The arguments of `run_command`")
    );
}
