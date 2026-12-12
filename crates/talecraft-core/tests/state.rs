//! The world state store: JSON-tree state, reversible changes, seeding from docs.

use serde_json::json;
use talecraft_core::doc::Doc;
use talecraft_core::state::{State, StateError};

fn doc(path: &str, text: &str) -> Doc {
    match Doc::parse(path, text) {
        Ok((doc, _)) => doc,
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn a_new_state_has_world_and_players() {
    let s = State::new();
    assert_eq!(s.to_json(), json!({ "world": {}, "players": {} }));
}

#[test]
fn set_creates_missing_parents_and_get_reads_back() {
    let mut s = State::new();
    s.set("/world/rooms/hall/dark", json!(true)).unwrap();

    assert_eq!(s.get("/world/rooms/hall/dark"), Some(&json!(true)));
    assert_eq!(s.get("/world/rooms/hall"), Some(&json!({ "dark": true })));
    assert_eq!(s.get("/world/rooms/cellar"), None);
}

#[test]
fn set_never_overwrites_a_non_object_parent() {
    let mut s = State::new();
    s.set("/world/gold", json!(5)).unwrap();

    let err = s.set("/world/gold/coins", json!(1)).unwrap_err();
    assert!(matches!(err, StateError::NotAnObject { .. }), "{err}");
    assert_eq!(
        s.get("/world/gold"),
        Some(&json!(5)),
        "state unchanged after an error"
    );
}

#[test]
fn root_and_top_level_containers_are_protected() {
    let mut s = State::new();
    assert!(matches!(s.set("", json!(1)), Err(StateError::Protected(_))));
    assert!(matches!(
        s.set("/world", json!(1)),
        Err(StateError::Protected(_))
    ));
    assert!(matches!(
        s.remove("/players"),
        Err(StateError::Protected(_))
    ));
    assert!(matches!(
        s.set("/session/x", json!(1)),
        Err(StateError::Protected(_))
    ));
}

#[test]
fn paths_must_be_json_pointers() {
    let mut s = State::new();
    assert!(matches!(
        s.set("world.gold", json!(1)),
        Err(StateError::BadPath(_))
    ));
}

#[test]
fn json_pointer_escapes_work_in_keys() {
    let mut s = State::new();
    s.set("/world/notes/a~1b~0c", json!("slash and tilde"))
        .unwrap();
    assert_eq!(
        s.to_json()["world"]["notes"]["a/b~c"],
        json!("slash and tilde")
    );
}

#[test]
fn every_change_reverts_exactly() {
    let mut s = State::new();
    s.set("/world/rooms/hall/items", json!(["key"])).unwrap();
    let original = s.to_json();

    let changes = vec![
        s.set("/world/rooms/hall/items", json!([])).unwrap(),
        s.set("/players/ana/inventory/items", json!(["key"]))
            .unwrap(),
        s.remove("/world/rooms/hall").unwrap(),
        s.set("/world/flags/escaped", json!(true)).unwrap(),
    ];
    let after = s.to_json();

    for change in changes.iter().rev() {
        s.revert(change).unwrap();
    }
    assert_eq!(
        s.to_json(),
        original,
        "undo, in reverse order, restores the start"
    );

    for change in &changes {
        s.apply(change).unwrap();
    }
    assert_eq!(s.to_json(), after, "redo, in order, restores the end");
}

#[test]
fn reverting_a_set_that_created_parents_removes_them() {
    let mut s = State::new();
    let change = s.set("/world/rooms/hall/dark", json!(true)).unwrap();
    s.revert(&change).unwrap();
    assert_eq!(s.to_json(), json!({ "world": {}, "players": {} }));
}

#[test]
fn removing_a_missing_path_is_an_error() {
    let mut s = State::new();
    assert!(matches!(
        s.remove("/world/nope"),
        Err(StateError::Missing(_))
    ));
}

#[test]
fn snapshots_round_trip_through_json() {
    let mut s = State::new();
    s.set("/world/rooms/hall/dark", json!(true)).unwrap();
    s.set("/players/ana/hp", json!(10)).unwrap();

    let text = serde_json::to_string(&s).unwrap();
    let back: State = serde_json::from_str(&text).unwrap();

    assert_eq!(back, s);
}

#[test]
fn seeding_merges_doc_data_into_the_world() {
    let docs = vec![
        doc(
            "map.md",
            "---\ndata:\n  rooms:\n    hall: { exits: { s: mouth }, dark: true }\n    mouth: { exits: { n: hall }, items: [lamp] }\n---\n",
        ),
        doc(
            "hall.md",
            "---\ndata:\n  rooms:\n    hall: { desc: \"Pitch black.\" }\n---\n",
        ),
        doc(
            "items.md",
            "---\ndata:\n  items:\n    lamp: { light: true }\n---\n",
        ),
        doc("story.md", "No data here."),
    ];

    let s = State::seed(&docs).unwrap();

    assert_eq!(
        s.get("/world/rooms/hall"),
        Some(&json!({ "exits": { "s": "mouth" }, "dark": true, "desc": "Pitch black." }))
    );
    assert_eq!(s.get("/world/items/lamp/light"), Some(&json!(true)));
}

#[test]
fn seeding_clashes_name_the_path_and_both_docs() {
    let docs = vec![
        doc(
            "map.md",
            "---\ndata:\n  rooms:\n    hall: { dark: true }\n---\n",
        ),
        doc(
            "lore/hall.md",
            "---\ndata:\n  rooms:\n    hall: { dark: false }\n---\n",
        ),
        doc("a.md", "---\ndata:\n  gold: 5\n---\n"),
        doc("b.md", "---\ndata:\n  gold: { coins: 5 }\n---\n"),
    ];

    let errors = State::seed(&docs).unwrap_err();

    assert_eq!(errors.len(), 2, "every clash is reported: {errors:?}");
    let first = errors[0].to_string();
    assert!(first.contains("/world/rooms/hall/dark"), "{first}");
    assert!(
        first.contains("map.md") && first.contains("lore/hall.md"),
        "{first}"
    );
    let second = errors[1].to_string();
    assert!(
        second.contains("/world/gold") && second.contains("a.md") && second.contains("b.md"),
        "{second}"
    );
}

#[test]
fn identical_values_from_two_docs_are_not_a_clash() {
    let docs = vec![
        doc(
            "map.md",
            "---\ndata:\n  rooms:\n    hall: { dark: true }\n---\n",
        ),
        doc(
            "hall.md",
            "---\ndata:\n  rooms:\n    hall: { dark: true }\n---\n",
        ),
    ];
    assert!(State::seed(&docs).is_ok());
}

#[test]
fn doc_data_must_be_a_map() {
    let docs = vec![doc("list.md", "---\ndata: [1, 2]\n---\n")];
    let errors = State::seed(&docs).unwrap_err();
    assert!(errors[0].to_string().contains("list.md"), "{:?}", errors);
}
