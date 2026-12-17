//! Scenario scripts in sandboxed Lua 5.4 (SPEC §6).
//!
//! ```lua
//! local tc = require("talecraft")      -- or just use the global `tc`
//!
//! tc.command {                          -- a new command
//!   name = "whistle", aliases = { "wh" }, syntax = "whistle", help = "Whistle a tune.",
//!   run = function(ctx, args)
//!     ctx.set("/world/flags/whistled", true)
//!     return "You whistle in the " .. ctx.location() .. "."   -- or ctx.fail("why not")
//!   end,
//! }
//!
//! tc.mixin("command:go", {              -- change an existing command
//!   before  = function(ctx, args) if not ctx.has("lamp") then return false, "Too dark." end end,
//!   replace = function(ctx, args) end,                -- return a string to replace the reply
//!   after   = function(ctx, args, text) return text .. " It hums." end,
//! })
//! ```
//!
//! ```lua
//! tc.tool {                            -- a tool the narrator can call
//!   name = "raise_alarm", description = "Raise the alarm when the player is caught.",
//!   params = { reason = "string" },    -- string | number | integer | boolean
//!   run = function(ctx, p) ctx.set("/world/flags/alarm", p.reason); return "Bells ring." end,
//! }
//!
//! tc.on("turn", function(ctx) ... end)  -- every time a turn ends; return text to show it
//! tc.panel { title = "Body", lines = function(ctx) return { "Health 7/10" } end }
//! tc.context(function(ctx) return "The player is poisoned." end)  -- tells the narrator
//! ```
//!
//! `ctx` gives `ctx.player`, `ctx.get(path)`, `ctx.set(path, value)` (JSON Pointer paths
//! under `/world` and `/players`; every write is undoable; `nil` removes),
//! `ctx.move_item(item, where)` (`"player"`, a room id, or nothing: gone),
//! `ctx.location()`, `ctx.has(item)`, `ctx.roll("2d6")`, `ctx.check(skill, chance)` and
//! `ctx.fail(message)`. Panels and context get a copy of the game: their writes are lost.
//!
//! **Sandbox:** no `io`, `os`, `debug`, `package`, `load`, `loadfile`, `dofile` or
//! `string.dump`; `require` only knows `"talecraft"`. Each call may run about a million
//! instructions, and the state may use 32 MiB. A script whose code errors is disabled
//! (its commands and mixins stop) with a message naming the file; the game goes on.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use mlua::{Function, HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, Value, VmState};
use talecraft_core::canvas::Canvas;
use talecraft_core::game::{Panel, is_engine_command};
use talecraft_core::world::{
    CommandHooks, CommandResult, CommandSpec, Ctx, Mechanic, Mechanics, NotFound, Place, Takes,
    ToolDef, Way,
};

pub mod rules;

/// Memory a scenario's scripts may use.
const MEMORY_LIMIT: usize = 32 * 1024 * 1024;
/// The hook runs every this many instructions...
const HOOK_EVERY: u32 = 1_000;
/// ...and stops a call after this many hook runs (about a million instructions).
const HOOK_BUDGET: u32 = 1_000;
/// How deep commands may run each other (`ctx.run`).
const MAX_DEPTH: u32 = 8;

struct ScriptCommand {
    file: String,
    spec: CommandSpec,
    run: Function,
    /// Lists what can follow it ([`Takes::Listed`]).
    takes: Option<Function>,
}

struct ScriptTool {
    file: String,
    def: ToolDef,
    run: Function,
}

/// Tool names the narrator already has: scripts can't take them.
const RESERVED_TOOLS: [&str; 11] = [
    "run_command",
    "get_state",
    "doc_search",
    "doc_read",
    "skill_check",
    "edit_state",
    "offer_choices",
    "agent_run",
    "illustrate",
    "mechanic",
    "save_scenario",
];

struct ScriptMixin {
    file: String,
    target: String,
    before: Option<Function>,
    replace: Option<Function>,
    after: Option<Function>,
}

/// A function that isn't a command: a turn hook, a panel or a context note.
struct ScriptFn {
    file: String,
    /// The panel's title (empty for the others).
    title: String,
    /// Where the panel goes: smaller is higher.
    order: i32,
    run: Function,
}

/// `tc.screen { draw, keys, key, every, tick }`.
struct ScriptScreen {
    file: String,
    draw: Function,
    /// The keys, or a function that lists them.
    keys: Value,
    key: Option<Function>,
    every: Option<f64>,
    tick: Option<Function>,
}

/// What scripts registered while they loaded.
#[derive(Default)]
struct Registry {
    commands: Vec<ScriptCommand>,
    tools: Vec<ScriptTool>,
    mixins: Vec<ScriptMixin>,
    turns: Vec<ScriptFn>,
    panels: Vec<ScriptFn>,
    screens: Vec<ScriptScreen>,
    contexts: Vec<ScriptFn>,
    errors: Vec<String>,
}

struct Inner {
    lua: Lua,
    commands: Vec<ScriptCommand>,
    tools: Vec<ScriptTool>,
    mixins: Vec<ScriptMixin>,
    turns: Vec<ScriptFn>,
    panels: Vec<ScriptFn>,
    screens: Vec<ScriptScreen>,
    contexts: Vec<ScriptFn>,
    /// Files that broke while playing, and how. Their code doesn't run any more.
    disabled: RefCell<BTreeMap<String, String>>,
    budget: Rc<Cell<u32>>,
    /// How many script functions are running inside each other.
    depth: Cell<u32>,
}

impl Inner {
    /// No scripts at all: what's left when the sandbox can't start.
    fn empty(lua: Lua) -> Self {
        Inner {
            lua,
            commands: Vec::new(),
            tools: Vec::new(),
            mixins: Vec::new(),
            turns: Vec::new(),
            panels: Vec::new(),
            screens: Vec::new(),
            contexts: Vec::new(),
            disabled: RefCell::new(BTreeMap::new()),
            budget: Rc::new(Cell::new(0)),
            depth: Cell::new(0),
        }
    }
}

/// A scenario's scripts, loaded into one sandboxed Lua state.
pub struct Scripts {
    inner: Rc<Inner>,
    errors: Vec<String>,
}

impl Scripts {
    /// Loads `(path, source)` pairs in order. Problems are collected in
    /// [`Scripts::errors`]; the other scripts still load.
    pub fn load(files: Vec<(String, String)>) -> Scripts {
        let lua = match sandbox() {
            Ok(lua) => lua,
            Err(e) => {
                return Scripts {
                    inner: Rc::new(Inner::empty(Lua::new())),
                    errors: vec![format!("could not start the script sandbox: {e}")],
                };
            }
        };
        let budget = Rc::new(Cell::new(0));
        let registry = Rc::new(RefCell::new(Registry::default()));
        let current = Rc::new(RefCell::new(String::new()));
        let mut errors = Vec::new();

        if let Err(e) = install_api(&lua, &registry, &current) {
            errors.push(format!("could not set up the script API: {e}"));
        }
        if let Err(e) = install_limits(&lua, &budget) {
            // Without the instruction limit, scripts must not run at all.
            return Scripts {
                inner: Rc::new(Inner::empty(lua)),
                errors: vec![format!("could not limit script running time: {e}")],
            };
        }

        for (path, source) in files {
            current.replace(path.clone());
            budget.set(0);
            if let Err(e) = lua.load(source.as_str()).set_name(path.as_str()).exec() {
                errors.push(format!("{path}: {}", short_error(&e)));
                // Drop anything a half-run file registered.
                let mut reg = registry.borrow_mut();
                reg.commands.retain(|c| c.file != path);
                reg.tools.retain(|t| t.file != path);
                reg.mixins.retain(|m| m.file != path);
                reg.turns.retain(|f| f.file != path);
                reg.panels.retain(|f| f.file != path);
                reg.screens.retain(|s| s.file != path);
                reg.contexts.retain(|f| f.file != path);
            }
        }

        // Take everything out of the shared registry (so no Lua closure keeps the
        // functions alive in a cycle), then check names and targets.
        let reg = std::mem::take(&mut *registry.borrow_mut());
        errors.extend(reg.errors);
        let mut commands: Vec<ScriptCommand> = Vec::new();
        for command in reg.commands {
            if is_engine_command(&command.spec.name) {
                errors.push(format!(
                    "{}: `/{}` belongs to the game itself; pick another name",
                    command.file, command.spec.name
                ));
            } else if commands.iter().any(|c| c.spec.name == command.spec.name) {
                errors.push(format!(
                    "{}: the command `{}` is already defined by another script",
                    command.file, command.spec.name
                ));
            } else {
                commands.push(command);
            }
        }
        let mut tools: Vec<ScriptTool> = Vec::new();
        for tool in reg.tools {
            if RESERVED_TOOLS.contains(&tool.def.name.as_str()) {
                errors.push(format!(
                    "{}: `{}` is one of the narrator's own tools; pick another name",
                    tool.file, tool.def.name
                ));
            } else if tools.iter().any(|t| t.def.name == tool.def.name) {
                errors.push(format!(
                    "{}: the tool `{}` is already defined by another script",
                    tool.file, tool.def.name
                ));
            } else {
                tools.push(tool);
            }
        }
        let mut mixins = Vec::new();
        for mut mixin in reg.mixins {
            // Found like a typed command: by name, then by alias.
            let find = |by: &dyn Fn(&CommandSpec) -> bool| {
                let found = commands.iter().find(|c| by(&c.spec));
                found.map(|c| c.spec.name.clone())
            };
            let canonical = find(&|spec| spec.name == mixin.target)
                .or_else(|| find(&|spec| spec.aliases.contains(&mixin.target)));
            match canonical {
                Some(name) => {
                    mixin.target = name;
                    mixins.push(mixin);
                }
                None => errors.push(format!(
                    "{}: tc.mixin(\"command:{}\"): no script of this scenario has a `{}` command{}",
                    mixin.file,
                    mixin.target,
                    mixin.target,
                    rules::with_command(&mixin.target)
                        .map(|rule| format!(" (the standard rule `{}` does)", rule.name))
                        .unwrap_or_default()
                )),
            }
        }

        let mut panels = reg.panels;
        panels.sort_by_key(|panel| panel.order);
        Scripts {
            inner: Rc::new(Inner {
                lua,
                commands,
                tools,
                mixins,
                turns: reg.turns,
                panels,
                screens: reg.screens,
                contexts: reg.contexts,
                disabled: RefCell::new(BTreeMap::new()),
                budget,
                depth: Cell::new(0),
            }),
            errors,
        }
    }

    /// Problems found while loading, each naming its file.
    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    /// These scripts' commands, mixins and the rest, for a game.
    pub fn into_mechanics(self) -> Mechanics {
        Mechanics::with(
            vec![Box::new(ScriptCommands(self.inner.clone()))],
            Some(Box::new(ScriptHooks(self.inner))),
        )
    }
}

/// Lua for [`Game::with_scripts`](talecraft_core::game::Game::with_scripts): loads the
/// scenario's scripts, and the mechanics written while playing.
#[derive(Debug, Clone, Copy, Default)]
pub struct LuaHost;

impl talecraft_core::live::ScriptHost for LuaHost {
    fn load(&self, files: Vec<(String, String)>) -> (Mechanics, Vec<String>) {
        let scripts = Scripts::load(files);
        let errors = scripts.errors().to_vec();
        (scripts.into_mechanics(), errors)
    }
}

/// A Lua state with only the safe libraries, and the dangerous base functions removed.
fn sandbox() -> mlua::Result<Lua> {
    let lua = Lua::new_with(
        StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8,
        LuaOptions::default(),
    )?;
    lua.set_memory_limit(MEMORY_LIMIT)?;
    let globals = lua.globals();
    for name in [
        "dofile",
        "loadfile",
        "load",
        "loadstring",
        "collectgarbage",
        "print",
    ] {
        globals.set(name, Value::Nil)?;
    }
    let string: Table = globals.get("string")?;
    string.set("dump", Value::Nil)?;
    Ok(lua)
}

fn install_limits(lua: &Lua, budget: &Rc<Cell<u32>>) -> mlua::Result<()> {
    let budget = budget.clone();
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(HOOK_EVERY),
        move |_lua, _debug| {
            let used = budget.get() + 1;
            budget.set(used);
            if used > HOOK_BUDGET {
                Err(mlua::Error::RuntimeError(
                    "script took too long (it ran over a million instructions)".to_owned(),
                ))
            } else {
                Ok(VmState::Continue)
            }
        },
    )
}

/// `tc.command`, `tc.mixin`, and `require("talecraft")`.
fn install_api(
    lua: &Lua,
    registry: &Rc<RefCell<Registry>>,
    current: &Rc<RefCell<String>>,
) -> mlua::Result<()> {
    let tc = lua.create_table()?;

    let (reg, file) = (registry.clone(), current.clone());
    tc.set(
        "command",
        lua.create_function(move |_, def: Table| {
            let name: String = def.get("name")?;
            let aliases: Vec<String> = def
                .get::<Option<Vec<String>>>("aliases")?
                .unwrap_or_default();
            let syntax: String = def
                .get::<Option<String>>("syntax")?
                .unwrap_or_else(|| name.clone());
            let help: String = def.get::<Option<String>>("help")?.unwrap_or_default();
            let run: Function = def.get("run")?;
            let shortcuts = def.get::<Option<BTreeMap<String, String>>>("shortcuts")?;
            let (takes, listed) = match def.get::<Value>("takes")? {
                Value::Nil => (Takes::Anything, None),
                Value::Function(list) => (Takes::Listed, Some(list)),
                Value::String(kind) => (takes(&name, &kind.to_str()?)?, None),
                _ => return Err(takes_error(&name)),
            };
            reg.borrow_mut().commands.push(ScriptCommand {
                file: file.borrow().clone(),
                spec: CommandSpec {
                    name,
                    aliases,
                    syntax,
                    help,
                    takes,
                    takes_time: def.get::<Option<bool>>("takes_time")?.unwrap_or(false),
                    shortcuts: shortcuts.unwrap_or_default().into_iter().collect(),
                },
                run,
                takes: listed,
            });
            Ok(())
        })?,
    )?;

    let (reg, file) = (registry.clone(), current.clone());
    tc.set(
        "tool",
        lua.create_function(move |_, def: Table| {
            let name: String = def.get("name")?;
            let description: String = def.get::<Option<String>>("description")?.unwrap_or_default();
            let run: Function = def.get("run")?;
            // params = { reason = "string", loud = "boolean" } becomes a JSON Schema.
            let mut properties = serde_json::Map::new();
            let mut required = Vec::new();
            if let Some(params) = def.get::<Option<Table>>("params")? {
                for pair in params.pairs::<String, String>() {
                    let (key, kind) = pair?;
                    if !matches!(kind.as_str(), "string" | "number" | "integer" | "boolean") {
                        return Err(mlua::Error::RuntimeError(format!(
                            "tc.tool `{name}`: parameter `{key}` has type `{kind}`; use string, number, integer or boolean"
                        )));
                    }
                    properties.insert(key.clone(), serde_json::json!({ "type": kind }));
                    required.push(key);
                }
            }
            required.sort();
            reg.borrow_mut().tools.push(ScriptTool {
                file: file.borrow().clone(),
                def: ToolDef {
                    name,
                    description,
                    parameters: serde_json::json!({
                        "type": "object",
                        "properties": properties,
                        "required": required,
                    }),
                },
                run,
            });
            Ok(())
        })?,
    )?;

    let (reg, file) = (registry.clone(), current.clone());
    tc.set(
        "mixin",
        lua.create_function(move |_, (target, def): (String, Table)| {
            let file = file.borrow().clone();
            let Some(command) = target.strip_prefix("command:") else {
                reg.borrow_mut().errors.push(format!(
                    "{file}: tc.mixin(\"{target}\"): only `command:` mixins exist so far (tool:, context:, panel: and agent: come later)"
                ));
                return Ok(());
            };
            reg.borrow_mut().mixins.push(ScriptMixin {
                file,
                target: command.to_owned(),
                before: def.get("before")?,
                replace: def.get("replace")?,
                after: def.get("after")?,
            });
            Ok(())
        })?,
    )?;

    let (reg, file) = (registry.clone(), current.clone());
    tc.set(
        "on",
        lua.create_function(move |_, (event, run): (String, Function)| {
            let file = file.borrow().clone();
            if event == "turn" {
                reg.borrow_mut().turns.push(ScriptFn {
                    file,
                    title: String::new(),
                    order: 0,
                    run,
                });
            } else {
                reg.borrow_mut().errors.push(format!(
                    "{file}: tc.on(\"{event}\"): there is no such event (only \"turn\" so far)"
                ));
            }
            Ok(())
        })?,
    )?;

    let (reg, file) = (registry.clone(), current.clone());
    tc.set(
        "panel",
        lua.create_function(move |_, def: Table| {
            reg.borrow_mut().panels.push(ScriptFn {
                file: file.borrow().clone(),
                title: def.get("title")?,
                order: def.get::<Option<i32>>("order")?.unwrap_or(0),
                run: def.get("lines")?,
            });
            Ok(())
        })?,
    )?;

    let (reg, file) = (registry.clone(), current.clone());
    tc.set(
        "screen",
        lua.create_function(move |_, def: Table| {
            reg.borrow_mut().screens.push(ScriptScreen {
                file: file.borrow().clone(),
                draw: def.get("draw")?,
                keys: def.get("keys")?,
                key: def.get("key")?,
                every: def.get("every")?,
                tick: def.get("tick")?,
            });
            Ok(())
        })?,
    )?;

    let (reg, file) = (registry.clone(), current.clone());
    tc.set(
        "context",
        lua.create_function(move |_, run: Function| {
            reg.borrow_mut().contexts.push(ScriptFn {
                file: file.borrow().clone(),
                title: String::new(),
                order: 0,
                run,
            });
            Ok(())
        })?,
    )?;

    let globals = lua.globals();
    globals.set("tc", tc.clone())?;
    globals.set(
        "require",
        lua.create_function(move |_, name: String| {
            if name == "talecraft" {
                Ok(tc.clone())
            } else {
                Err(mlua::Error::RuntimeError(format!(
                    "require(\"{name}\"): scenario scripts can only require \"talecraft\""
                )))
            }
        })?,
    )?;
    Ok(())
}

/// What `takes = "..."` means.
fn takes(command: &str, kind: &str) -> mlua::Result<Takes> {
    match kind {
        "exit" => Ok(Takes::Exit),
        "place" => Ok(Takes::Place),
        "here" => Ok(Takes::Here),
        "carried" => Ok(Takes::Carried),
        "item" => Ok(Takes::Item),
        _ => Err(takes_error(command)),
    }
}

fn takes_error(command: &str) -> mlua::Error {
    mlua::Error::RuntimeError(format!(
        "tc.command `{command}`: `takes` is \"exit\", \"place\", \"here\", \"carried\", \"item\" or a \
         function that lists what it takes"
    ))
}

/// Where `ctx.items("here")` and the like look.
fn place(name: Option<String>) -> mlua::Result<Place> {
    match name.as_deref() {
        None => Ok(Place::Around),
        Some("here") => Ok(Place::Here),
        Some("carried") => Ok(Place::Carried),
        Some(other) => Err(mlua::Error::RuntimeError(format!(
            "`{other}` is no place for items: use \"here\", \"carried\", or nothing for both"
        ))),
    }
}

/// The keys of a screen: `{ { "left", "Step back" }, { "a", "Strike" } }` in that order,
/// or `{ left = "Step back" }` in any.
fn key_list(keys: &Table) -> mlua::Result<Vec<(String, String)>> {
    let mut list = Vec::new();
    for pair in keys.pairs::<Value, Value>() {
        match pair? {
            (Value::Integer(_), Value::Table(pair)) => list.push((pair.get(1)?, pair.get(2)?)),
            (Value::String(key), Value::String(what)) => {
                list.push((key.to_str()?.to_owned(), what.to_str()?.to_owned()));
            }
            _ => {
                return Err(mlua::Error::RuntimeError(
                    "tc.screen: `keys` is a list like { { \"left\", \"Step back\" } }".to_owned(),
                ));
            }
        }
    }
    if keys.raw_len() == 0 {
        list.sort();
    }
    for (key, _) in &mut list {
        *key = key.to_lowercase();
    }
    Ok(list)
}

/// What a script returns to refuse: `ctx.fail(message)`.
fn refusal(lua: &Lua, message: &str) -> mlua::Result<Table> {
    let marker = lua.create_table()?;
    marker.set("__talecraft_fail", message)?;
    Ok(marker)
}

/// What a script returns when a phrase named nothing, or several things: then the
/// player is asked which.
fn not_found(lua: &Lua, why: NotFound) -> mlua::Result<Table> {
    let marker = refusal(lua, &why.text)?;
    if !why.choices.is_empty() {
        marker.set("choices", why.choices)?;
    }
    Ok(marker)
}

/// An exit as scripts see it.
fn exit_table(lua: &Lua, way: &Way) -> mlua::Result<Table> {
    let exit = lua.create_table()?;
    exit.set("name", way.name.as_str())?;
    exit.set("to", way.to.as_str())?;
    exit.set("place", way.place.as_deref())?;
    exit.set("text", way.text.as_deref())?;
    exit.set("way", way.spoken())?;
    exit.set("compass", way.is_compass())?;
    Ok(exit)
}

/// The first line of a Lua error, without the stack traceback.
fn short_error(e: &mlua::Error) -> String {
    let text = match e {
        mlua::Error::CallbackError { cause, .. } => return short_error(cause),
        mlua::Error::MemoryError(_) => "the script ran out of memory (32 MiB)".to_owned(),
        other => other.to_string(),
    };
    text.lines().next().unwrap_or_default().to_owned()
}

/// How a script function is called, after `ctx`.
enum CallArgs<'a> {
    /// A command or `before`/`replace`: `(ctx, args)`.
    Command(&'a str),
    /// An `after` mixin: `(ctx, args, text)`.
    After(&'a str, &'a str),
    /// A tool: `(ctx, params)`, the JSON arguments as a table.
    Tool(&'a serde_json::Value),
    /// A turn hook, panel or context note: `(ctx)`.
    Bare,
    /// A screen's `key`: `(ctx, key)`.
    Key(&'a str),
}

/// What a script function returned.
enum Outcome {
    /// Several lines (a panel's).
    Lines(Vec<String>),
    /// Nothing (nil, or `true` from a `before`).
    Nothing,
    /// A reply text.
    Text(String),
    /// `ctx.fail(message)`, or `false, message` from a `before`.
    Fail(String),
    /// "Which do you mean...?": the question, and the ids to choose from.
    Ask(String, Vec<String>),
}

impl Inner {
    /// Calls a script function with a fresh `ctx` bound to the command's context.
    fn call(
        &self,
        ctx: &mut Ctx<'_>,
        function: &Function,
        args: CallArgs<'_>,
    ) -> mlua::Result<Outcome> {
        if self.depth.get() >= MAX_DEPTH {
            return Err(mlua::Error::RuntimeError(
                "commands run each other in a circle (ctx.run)".to_owned(),
            ));
        }
        // What a function runs through `ctx.run` counts towards its own limit.
        if self.depth.get() == 0 {
            self.budget.set(0);
        }
        self.depth.set(self.depth.get() + 1);
        let outcome = self.call_scoped(ctx, function, args);
        self.depth.set(self.depth.get() - 1);
        outcome
    }

    fn call_scoped(
        &self,
        ctx: &mut Ctx<'_>,
        function: &Function,
        args: CallArgs<'_>,
    ) -> mlua::Result<Outcome> {
        let player = ctx.player.to_owned();
        let cell = RefCell::new(ctx);
        let lua = &self.lua;
        lua.scope(|scope| {
            let api = lua.create_table()?;
            api.set("player", player)?;
            api.set(
                "get",
                scope.create_function(|lua, path: String| {
                    match cell.borrow().state.get(&path).cloned() {
                        Some(value) => lua.to_value(&value),
                        None => Ok(Value::Nil),
                    }
                })?,
            )?;
            api.set(
                "set",
                scope.create_function(|lua, (path, value): (String, Value)| {
                    let mut ctx = cell.borrow_mut();
                    let result = if value.is_nil() {
                        ctx.remove(&path)
                    } else {
                        let mut json: serde_json::Value = lua.from_value(value)?;
                        // Lua can't tell `{}` the list from `{}` the map: keep what was there.
                        if json.as_object().is_some_and(serde_json::Map::is_empty)
                            && ctx
                                .state
                                .get(&path)
                                .is_some_and(serde_json::Value::is_array)
                        {
                            json = serde_json::json!([]);
                        }
                        ctx.set(&path, json)
                    };
                    result.map_err(|e| mlua::Error::RuntimeError(e.to_string()))
                })?,
            )?;
            api.set(
                "move_item",
                scope.create_function(|_, (item, to): (String, Option<String>)| {
                    cell.borrow_mut()
                        .move_item(&item, to.as_deref())
                        .map_err(mlua::Error::RuntimeError)
                })?,
            )?;
            api.set(
                "location",
                scope.create_function(|_, ()| Ok(cell.borrow().location()))?,
            )?;
            api.set(
                "roll",
                scope.create_function(|_, expression: String| {
                    cell.borrow_mut()
                        .roll(&expression)
                        .map_err(mlua::Error::RuntimeError)
                })?,
            )?;
            api.set(
                "check",
                scope.create_function(|_, (skill, chance): (String, u32)| {
                    let _ = skill;
                    let check = cell
                        .borrow_mut()
                        .check(chance)
                        .map_err(mlua::Error::RuntimeError)?;
                    Ok((check.success, check.roll))
                })?,
            )?;
            api.set(
                "has",
                scope.create_function(|_, item: String| Ok(cell.borrow().has(&item)))?,
            )?;
            api.set(
                "fail",
                scope.create_function(|lua, message: String| refusal(lua, &message))?,
            )?;
            api.set(
                "run",
                scope.create_function(|_, line: String| {
                    let line = line.trim().trim_start_matches('/');
                    let (name, args) = line.split_once(' ').unwrap_or((line, ""));
                    Ok(match cell.borrow_mut().run(name, args) {
                        CommandResult::Done { text, .. } => (true, text),
                        CommandResult::Refused { text } | CommandResult::Ask { text, .. } => {
                            (false, text)
                        }
                        CommandResult::Unknown => {
                            (false, format!("There is no /{name} command here."))
                        }
                    })
                })?,
            )?;
            api.set(
                "items",
                scope
                    .create_function(|_, at: Option<String>| Ok(cell.borrow().items(place(at)?)))?,
            )?;
            api.set(
                "find_item",
                scope.create_function(|lua, (phrase, at): (String, Option<String>)| {
                    Ok(match cell.borrow_mut().find_item(&phrase, place(at)?) {
                        Ok(id) => (Some(id), None),
                        Err(why) => (None, Some(not_found(lua, why)?)),
                    })
                })?,
            )?;
            api.set(
                "find_items",
                scope.create_function(|lua, (phrase, at): (String, Option<String>)| {
                    Ok(match cell.borrow_mut().find_items(&phrase, place(at)?) {
                        Ok((ids, all)) => (Some(ids), None, all),
                        Err(why) => (None, Some(not_found(lua, why)?), false),
                    })
                })?,
            )?;
            api.set(
                "exits",
                scope.create_function(|lua, ()| {
                    let exits = cell.borrow().exits();
                    let exits = exits.iter().map(|way| exit_table(lua, way));
                    exits.collect::<mlua::Result<Vec<Table>>>()
                })?,
            )?;
            api.set(
                "find_exit",
                scope.create_function(|lua, phrase: String| {
                    Ok(match cell.borrow().find_exit(&phrase) {
                        Ok(way) => (Some(exit_table(lua, &way)?), None),
                        Err(why) => (None, Some(refusal(lua, &why)?)),
                    })
                })?,
            )?;
            api.set(
                "find_route",
                scope.create_function(|lua, phrase: String| {
                    Ok(match cell.borrow().find_route(&phrase) {
                        Ok(route) => {
                            let route = route.iter().map(|way| exit_table(lua, way));
                            (Some(route.collect::<mlua::Result<Vec<Table>>>()?), None)
                        }
                        Err(why) => (None, Some(refusal(lua, &why)?)),
                    })
                })?,
            )?;
            api.set(
                "move_player",
                scope.create_function(|_, room: String| {
                    cell.borrow_mut()
                        .move_player(&room)
                        .map_err(mlua::Error::RuntimeError)
                })?,
            )?;
            api.set(
                "describe",
                scope.create_function(|_, ()| Ok(cell.borrow().describe()))?,
            )?;
            api.set(
                "ways",
                scope.create_function(|_, ()| Ok(cell.borrow().ways_out()))?,
            )?;
            api.set(
                "can_see",
                scope.create_function(|_, ()| Ok(cell.borrow().can_see()))?,
            )?;
            api.set(
                "name",
                scope.create_function(|_, id: String| Ok(cell.borrow().name(&id)))?,
            )?;
            let (first, second): (Value, Value) = match args {
                CallArgs::Command(args) => function.call((api, args))?,
                CallArgs::After(args, text) => function.call((api, args, text))?,
                CallArgs::Tool(params) => function.call((api, lua.to_value(params)?))?,
                CallArgs::Bare => function.call(api)?,
                CallArgs::Key(key) => function.call((api, key))?,
            };
            Ok(match (first, second) {
                (Value::String(s), _) => Outcome::Text(s.to_str()?.to_owned()),
                (Value::Table(t), _) => match t.get::<Option<String>>("__talecraft_fail")? {
                    Some(message) => match t.get::<Option<Vec<String>>>("choices")? {
                        Some(choices) => Outcome::Ask(message, choices),
                        None => Outcome::Fail(message),
                    },
                    None => {
                        let lines: Vec<String> =
                            t.sequence_values::<String>().collect::<mlua::Result<_>>()?;
                        Outcome::Lines(lines)
                    }
                },
                (Value::Boolean(false), Value::String(message)) => {
                    Outcome::Fail(message.to_str()?.to_owned())
                }
                (Value::Boolean(false), _) => Outcome::Fail("You can't do that.".to_owned()),
                _ => Outcome::Nothing,
            })
        })
    }

    /// Calls a hook, panel or context function and returns its lines. One that errors
    /// is rolled back and its file disabled; `Err` is the message to show.
    fn lines(&self, ctx: &mut Ctx<'_>, f: &ScriptFn) -> Result<Vec<String>, String> {
        if self.is_disabled(&f.file) {
            return Ok(Vec::new());
        }
        let mark = ctx.mark();
        match self.call(ctx, &f.run, CallArgs::Bare) {
            Ok(Outcome::Nothing) => Ok(Vec::new()),
            Ok(Outcome::Text(text)) => Ok(vec![text]),
            Ok(Outcome::Lines(lines)) => Ok(lines),
            Ok(Outcome::Fail(message) | Outcome::Ask(message, _)) => {
                ctx.roll_back(mark);
                Ok(vec![message])
            }
            Err(e) => {
                ctx.roll_back(mark);
                self.disable(&f.file, &e);
                Err(format!(
                    "(script error in {}: {}. The script is now disabled; the game goes on.)",
                    f.file,
                    short_error(&e)
                ))
            }
        }
    }

    /// The screen to show now, and the script's that draws it.
    fn screen(&self, ctx: &mut Ctx<'_>) -> Option<(&ScriptScreen, Canvas)> {
        for screen in self.screens.iter().filter(|s| !self.is_disabled(&s.file)) {
            let drawn = self.call(ctx, &screen.draw, CallArgs::Bare);
            let text = match drawn {
                Ok(Outcome::Text(text)) => text,
                Ok(Outcome::Lines(lines)) if !lines.is_empty() => lines.join("\n"),
                Ok(_) => continue,
                Err(e) => {
                    self.disable(&screen.file, &e);
                    continue;
                }
            };
            let keys = match &screen.keys {
                Value::Function(list) => self.call_for_keys(ctx, list),
                Value::Table(keys) => key_list(keys),
                _ => Ok(Vec::new()),
            };
            match keys {
                Ok(keys) => return Some((screen, Canvas::new(&text, keys, screen.every))),
                Err(e) => self.disable(&screen.file, &e),
            }
        }
        None
    }

    /// Keys that depend on the moment: the function returns them as lines, `a Strike`.
    fn call_for_keys(
        &self,
        ctx: &mut Ctx<'_>,
        list: &Function,
    ) -> mlua::Result<Vec<(String, String)>> {
        let lines = match self.call(ctx, list, CallArgs::Bare)? {
            Outcome::Lines(lines) => lines,
            Outcome::Text(line) => vec![line],
            _ => Vec::new(),
        };
        let pair = |line: String| {
            let (key, what) = line.split_once(' ').unwrap_or((&line, ""));
            (key.to_lowercase(), what.trim().to_owned())
        };
        Ok(lines.into_iter().map(pair).collect())
    }

    /// Runs what a screen does on a key or a tick.
    fn act(
        &self,
        ctx: &mut Ctx<'_>,
        file: &str,
        run: Option<&Function>,
        args: CallArgs<'_>,
    ) -> CommandResult {
        let Some(run) = run else {
            return CommandResult::Unknown;
        };
        match self.call(ctx, run, args) {
            Ok(Outcome::Text(text)) => ctx.done(text),
            Ok(Outcome::Lines(lines)) => ctx.done(lines.join("\n")),
            Ok(Outcome::Nothing) => ctx.done(""),
            Ok(Outcome::Fail(text) | Outcome::Ask(text, _)) => ctx.fail(text),
            Err(e) => self.failed(ctx, file, &e),
        }
    }

    fn disable(&self, file: &str, error: &mlua::Error) {
        self.disabled
            .borrow_mut()
            .insert(file.to_owned(), short_error(error));
    }

    fn is_disabled(&self, file: &str) -> bool {
        self.disabled.borrow().contains_key(file)
    }

    /// Turns a runtime error into a refusal and disables the script's file.
    fn failed(&self, ctx: &mut Ctx<'_>, file: &str, error: &mlua::Error) -> CommandResult {
        self.disable(file, error);
        ctx.fail(format!(
            "(script error in {file}: {}. The script is now disabled; the game goes on.)",
            short_error(error)
        ))
    }
}

/// The scripts' commands, as a mechanic.
struct ScriptCommands(Rc<Inner>);

impl Mechanic for ScriptCommands {
    fn name(&self) -> &'static str {
        "scripts"
    }

    fn tools(&self) -> Vec<ToolDef> {
        self.0
            .tools
            .iter()
            .filter(|t| !self.0.is_disabled(&t.file))
            .map(|t| t.def.clone())
            .collect()
    }

    fn call_tool(&self, ctx: &mut Ctx<'_>, name: &str, args: &serde_json::Value) -> CommandResult {
        let Some(tool) = self.0.tools.iter().find(|t| t.def.name == name) else {
            return CommandResult::Unknown;
        };
        match self.0.call(ctx, &tool.run, CallArgs::Tool(args)) {
            Ok(Outcome::Text(text)) => ctx.done(text),
            Ok(Outcome::Lines(lines)) => ctx.done(lines.join("\n")),
            Ok(Outcome::Nothing) => ctx.done("Done."),
            Ok(Outcome::Fail(message)) => ctx.fail(message),
            Ok(Outcome::Ask(question, choices)) => ctx.ask(question, choices),
            Err(e) => self.0.failed(ctx, &tool.file, &e),
        }
    }

    fn problems(&self) -> Vec<(String, String)> {
        let disabled = self.0.disabled.borrow();
        disabled
            .iter()
            .map(|(f, p)| (f.clone(), p.clone()))
            .collect()
    }

    fn choices(&self, ctx: &mut Ctx<'_>, command: &str) -> Vec<String> {
        let Some(script) = self.0.commands.iter().find(|c| c.spec.name == command) else {
            return Vec::new();
        };
        let Some(list) = &script.takes else {
            return Vec::new();
        };
        let list = ScriptFn {
            file: script.file.clone(),
            title: String::new(),
            order: 0,
            run: list.clone(),
        };
        // Nothing to suggest if it breaks; `!mechanics` says what did.
        self.0.lines(ctx, &list).unwrap_or_default()
    }

    fn on_turn(&self, ctx: &mut Ctx<'_>) -> Vec<String> {
        let mut out = Vec::new();
        for hook in &self.0.turns {
            match self.0.lines(ctx, hook) {
                Ok(lines) => out.extend(lines),
                Err(message) => out.push(message),
            }
        }
        out
    }

    fn canvas(&self, ctx: &mut Ctx<'_>) -> Option<Canvas> {
        self.0.screen(ctx).map(|(_, canvas)| canvas)
    }

    fn key(&self, ctx: &mut Ctx<'_>, key: &str) -> CommandResult {
        let mark = ctx.mark();
        let Some((screen, _)) = self.0.screen(ctx) else {
            return CommandResult::Unknown;
        };
        ctx.roll_back(mark); // drawing changes nothing
        let run = screen.key.as_ref();
        self.0.act(ctx, &screen.file, run, CallArgs::Key(key))
    }

    fn tick(&self, ctx: &mut Ctx<'_>) -> CommandResult {
        let mark = ctx.mark();
        let Some((screen, _)) = self.0.screen(ctx) else {
            return CommandResult::Unknown;
        };
        ctx.roll_back(mark); // drawing changes nothing
        let run = screen.tick.as_ref();
        self.0.act(ctx, &screen.file, run, CallArgs::Bare)
    }

    fn panels(&self, ctx: &mut Ctx<'_>) -> Vec<Panel> {
        self.0
            .panels
            .iter()
            .filter(|p| !self.0.is_disabled(&p.file))
            .map(|p| Panel {
                title: p.title.clone(),
                lines: self.0.lines(ctx, p).unwrap_or_else(|message| vec![message]),
            })
            .filter(|p| !p.lines.is_empty())
            .collect()
    }

    fn context(&self, ctx: &mut Ctx<'_>) -> Vec<String> {
        // A note that errors is disabled quietly: the narrator can't do anything about it.
        self.0
            .contexts
            .iter()
            .flat_map(|note| self.0.lines(ctx, note).unwrap_or_default())
            .collect()
    }

    fn commands(&self) -> Vec<CommandSpec> {
        self.0.commands.iter().map(|c| c.spec.clone()).collect()
    }

    fn run(&self, ctx: &mut Ctx<'_>, command: &str, args: &str) -> CommandResult {
        let Some(script) = self.0.commands.iter().find(|c| c.spec.name == command) else {
            return CommandResult::Unknown;
        };
        if self.0.is_disabled(&script.file) {
            return ctx.fail(format!(
                "(/{command} comes from {}, which was disabled after an error.)",
                script.file
            ));
        }
        match self.0.call(ctx, &script.run, CallArgs::Command(args)) {
            Ok(Outcome::Text(text)) => ctx.done(text),
            Ok(Outcome::Lines(lines)) => ctx.done(lines.join("\n")),
            Ok(Outcome::Nothing) => ctx.done("Done."),
            Ok(Outcome::Fail(message)) => ctx.fail(message),
            Ok(Outcome::Ask(question, choices)) => ctx.ask(question, choices),
            Err(e) => self.0.failed(ctx, &script.file, &e),
        }
    }
}

/// The scripts' mixins, as command hooks.
struct ScriptHooks(Rc<Inner>);

impl CommandHooks for ScriptHooks {
    fn before(&self, ctx: &mut Ctx<'_>, command: &str, args: &str) -> Option<CommandResult> {
        for mixin in self.0.mixins.iter().filter(|m| m.target == command) {
            if self.0.is_disabled(&mixin.file) {
                continue;
            }
            for function in [&mixin.before, &mixin.replace].into_iter().flatten() {
                match self.0.call(ctx, function, CallArgs::Command(args)) {
                    Ok(Outcome::Nothing) => {}
                    Ok(Outcome::Lines(lines)) => return Some(ctx.done(lines.join("\n"))),
                    Ok(Outcome::Text(text)) => return Some(ctx.done(text)),
                    Ok(Outcome::Fail(message)) => return Some(ctx.fail(message)),
                    Ok(Outcome::Ask(question, choices)) => return Some(ctx.ask(question, choices)),
                    Err(e) => return Some(self.0.failed(ctx, &mixin.file, &e)),
                }
            }
        }
        None
    }

    fn after(&self, ctx: &mut Ctx<'_>, command: &str, args: &str, mut text: String) -> String {
        for mixin in self.0.mixins.iter().filter(|m| m.target == command) {
            let Some(function) = &mixin.after else {
                continue;
            };
            if self.0.is_disabled(&mixin.file) {
                continue;
            }
            match self.0.call(ctx, function, CallArgs::After(args, &text)) {
                Ok(Outcome::Text(new)) => text = new,
                Ok(_) => {}
                Err(e) => {
                    self.0.disable(&mixin.file, &e);
                    text.push_str(&format!(
                        "\n(script error in {}: {}. The script is now disabled.)",
                        mixin.file,
                        short_error(&e)
                    ));
                }
            }
        }
        text
    }
}
