//! The game engine: input routing, the event log, undo and branches, meta commands,
//! disambiguation answers and pronouns.

use serde_json::json;
use talecraft_core::doc::Doc;
use talecraft_core::game::{Game, Reply, Subject};
use talecraft_core::input::Input;
use talecraft_core::state::State;
use talecraft_core::world::Mechanics;
use talecraft_script::Scripts;

/// The standard rules, as a scenario has them in its `scripts/`.
fn rules() -> Mechanics {
    Scripts::load(talecraft_script::rules::files()).into_mechanics()
}

const MAP: &str = r#"---
data:
  start: mouth
  rooms:
    mouth: { name: Cave mouth, exits: { n: hall }, items: [lamp, brass_key, iron_key] }
    hall: { name: The hall, exits: { s: mouth } }
  items:
    lamp: { name: brass lamp, light: true }
    brass_key: { name: brass key }
    iron_key: { name: iron key }
---
"#;

fn game() -> Game {
    let doc = Doc::parse("map.md", MAP)
        .unwrap_or_else(|e| panic!("{e}"))
        .0;
    let state = State::seed(&[doc]).unwrap_or_else(|e| panic!("{e:?}"));
    let mut game = Game::with_mechanics(state, rules());
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    game
}

fn say(game: &mut Game, line: &str) -> String {
    match game.submit("ana", line) {
        Reply::Text(text) | Reply::Ask(text) => text,
        other => format!("{other:?}"),
    }
}

#[test]
fn joining_describes_the_start_room() {
    let doc = Doc::parse("map.md", MAP).unwrap().0;
    let mut game = Game::with_mechanics(State::seed(&[doc]).unwrap(), rules());
    let intro = game.join("ana").unwrap();
    assert!(intro.starts_with("Cave mouth"), "{intro}");
}

#[test]
fn commands_run_and_other_prefixes_go_to_the_agents() {
    let mut g = game();
    assert_eq!(say(&mut g, "/take lamp"), "Taken: brass lamp.");
    assert_eq!(
        g.submit("ana", "I hum to keep my nerve"),
        Reply::NeedsAgent(Input::InStory {
            text: "I hum to keep my nerve".into()
        })
    );
    assert!(matches!(
        g.submit("ana", "? what now"),
        Reply::NeedsAgent(Input::Ask { .. })
    ));
    assert!(matches!(
        g.submit("ana", "@ make it rain"),
        Reply::NeedsAgent(Input::Direct { .. })
    ));
    assert!(matches!(
        g.submit("ana", "~ Thunder."),
        Reply::NeedsAgent(Input::Narrate { .. })
    ));
    assert_eq!(g.submit("ana", "# brb"), Reply::Chat("brb".into()));
    assert_eq!(g.submit("ana", "   "), Reply::Empty);
    assert_eq!(g.submit("ana", "/quit"), Reply::Quit);
    assert_eq!(
        g.submit("ana", "/menu"),
        Reply::Quit,
        "/menu leaves the game too"
    );
}

#[test]
fn unknown_commands_say_so_and_suggest_help() {
    let mut g = game();
    assert_eq!(
        say(&mut g, "/dance"),
        "There is no /dance command here. Type /help to see the commands."
    );
    assert_eq!(say(&mut g, "/"), "Type /help to see the commands.");
}

#[test]
fn undo_restores_the_state_exactly() {
    let mut g = game();
    let before = g.state().to_json();
    say(&mut g, "/take lamp");
    say(&mut g, "/n");
    assert_eq!(say(&mut g, "/undo"), "Undone: /n");
    assert_eq!(say(&mut g, "/undo"), "Undone: /take lamp");
    assert_eq!(g.state().to_json(), before);
    assert_eq!(say(&mut g, "/undo"), "Nothing to undo.");
}

#[test]
fn input_after_an_undo_starts_a_branch_and_keeps_the_old_one() {
    let mut g = game();
    say(&mut g, "/take lamp");
    say(&mut g, "/undo");
    say(&mut g, "/take brass key");

    let lines: Vec<&str> = g
        .log()
        .current_branch()
        .iter()
        .map(|t| t.input.as_str())
        .collect();
    assert_eq!(lines, vec!["/take brass key"]);
    assert_eq!(
        g.log().len(),
        2,
        "the undone turn is kept as another branch"
    );
    assert_eq!(
        g.state().get("/players/ana/inventory"),
        Some(&json!(["brass_key"]))
    );
}

#[test]
fn rewind_goes_back_several_turns() {
    let mut g = game();
    let before = g.state().to_json();
    say(&mut g, "/take lamp");
    say(&mut g, "/n");
    say(&mut g, "/s");
    assert_eq!(say(&mut g, "/rewind 3"), "Rewound 3 turns.");
    assert_eq!(g.state().to_json(), before);
    assert_eq!(
        say(&mut g, "/rewind 5"),
        "Rewound 0 turns: there is nothing earlier."
    );
    assert_eq!(
        say(&mut g, "/rewind lots"),
        "Usage: /rewind <number of turns>"
    );
}

#[test]
fn a_disambiguation_question_is_answered_with_a_word() {
    let mut g = game();
    assert_eq!(
        say(&mut g, "/take key"),
        "Which do you mean, the brass key or the iron key?"
    );
    assert_eq!(say(&mut g, "brass"), "Taken: brass key.");
    assert_eq!(
        g.state().get("/players/ana/inventory"),
        Some(&json!(["brass_key"]))
    );
}

#[test]
fn an_answer_that_matches_nothing_drops_the_question_and_goes_to_the_story() {
    let mut g = game();
    say(&mut g, "/take key");
    assert!(matches!(
        g.submit("ana", "never mind, I look around"),
        Reply::NeedsAgent(_)
    ));
    assert_eq!(
        say(&mut g, "brass"),
        "NeedsAgent(InStory { text: \"brass\" })"
    );
}

#[test]
fn it_refers_to_the_last_item() {
    let mut g = game();
    say(&mut g, "/take iron key");
    assert_eq!(say(&mut g, "/drop it"), "Dropped: iron key.");
    assert_eq!(
        say(&mut g, "/x it"),
        "You see nothing special about the iron key."
    );
}

#[test]
fn again_repeats_the_last_command() {
    let mut g = game();
    say(&mut g, "/n");
    assert_eq!(
        say(&mut g, "/s"),
        "Cave mouth\nYou can go north (The hall).\nYou see: brass key, brass lamp, iron key."
    );
    say(&mut g, "/n");
    assert_eq!(
        say(&mut g, "/g"),
        "You can't go that way. You can go south (Cave mouth).",
        "/g repeats /n, from the hall"
    );
}

#[test]
fn help_lists_the_commands() {
    let mut g = game();
    let help = say(&mut g, "/help");
    for expected in [
        "/look",
        "/take <item>",
        "/undo",
        "/rewind <n>",
        "/help",
        "/quit",
    ] {
        assert!(help.contains(expected), "missing {expected} in:\n{help}");
    }
}

#[test]
fn every_turn_is_logged_with_its_output() {
    let mut g = game();
    say(&mut g, "/take lamp");
    let turn = &g.log().current_branch()[0];
    assert_eq!(turn.player, "ana");
    assert_eq!(turn.input, "/take lamp");
    assert_eq!(turn.output, "Taken: brass lamp.");
    assert!(!turn.changes.is_empty());
}

#[test]
fn switching_branches_replays_the_other_branch() {
    let mut g = game();
    say(&mut g, "/take lamp"); // turn 0
    say(&mut g, "/undo");
    say(&mut g, "/take brass key"); // turn 1, a second branch
    assert_eq!(
        g.log().children(None).len(),
        2,
        "two first turns: two branches"
    );

    g.switch_to(Some(0)).unwrap();
    assert_eq!(
        g.state().get("/players/ana/inventory"),
        Some(&json!(["lamp"]))
    );
    g.switch_to(Some(1)).unwrap();
    assert_eq!(
        g.state().get("/players/ana/inventory"),
        Some(&json!(["brass_key"]))
    );
    g.switch_to(None).unwrap();
    assert_eq!(g.state().get("/players/ana/inventory"), Some(&json!([])));
}

#[test]
fn panels_show_the_location_and_the_inventory() {
    let mut g = game();
    say(&mut g, "/take lamp");
    let panels = g.panels("ana");
    assert_eq!(panels.len(), 2);
    assert_eq!(panels[0].title, "Location");
    assert_eq!(panels[0].lines, vec!["Cave mouth", "north: The hall"]);
    assert_eq!(panels[1].title, "Inventory");
    assert_eq!(panels[1].lines, vec!["brass lamp"]);
}

#[test]
fn panels_without_a_map_show_only_the_inventory() {
    let mut g = Game::with_mechanics(State::new(), rules());
    g.join("ana").unwrap();
    let panels = g.panels("ana");
    assert_eq!(panels.len(), 1);
    assert_eq!(panels[0].lines, vec!["(empty-handed)"]);
}

fn texts(list: &[talecraft_core::game::Completion]) -> Vec<String> {
    list.iter().map(|c| c.text.clone()).collect()
}

#[test]
fn slash_completes_command_names_with_their_help() {
    let g = game();
    let all = g.complete("ana", "/");
    assert!(texts(&all).contains(&"/look".to_owned()));
    assert!(texts(&all).contains(&"/undo".to_owned()));

    let ta = g.complete("ana", "/ta");
    assert_eq!(
        ta[0].text, "/take ",
        "commands that need an argument end with a space"
    );
    assert_eq!(ta[0].label, "/take <item>");
    assert_eq!(ta[0].detail, "Pick something up.");

    let un = g.complete("ana", "/un");
    assert_eq!(texts(&un), vec!["/undo"]);
}

#[test]
fn arguments_complete_from_the_game() {
    let mut g = game();
    assert_eq!(
        texts(&g.complete("ana", "/take b")),
        vec!["/take brass key", "/take brass lamp"]
    );
    assert_eq!(
        texts(&g.complete("ana", "/take k")),
        vec!["/take brass key", "/take iron key"],
        "any word matches"
    );
    assert_eq!(g.complete("ana", "/take b")[0].detail, "here");
    say(&mut g, "/take lamp");
    assert_eq!(
        texts(&g.complete("ana", "/drop ")),
        vec!["/drop brass lamp"]
    );
    assert_eq!(
        texts(&g.complete("ana", "/x l")),
        vec!["/x brass lamp"],
        "aliases complete like their command"
    );
    assert_eq!(texts(&g.complete("ana", "/go ")), vec!["/go north"]);
}

#[test]
fn at_completes_agents_and_plain_text_completes_nothing() {
    let g = game();
    let at = g.complete("ana", "@");
    assert_eq!(at[0].text, "@ ");
    assert!(at[0].detail.contains("narrator"));
    assert!(g.complete("ana", "I take the lamp").is_empty());
    assert!(g.complete("ana", "").is_empty());
}

#[test]
fn oops_corrects_the_last_word() {
    let mut g = game();
    assert_eq!(say(&mut g, "/take lmap"), "You see no lmap here.");
    assert_eq!(say(&mut g, "/oops lamp"), "Taken: brass lamp.");
    assert_eq!(
        say(&mut g, "/oops"),
        "Usage: /oops <word> fixes the last word of your last command."
    );
}

#[test]
fn travel_completes_visited_places() {
    let mut g = game();
    say(&mut g, "/n");
    say(&mut g, "/s");
    let places: Vec<String> = g
        .complete("ana", "/travel ")
        .into_iter()
        .map(|c| c.text)
        .collect();
    assert_eq!(places, vec!["/travel The hall"], "not where you are");
}

#[test]
fn context_is_a_game_command_for_the_frontend() {
    let mut g = game();
    assert_eq!(g.submit("ana", "/context"), Reply::Context);
}

#[test]
fn choices_mode_is_a_saved_undoable_setting() {
    let mut g = game();
    assert!(!g.directed());
    assert!(
        matches!(g.submit("ana", "/choices on"), Reply::Text(t) if t.contains("Directed story on"))
    );
    assert!(g.directed());
    assert!(matches!(g.submit("ana", "/choices"), Reply::Text(t) if t.contains("on")));
    g.submit("ana", "/undo");
    assert!(!g.directed(), "undo turns it back off");
    assert!(matches!(g.submit("ana", "/choices maybe"), Reply::Text(t) if t.contains("Usage")));
}

#[test]
fn developer_commands_show_state_and_history_and_pass_the_rest_on() {
    let mut g = game();
    match g.submit("ana", "!state /players/ana") {
        Reply::Text(t) => assert!(t.contains("\"location\""), "{t}"),
        other => panic!("{other:?}"),
    }
    assert!(
        matches!(g.submit("ana", "!state /nope"), Reply::Text(t) if t.contains("Nothing at /nope"))
    );
    g.submit("ana", "/roll 1d6");
    assert!(matches!(g.submit("ana", "!history"), Reply::Text(t) if t.contains("/roll 1d6")));
    assert_eq!(
        g.submit("ana", "!usage"),
        Reply::Dev {
            name: "usage".into(),
            args: String::new()
        }
    );
    let names: Vec<String> = g.complete("ana", "!").into_iter().map(|c| c.text).collect();
    assert!(
        names.contains(&"!usage".to_owned()) && names.contains(&"!state ".to_owned()),
        "{names:?}"
    );
}

#[test]
fn reloading_the_world_adds_new_places_and_updates_descriptions_but_keeps_play() {
    let mut g = game();
    let before = g.state().to_json();
    let rooms = before["world"]["rooms"].as_object().unwrap().clone();
    let (first, room) = rooms
        .iter()
        .next()
        .map(|(k, v)| (k.clone(), v.clone()))
        .unwrap();

    let mut fresh = before["world"].clone();
    fresh["rooms"][&first]["desc"] = json!("Freshly written.");
    fresh["rooms"][&first]["items"] = json!(["ghost-item"]);
    fresh["rooms"]["attic"] = json!({ "name": "Attic", "desc": "Dusty." });
    fresh["items"]["feather"] = json!({ "name": "feather" });

    let summary = g.reload_world("ana", &fresh);
    assert!(
        summary.contains("1 new room") && summary.contains("1 new item"),
        "{summary}"
    );
    assert_eq!(g.state().get("/world/rooms/attic/name").unwrap(), "Attic");
    assert_eq!(
        g.state()
            .get(&format!("/world/rooms/{first}/desc"))
            .unwrap(),
        "Freshly written."
    );
    assert_eq!(
        g.state().get(&format!("/world/rooms/{first}/items")),
        room.get("items"),
        "where things are now is play, not docs"
    );
    g.submit("ana", "/undo");
    assert!(g.state().get("/world/rooms/attic").is_none(), "undoable");
}

#[test]
fn illustrate_and_images_go_to_the_frontend() {
    let mut g = game();
    for (typed, subject) in [
        ("/illustrate", Subject::Last(6)),
        ("/illustrate last 12", Subject::Last(12)),
        ("/draw 3", Subject::Last(3)),
        ("/illustrate 0", Subject::Last(1)),
        ("/illustrate Scene", Subject::Scene),
        (
            "/illustrate a red door",
            Subject::Prompt("a red door".into()),
        ),
        (
            "/illustrate last orders at the bar",
            Subject::Prompt("last orders at the bar".into()),
        ),
    ] {
        assert_eq!(
            g.submit("ana", typed),
            Reply::Illustrate(subject),
            "{typed}"
        );
    }
    assert_eq!(
        g.submit("ana", "/images pollinations"),
        Reply::Images(Some("pollinations".into()))
    );
    assert_eq!(g.submit("ana", "/images"), Reply::Images(None));
}

#[test]
fn retry_asks_for_the_last_story_turn_again() {
    let mut g = game();
    assert_eq!(
        say(&mut g, "/retry"),
        "There is no story turn to retry yet."
    );
    say(&mut g, "/take lamp");
    assert!(
        say(&mut g, "/retry").contains("a command, not a story turn"),
        "commands come out the same every time"
    );
    g.record_turn("ana", "I hum", "You hum.", Vec::new());
    assert_eq!(
        g.submit("ana", "/retry  make it darker "),
        Reply::Retry {
            note: "make it darker".into()
        }
    );
    g.record_turn("ana", "@ add rain", "It rains.", Vec::new());
    assert!(matches!(g.submit("ana", "/retry"), Reply::Retry { note } if note.is_empty()));
    assert!(g.tool_command("ana", "/retry").is_err(), "only for players");
}

#[test]
fn alt_switches_between_the_versions_of_a_turn() {
    let mut g = game();
    say(&mut g, "/take lamp");
    let tell = |g: &mut Game, text: &str, flag: i64| {
        let set = g.tool_edit("set", "/world/flags/mood", Some(json!(flag)));
        let change = set.unwrap_or_else(|e| panic!("{e}"));
        g.record_turn("ana", "I hum", text, vec![change]);
    };
    tell(&mut g, "You hum.", 1);
    assert!(say(&mut g, "/alt").contains("only one version"));
    say(&mut g, "/undo");
    tell(&mut g, "You hum badly.", 2);
    say(&mut g, "/undo");
    // Something else done instead is not a version of the same turn.
    g.record_turn("ana", "I sing", "La.", Vec::new());
    assert!(say(&mut g, "/alt").contains("only one version"));
    say(&mut g, "/undo");
    tell(&mut g, "You hum sweetly.", 3);

    let mood = |g: &Game| g.state().get("/world/flags/mood").cloned();
    let version = |reply: Reply| match reply {
        Reply::Version { text, number, of } => (text, number, of),
        other => panic!("{other:?}"),
    };
    assert_eq!(version(g.submit("ana", "/alt")), ("You hum.".into(), 1, 3));
    assert_eq!(mood(&g), Some(json!(1)), "the world goes with the story");
    assert_eq!(
        version(g.submit("ana", "/alt 3")),
        ("You hum sweetly.".into(), 3, 3)
    );
    assert_eq!(mood(&g), Some(json!(3)));
    assert!(say(&mut g, "/alt 9").contains("3 versions"));
    assert_eq!(
        g.state().get("/players/ana/inventory"),
        Some(&json!(["lamp"]))
    );
}

#[test]
fn the_last_messages_are_what_was_said_on_this_branch() {
    let mut g = game();
    say(&mut g, "/take lamp");
    g.record_turn("ana", "I hum", "It echoes.", Vec::new());
    say(&mut g, "/undo");
    g.record_turn("ana", "I sing", "A bat leaves.", Vec::new());
    g.record_turn("ana", "!keys", "", Vec::new());
    assert_eq!(g.last_messages(2), ["ana: I sing", "A bat leaves."]);
    assert_eq!(g.last_messages(3)[0], "Taken: brass lamp.");
    assert_eq!(g.last_messages(50).len(), 4);
    assert_eq!(g.submit("ana", "/recap"), Reply::Recap);
}

#[test]
fn notes_belong_to_their_branch_and_are_saved() {
    let mut g = game();
    let first = g.record_turn("ana", "I hum", "It echoes.", Vec::new());
    let second = g.record_turn("ana", "I sing", "A bat leaves.", Vec::new());
    g.record_turn("ana", "I stop", "Silence.", Vec::new());
    assert_eq!(g.log().summary(), None);
    g.summarize(first, "Ana hummed.".into());
    g.summarize(second, "Ana hummed and sang.".into());
    let notes = |g: &Game| g.log().summary().map(|(t, n)| (t.id, n.to_owned()));
    assert_eq!(notes(&g), Some((second, "Ana hummed and sang.".into())));

    let saved = serde_json::to_string(g.log()).unwrap();
    let loaded: talecraft_core::log::Log = serde_json::from_str(&saved).unwrap();
    assert_eq!(&loaded, g.log());
    assert_eq!(
        saved.matches("summary").count(),
        2,
        "only where there are some"
    );

    say(&mut g, "/undo");
    say(&mut g, "/undo");
    assert_eq!(notes(&g), Some((first, "Ana hummed.".into())));
}

#[test]
fn steer_is_kept_until_it_is_changed_and_can_be_undone() {
    let mut g = game();
    assert!(say(&mut g, "/steer").starts_with("Nothing in particular"));
    say(&mut g, "/steer slower, please");
    assert_eq!(g.steering(), Some("slower, please"));
    assert!(say(&mut g, "/steer").contains("slower, please"));
    say(&mut g, "/steer off");
    assert_eq!(g.steering(), None);
    say(&mut g, "/undo");
    assert_eq!(g.steering(), Some("slower, please"));
}

#[test]
fn continue_goes_to_the_narrator_and_can_be_told_again() {
    let mut g = game();
    let go_on = Input::Continue {
        text: "until dawn".into(),
    };
    let reply = g.submit("ana", "/continue until dawn");
    assert_eq!(reply, Reply::NeedsAgent(go_on.clone()));
    let id = g.record_turn("ana", "/continue until dawn", "Dawn comes.", Vec::new());
    assert_eq!(g.story_turn(), Ok((id, go_on)));
}
