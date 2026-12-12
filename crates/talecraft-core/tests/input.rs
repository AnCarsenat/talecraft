//! Input prefixes (SPEC §8) and the cheap say/do rules (SPEC §8.0).

use talecraft_core::input::{Input, SayDo, classify, parse};

fn story(text: &str) -> Input {
    Input::InStory { text: text.into() }
}

#[test]
fn plain_text_is_in_story() {
    assert_eq!(parse("I cower"), story("I cower"));
    assert_eq!(
        parse("  We're not here to fight.  "),
        story("We're not here to fight.")
    );
    assert_eq!(
        parse("take lamp"),
        story("take lamp"),
        "no prefix is never a command"
    );
}

#[test]
fn slash_is_a_command_with_name_and_arguments() {
    assert_eq!(
        parse("/take brass key"),
        Input::Command {
            name: "take".into(),
            args: "brass key".into()
        }
    );
    assert_eq!(
        parse("/Inventory"),
        Input::Command {
            name: "inventory".into(),
            args: "".into()
        }
    );
    assert_eq!(
        parse("/travel   docks "),
        Input::Command {
            name: "travel".into(),
            args: "docks".into()
        }
    );
    assert_eq!(
        parse("/"),
        Input::Command {
            name: "".into(),
            args: "".into()
        }
    );
}

#[test]
fn at_directs_the_main_agent_or_a_named_one() {
    assert_eq!(
        parse("@ make it start raining"),
        Input::Direct {
            agent: None,
            text: "make it start raining".into()
        }
    );
    assert_eq!(
        parse("@director slow the pacing down"),
        Input::Direct {
            agent: Some("director".into()),
            text: "slow the pacing down".into()
        }
    );
    assert_eq!(
        parse("@"),
        Input::Direct {
            agent: None,
            text: "".into()
        }
    );
}

#[test]
fn other_prefixes() {
    assert_eq!(
        parse("? what exits are there"),
        Input::Ask {
            text: "what exits are there".into()
        }
    );
    assert_eq!(
        parse("~ Thunder rolls."),
        Input::Narrate {
            text: "Thunder rolls.".into()
        }
    );
    assert_eq!(
        parse("# brb, pizza"),
        Input::TableChat {
            text: "brb, pizza".into()
        }
    );
}

#[test]
fn backslash_escapes_a_prefix() {
    assert_eq!(parse("\\/shrug, whatever"), story("/shrug, whatever"));
    assert_eq!(parse("\\# not chat"), story("# not chat"));
}

#[test]
fn empty_input() {
    assert_eq!(parse(""), Input::Empty);
    assert_eq!(parse("   \t "), Input::Empty);
}

#[test]
fn a_question_mark_later_in_the_line_is_not_a_prefix() {
    assert_eq!(parse("who's there?"), story("who's there?"));
}

#[test]
fn quoted_text_is_said() {
    assert_eq!(classify("\"Get down!\"", "The guard turns."), SayDo::Say);
    assert_eq!(classify("“We come in peace.”", ""), SayDo::Say);
}

#[test]
fn quoted_and_unquoted_parts_are_both() {
    assert_eq!(
        classify(
            "\"Get down!\" I pull Ana behind the crates",
            "Shots ring out."
        ),
        SayDo::Both
    );
}

#[test]
fn first_person_actions_are_done() {
    assert_eq!(
        classify("I cower", "The troll swings its club at you."),
        SayDo::Do
    );
    assert_eq!(classify("we run for the door", ""), SayDo::Do);
    assert_eq!(
        classify("I nod and pocket the map", "Vex: \"Are you in or not?\""),
        SayDo::Do,
        "an action stays an action even after a question"
    );
}

#[test]
fn a_reply_to_a_question_is_said() {
    assert_eq!(
        classify("I'm in.", "Vex: \"Are you in or not?\""),
        SayDo::Say
    );
    assert_eq!(
        classify("yes", "\"Will you help me?\" asks the keeper."),
        SayDo::Say
    );
}

#[test]
fn everything_else_is_left_to_the_narrator() {
    assert_eq!(
        classify("duck!", "The troll swings its club at you."),
        SayDo::Unsure
    );
    assert_eq!(
        classify("the lamp", "You see a lamp and a key."),
        SayDo::Unsure
    );
}

#[test]
fn the_input_line_hint_follows_the_prefix() {
    use talecraft_core::input::hint;
    assert_eq!(
        hint(""),
        "say or do something · / command · @ narrator · ? ask"
    );
    assert_eq!(hint("I cower"), "say/do");
    assert_eq!(hint("/ta"), "command");
    assert_eq!(hint("@ more rain"), "talk to the narrator");
    assert_eq!(hint("@director faster"), "talk to an agent");
    assert_eq!(hint("? where"), "ask (changes nothing)");
    assert_eq!(hint("~ Thunder"), "narrate");
    assert_eq!(hint("# brb"), "table chat");
    assert_eq!(hint("\\/shrug"), "say/do (escaped)");
}

#[test]
fn bang_is_a_developer_command() {
    assert_eq!(
        parse("!usage"),
        Input::Dev {
            name: "usage".into(),
            args: String::new()
        }
    );
    assert_eq!(
        parse("!Open saves"),
        Input::Dev {
            name: "open".into(),
            args: "saves".into()
        }
    );
    assert_eq!(
        parse("!"),
        Input::Dev {
            name: String::new(),
            args: String::new()
        }
    );
    assert_eq!(talecraft_core::input::hint("!lo"), "developer command");
}
