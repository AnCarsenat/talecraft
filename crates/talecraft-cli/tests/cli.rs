//! End-to-end tests for the `talecraft` binary.

use std::process::Command;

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
