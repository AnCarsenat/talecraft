//! End-to-end tests for the `talecraft` binary.

use std::fs;
use std::process::Command;

use tempfile::TempDir;

fn talecraft() -> Command {
    Command::new(env!("CARGO_BIN_EXE_talecraft"))
}

#[test]
fn version_prints_name_and_workspace_version() {
    let out = talecraft().arg("--version").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        stdout.trim(),
        format!("talecraft {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn help_mentions_the_project() {
    let out = talecraft().arg("--help").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("text adventure"), "help was: {stdout}");
}

#[test]
fn check_reports_a_valid_scenario_and_exits_zero() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("lamp-and-key");
    fs::create_dir_all(dir.join("scripts")).unwrap();
    fs::write(dir.join("story.md"), "You wake in a cave.").unwrap();
    fs::write(dir.join("map.md"), "# Map").unwrap();
    fs::write(dir.join("scripts/dark.lua"), "-- dark rooms").unwrap();
    fs::write(dir.join("cave.webp"), "img").unwrap();

    let out = talecraft().arg("check").arg(&dir).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert!(out.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("lamp-and-key"), "{stdout}");
    assert!(stdout.contains("docs (2)"), "{stdout}");
    assert!(
        stdout.contains("map.md  map (guessed)  \"Map\""),
        "{stdout}"
    );
    assert!(stdout.contains("scripts (1)"), "{stdout}");
    assert!(stdout.contains("cave.webp  image/webp"), "{stdout}");
    assert!(stdout.lines().last().unwrap().starts_with("ok"), "{stdout}");
}

#[test]
fn check_prints_warnings_but_still_succeeds() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("notes.txt"), "no docs here").unwrap();

    let out = talecraft().arg("check").arg(tmp.path()).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert!(out.status.success());
    assert!(stdout.contains("warning: no markdown docs"), "{stdout}");
}

#[test]
fn check_fails_with_location_on_a_broken_manifest() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("story.md"), "x").unwrap();
    fs::write(tmp.path().join("scenario.toml"), "[scenario]\nrating = 5\n").unwrap();

    let out = talecraft().arg("check").arg(tmp.path()).output().unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();

    assert_eq!(out.status.code(), Some(1));
    assert!(stderr.contains("scenario.toml:2:10:"), "{stderr}");
}

#[test]
fn check_fails_on_a_missing_folder() {
    let out = talecraft()
        .args(["check", "/definitely/not/here"])
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();

    assert_eq!(out.status.code(), Some(1));
    assert!(stderr.contains("no such folder"), "{stderr}");
}

#[test]
fn check_fails_with_location_on_a_broken_doc_and_reports_the_rest() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("story.md"), "# Story").unwrap();
    fs::write(tmp.path().join("map.md"), "---\nkind: mapp\n---\n").unwrap();

    let out = talecraft().arg("check").arg(tmp.path()).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert_eq!(out.status.code(), Some(1));
    assert!(stdout.contains("error: map.md:2:7: "), "{stdout}");
    assert!(
        stdout.contains("story.md  lore (guessed)  \"Story\""),
        "{stdout}"
    );
    assert!(
        stdout
            .lines()
            .last()
            .unwrap()
            .starts_with("FAILED: 1 error"),
        "{stdout}"
    );
}
