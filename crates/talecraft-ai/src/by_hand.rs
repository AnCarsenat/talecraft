//! Running the narrator's tools by hand (`!tool`): to test a scenario, or to make
//! something happen without asking the model. It works without a model, too.

use serde_json::Value;
use talecraft_core::game::Game;
use talecraft_core::tool_args;
use talecraft_core::world::ToolDef;

use crate::agent::{self, Narrator};
use crate::chat::{ToolCall, ToolSpec};

/// Every tool that can be run by hand: the scenario's and the mechanics' own first,
/// then the narrator's built-in ones, then those of MCP servers.
pub fn tools(game: &Game, narrator: Option<&Narrator>) -> Vec<ToolSpec> {
    let mut list = agent::scenario_tools(game);
    list.extend(agent::built_in_tools(game));
    list.extend(narrator.map(Narrator::mcp_tools).unwrap_or_default());
    list
}

/// Runs one tool with arguments as typed (see [`parse_args`]). What it changes is one
/// undoable turn, and the narrator is told about it. `Err` holds the tool's refusal, or
/// what was wrong with the arguments.
pub async fn run(
    game: &mut Game,
    mut narrator: Option<&mut Narrator>,
    player: &str,
    name: &str,
    typed: &str,
) -> Result<String, String> {
    let spec = tools(game, narrator.as_deref())
        .into_iter()
        .find(|t| t.name == name)
        .ok_or_else(|| format!("There is no tool `{name}`. `!tool` lists them."))?;
    let args = parse_args(&spec, typed)?;
    let mcp = narrator.as_deref().and_then(|n| n.mcp_hub(name));
    let mut changes = Vec::new();
    let result = match mcp {
        Some(hub) => hub.call(name, &args).await?,
        None => {
            let call = ToolCall {
                id: "by-hand".to_owned(),
                name: name.to_owned(),
                arguments: args.to_string(),
            };
            let docs = narrator.as_deref().map(Narrator::readable_docs);
            let text =
                agent::run_by_hand(game, docs.unwrap_or_default(), player, &call, &mut changes);
            if let Some(error) = text.strip_prefix("error: ") {
                return Err(error.to_owned());
            }
            text
        }
    };
    if !changes.is_empty() {
        let line = format!("!{name} {typed}");
        let logged = game.record_turn(player, line.trim_end(), &result, changes);
        if let Some(narrator) = &mut narrator {
            let turn = narrator.next_turn();
            narrator.remember(turn, logged, player, line.trim_end(), &result);
        }
    }
    Ok(result)
}

/// How to call a tool, e.g. `raise_alarm reason=<string>`.
pub fn usage(spec: &ToolSpec) -> String {
    tool_args::usage(&def(spec))
}

/// Arguments as people type them (see [`tool_args::parse`]).
pub fn parse_args(spec: &ToolSpec, typed: &str) -> Result<Value, String> {
    tool_args::parse(&def(spec), typed)
}

fn def(spec: &ToolSpec) -> ToolDef {
    ToolDef {
        name: spec.name.clone(),
        description: spec.description.clone(),
        parameters: spec.parameters.clone(),
    }
}
