//! The standard rules at work: rooms, items, light (SPEC §6.2, §8.1).

use serde_json::json;
use talecraft_core::doc::Doc;
use talecraft_core::state::State;
use talecraft_core::world::{CommandResult, Mechanics, start_player};
use talecraft_script::Scripts;

/// The standard rules, as a scenario has them in its `scripts/`.
fn rules() -> Mechanics {
    Scripts::load(talecraft_script::rules::files()).into_mechanics()
}

const MAP: &str = r#"---
data:
  start: cave_mouth
  rooms:
    cave_mouth:
      name: Cave mouth
      desc: A cold wind blows from the dark.
      exits: { north: hall, e: ledge }
      ways: { north: into the dark hall }
      items: [lamp, rock, brass_key]
    hall:
      name: The hall
      desc: Water drips somewhere.
      exits: { s: cave_mouth }
      items: [iron_key]
      dark: true
    ledge:
      name: Ledge
      exits: { west: cave_mouth }
      items: []
  items:
    lamp: { name: brass lamp, aliases: [lantern], light: true, lit: false }
    rock: { name: big rock, portable: false }
    brass_key: { name: brass key }
    iron_key: { name: iron key }
---
"#;

fn world() -> (State, Mechanics) {
    let doc = match Doc::parse("map.md", MAP) {
        Ok((doc, _)) => doc,
        Err(e) => panic!("{e}"),
    };
    let mut state = State::seed(&[doc]).unwrap_or_else(|e| panic!("{e:?}"));
    start_player(&mut state, "ana").unwrap_or_else(|e| panic!("{e}"));
    (state, rules())
}

fn text(result: &CommandResult) -> &str {
    match result {
        CommandResult::Done { text, .. }
        | CommandResult::Refused { text }
        | CommandResult::Ask { text, .. } => text,
        CommandResult::Unknown => "<unknown>",
    }
}

#[test]
fn players_start_in_the_start_room_with_nothing() {
    let (state, _) = world();
    assert_eq!(
        state.get("/players/ana"),
        Some(&json!({ "location": "cave_mouth", "inventory": [] }))
    );
}

#[test]
fn look_describes_the_room_exits_and_items() {
    let (mut state, m) = world();
    let out = m.run(&mut state, "ana", "look", "");
    let t = text(&out);
    assert!(
        t.starts_with("Cave mouth\nA cold wind blows from the dark."),
        "{t}"
    );
    assert!(
        t.contains("You can go north, into the dark hall; or east (Ledge)."),
        "{t}"
    );
    assert!(!t.contains("Exits:"), "no bare list: {t}");
    assert!(
        t.contains("You see: big rock, brass key, brass lamp."),
        "{t}"
    );
    assert_eq!(text(&m.run(&mut state, "ana", "l", "")), t, "`l` is `look`");
}

#[test]
fn take_and_drop_move_items_and_record_changes() {
    let (mut state, m) = world();
    let out = m.run(&mut state, "ana", "take", "the brass lamp");
    let CommandResult::Done {
        text: message,
        changes,
        subject,
    } = &out
    else {
        panic!("{out:?}")
    };
    assert_eq!(message, "Taken: brass lamp.");
    assert_eq!(
        subject.as_deref(),
        Some("lamp"),
        "the command reports what it was about"
    );
    assert!(!changes.is_empty());
    assert_eq!(state.get("/players/ana/inventory"), Some(&json!(["lamp"])));
    assert_eq!(
        state.get("/world/rooms/cave_mouth/items"),
        Some(&json!(["rock", "brass_key"]))
    );

    let out = m.run(&mut state, "ana", "drop", "lantern");
    assert_eq!(text(&out), "Dropped: brass lamp.");
    assert_eq!(state.get("/players/ana/inventory"), Some(&json!([])));
}

#[test]
fn every_command_can_be_undone_from_its_changes() {
    let (mut state, m) = world();
    let before = state.to_json();
    let CommandResult::Done { changes, .. } = m.run(&mut state, "ana", "take", "lamp") else {
        panic!()
    };
    for change in changes.iter().rev() {
        state.revert(change).unwrap();
    }
    assert_eq!(state.to_json(), before);
}

#[test]
fn fixed_items_and_missing_items_are_refused() {
    let (mut state, m) = world();
    assert_eq!(
        text(&m.run(&mut state, "ana", "take", "rock")),
        "The big rock won't budge."
    );
    assert_eq!(
        text(&m.run(&mut state, "ana", "take", "sword")),
        "You see no sword here."
    );
    assert_eq!(
        text(&m.run(&mut state, "ana", "drop", "lamp")),
        "You aren't carrying any lamp."
    );
    assert_eq!(text(&m.run(&mut state, "ana", "take", "")), "Take what?");
}

#[test]
fn ambiguous_nouns_ask_which_one() {
    let (mut state, m) = world();
    m.run(&mut state, "ana", "go", "north");
    m.run(&mut state, "ana", "go", "south");
    // Put the iron key here too, so "key" matches two items.
    state
        .set(
            "/world/rooms/cave_mouth/items",
            json!(["lamp", "rock", "brass_key", "iron_key"]),
        )
        .unwrap();
    let out = m.run(&mut state, "ana", "take", "key");
    let CommandResult::Ask {
        text: question,
        choices,
    } = &out
    else {
        panic!("{out:?}")
    };
    assert_eq!(
        question,
        "Which do you mean, the brass key or the iron key?"
    );
    assert_eq!(
        choices,
        &vec!["brass_key".to_owned(), "iron_key".to_owned()]
    );
}

#[test]
fn go_follows_exits_by_full_or_short_name() {
    let (mut state, m) = world();
    assert_eq!(
        text(&m.run(&mut state, "ana", "go", "e")),
        "Ledge\nYou can go west (Cave mouth)."
    );
    assert_eq!(
        text(&m.run(&mut state, "ana", "w", "")),
        text(&m.run(&mut state, "ana", "look", ""))
    );
    assert_eq!(
        state.get("/players/ana/location"),
        Some(&json!("cave_mouth"))
    );
    assert_eq!(
        text(&m.run(&mut state, "ana", "go", "south")),
        "You can't go that way. You can go north, into the dark hall; or east (Ledge)."
    );
    assert_eq!(
        text(&m.run(&mut state, "ana", "go", "sideways")),
        "You can't go there from here. You can go north, into the dark hall; or east (Ledge)."
    );
}

#[test]
fn dark_rooms_hide_things_until_a_light_is_lit() {
    let (mut state, m) = world();
    m.run(&mut state, "ana", "take", "lamp");
    assert_eq!(
        text(&m.run(&mut state, "ana", "n", "")),
        "It is pitch black. You can't see a thing."
    );
    assert_eq!(
        text(&m.run(&mut state, "ana", "take", "iron key")),
        "It's too dark to see."
    );

    assert_eq!(
        text(&m.run(&mut state, "ana", "light", "lamp")),
        "The brass lamp is now lit."
    );
    let look = m.run(&mut state, "ana", "look", "");
    assert!(
        text(&look).starts_with("The hall\nWater drips somewhere."),
        "{}",
        text(&look)
    );
    assert_eq!(
        text(&m.run(&mut state, "ana", "take", "iron key")),
        "Taken: iron key."
    );
}

#[test]
fn inventory_and_examine() {
    let (mut state, m) = world();
    assert_eq!(
        text(&m.run(&mut state, "ana", "i", "")),
        "You are empty-handed."
    );
    m.run(&mut state, "ana", "take", "lamp");
    m.run(&mut state, "ana", "take", "brass key");
    assert_eq!(
        text(&m.run(&mut state, "ana", "inventory", "")),
        "You are carrying: brass key, brass lamp."
    );
    assert_eq!(
        text(&m.run(&mut state, "ana", "x", "rock")),
        "You see nothing special about the big rock."
    );
}

#[test]
fn unknown_commands_pass_through() {
    let (mut state, m) = world();
    assert_eq!(
        m.run(&mut state, "ana", "dance", ""),
        CommandResult::Unknown
    );
}

#[test]
fn a_world_without_a_start_room_is_an_error_unless_there_is_one_room() {
    let mut state = State::new();
    state.set("/world/rooms/only", json!({})).unwrap();
    start_player(&mut state, "ana").unwrap();
    assert_eq!(state.get("/players/ana/location"), Some(&json!("only")));

    let mut state = State::new();
    state.set("/world/rooms/a", json!({})).unwrap();
    state.set("/world/rooms/b", json!({})).unwrap();
    let err = start_player(&mut state, "ana").unwrap_err();
    assert!(err.contains("start"), "{err}");
}

#[test]
fn take_all_takes_what_it_can_item_by_item() {
    let (mut state, m) = world();
    let out = m.run(&mut state, "ana", "take", "all");
    assert_eq!(
        text(&out),
        "big rock: The big rock won't budge.\nbrass key: Taken.\nbrass lamp: Taken."
    );
    assert_eq!(
        state.get("/players/ana/inventory"),
        Some(&json!(["brass_key", "lamp"]))
    );
    assert_eq!(
        state.get("/world/rooms/cave_mouth/items"),
        Some(&json!(["rock"]))
    );
}

#[test]
fn all_except_leaves_things_out_and_drop_all_works() {
    let (mut state, m) = world();
    let out = m.run(&mut state, "ana", "take", "all except the lamp and rock");
    assert_eq!(text(&out), "brass key: Taken.");
    m.run(&mut state, "ana", "take", "lamp");
    assert_eq!(
        text(&m.run(&mut state, "ana", "drop", "all")),
        "brass key: Dropped.\nbrass lamp: Dropped."
    );
    assert_eq!(
        text(&m.run(&mut state, "ana", "drop", "all")),
        "You aren't carrying anything."
    );
}

#[test]
fn take_all_in_an_empty_room() {
    let (mut state, m) = world();
    m.run(&mut state, "ana", "e", "");
    assert_eq!(
        text(&m.run(&mut state, "ana", "take", "all")),
        "There is nothing here to take."
    );
}

#[test]
fn travel_walks_a_known_route_to_a_visited_place() {
    let (mut state, m) = world();
    m.run(&mut state, "ana", "e", ""); // ledge
    m.run(&mut state, "ana", "w", ""); // back to the mouth
    m.run(&mut state, "ana", "take", "lamp");
    m.run(&mut state, "ana", "light", "lamp");
    m.run(&mut state, "ana", "n", ""); // hall
    let out = m.run(&mut state, "ana", "travel", "ledge");
    assert!(
        text(&out).starts_with("You go south, then east.\n\nLedge"),
        "{}",
        text(&out)
    );
    assert_eq!(state.get("/players/ana/location"), Some(&json!("ledge")));
}

#[test]
fn travel_only_knows_places_you_have_been() {
    let (mut state, m) = world();
    assert_eq!(
        text(&m.run(&mut state, "ana", "travel", "hall")),
        "You haven't been anywhere called hall."
    );
    assert_eq!(
        text(&m.run(&mut state, "ana", "travel", "cave mouth")),
        "You are already there."
    );
    assert_eq!(
        text(&m.run(&mut state, "ana", "travel", "")),
        "Travel where? You can go to places you have visited."
    );
}

#[test]
fn a_refusal_in_the_middle_of_take_all_keeps_the_items_before_it() {
    let (mut state, m) = world();
    // "brass key" sorts before "zinc anvil", which can't be moved.
    state
        .set(
            "/world/items/anvil",
            json!({ "name": "zinc anvil", "portable": false }),
        )
        .unwrap();
    state
        .set(
            "/world/rooms/cave_mouth/items",
            json!(["brass_key", "anvil"]),
        )
        .unwrap();
    let before = state.to_json();
    let out = m.run(&mut state, "ana", "take", "all");
    assert_eq!(
        text(&out),
        "brass key: Taken.\nzinc anvil: The zinc anvil won't budge."
    );
    assert_eq!(
        state.get("/players/ana/inventory"),
        Some(&json!(["brass_key"]))
    );
    let CommandResult::Done { changes, .. } = out else {
        panic!()
    };
    for change in changes.iter().rev() {
        state.revert(change).unwrap();
    }
    assert_eq!(state.to_json(), before, "the whole take-all undoes as one");
}

#[test]
fn exits_lists_the_ways_out_in_words() {
    let (mut state, m) = world();
    assert_eq!(
        text(&m.run(&mut state, "ana", "exits", "")),
        "You can go north, into the dark hall; or east (Ledge)."
    );
    m.run(&mut state, "ana", "go", "e");
    assert_eq!(
        text(&m.run(&mut state, "ana", "exits", "")),
        "You can go west (Cave mouth)."
    );
}

#[test]
fn descriptions_that_promise_a_missing_way_are_warned_about() {
    let world = serde_json::json!({
        "rooms": {
            "hall": {
                "desc": "To the north, a door. Northwest lies nothing. Sunlight falls eastward.",
                "exits": { "n": "yard" },
                "ways": { "west": "through a crack" }
            },
            "yard": { "desc": "Open sky. Southern winds.", "exits": { "south": "hall" } }
        }
    });
    let warnings = talecraft_core::world::warnings(&world);
    assert_eq!(
        warnings,
        vec![
            "room `hall` mentions `northwest` but has no northwest exit".to_owned(),
            "room `hall` has `ways` text for `west`, which is not one of its exits".to_owned(),
        ],
        "whole words only: `eastward` and `Southern` don't count"
    );
}

/// Exits named after places, the way people say them.
const BRIDGE: &str = "---\ndata:\n  start: head\n  rooms:\n    head:\n      name: Bridge head\n      exits: { field: field, bridge: far, trail: trail, down: cave }\n      ways:\n        field: to the field of stones\n        bridge: towards the bridge, where the philosopher stands\n        down: through a narrow cut\n    field: { name: Cairn Field, exits: { back: head } }\n    far: { name: Harrowmere Gate, exits: { bridge: head } }\n    trail: { name: Switchback Trail, exits: { up: head } }\n    cave: { name: Sparrow Cave, exits: { up: head } }\n---\n";

fn bridge() -> (State, Mechanics) {
    let doc = Doc::parse("map.md", BRIDGE)
        .unwrap_or_else(|e| panic!("{e}"))
        .0;
    let mut state = State::seed(&[doc]).unwrap_or_else(|e| panic!("{e:?}"));
    start_player(&mut state, "ana").unwrap_or_else(|e| panic!("{e}"));
    (state, rules())
}

#[test]
fn exits_can_be_named_after_places() {
    let (mut state, m) = bridge();
    assert_eq!(
        text(&m.run(&mut state, "ana", "exits", "")),
        "You can go down, through a narrow cut; towards the bridge, where the philosopher \
         stands; to the field of stones; or to the trail."
    );
    for (typed, room) in [
        ("to the field", "Cairn Field"),
        ("field of stones", "Cairn Field"),
        ("towards the bridge", "Harrowmere Gate"),
        ("harrowmere", "Harrowmere Gate"),
        ("trail", "Switchback Trail"),
        ("through the narrow cut", "Sparrow Cave"),
        ("d", "Sparrow Cave"),
    ] {
        let (mut state, m) = bridge();
        let out = m.run(&mut state, "ana", "go", typed);
        assert!(text(&out).starts_with(room), "/go {typed}: {}", text(&out));
    }
    let out = m.run(&mut state, "ana", "go", "to the moon");
    assert!(text(&out).starts_with("You can't go there from here. You can go down"));
    let out = m.run(&mut state, "ana", "go", "north");
    assert!(text(&out).starts_with("You can't go that way. You can go down"));
}

#[test]
fn places_work_for_compass_exits_too() {
    let (mut state, m) = world();
    assert!(text(&m.run(&mut state, "ana", "go", "to the ledge")).starts_with("Ledge"));
    let names = m.candidates(&state, "ana", "go");
    assert_eq!(names, vec![("west".to_owned(), "Cave mouth".to_owned())]);
}

/// Refuses to let anyone go east.
struct Guard;

impl talecraft_core::world::CommandHooks for Guard {
    fn before(
        &self,
        ctx: &mut talecraft_core::world::Ctx<'_>,
        command: &str,
        args: &str,
    ) -> Option<CommandResult> {
        (command == "go" && args == "east").then(|| ctx.fail("Not this way."))
    }
    fn after(
        &self,
        _: &mut talecraft_core::world::Ctx<'_>,
        _: &str,
        _: &str,
        text: String,
    ) -> String {
        text
    }
}

#[test]
fn a_guarded_way_is_guarded_however_you_take_it() {
    let (mut state, _) = world();
    let m = rules().hook(Box::new(Guard));
    state
        .set(
            "/players/ana/visited",
            serde_json::json!(["ledge", "hall", "cave_mouth"]),
        )
        .unwrap();
    for (command, args) in [
        ("go", "east"),
        ("go", "e"),
        ("e", ""),
        ("go", "to the ledge"),
        ("travel", "ledge"),
    ] {
        let out = m.run(&mut state, "ana", command, args);
        assert!(
            text(&out).ends_with("Not this way."),
            "/{command} {args}: {}",
            text(&out)
        );
        assert_eq!(state.get("/players/ana/location").unwrap(), "cave_mouth");
    }
    // Halfway through a journey, you get as far as the guard.
    m.run(&mut state, "ana", "go", "north");
    let out = m.run(&mut state, "ana", "travel", "ledge");
    let t = text(&out);
    assert!(
        t.starts_with("You go south.") && t.ends_with("Not this way."),
        "{t}"
    );
    assert_eq!(state.get("/players/ana/location").unwrap(), "cave_mouth");
}

#[test]
fn the_dark_keeps_its_ways_out_to_itself() {
    let (mut state, m) = world();
    m.run(&mut state, "ana", "go", "north");
    assert_eq!(
        text(&m.run(&mut state, "ana", "go", "east")),
        "You can't go that way."
    );
}

#[test]
fn broken_worlds_are_warned_about() {
    let world = serde_json::json!({
        "start": "hall",
        "rooms": {
            "hall": { "name": "Hall", "exits": { "north": "nowhere" }, "items": ["ghost", "lamp"], "drak": true },
            "lost": { "name": "Lost", "exits": { "south": "hall" }, "mood": "grim" }
        },
        "items": { "lamp": { "nmae": "lamp", "price": 3 }, "spare": { "name": "spare key" } }
    });
    assert_eq!(
        talecraft_core::world::warnings(&world),
        vec![
            "item `lamp` has a field `nmae`: did you mean `name`?",
            "room `hall` has a field `drak`: did you mean `dark`?",
            "room `hall` exit `north` leads to `nowhere`, which is not a room",
            "room `hall` holds `ghost`, which is not described under `items`",
        ],
        "fields of a scenario's own (`mood`, `price`) are fine"
    );
    assert_eq!(
        talecraft_core::world::loose_ends(&world),
        vec!["no way leads to room `lost`", "item `spare` is in no room"]
    );
}
