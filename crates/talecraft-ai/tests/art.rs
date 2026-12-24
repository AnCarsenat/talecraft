//! Every picture goes through the art direction (mock provider; no image service).

use serde_json::json;
use talecraft_ai::agent::Narrator;
use talecraft_ai::art::Wanted;
use talecraft_ai::chat::ChatResponse;
use talecraft_ai::mock::MockProvider;
use talecraft_ai::provider::Provider;
use talecraft_core::doc::Doc;
use talecraft_core::game::Game;
use talecraft_core::state::State;

fn setup(replies: Vec<ChatResponse>) -> (Game, Narrator, MockProvider) {
    let docs = vec![
        Doc::parse(
            "story.md",
            "# Harbour Street\nA dating sim. Mara is a night baker, 29.\n",
        )
        .unwrap_or_else(|e| panic!("{e}"))
        .0,
    ];
    let state = State::seed(&docs).unwrap_or_else(|e| panic!("{e:?}"));
    let mut game = Game::new(state);
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    let mock = MockProvider::new(replies);
    let narrator = Narrator::new(Provider::Mock(mock.clone()), "Harbour Street", &docs);
    (game, narrator, mock)
}

fn answer(value: serde_json::Value) -> ChatResponse {
    ChatResponse::text(format!("```json\n{value}\n```"))
}

#[tokio::test]
async fn the_first_picture_chooses_a_style_and_looks_that_the_others_keep() {
    let (mut game, mut narrator, mock) = setup(vec![
        answer(json!({
            "style": "gouache, warm dusk palette, soft edges.",
            "looks": { "Mara": "woman of 29, flour on her apron, dark bob" },
            "shows": ["Mara"],
            "picture": "A baker hands a paper bag across her counter at night."
        })),
        answer(json!({
            "style": "photograph",
            "looks": { "mara": "someone else", "Jun": "man of 31, round glasses, cardigan" },
            "shows": ["Jun", "Mara"],
            "picture": "Two people laugh outside a record shop."
        })),
    ]);
    game.record_turn(
        "ana",
        "I buy croissants",
        "Mara hands you a bag.",
        Vec::new(),
    );
    let moment = Wanted::Moment(game.last_messages(6));
    let (first, _) = narrator.picture(&mut game, "ana", moment).await;
    let first = first.expect("a picture");
    assert_eq!(
        first.prompt,
        "gouache, warm dusk palette, soft edges. A baker hands a paper bag across her counter \
         at night. woman of 29, flour on her apron, dark bob"
    );
    assert_eq!(
        first.caption,
        "A baker hands a paper bag across her counter at night"
    );
    let asked = &mock.requests()[0].messages[1].content;
    assert!(asked.contains("Mara is a night baker") && asked.contains("Mara hands you a bag"));
    assert!(asked.contains("Style: (none yet: choose one)"), "{asked}");

    let (second, _) = narrator.picture(&mut game, "ana", Wanted::Scene).await;
    let second = second.expect("a picture");
    assert!(
        second.prompt.starts_with("gouache, warm dusk palette"),
        "the style stays"
    );
    assert!(
        second
            .prompt
            .ends_with("cardigan. woman of 29, flour on her apron, dark bob")
    );
    let asked = &mock.requests()[1].messages[1].content;
    assert!(asked.contains("Style: gouache") && asked.contains("- Mara: woman of 29"));
    assert_eq!(game.art().looks.len(), 2, "Mara keeps her look");

    // It is saved with the game.
    let saved = serde_json::to_string(game.log()).unwrap();
    assert!(saved.contains("dark bob") && saved.contains("gouache"));
}

#[tokio::test]
async fn the_narrators_pictures_need_no_question_once_everyone_has_a_look() {
    let (mut game, mut narrator, mock) = setup(vec![answer(json!({
        "style": "ink and watercolour",
        "looks": { "Tess": "woman of 27, grease on her hands, red overalls" },
        "picture": "A mechanic grins under a ferry's hull."
    }))]);
    let asks = |picture: &str, shows: &[&str]| Wanted::Narrator {
        picture: picture.to_owned(),
        shows: shows.iter().map(|s| (*s).to_owned()).collect(),
    };
    let (first, _) = narrator
        .picture(&mut game, "ana", asks("Tess fixes the ferry.", &["Tess"]))
        .await;
    let first = first.expect("a picture");
    assert!(first.prompt.contains("ink and watercolour") && first.prompt.contains("red overalls"));
    let (second, used) = narrator
        .picture(
            &mut game,
            "ana",
            asks("Tess waves from the deck.", &["tess"]),
        )
        .await;
    let second = second.expect("a picture");
    assert_eq!(
        second.prompt,
        "ink and watercolour. Tess waves from the deck. woman of 27, grease on her hands, red overalls"
    );
    assert_eq!(
        (used.input, mock.requests().len()),
        (0, 1),
        "nothing to ask"
    );
}

#[tokio::test]
async fn what_the_player_types_is_drawn_as_typed_in_the_games_style() {
    let (mut game, mut narrator, mock) = setup(Vec::new());
    let (plain, _) = narrator
        .picture(&mut game, "ana", Wanted::Exact("a red door".into()))
        .await;
    let plain = plain.expect("a picture");
    assert_eq!(plain.prompt, "a red door");
    game.art_mut().style = "pixel art".into();
    let (styled, _) = narrator
        .picture(&mut game, "ana", Wanted::Exact("a red door".into()))
        .await;
    let styled = styled.expect("a picture");
    assert_eq!(styled.prompt, "pixel art. a red door");
    assert!(mock.requests().is_empty());
}

#[tokio::test]
async fn without_an_answer_the_last_message_is_drawn() {
    let (mut game, mut narrator, _) = setup(vec![ChatResponse::text("I'd rather not.")]);
    game.record_turn("ana", "I wait", "The ferry horn sounds.", Vec::new());
    let moment = Wanted::Moment(game.last_messages(6));
    let (picture, _) = narrator.picture(&mut game, "ana", moment).await;
    let picture = picture.expect("a picture");
    assert_eq!(picture.prompt, "The ferry horn sounds");
    assert!(game.art().style.is_empty(), "nothing was chosen");
}
