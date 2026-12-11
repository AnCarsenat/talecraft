//! Scenario folder discovery (SPEC §5): what each file in a scenario folder becomes.

use std::fs;
use std::path::Path;

use talecraft_core::doc::DocKind;
use talecraft_core::scenario::{Rating, Scenario, ScenarioError};
use tempfile::TempDir;

fn doc_paths(s: &Scenario) -> Vec<&str> {
    s.docs.iter().map(|d| d.path.as_str()).collect()
}

// Helpers panic with context instead of unwrapping: clippy's `allow-unwrap-in-tests`
// only covers `#[test]` functions, not helpers.

fn write(root: &Path, rel: &str, contents: &str) {
    let path = root.join(rel);
    let result = match path.parent() {
        Some(parent) => fs::create_dir_all(parent).and_then(|()| fs::write(&path, contents)),
        None => fs::write(&path, contents),
    };
    if let Err(e) = result {
        panic!("could not write {}: {e}", path.display());
    }
}

fn scenario_dir(name: &str) -> (TempDir, std::path::PathBuf) {
    let tmp = TempDir::new().unwrap_or_else(|e| panic!("no temp dir: {e}"));
    let dir = tmp.path().join(name);
    if let Err(e) = fs::create_dir(&dir) {
        panic!("could not create {}: {e}", dir.display());
    }
    (tmp, dir)
}

#[test]
fn classifies_files_by_type() {
    let (_tmp, dir) = scenario_dir("night-heist");
    write(&dir, "story.md", "# Story");
    write(&dir, "characters/vex.md", "# Vex");
    write(&dir, "scripts/lockpick.lua", "-- lua");
    write(&dir, "tests/main.walk", "> /take lamp");
    write(&dir, "cover.webp", "img");
    write(&dir, "assets/vault.webp", "img");
    write(&dir, "assets/alarm.ogg", "snd");
    write(
        &dir,
        "scenario.toml",
        "[scenario]\ntitle = \"Night Heist\"\n",
    );

    let s = Scenario::discover(&dir).unwrap();

    assert_eq!(doc_paths(&s), vec!["characters/vex.md", "story.md"]);
    assert_eq!(s.scripts, vec!["scripts/lockpick.lua"]);
    assert_eq!(s.walkthroughs, vec!["tests/main.walk"]);
    assert_eq!(s.cover.as_deref(), Some("cover.webp"));
    let assets: Vec<_> = s.assets.iter().map(|a| a.path.as_str()).collect();
    assert_eq!(assets, vec!["assets/alarm.ogg", "assets/vault.webp"]);
    assert_eq!(s.title(), "Night Heist");
}

#[test]
fn a_single_markdown_file_is_a_scenario() {
    let (_tmp, dir) = scenario_dir("hello-cave");
    write(&dir, "story.md", "You wake in a cave.");

    let s = Scenario::discover(&dir).unwrap();

    assert_eq!(doc_paths(&s), vec!["story.md"]);
    assert!(s.manifest.is_none());
    assert_eq!(s.title(), "hello-cave", "title defaults to the folder name");
}

#[test]
fn cover_only_counts_at_the_root() {
    let (_tmp, dir) = scenario_dir("s");
    write(&dir, "story.md", "x");
    write(&dir, "art/cover.png", "img");

    let s = Scenario::discover(&dir).unwrap();

    assert!(s.cover.is_none());
    assert_eq!(s.assets[0].path, "art/cover.png");
}

#[test]
fn skips_dot_and_underscore_names_and_talecraftignore() {
    let (_tmp, dir) = scenario_dir("s");
    write(&dir, "story.md", "x");
    write(&dir, ".git/config", "x");
    write(&dir, ".notes.md", "x");
    write(&dir, "_drafts/old.md", "x");
    write(&dir, "_scratch.lua", "x");
    write(&dir, "assets/huge.psd", "x");
    write(&dir, "assets/keep.png", "x");
    write(&dir, ".talecraftignore", "*.psd\n");

    let s = Scenario::discover(&dir).unwrap();

    assert_eq!(doc_paths(&s), vec!["story.md"]);
    assert!(s.scripts.is_empty());
    let assets: Vec<_> = s.assets.iter().map(|a| a.path.as_str()).collect();
    assert_eq!(assets, vec!["assets/keep.png"]);
}

#[test]
fn assets_record_mime_type_and_size() {
    let (_tmp, dir) = scenario_dir("s");
    write(&dir, "assets/vault.png", "12345");
    write(&dir, "data/loot.csv", "a,b");
    write(&dir, "blob.zzunknown", "?");

    let s = Scenario::discover(&dir).unwrap();
    let find = |p: &str| s.assets.iter().find(|a| a.path == p).unwrap();

    assert_eq!(find("assets/vault.png").mime, "image/png");
    assert_eq!(find("assets/vault.png").size, 5);
    assert_eq!(find("data/loot.csv").mime, "text/csv");
    assert_eq!(find("blob.zzunknown").mime, "application/octet-stream");
}

#[test]
fn manifest_fields_are_parsed() {
    let (_tmp, dir) = scenario_dir("s");
    write(&dir, "story.md", "x");
    write(
        &dir,
        "scenario.toml",
        r#"
[scenario]
title = "Night Heist"
summary = "Rob the Duke's vault before dawn."
tags = ["heist", "stealth"]
length = "1-2h"
rating = "teen"
extends = ["../base-fantasy"]

[play]
view = "private"
"#,
    );

    let s = Scenario::discover(&dir).unwrap();
    let meta = &s.manifest.as_ref().unwrap().scenario;

    assert_eq!(
        meta.summary.as_deref(),
        Some("Rob the Duke's vault before dawn.")
    );
    assert_eq!(meta.tags, vec!["heist", "stealth"]);
    assert_eq!(meta.rating, Some(Rating::Teen));
    assert_eq!(meta.extends, vec!["../base-fantasy"]);
    assert!(
        s.warnings.is_empty(),
        "known sections give no warning: {:?}",
        s.warnings
    );
}

#[test]
fn invalid_manifest_reports_file_line_and_column() {
    let (_tmp, dir) = scenario_dir("s");
    write(
        &dir,
        "scenario.toml",
        "[scenario]\ntitle = \"ok\"\nrating = 5\n",
    );

    let err = Scenario::discover(&dir).unwrap_err();

    match &err {
        ScenarioError::Manifest { line, column, .. } => {
            assert_eq!(*line, 3);
            assert_eq!(*column, 10);
        }
        other => panic!("expected a manifest error, got {other:?}"),
    }
    let msg = err.to_string();
    assert!(
        msg.starts_with("scenario.toml:3:10: "),
        "message was: {msg}"
    );
}

#[test]
fn unknown_manifest_fields_are_errors_and_unknown_sections_are_warnings() {
    let (_tmp, dir) = scenario_dir("s");
    write(&dir, "story.md", "x");
    write(&dir, "scenario.toml", "[scenario]\ntitel = \"typo\"\n");
    assert!(matches!(
        Scenario::discover(&dir),
        Err(ScenarioError::Manifest { .. })
    ));

    write(&dir, "scenario.toml", "[weather]\nrain = true\n");
    let s = Scenario::discover(&dir).unwrap();
    assert_eq!(s.warnings.len(), 1);
    assert!(s.warnings[0].contains("weather"), "{:?}", s.warnings);
}

#[test]
fn missing_or_non_directory_paths_are_errors() {
    let tmp = TempDir::new().unwrap();
    assert!(matches!(
        Scenario::discover(tmp.path().join("nope")),
        Err(ScenarioError::NotFound(_))
    ));
    let file = tmp.path().join("file.md");
    fs::write(&file, "x").unwrap();
    assert!(matches!(
        Scenario::discover(&file),
        Err(ScenarioError::NotADirectory(_))
    ));
}

#[cfg(unix)]
#[test]
fn symlinks_are_never_followed() {
    let (tmp, dir) = scenario_dir("s");
    write(&dir, "story.md", "x");
    let outside = tmp.path().join("secret.md");
    fs::write(&outside, "do not read").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("linked.md")).unwrap();
    std::os::unix::fs::symlink(tmp.path(), dir.join("escape")).unwrap();

    let s = Scenario::discover(&dir).unwrap();

    assert_eq!(doc_paths(&s), vec!["story.md"]);
    assert!(s.assets.is_empty());
    assert_eq!(s.warnings.len(), 2, "{:?}", s.warnings);
    assert!(s.warnings.iter().all(|w| w.contains("symlink")));
}

#[test]
fn an_empty_folder_warns_that_there_is_nothing_to_play() {
    let (_tmp, dir) = scenario_dir("empty");
    let s = Scenario::discover(&dir).unwrap();
    assert!(s.warnings.iter().any(|w| w.contains("no markdown docs")));
}

#[test]
fn docs_are_parsed_with_their_frontmatter() {
    let (_tmp, dir) = scenario_dir("s");
    write(&dir, "map.md", "---\nkind: map\n---\n# The cave\n");
    write(&dir, "characters/vex.md", "# Vex\n");

    let s = Scenario::discover(&dir).unwrap();

    assert_eq!(s.docs[0].path, "characters/vex.md");
    assert_eq!(s.docs[0].kind, DocKind::Character);
    assert_eq!(s.docs[1].title, "The cave");
    assert!(s.errors.is_empty(), "{:?}", s.errors);
}

#[test]
fn a_broken_doc_is_an_error_but_the_other_docs_still_load() {
    let (_tmp, dir) = scenario_dir("s");
    write(&dir, "story.md", "# Story\n");
    write(&dir, "map.md", "---\nkindd: map\n---\n");
    write(&dir, "vex.md", "---\nload: always\nkeys: [vex]\n---\n");

    let s = Scenario::discover(&dir).unwrap();

    assert_eq!(doc_paths(&s), vec!["story.md", "vex.md"]);
    assert_eq!(s.errors.len(), 1, "{:?}", s.errors);
    assert!(s.errors[0].starts_with("map.md:2:1: "), "{:?}", s.errors);
    assert!(
        s.warnings.iter().any(|w| w.starts_with("vex.md:3: ")),
        "doc warnings are collected: {:?}",
        s.warnings
    );
}

#[test]
fn a_doc_that_is_not_utf8_is_an_error() {
    let (_tmp, dir) = scenario_dir("s");
    write(&dir, "story.md", "ok");
    fs::write(dir.join("bad.md"), [0xff, 0xfe, 0x00]).unwrap();

    let s = Scenario::discover(&dir).unwrap();

    assert_eq!(s.errors.len(), 1, "{:?}", s.errors);
    assert!(
        s.errors[0].contains("bad.md") && s.errors[0].contains("UTF-8"),
        "{:?}",
        s.errors
    );
}
