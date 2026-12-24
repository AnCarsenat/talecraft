//! Image generation: free providers, cached on disk (wiremock; no real calls).

use serde_json::json;
use talecraft_ai::images::{ImageSpec, Images};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F'];
const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

fn spec(provider: &str, server: &MockServer) -> ImageSpec {
    ImageSpec {
        provider: provider.to_owned(),
        base_url: Some(server.uri()),
        model: None,
        width: Some(512),
        show: None,
        height: Some(384),
    }
}

#[tokio::test]
async fn pollinations_images_are_fetched_once_and_cached() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/prompt/a%20brass%20lamp%20in%20a%20cave"))
        .and(query_param("width", "512"))
        .and(query_param("height", "384"))
        .and(query_param("nologo", "true"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(JPEG))
        .expect(1)
        .mount(&server)
        .await;
    let cache = tempfile::tempdir().unwrap();
    let images = Images::new(&spec("pollinations", &server), cache.path()).unwrap();
    let first = images.generate("a brass lamp in a cave").await.unwrap();
    assert!(
        first.starts_with(cache.path()) && first.extension().unwrap() == "jpg",
        "{first:?}"
    );
    assert_eq!(std::fs::read(&first).unwrap(), JPEG);
    let again = images.generate("a brass lamp in a cave").await.unwrap();
    assert_eq!(again, first, "the same prompt comes from the cache");
    assert_eq!(images.label(), "pollinations");
}

#[tokio::test]
async fn automatic1111_images_are_decoded_from_base64() {
    let server = MockServer::start().await;
    use base64::Engine as _;
    Mock::given(method("POST"))
        .and(path("/sdapi/v1/txt2img"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "images": [base64::engine::general_purpose::STANDARD.encode(PNG)]
        })))
        .mount(&server)
        .await;
    let cache = tempfile::tempdir().unwrap();
    let images = Images::new(&spec("automatic1111", &server), cache.path()).unwrap();
    let file = images.generate("a tower at dusk").await.unwrap();
    assert_eq!(file.extension().unwrap(), "png");
    assert_eq!(std::fs::read(&file).unwrap(), PNG);
    let body: serde_json::Value = server.received_requests().await.unwrap()[0]
        .body_json()
        .unwrap();
    assert_eq!(
        (body["prompt"].as_str(), body["width"].as_u64()),
        (Some("a tower at dusk"), Some(512))
    );
}

#[tokio::test]
async fn failures_are_readable_and_unknown_providers_refused() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(502).set_body_string("upstream busy"))
        .mount(&server)
        .await;
    let cache = tempfile::tempdir().unwrap();
    let images = Images::new(&spec("pollinations", &server), cache.path()).unwrap();
    let err = images.generate("x").await.unwrap_err();
    assert!(
        err.contains("502") && err.contains("upstream busy"),
        "{err}"
    );

    let html = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>not an image</html>"))
        .mount(&html)
        .await;
    let images = Images::new(&spec("pollinations", &html), cache.path()).unwrap();
    assert!(
        images
            .generate("y")
            .await
            .unwrap_err()
            .contains("not an image")
    );

    let bad = ImageSpec {
        provider: "dalle-free".into(),
        base_url: None,
        model: None,
        width: None,
        show: None,
        height: None,
    };
    assert!(
        Images::new(&bad, cache.path())
            .unwrap_err()
            .contains("pollinations")
    );
}

#[tokio::test]
async fn with_a_key_pollinations_draws_on_its_current_service() {
    use wiremock::matchers::header;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/image/a%20baker"))
        .and(header("authorization", "Bearer sk_test"))
        .and(query_param("model", "flux"))
        .and(query_param("width", "1152"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(JPEG))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/image/a%20poor%20baker"))
        .respond_with(
            ResponseTemplate::new(402).set_body_json(json!({ "error": "Insufficient balance" })),
        )
        .mount(&server)
        .await;
    let cache = tempfile::tempdir().unwrap();
    let mut spec = spec("pollinations", &server);
    (spec.width, spec.height, spec.model) = (None, None, Some("flux".into()));
    let images = Images::new(&spec, cache.path())
        .unwrap()
        .with_key(Some("sk_test".into()));
    assert_eq!(images.describe(), "pollinations with your key (flux)");
    images.generate("a baker").await.unwrap();
    let broke = images.generate("a poor baker").await.unwrap_err();
    assert!(
        broke.contains("balance is used up") && !broke.contains("sk_test"),
        "{broke}"
    );

    // Without one: as before, and it says why it is slow.
    let free = Images::new(&spec, cache.path())
        .unwrap()
        .with_key(Some(" ".into()));
    assert!(free.describe().contains("free"));
}
