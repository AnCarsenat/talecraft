//! Markdown docs and their frontmatter (SPEC §5.1).

use serde_json::json;
use talecraft_core::doc::{Audience, Doc, DocKind, Load};

fn parse(path: &str, text: &str) -> Doc {
    match Doc::parse(path, text) {
        Ok((doc, _warnings)) => doc,
        Err(e) => panic!("expected {path} to parse, got: {e}"),
    }
}

#[test]
fn no_frontmatter_means_defaults_and_the_whole_file_is_the_body() {
    let doc = parse("story.md", "You wake in a lighthouse.\n");

    assert_eq!(doc.kind, DocKind::Lore);
    assert!(doc.kind_guessed);
    assert_eq!(doc.audience, Audience::Ai);
    assert_eq!(doc.load, Load::Auto);
    assert_eq!(doc.body, "You wake in a lighthouse.\n");
    assert_eq!(doc.title, "story", "no heading: the title is the file stem");
}

#[test]
fn frontmatter_fields_are_read() {
    let doc = parse(
        "characters/vex.md",
        "---\nkind: character\naudience: both\nload: when\nwhen: \"flags.met_vex\"\nfor: [narrator, vex]\npriority: 10\ndata:\n  npc: { id: vex, trust: 0 }\n---\n# Vex\nA smuggler.\n",
    );

    assert_eq!(doc.kind, DocKind::Character);
    assert!(!doc.kind_guessed);
    assert_eq!(doc.audience, Audience::Both);
    assert_eq!(doc.load, Load::When);
    assert_eq!(doc.when.as_deref(), Some("flags.met_vex"));
    assert_eq!(doc.for_agents, vec!["narrator", "vex"]);
    assert_eq!(doc.priority, 10);
    assert_eq!(
        doc.data,
        Some(json!({ "npc": { "id": "vex", "trust": 0 } }))
    );
    assert_eq!(doc.title, "Vex");
    assert_eq!(doc.body, "# Vex\nA smuggler.\n");
    assert_eq!(doc.body_line, 11, "body starts after the closing ---");
}

#[test]
fn kind_is_guessed_from_the_file_name_then_the_folder() {
    let cases = [
        ("map.md", DocKind::Map),
        ("world/items.md", DocKind::Items),
        ("hints.md", DocKind::Hints),
        ("beats.md", DocKind::Beats),
        ("rules.md", DocKind::Rules),
        ("characters/vex.md", DocKind::Character),
        ("npcs/guard.md", DocKind::Character),
        ("agents/director.md", DocKind::Agent),
        ("handouts/letter.md", DocKind::Handout),
        ("ai/narrator-style.md", DocKind::Instructions),
        ("notes/todo.md", DocKind::Notes),
        ("lore/history.md", DocKind::Lore),
        ("characters/map.md", DocKind::Map), // the file name wins over the folder
        ("chapter-one.md", DocKind::Lore),
    ];
    for (path, kind) in cases {
        let doc = parse(path, "x");
        assert_eq!(doc.kind, kind, "{path}");
        assert!(doc.kind_guessed, "{path}");
    }
}

#[test]
fn explicit_kind_wins_over_guessing() {
    let doc = parse("map.md", "---\nkind: lore\n---\nx");
    assert_eq!(doc.kind, DocKind::Lore);
    assert!(!doc.kind_guessed);
}

#[test]
fn handouts_default_to_players() {
    assert_eq!(
        parse("letter.md", "---\nkind: handout\n---\nx").audience,
        Audience::Players
    );
    assert_eq!(
        parse("handouts/map.md", "---\nkind: handout\n---\nx").audience,
        Audience::Players
    );
}

#[test]
fn keys_or_when_imply_their_load_mode() {
    let keyed = parse("vex.md", "---\nkeys: [vex, smuggler]\n---\nx");
    assert_eq!(keyed.load, Load::Keys);
    assert_eq!(keyed.keys, vec!["vex", "smuggler"]);

    let conditional = parse("vault.md", "---\nwhen: \"flags.vault_open\"\n---\nx");
    assert_eq!(conditional.load, Load::When);
}

#[test]
fn load_keys_without_keys_is_an_error() {
    let err = Doc::parse("vex.md", "---\nload: keys\n---\nx").unwrap_err();
    assert!(err.to_string().starts_with("vex.md:2:1: "), "{err}");
    assert!(err.to_string().contains("keys"), "{err}");
}

#[test]
fn load_when_without_when_is_an_error() {
    let err = Doc::parse("v.md", "---\nload: when\n---\nx").unwrap_err();
    assert!(err.to_string().contains("when"), "{err}");
}

#[test]
fn conflicting_load_settings_warn() {
    let (doc, warnings) = Doc::parse("v.md", "---\nload: always\nkeys: [vex]\n---\nx").unwrap();
    assert_eq!(doc.load, Load::Always);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("keys"), "{warnings:?}");
}

#[test]
fn typos_are_errors_with_the_file_line_and_column() {
    // Line 1 is the opening ---, so the YAML's line 2 is the file's line 3.
    let err = Doc::parse("map.md", "---\nkind: map\nkindd: lore\n---\nx").unwrap_err();
    let msg = err.to_string();
    assert!(msg.starts_with("map.md:3:1: "), "{msg}");
    assert!(msg.contains("kindd"), "{msg}");
}

#[test]
fn bad_values_point_at_the_value() {
    let err = Doc::parse("map.md", "---\npriority: high\n---\nx").unwrap_err();
    assert!(err.to_string().starts_with("map.md:2:11: "), "{err}");

    let err = Doc::parse("map.md", "---\nkind: mapp\n---\nx").unwrap_err();
    assert!(err.to_string().starts_with("map.md:2:7: "), "{err}");
}

#[test]
fn unclosed_frontmatter_is_an_error() {
    let err = Doc::parse("map.md", "---\nkind: map\n# The map\n").unwrap_err();
    let msg = err.to_string();
    assert!(msg.starts_with("map.md:1:1: "), "{msg}");
    assert!(msg.contains("closing `---`"), "{msg}");
}

#[test]
fn empty_frontmatter_and_windows_line_endings_work() {
    let doc = parse("a.md", "---\n---\n# Title\n");
    assert_eq!(doc.title, "Title");

    let doc = parse("b.md", "---\r\nkind: map\r\n---\r\n# Map\r\n");
    assert_eq!(doc.kind, DocKind::Map);
    assert_eq!(doc.title, "Map");
}

#[test]
fn a_horizontal_rule_later_in_the_body_is_not_frontmatter() {
    let doc = parse("a.md", "# Title\n\n---\n\nmore\n");
    assert_eq!(doc.kind, DocKind::Lore);
    assert_eq!(doc.title, "Title");
    assert_eq!(doc.body, "# Title\n\n---\n\nmore\n");
}

#[test]
fn agent_docs_accept_agent_fields() {
    let doc = parse(
        "agents/vex.md",
        "---\nkind: agent\nname: vex\ndescription: Plays Vex. Use it for every Vex line.\nprofile: local-small\nspeaks: direct\ntools: [memory.add]\nsees: [story.md]\n---\nYou are Vex.\n",
    );
    let agent = doc.agent.expect("agent fields");
    assert_eq!(agent.name.as_deref(), Some("vex"));
    assert_eq!(agent.profile.as_deref(), Some("local-small"));
    assert_eq!(agent.tools, vec!["memory.add"]);
    assert_eq!(
        agent.description.as_deref(),
        Some("Plays Vex. Use it for every Vex line.")
    );
    assert_eq!(agent.speaks.as_deref(), Some("direct"));
}

#[test]
fn agent_fields_on_other_kinds_are_errors() {
    let err = Doc::parse("story.md", "---\nprofile: local-small\n---\nx").unwrap_err();
    assert!(err.to_string().contains("profile"), "{err}");
}

#[test]
fn description_is_an_agent_only_field() {
    let err = Doc::parse("story.md", "---\ndescription: hi\n---\nx").unwrap_err();
    assert!(err.to_string().contains("description"), "{err}");
}
