//! What the narrator remembers of a long story (SPEC §14), driven by the mock provider.

use talecraft_ai::agent::Narrator;
use talecraft_ai::chat::{ChatRequest, ChatResponse, Role};
use talecraft_ai::mock::MockProvider;
use talecraft_ai::provider::Provider;
use talecraft_core::game::Game;
use talecraft_core::input::Input;
use talecraft_core::state::State;

fn setup(replies: Vec<ChatResponse>) -> (Game, Narrator, MockProvider) {
    let state = State::seed(&[]).unwrap_or_else(|e| panic!("{e:?}"));
    let mut game = Game::new(state);
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    let (narrator, mock) = narrator(replies);
    (game, narrator, mock)
}

fn narrator(replies: Vec<ChatResponse>) -> (Narrator, MockProvider) {
    let mock = MockProvider::new(replies);
    let narrator = Narrator::new(Provider::Mock(mock.clone()), "The Lamp", &[]);
    (narrator, mock)
}

/// Plays turns `from..=to`: "line 3" is answered with "answer 3".
async fn play(game: &mut Game, narrator: &mut Narrator, from: usize, to: usize) {
    for n in from..=to {
        let text = format!("line {n}");
        let turn = narrator.turn(game, "ana", &Input::InStory { text }).await;
        turn.unwrap_or_else(|e| panic!("{e}"));
    }
}

fn answers(from: usize, to: usize) -> Vec<ChatResponse> {
    (from..=to)
        .map(|n| ChatResponse::text(format!("answer {n}.")))
        .collect()
}

fn asks_for_notes(request: &ChatRequest) -> bool {
    request.messages[0]
        .content
        .starts_with("You keep the notes")
}

/// The story as it was sent, without the instructions and the new line.
fn story_sent(request: &ChatRequest) -> Vec<&str> {
    let messages = &request.messages[1..request.messages.len() - 1];
    messages.iter().map(|m| m.content.as_str()).collect()
}

#[tokio::test]
async fn older_turns_become_notes() {
    let mut replies = answers(1, 24);
    replies.push(ChatResponse::text(" Ana said lines 1 to 12. "));
    replies.extend(answers(25, 36));
    replies.push(ChatResponse::text("Ana said lines 1 to 24."));
    replies.extend(answers(37, 37));
    let (mut game, mut narrator, mock) = setup(replies);

    play(&mut game, &mut narrator, 1, 25).await;
    let requests = mock.requests();
    assert_eq!(requests.iter().filter(|r| asks_for_notes(r)).count(), 1);
    let asked = &requests[24];
    assert!(asks_for_notes(asked) && asked.tools.is_empty() && asked.conversation.is_none());
    let read = &asked.messages[1].content;
    assert!(read.contains("ana: line 1\nanswer 1.") && read.contains("answer 12."));
    assert!(
        !read.contains("line 13"),
        "the last 12 stay as they are: {read}"
    );
    let (turn, notes) = game.log().summary().unwrap();
    assert_eq!(
        (turn.input.as_str(), notes),
        ("line 12", "Ana said lines 1 to 12.")
    );

    let sent = story_sent(&requests[25]);
    assert_eq!(sent.len(), 24);
    assert!(sent[0].contains("Ana said lines 1 to 12.") && sent[0].ends_with("ana: line 13"));
    assert_eq!(requests[25].messages[1].role, Role::User);
    assert!(!sent[1..].iter().any(|m| m.contains("in short")));
    assert_eq!(requests[25].messages[0], requests[0].messages[0]);

    // The next notes go on from these.
    play(&mut game, &mut narrator, 26, 37).await;
    let requests = mock.requests();
    let again = requests.iter().rfind(|r| asks_for_notes(r)).unwrap();
    let read = &again.messages[1].content;
    assert!(read.contains("Ana said lines 1 to 12.") && read.contains("answer 24."));
    assert!(
        !read.contains("line 12\n") && !read.contains("line 25"),
        "{read}"
    );
    let sent = story_sent(&requests[requests.len() - 1]);
    assert!(sent[0].contains("Ana said lines 1 to 24.") && sent[0].ends_with("ana: line 25"));
}

#[tokio::test]
async fn notes_come_back_after_a_load_and_go_with_an_undo() {
    let mut replies = answers(1, 24);
    replies.push(ChatResponse::text("Ana said a lot."));
    let (mut game, mut first, _) = setup(replies);
    play(&mut game, &mut first, 1, 24).await;

    let (mut loaded, mock) = narrator(answers(25, 26));
    loaded.restore_history(&game, "ana");
    assert!(loaded.preview(&mut game, "ana").contains("Ana said a lot."));
    play(&mut game, &mut loaded, 25, 25).await;
    let sent = mock.requests()[0].clone();
    assert!(story_sent(&sent)[0].contains("Ana said a lot."));
    assert_eq!(story_sent(&sent).len(), 24);

    // Back to turn 5: the notes told of what never happened.
    game.submit("ana", "/rewind 20");
    assert_eq!(game.log().current_branch().len(), 5);
    play(&mut game, &mut loaded, 26, 26).await;
    let sent = mock.requests()[1].clone();
    let story = story_sent(&sent);
    assert!(!story.iter().any(|m| m.contains("a lot")), "{story:?}");
    assert_eq!(story[0], "ana: line 1", "and those turns are there again");
    assert_eq!(story.len(), 10);
}

#[tokio::test]
async fn without_notes_the_story_goes_on_and_they_are_asked_for_later() {
    let mut replies = answers(1, 24);
    replies.push(ChatResponse::text("  "));
    replies.extend(answers(25, 28));
    replies.push(ChatResponse::text("Notes after all."));
    let (mut game, mut narrator, mock) = setup(replies);
    play(&mut game, &mut narrator, 1, 27).await;
    let asked = |mock: &MockProvider| mock.requests().iter().filter(|r| asks_for_notes(r)).count();
    assert_eq!((asked(&mock), game.log().summary()), (1, None));
    assert_eq!(story_sent(&mock.requests()[27]).len(), 48, "never too many");
    play(&mut game, &mut narrator, 28, 28).await;
    assert_eq!(asked(&mock), 2);
    assert_eq!(game.log().summary().unwrap().0.input, "line 16");
}

#[tokio::test]
async fn an_old_long_save_is_caught_up_with_in_parts() {
    let (mut game, _, _) = setup(Vec::new());
    for n in 0..60 {
        let long = format!("answer {n} {}", "é".repeat(900));
        game.record_turn("ana", &format!("old {n}"), &long, Vec::new());
    }
    game.record_turn("ana", "!keys", "score 5", Vec::new());
    let mut replies = answers(1, 1);
    replies.push(ChatResponse::text("Part one."));
    replies.extend(answers(2, 2));
    replies.push(ChatResponse::text("Part two."));
    let (mut narrator, mock) = narrator(replies);
    narrator.restore_history(&game, "ana");
    play(&mut game, &mut narrator, 1, 1).await;
    let read = mock.requests()[1].messages[1].content.clone();
    assert!(
        read.contains("old 0\n") && read.len() < 30_000,
        "{}",
        read.len()
    );
    let up_to = game.log().summary().unwrap().0.id;
    play(&mut game, &mut narrator, 2, 2).await;
    assert!(
        game.log().summary().unwrap().0.id > up_to,
        "then the next part"
    );
    let read = mock.requests()[3].messages[1].content.clone();
    assert!(read.contains("Part one.") && read.contains(&format!("old {}\n", up_to + 1)));
}

#[tokio::test]
async fn a_recap_tells_the_player_without_being_part_of_the_story() {
    let (mut game, mut narrator, mock) = setup(vec![
        ChatResponse::text("answer 1."),
        ChatResponse::text("You said a line."),
        ChatResponse::text(""),
    ]);
    assert_eq!(narrator.recap(&game).await, None, "nothing happened yet");
    play(&mut game, &mut narrator, 1, 1).await;
    let (text, _) = narrator.recap(&game).await.unwrap();
    assert_eq!(text, "You said a line.");
    assert!(
        mock.requests()[1].messages[1]
            .content
            .contains("ana: line 1\nanswer 1.")
    );
    assert_eq!(game.log().len(), 1);
    // Without an answer: what there is.
    let (text, _) = narrator.recap(&game).await.unwrap();
    assert_eq!(text, "ana: line 1\n\nanswer 1.");
}
