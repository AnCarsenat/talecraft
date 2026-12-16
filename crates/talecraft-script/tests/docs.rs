//! docs/SCRIPTING.md does what it says: every script in it loads, and every recipe is
//! played by its walkthrough.

use talecraft_core::doc::Doc;
use talecraft_core::game::{Game, Reply};
use talecraft_core::live::ScriptHost as _;
use talecraft_core::state::State;
use talecraft_core::walk::{Walkthrough, run_game};
use talecraft_script::{LuaHost, rules};

const DOC: &str = include_str!("../../../docs/SCRIPTING.md");

/// The fenced blocks of a language in a part of the doc, without their indentation.
fn blocks(text: &str, language: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut open: Option<(&str, usize, String)> = None;
    for line in text.lines() {
        let indent = line.len() - line.trim_start().len();
        let fence = line.trim().strip_prefix("```");
        match (&mut open, fence) {
            (None, Some(tag)) => open = Some((tag, indent, String::new())),
            (None, None) => {}
            (Some((tag, _, block)), Some("")) => {
                if *tag == language {
                    found.push(std::mem::take(block));
                }
                open = None;
            }
            (Some((_, indent, block)), _) => {
                block.push_str(line.get(*indent..).unwrap_or(""));
                block.push('\n');
            }
        }
    }
    found
}

#[test]
fn every_script_loads() {
    let scripts = blocks(DOC, "lua");
    assert!(scripts.len() >= 9, "found {}", scripts.len());
    for source in scripts {
        let mut files = rules::files();
        files.push(("scripts/z.lua".to_owned(), source.clone()));
        let (_, errors) = LuaHost.load(files);
        assert!(errors.is_empty(), "{errors:?}\n{source}");
    }
}

#[test]
fn every_recipe_plays() {
    let recipes = DOC.split_once("\n## Recipes").unwrap().1;
    let recipes = recipes.split("\n## ").next().unwrap();
    let mut played = 0;
    for recipe in recipes.split("\n### ").skip(1) {
        let title = recipe.lines().next().unwrap();
        let part = |language: &str| blocks(recipe, language).concat();
        let data: String = part("yaml").lines().map(|l| format!("  {l}\n")).collect();
        let doc = Doc::parse("map.md", &format!("---\ndata:\n{data}---\n"));
        let (doc, _) = doc.unwrap_or_else(|e| panic!("{title}: {e}"));
        let state = State::seed(&[doc]).unwrap_or_else(|e| panic!("{title}: {e:?}"));
        let world = state.get("/world").unwrap();
        assert!(talecraft_core::world::warnings(world).is_empty(), "{title}");

        let mut files = rules::files();
        files.push(("scripts/recipe.lua".to_owned(), part("lua")));
        let game = Game::with_scripts(state, Box::new(LuaHost), files);
        let walk = Walkthrough::parse(title, &part("walk")).unwrap();
        let report = run_game(&walk, game);
        assert!(
            report.failures.is_empty(),
            "{title}: {:#?}",
            report.failures
        );
        assert!(
            report.steps > 0 && report.checks > 0,
            "{title} has no walkthrough"
        );
        played += 1;
    }
    assert!(played >= 8, "only {played} recipes");
}

#[test]
fn what_it_says_about_the_state_and_dice_is_true() {
    let source = r#"
      tc.command { name = "outside", run = function(ctx) ctx.set("/meta/x", 1) end }
      tc.command { name = "copy", run = function(ctx) ctx.get("/world/flags").a = 9; return tostring(ctx.get("/world/flags").a) end }
      tc.command { name = "first", run = function(ctx) return ctx.get("/world/flags/list/0") end }
      tc.command { name = "dice", run = function(ctx) return "" .. ctx.roll("1d1000") end }
      tc.command { name = "has_print", run = function() return tostring(print) .. tostring(io) .. tostring(os) end }
    "#;
    let data = "---\ndata:\n  flags: { a: 1, list: [one, two] }\n---\n";
    let doc = Doc::parse("a.md", data).unwrap().0;
    let state = State::seed(&[doc]).unwrap();
    let files = vec![("a.lua".to_owned(), source.to_owned())];
    let mut game = Game::with_scripts(state, Box::new(LuaHost), files);
    game.join("player").unwrap();
    let mut say = |line: &str| match game.submit("player", line) {
        Reply::Text(text) => text,
        other => format!("{other:?}"),
    };
    assert_eq!(say("/copy"), "1", "get gives a copy");
    assert_eq!(say("/first"), "one", "lists count from 0");
    assert_eq!(say("/has_print"), "nilnilnil");
    let rolled = say("/dice");
    say("/undo");
    assert_eq!(say("/dice"), rolled, "an undone roll comes out the same");
    assert!(
        say("/outside").contains("script error"),
        "other paths are refused"
    );
}

const GUIDE: &str = include_str!("../../../docs/HOW-IT-WORKS.md");

#[test]
fn the_guides_example_world_plays_its_walkthrough() {
    let examples = blocks(GUIDE, "markdown");
    let docs: Vec<Doc> = examples
        .iter()
        .map(|text| {
            Doc::parse("example.md", text)
                .unwrap_or_else(|e| panic!("{e}\n{text}"))
                .0
        })
        .collect();
    let world = docs.iter().find(|doc| doc.data.is_some()).unwrap();
    let state = State::seed(std::slice::from_ref(world)).unwrap();
    let facts = state.get("/world").unwrap();
    assert!(talecraft_core::world::warnings(facts).is_empty());
    assert!(talecraft_core::world::loose_ends(facts).is_empty());

    let walks = blocks(GUIDE, "");
    let walk = walks
        .iter()
        .find(|text| text.contains("solution.walk"))
        .unwrap();
    let game = Game::with_scripts(state, Box::new(LuaHost), rules::files());
    let report = run_game(&Walkthrough::parse("guide", walk).unwrap(), game);
    assert!(report.failures.is_empty(), "{:#?}", report.failures);
    assert_eq!(report.checks, 3);
}

/// Every `[text](#heading)` and `[text](FILE.md)` in the guides leads somewhere.
#[test]
fn links_in_the_guides_work() {
    for (name, text) in [("SCRIPTING", DOC), ("HOW-IT-WORKS", GUIDE)] {
        let anchors: Vec<String> = text
            .lines()
            .filter(|line| line.starts_with('#'))
            .map(|line| {
                let title = line.trim_start_matches('#').trim().to_lowercase();
                title
                    .chars()
                    .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
                    .map(|c| if c == ' ' { '-' } else { c })
                    .collect()
            })
            .collect();
        for link in text
            .split("](")
            .skip(1)
            .filter_map(|rest| rest.split(')').next())
        {
            match link.strip_prefix('#') {
                Some(anchor) => assert!(anchors.iter().any(|a| a == anchor), "{name}: #{anchor}"),
                None => {
                    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../docs")
                        .join(link);
                    assert!(file.is_file(), "{name}: {link}");
                }
            }
        }
    }
}
