//! Luma's declarative widget runtime. The host owns all I/O and activation.
mod config;
mod connection;
mod feed;
mod history;
mod layout;
mod live;
mod login;
mod memory;
mod mirror;
pub use config::{Field, Kind, Size};
pub use connection::{Access, Command, Connection, Plan, Request, SDK, Server, Values};
pub use feed::{Action, Failure, Method, Scheme, fetch, valid_token, validate_url};
pub use history::{History, HistoryMonth, HistoryPrice, HistoryStyle};
pub use layout::{Band, ICONS, Row, Span};
pub use live::{Link, Live, Message, Sender, base64, frame};
pub use login::{Choice, Login, LoginField, LoginKind, Session, SignInError};
pub use memory::valid_state;
pub use mirror::validate_mirror;
use mlua::{
    ChunkMode, Function, HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, VmState,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    cell::Cell,
    collections::BTreeMap,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Source {
    pub code: String,
    pub url: String,
    pub lan: bool,
    pub settings: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub feeds: BTreeMap<String, Feed>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub images: BTreeMap<String, Feed>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub actions: BTreeMap<String, Action>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mirror: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub inventory: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feed {
    pub url: String,
    #[serde(default)]
    pub lan: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub width: u8,
    pub height: u8,
    pub refresh: u32,
    // One removed or newer provider must not make all saved preferences unreadable.
    #[serde(default, deserialize_with = "known_provider")]
    pub provider: Option<Provider>,
    #[serde(default)]
    pub instance: u8,
    #[serde(default)]
    pub sizes: Vec<Size>,
    #[serde(default)]
    pub settings: Vec<Field>,
    #[serde(default)]
    pub forecast: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<Connection>,
}

fn known_provider<'de, D: serde::Deserializer<'de>>(
    source: D,
) -> Result<Option<Provider>, D::Error> {
    let name = Option::<Value>::deserialize(source)?;
    Ok(name.and_then(|name| serde_json::from_value(name).ok()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Greeting,
    Weather,
    Crypto,
    Stocks,
    Apps,
    Inputs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TileState {
    On,
    Off,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    /// Drawn as a square button with an icon for its state instead of a full row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile: Option<TileState>,
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
    pub action: Option<String>,
}

pub struct Frame {
    pub manifest: Manifest,
    pub rows: Vec<Line>,
    pub state: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Line {
    Item(Item),
    Text(String),
    Headline(String),
    Caption(String),
    Row(Row),
    Layout {
        kind: String,
        columns: usize,
        gap: f32,
        items: Vec<Line>,
    },
    /// Only as the first line: the rest of the card is to the right of it.
    Side {
        width: f32,
        items: Vec<Line>,
    },
    Divider(String),
    History(Box<History>),
    #[serde(untagged)]
    Chart {
        #[serde(flatten)]
        series: Series,
        color: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Series {
    Progress(f32),
    Bars(Vec<f32>),
    Sparkline(Vec<f32>),
    Curve(Vec<f32>),
}

struct Program {
    lua: Lua,
    manifest: Manifest,
    render: Function,
    requests: mlua::Value,
    actions: mlua::Value,
    live: mlua::Value,
    update: Option<Function>,
    settings: Value,
}

fn invalid(message: &str) -> mlua::Error {
    mlua::Error::runtime(message)
}

fn label(value: String, limit: usize) -> mlua::Result<String> {
    if value.trim().is_empty() || value.chars().count() > limit || value.contains(char::is_control)
    {
        return Err(invalid("Expected a short, single-line label"));
    }
    Ok(value)
}

fn sandbox() -> mlua::Result<(Lua, Table)> {
    let lua = Lua::new_with(
        StdLib::MATH | StdLib::STRING | StdLib::TABLE,
        LuaOptions::default(),
    )?;
    lua.set_memory_limit(2 * 1024 * 1024)?;
    let globals = lua.globals();
    let env = lua.create_table()?;
    // No pcall/coroutines (a budget error must end execution), loaders, metatables,
    // module searchers, I/O, debug hooks or host handles. Strings also have an
    // implicit __index, so restrict the original library, not just the environment.
    for name in [
        "assert", "ipairs", "pairs", "next", "tonumber", "tostring", "type", "math", "string",
    ] {
        env.set(name, globals.get::<mlua::Value>(name)?)?;
    }
    let strings = globals.get::<Table>("string")?;
    for name in [
        "dump", "rep", "find", "match", "gmatch", "gsub", "pack", "unpack", "packsize",
    ] {
        strings.set(name, mlua::Nil)?;
    }
    let table = lua.create_table()?;
    table.set(
        "insert",
        globals.get::<Table>("table")?.get::<Function>("insert")?,
    )?;
    env.set("table", table)?;
    let ui: Table = lua.load(include_str!("ui.lua")).eval()?;
    env.set("ui", ui)?;
    let started = Instant::now();
    let remaining = Cell::new(200);
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(1000),
        move |_, _| {
            if remaining.get() == 0 || started.elapsed() > Duration::from_millis(50) {
                return Err(invalid("Widget execution budget exceeded"));
            }
            remaining.set(remaining.get() - 1);
            Ok(VmState::Continue)
        },
    )?;
    Ok((lua, env))
}

fn valid_key(key: &str) -> bool {
    (1..=32).contains(&key.len())
        && key.as_bytes()[0].is_ascii_alphabetic()
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl Source {
    /// A connection is the only source of its widget's data. Fixed actions stay available.
    pub fn connection_compatible(&self) -> bool {
        self.url.is_empty()
            && self.feeds.is_empty()
            && self.images.is_empty()
            && !self.mirror
            && !self.inventory
            && !self.lan
    }

    pub fn bounded(&self) -> bool {
        !self.code.is_empty()
            && self.code.len() <= 32768
            && self.settings.len() <= 4096
            && validate_url(&self.url, self.lan)
            && (!self.mirror || (!self.lan && validate_mirror(&self.url)))
            && self.feeds.len() <= 3
            && self.images.len() <= 2
            && self.feeds.iter().chain(&self.images).all(|(name, feed)| {
                valid_key(name)
                    && feed.refresh.is_none_or(|s| (60..=86400).contains(&s))
                    && feed.auth.as_deref().is_none_or(valid_key)
                    && !feed.url.is_empty()
                    && validate_url(&feed.url, feed.lan)
            })
            && self.images.values().all(|f| f.auth.is_none())
            && self.actions.len() <= 12
            && self
                .actions
                .iter()
                .all(|(name, action)| valid_key(name) && action.valid())
    }

    fn program(&self) -> mlua::Result<Program> {
        if !self.bounded() {
            return Err(invalid(
                "Check source, settings, URLs, refresh intervals (60..86400) and bindings (3 feeds, 2 images, 12 actions max)",
            ));
        }
        let mut settings = serde_json::from_str::<Value>(if self.settings.is_empty() {
            "{}"
        } else {
            &self.settings
        })
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| invalid("Settings must be a JSON object"))?;
        let (lua, env) = sandbox()?;
        let widget: Table = lua
            .load(&self.code)
            .set_name("widget.lua")
            .set_mode(ChunkMode::Text)
            .set_environment(env)
            .eval()?;
        let name = label(widget.raw_get("name")?, 28)?;
        let sizes = config::sizes(&widget)?;
        let [width, height] = self.size.unwrap_or(sizes[0]);
        if !sizes.contains(&[width, height]) {
            return Err(invalid("Choose a declared widget size"));
        }
        let fields = config::fields(&widget, &mut settings)?;
        let refresh = widget.raw_get::<Option<u32>>("refresh")?.unwrap_or(300);
        let provider = widget
            .raw_get::<Option<String>>("provider")?
            .map(|name| {
                serde_json::from_value(Value::String(name)).map_err(|_| invalid("Unknown provider"))
            })
            .transpose()?;
        let instance = widget
            .raw_get::<Option<u8>>("instance")?
            .unwrap_or_default();
        let connection = Connection::parse(&widget)?;
        let requests: mlua::Value = widget.raw_get("requests")?;
        let actions: mlua::Value = widget.raw_get("actions")?;
        let live: mlua::Value = widget.raw_get("live")?;
        if let Some(connection) = &connection {
            if provider.is_some() || !self.connection_compatible() {
                return Err(invalid(
                    "A connection supplies all data. Remove the provider, feeds, images and LAN access.",
                ));
            }
            // A function needs the owner's settings and time, so it is checked when it runs.
            let ready = |value: &mlua::Value, required: bool| match value {
                mlua::Value::Table(table) => Ok(Some(table.clone())),
                mlua::Value::Function(_) => Ok(None),
                mlua::Value::Nil if !required => Ok(None),
                mlua::Value::Nil if connection.mqtt() => {
                    Err(invalid("An MQTT connection needs live topics"))
                }
                mlua::Value::Nil => Err(invalid("A connection needs requests or live")),
                _ => Err(invalid(
                    "requests, actions and live are tables or functions",
                )),
            };
            let live = ready(&live, connection.mqtt() || requests.is_nil())?;
            Plan::parse(
                connection,
                ready(&requests, false)?,
                ready(&actions, false)?,
                live,
            )?;
        }
        let forecast = widget.raw_get::<bool>("forecast")?;
        if (forecast || self.mirror) && provider != Some(Provider::Weather) {
            return Err(invalid("forecast and mirror require the weather provider"));
        }
        if self.inventory
            && (!matches!(provider, Some(Provider::Apps | Provider::Inputs))
                || !self.url.is_empty())
        {
            return Err(invalid(
                "Inventory requires the apps or inputs provider and no primary URL",
            ));
        }
        if !(1..=4).contains(&width)
            || !(1..=2).contains(&height)
            || !(60..=86400).contains(&refresh)
        {
            return Err(invalid("Expected size {1..4, 1..2} and refresh 60..86400"));
        }
        Ok(Program {
            lua,
            manifest: Manifest {
                name,
                width,
                height,
                refresh,
                provider,
                instance,
                sizes,
                settings: fields,
                forecast,
                connection,
            },
            render: widget.raw_get("render")?,
            requests,
            actions,
            live,
            update: widget.raw_get("update")?,
            settings,
        })
    }

    /// Apply the context's new `messages` to its `live` state, then ask for the connection's
    /// requests, actions and live source with these settings, time and replies so far.
    pub fn plan(&self, time: &Value, context: &Value) -> Result<Plan, String> {
        self.program()
            .and_then(|p| p.plan(time, context.clone()))
            .map_err(diagnostic)
    }

    pub fn inspect(&self) -> Result<Manifest, String> {
        self.program().map(|p| p.manifest).map_err(diagnostic)
    }

    pub fn run(&self, time: &Value, data: &Value) -> Result<(Manifest, Vec<Line>), String> {
        self.run_with(time, data, &Value::Null)
    }

    pub fn run_with(
        &self,
        time: &Value,
        data: &Value,
        context: &Value,
    ) -> Result<(Manifest, Vec<Line>), String> {
        self.render_frame(time, data, context)
            .map(|f| (f.manifest, f.rows))
    }

    pub fn render_frame(
        &self,
        time: &Value,
        data: &Value,
        context: &Value,
    ) -> Result<Frame, String> {
        self.program()
            .and_then(|p| p.run(time, data, context))
            .map_err(diagnostic)
    }
}

fn diagnostic(error: mlua::Error) -> String {
    error.to_string().chars().take(400).collect()
}

impl Program {
    fn context(&self, time: &Value, data: &Value, context: &Value) -> mlua::Result<Table> {
        let ctx = self.lua.create_table()?;
        self.lua
            .load(include_str!("context.lua"))
            .call::<()>((ctx.clone(), self.lua.to_value(context)?))?;
        ctx.set("time", self.lua.to_value(time)?)?;
        let size = self.lua.create_table()?;
        size.set("width", self.manifest.width)?;
        size.set("height", self.manifest.height)?;
        ctx.set("size", size)?;
        ctx.set("settings", self.lua.to_value(&self.settings)?)?;
        ctx.set("data", self.lua.to_value(data)?)?;
        Ok(ctx)
    }

    fn plan(&self, time: &Value, mut context: Value) -> mlua::Result<Plan> {
        let Some(connection) = &self.manifest.connection else {
            return Ok(Plan::default());
        };
        let messages = context.get_mut("messages").map(Value::take);
        let (state, refused) = match messages.as_ref().and_then(Value::as_array) {
            Some(messages) => self.receive(connection.mqtt(), time, &context, messages)?,
            None => (context["live"].clone(), None),
        };
        context["live"] = state.clone();
        let build = |value: &mlua::Value| match value {
            mlua::Value::Function(build) => {
                build.call(self.context(time, &Value::Null, &context)?)
            }
            mlua::Value::Table(table) => Ok(Some(table.clone())),
            _ => Ok(None),
        };
        let [requests, actions, live] = [&self.requests, &self.actions, &self.live].map(build);
        Ok(Plan {
            state,
            refused,
            ..Plan::parse(connection, requests?, actions?, live?)?
        })
    }

    /// `ctx.live` after these messages. Without `update`, a WebSocket keeps its latest
    /// message and MQTT the latest payload of each topic.
    fn receive(
        &self,
        mqtt: bool,
        time: &Value,
        context: &Value,
        messages: &[Value],
    ) -> mlua::Result<(Value, Option<String>)> {
        let before = &context["live"];
        if messages.is_empty() {
            return Ok((before.clone(), None));
        }
        let ctx = self.context(time, &Value::Null, context)?;
        for message in messages {
            let value = self.lua.to_value(message)?;
            let next = if let Some(update) = &self.update {
                match update.call::<(Option<Table>, Option<String>)>((ctx.clone(), value))? {
                    (Some(next), _) => next,
                    (None, None) => continue,
                    (None, Some(reason)) => {
                        let reason = connection::one_line(&reason);
                        return Ok((before.clone(), Some(reason.unwrap_or_default())));
                    }
                }
            } else if mqtt {
                let live = ctx.raw_get::<Table>("live")?;
                let name = message["name"].as_str().unwrap_or_default();
                live.raw_set(name, self.lua.to_value(&message["payload"])?)?;
                live
            } else if let mlua::Value::Table(next) = value {
                next
            } else {
                continue;
            };
            ctx.raw_set("live", next)?;
        }
        let state = connection::json(ctx.raw_get("live")?, 8, &mut 4096)?;
        if state.to_string().len() > live::MESSAGE {
            return Err(invalid("ctx.live allows at most 64 KiB"));
        }
        Ok((state, None))
    }

    fn run(self, time: &Value, data: &Value, context: &Value) -> mlua::Result<Frame> {
        let card: Table = self.render.call(self.context(time, data, context)?)?;
        let state = memory::parse(&card)?;
        // What stands beside the rows does not take one of them.
        let side = card
            .raw_get::<Table>(1)
            .and_then(|first| first.raw_get::<String>(1))
            .is_ok_and(|kind| kind == "side");
        let side = usize::from(side);
        let lines = parse_lines(card, 0, &mut 32, 6 + side)?;
        if matches!(lines.as_slice(), [Line::History(_)])
            && (!(2..=4).contains(&self.manifest.width) || self.manifest.height != 2)
        {
            return Err(invalid("History requires size {2..4, 2}"));
        }
        let tile = |line: &Line| matches!(line, Line::Item(item) if item.tile.is_some());
        if lines.iter().any(tile)
            && (side == 0
                || !lines[1..].iter().all(tile)
                || lines.len() - 1 > usize::from(self.manifest.height))
        {
            return Err(invalid(
                "Tiles stand beside a side, one per grid row and without other rows",
            ));
        }
        if lines.iter().any(|line| matches!(line, Line::Item(_)))
            && lines
                .iter()
                .any(|line| matches!(line, Line::Row(row) if row.top.is_some() || row.center))
        {
            return Err(invalid("Interactive cards require equal-height rows"));
        }
        if lines.len() - side > usize::from(self.manifest.height) * 3
            && !lines[side..]
                .iter()
                .all(|line| matches!(line,Line::Row(row) if row.top.is_some()))
        {
            return Err(invalid("Use one to three rows per grid row"));
        }
        Ok(Frame {
            manifest: self.manifest,
            rows: lines,
            state,
        })
    }
}

fn parse_lines(
    card: Table,
    depth: usize,
    budget: &mut usize,
    limit: usize,
) -> mlua::Result<Vec<Line>> {
    let len = card.raw_len();
    if !(1..=limit).contains(&len) || depth > 3 || len > *budget {
        return Err(invalid("Layout exceeds depth, item or line budget"));
    }
    *budget -= len;
    let mut lines = Vec::with_capacity(len);
    for i in 1..=len {
        let row = card.raw_get::<Table>(i)?;
        let fraction = |value: f32| {
            if (0.0..=1.0).contains(&value) {
                Ok(value)
            } else {
                Err(invalid("Expected a fraction from 0 to 1"))
            }
        };
        lines.push(match row.raw_get::<String>(1)?.as_str() {
            kind @ ("item" | "tile") if depth == 0 => {
                let options = row.raw_get::<Table>(3)?;
                let id = options.raw_get::<String>("id")?;
                let action = options.raw_get::<Option<String>>("action")?;
                if !valid_key(&id)
                    || action.as_deref().is_some_and(|key| !valid_key(key))
                    || lines
                        .iter()
                        .any(|l| matches!(l, Line::Item(other) if other.id == id))
                {
                    return Err(invalid("Use unique item IDs and valid named actions"));
                }
                let tile = if kind == "tile" {
                    Some(match options.raw_get::<String>("state")?.as_str() {
                        "on" => TileState::On,
                        "off" => TileState::Off,
                        "unknown" if action.is_none() => TileState::Unknown,
                        _ => {
                            return Err(invalid("A tile is on, off, or unknown without an action"));
                        }
                    })
                } else {
                    None
                };
                Line::Item(Item {
                    tile,
                    id,
                    action,
                    label: label(row.raw_get(2)?, 96)?,
                    detail: options
                        .raw_get::<Option<String>>("detail")?
                        .map(|s| label(s, 96))
                        .transpose()?,
                })
            }
            "side" if depth == 0 && i == 1 && len > 1 => {
                let width = row.raw_get::<Option<f32>>("width")?.unwrap_or(0.5);
                if !(0.2..=0.8).contains(&width) {
                    return Err(invalid("side takes a width from 0.2 to 0.8 of the card"));
                }
                let items = parse_lines(row.raw_get(2)?, depth + 1, budget, 6)?;
                Line::Side { width, items }
            }
            "headline" => Line::Headline(label(row.raw_get(2)?, 96)?),
            "caption" => Line::Caption(label(row.raw_get(2)?, 96)?),
            "text" => Line::Text(label(row.raw_get(2)?, 96)?),
            "row" => Line::Row(Row::parse(row.raw_get(2)?)?),
            "divider" => Line::Divider(layout::color(&row.raw_get(2)?)?),
            "history" => {
                if depth != 0 || len != 1 {
                    return Err(invalid("History must be the only line in a card"));
                }
                Line::History(Box::new(History::parse(&card, &row)?))
            }
            kind @ ("grid" | "stack" | "column") => {
                // A week fits in one grid. Cards, stacks and columns retain the six-line limit.
                let limit = if kind == "grid" { 7 } else { 6 };
                let items = parse_lines(row.raw_get(2)?, depth + 1, budget, limit)?;
                let columns = if kind == "grid" {
                    row.raw_get::<Option<usize>>("columns")?
                        .unwrap_or(items.len())
                } else {
                    1
                };
                let gap = row
                    .raw_get::<Option<f32>>("gap")?
                    .unwrap_or(if kind == "grid" { 8. } else { 0. });
                if !(1..=limit).contains(&columns) || !(0.0..=48.).contains(&gap) {
                    return Err(invalid("Invalid columns or gap"));
                }
                Line::Layout {
                    kind: kind.into(),
                    columns,
                    gap,
                    items,
                }
            }
            kind @ ("progress" | "bars" | "sparkline" | "curve") => {
                let color = match row.raw_get::<Option<Table>>(3)? {
                    Some(options) => layout::color(&options)?,
                    None => "white".into(),
                };
                let series = if kind == "progress" {
                    Series::Progress(fraction(row.raw_get(2)?)?)
                } else if kind == "curve" {
                    Series::Curve(layout::curve(row.raw_get(2)?)?)
                } else {
                    let values: Table = row.raw_get(2)?;
                    if !(1..=32).contains(&values.raw_len()) {
                        return Err(invalid("Expected 1..32 bars"));
                    }
                    let samples = (1..=values.raw_len())
                        .map(|i| fraction(values.raw_get(i)?))
                        .collect::<mlua::Result<_>>()?;
                    if kind == "bars" {
                        Series::Bars(samples)
                    } else {
                        Series::Sparkline(samples)
                    }
                };
                Line::Chart { series, color }
            }
            _ => return Err(invalid("Unknown row type")),
        });
    }
    Ok(lines)
}
