//! MCP support (SPEC §16): Talecraft as an MCP client. Servers come from the user's
//! config (`[mcp.<name>]`); their tools are offered to the narrator as
//! `mcp_<server>_<tool>`, under the same rules as any other tool.
//!
//! ```toml
//! [mcp.dice]
//! command = "dice-mcp"        # a stdio server: a program to start
//! args = ["--fair"]
//! ```

use std::collections::BTreeMap;

use rmcp::ServiceExt;
use rmcp::model::CallToolRequestParams;
use rmcp::service::{RoleClient, RunningService};
use rmcp::transport::TokioChildProcess;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How to reach one MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ServerSpec {
    /// A program speaking MCP over stdio.
    pub command: Option<String>,
    /// Its arguments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// An HTTP server (not supported yet: stdio servers only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A tool from an MCP server, as offered to the narrator.
#[derive(Debug, Clone, PartialEq)]
pub struct McpTool {
    /// `mcp_<server>_<tool>`.
    pub name: String,
    /// The server's description, tagged with the server's name.
    pub description: String,
    /// JSON Schema of the arguments.
    pub parameters: Value,
}

struct Connected {
    service: RunningService<RoleClient, ()>,
    tools: Vec<(McpTool, String)>,
}

/// The connected MCP servers.
#[derive(Default)]
pub struct Hub {
    servers: BTreeMap<String, Connected>,
    order: Vec<String>,
}

/// Tool names keep to what every model API accepts: letters, digits, `_` and `-`.
fn clean(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

impl Hub {
    /// Starts every server and lists its tools. Servers that fail are reported (one
    /// message each, naming the server) and skipped.
    pub async fn connect(servers: Vec<(String, ServerSpec)>) -> (Hub, Vec<String>) {
        let mut hub = Hub::default();
        let mut errors = Vec::new();
        for (name, spec) in servers {
            match connect_one(&name, &spec).await {
                Ok(connected) => {
                    hub.order.push(name.clone());
                    hub.servers.insert(name, connected);
                }
                Err(e) => errors.push(format!("MCP server {name}: {e}")),
            }
        }
        (hub, errors)
    }

    /// Every tool of every connected server, in server order.
    pub fn tools(&self) -> Vec<McpTool> {
        self.order
            .iter()
            .filter_map(|name| self.servers.get(name))
            .flat_map(|s| s.tools.iter().map(|(tool, _)| tool.clone()))
            .collect()
    }

    /// Whether `name` is one of the hub's tools.
    pub fn has(&self, name: &str) -> bool {
        self.servers
            .values()
            .any(|s| s.tools.iter().any(|(t, _)| t.name == name))
    }

    /// Calls a tool. `Ok(text)` on success; `Err(text)` when the tool reports an
    /// error or the call fails.
    pub async fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        let Some((server, original)) = self.servers.values().find_map(|s| {
            s.tools
                .iter()
                .find(|(t, _)| t.name == name)
                .map(|(_, original)| (s, original.clone()))
        }) else {
            return Err(format!("unknown MCP tool `{name}`"));
        };
        let mut params = CallToolRequestParams::new(original);
        if let Value::Object(map) = args {
            params = params.with_arguments(map.clone());
        }
        let result = server
            .service
            .call_tool(params)
            .await
            .map_err(|e| format!("the MCP call failed: {e}"))?;
        let text: Vec<String> = result
            .content
            .iter()
            .filter_map(|block| block.as_text().map(|t| t.text.clone()))
            .collect();
        let text = if text.is_empty() {
            result
                .structured_content
                .map(|v| v.to_string())
                .unwrap_or_default()
        } else {
            text.join("\n")
        };
        if result.is_error == Some(true) {
            Err(text)
        } else {
            Ok(text)
        }
    }
}

async fn connect_one(name: &str, spec: &ServerSpec) -> Result<Connected, String> {
    let Some(command) = &spec.command else {
        return Err(match &spec.url {
            Some(_) => "HTTP servers aren't supported yet; use a stdio `command`".to_owned(),
            None => "needs a `command`".to_owned(),
        });
    };
    let mut cmd = tokio::process::Command::new(command);
    cmd.args(&spec.args);
    let transport =
        TokioChildProcess::new(cmd).map_err(|e| format!("could not start `{command}`: {e}"))?;
    let service = ().serve(transport).await.map_err(|e| format!("did not start talking MCP: {e}"))?;
    let listed = service
        .list_all_tools()
        .await
        .map_err(|e| format!("could not list its tools: {e}"))?;
    let tools = listed
        .into_iter()
        .map(|tool| {
            let original = tool.name.to_string();
            let mcp = McpTool {
                name: format!("mcp_{}_{}", clean(name), clean(&original)),
                description: format!(
                    "[MCP server {name}] {}",
                    tool.description.as_deref().unwrap_or("")
                ),
                parameters: Value::Object((*tool.input_schema).clone()),
            };
            (mcp, original)
        })
        .collect();
    Ok(Connected { service, tools })
}
