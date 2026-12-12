//! The MCP client against a tiny stdio server (needs python3).
#![cfg(unix)]

use serde_json::json;
use talecraft_mcp::{Hub, ServerSpec};

fn server() -> ServerSpec {
    ServerSpec {
        command: Some("python3".into()),
        args: vec![concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/dice_server.py").into()],
        url: None,
    }
}

#[tokio::test]
async fn tools_are_listed_with_prefixed_names_and_called() {
    let (hub, errors) = Hub::connect(vec![("dice".into(), server())]).await;
    assert!(errors.is_empty(), "{errors:?}");

    let tools = hub.tools();
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, vec!["mcp_dice_roll_d6", "mcp_dice_fail"]);
    assert!(tools[0].description.contains("[MCP server dice]"));
    assert_eq!(
        tools[0].parameters["properties"]["times"]["type"],
        "integer"
    );

    assert_eq!(
        hub.call("mcp_dice_roll_d6", &json!({ "times": 2 })).await,
        Ok("rolled 4,4".to_owned())
    );
    assert_eq!(
        hub.call("mcp_dice_fail", &json!({})).await,
        Err("boom".to_owned())
    );
    assert!(
        hub.call("mcp_dice_nope", &json!({}))
            .await
            .unwrap_err()
            .contains("unknown")
    );
}

#[tokio::test]
async fn a_server_that_cannot_start_is_reported_and_skipped() {
    let bad = ServerSpec {
        command: Some("/definitely/not/a/program".into()),
        args: vec![],
        url: None,
    };
    let (hub, errors) = Hub::connect(vec![("ghost".into(), bad), ("dice".into(), server())]).await;
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("MCP server ghost:"), "{errors:?}");
    assert_eq!(hub.tools().len(), 2);
}
