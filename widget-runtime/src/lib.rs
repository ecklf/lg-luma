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
    collections::{BTreeMap, BTreeSet},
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

const BUTTONS: usize = 12;
/// Room for the focus of a button next to another one.
pub const BUTTON_GAP: f32 = 10.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ButtonState {
    On,
    Off,
    /// Not reported yet, so there is nothing sensible to press.
    Unknown,
}

/// A script says what a button is. Its shape, focus and status belong to the host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Button {
    pub id: String,
    pub label: String,
    pub icon: Option<String>,
    /// An image that takes the place of everything else once it has loaded.
    pub image: Option<String>,
    /// Whether a large image shows the label while it has the focus.
    pub caption: bool,
    pub state: Option<ButtonState>,
    pub value: Option<String>,
    /// What "on" looks like, if not the usual amber.
    pub color: Option<String>,
    pub detail: Option<String>,
    /// A binding of the owner, or a key of `Frame::actions`.
    pub action: Option<String>,
}

pub struct Frame {
    pub manifest: Manifest,
    pub rows: Vec<Line>,
    pub state: Option<Value>,
    /// What the buttons send to the widget's own connection.
    pub actions: BTreeMap<String, Command>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Line {
    Button(Button),
    Text(String),
    Headline(String),
    Caption(String),
    Row(Row),
    Layout {
        kind: String,
        columns: usize,
        /// Relative column widths. Empty means equal ones.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        widths: Vec<f32>,
        gap: f32,
        items: Vec<Line>,
    },
    /// A picture as large as its place allows.
    Image(String),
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

/// Every button of a card, in reading order.
pub fn buttons(lines: &[Line]) -> Vec<&Button> {
    lines
        .iter()
        .flat_map(|line| match line {
            Line::Button(button) => vec![button],
            Line::Layout { items, .. } => buttons(items),
            _ => vec![],
        })
        .collect()
}

struct Program {
    lua: Lua,
    manifest: Manifest,
    render: Function,
    requests: mlua::Value,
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
                _ => Err(invalid("requests and live are tables or functions")),
            };
            let live = ready(&live, connection.mqtt() || requests.is_nil())?;
            Plan::parse(connection, ready(&requests, false)?, live)?;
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
            live,
            update: widget.raw_get("update")?,
            settings,
        })
    }

    /// Apply the context's new `messages` to its `live` state, then ask for the connection's
    /// requests and live source with these settings, time and replies so far.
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
        let [requests, live] = [&self.requests, &self.live].map(build);
        Ok(Plan {
            state,
            refused,
            ..Plan::parse(connection, requests?, live?)?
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
        let mut parser = Parser {
            connection: self.manifest.connection.as_ref(),
            budget: 32,
            ids: BTreeSet::new(),
            actions: BTreeMap::new(),
        };
        let lines = parser.lines(card, 0, 6)?;
        let placed = |line: &Line| matches!(line, Line::Row(row) if row.top.is_some());
        if matches!(lines.as_slice(), [Line::History(_)])
            && (!(2..=4).contains(&self.manifest.width) || self.manifest.height != 2)
        {
            return Err(invalid("History requires size {2..4, 2}"));
        }
        if !parser.ids.is_empty()
            && lines
                .iter()
                .any(|line| placed(line) || matches!(line, Line::Row(row) if row.center))
        {
            return Err(invalid(
                "Luma places the rows of a card with buttons. Remove top and center",
            ));
        }
        if lines.len() > usize::from(self.manifest.height) * 3 && !lines.iter().all(placed) {
            return Err(invalid("Use one to three rows per grid row"));
        }
        let actions = parser.actions;
        Ok(Frame {
            manifest: self.manifest,
            rows: lines,
            state,
            actions,
        })
    }
}

/// Collects what the lines of one card share, however deep they are.
struct Parser<'a> {
    connection: Option<&'a Connection>,
    budget: usize,
    ids: BTreeSet<String>,
    actions: BTreeMap<String, Command>,
}

impl Parser<'_> {
    fn button(&mut self, options: &Table) -> mlua::Result<Button> {
        connection::only(
            options,
            &[
                "label", "icon", "image", "caption", "state", "value", "color", "detail", "action",
                "id",
            ],
        )?;
        let text = |key: &str, limit| {
            options
                .raw_get::<Option<String>>(key)?
                .map(|value| label(value, limit))
                .transpose()
        };
        let name = text("label", 96)?.ok_or_else(|| invalid("A button needs a label"))?;
        let id = text("id", 96)?.unwrap_or_else(|| name.clone());
        if self.ids.len() == BUTTONS {
            return Err(invalid("A card has at most 12 buttons"));
        }
        if !self.ids.insert(id.clone()) {
            return Err(invalid("Give buttons with the same label different ids"));
        }
        let icon = options.raw_get::<Option<String>>("icon")?;
        if icon
            .as_deref()
            .is_some_and(|icon| ICONS.binary_search(&icon).is_err())
        {
            return Err(invalid("Unknown button icon"));
        }
        let state = match options.raw_get::<Option<String>>("state")?.as_deref() {
            None => None,
            Some("on") => Some(ButtonState::On),
            Some("off") => Some(ButtonState::Off),
            Some("unknown") => Some(ButtonState::Unknown),
            _ => return Err(invalid("state is \"on\", \"off\" or \"unknown\"")),
        };
        let color = options
            .raw_get::<Option<String>>("color")?
            .map(|_| layout::color(options))
            .transpose()?;
        let action = match options.raw_get::<mlua::Value>("action")? {
            mlua::Value::Nil => None,
            mlua::Value::String(name) => {
                let name = name.to_str()?.to_owned();
                if !valid_key(&name) {
                    return Err(invalid("Name an action like living_room"));
                }
                Some(name)
            }
            mlua::Value::Table(entry) => {
                let connection = self.connection.ok_or_else(|| {
                    invalid("An action needs a connection, or the name of a binding")
                })?;
                let command = Command::parse(connection, &entry)?;
                // Part of the button's identity: a press never sends what a later render
                // put in its place. No binding of the owner can have such a name.
                let key = command.key();
                self.actions.insert(key.clone(), command);
                Some(key)
            }
            _ => return Err(invalid("action is a request, a message or a name")),
        };
        Ok(Button {
            id,
            label: name,
            icon,
            image: text("image", 32)?,
            caption: options.raw_get::<Option<bool>>("caption")?.unwrap_or(true),
            state,
            value: text("value", 48)?,
            color,
            detail: text("detail", 96)?,
            action: action.filter(|_| state != Some(ButtonState::Unknown)),
        })
    }

    fn lines(&mut self, card: Table, depth: usize, limit: usize) -> mlua::Result<Vec<Line>> {
        let len = card.raw_len();
        if !(1..=limit).contains(&len) || depth > 3 || len > self.budget {
            return Err(invalid("Layout exceeds depth, item or line budget"));
        }
        self.budget -= len;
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
                "button" => Line::Button(self.button(&row.raw_get(2)?)?),
                "image" => Line::Image(label(row.raw_get(2)?, 32)?),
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
                    let before = self.ids.len();
                    let items = self.lines(row.raw_get(2)?, depth + 1, limit)?;
                    let pressable = self.ids.len() > before;
                    if kind == "stack" && pressable {
                        return Err(invalid("Buttons cannot overlap in a stack"));
                    }
                    let widths = match row.raw_get::<Option<Table>>("widths")? {
                        Some(list) if kind == "grid" => layout::widths(&list, limit)?,
                        _ => vec![],
                    };
                    let columns = row.raw_get::<Option<usize>>("columns")?;
                    let columns = match (kind, widths.len()) {
                        ("grid", 0) => columns.unwrap_or(items.len()),
                        ("grid", count) if columns.is_none_or(|n| n == count) => count,
                        ("grid", _) => return Err(invalid("columns must match widths")),
                        _ => 1,
                    };
                    let gap =
                        row.raw_get::<Option<f32>>("gap")?
                            .unwrap_or(match (kind, pressable) {
                                (_, true) => BUTTON_GAP,
                                ("grid", _) => 8.,
                                _ => 0.,
                            });
                    if !(1..=limit).contains(&columns) || !(0.0..=48.).contains(&gap) {
                        return Err(invalid("Invalid columns or gap"));
                    }
                    Line::Layout {
                        kind: kind.into(),
                        columns,
                        widths,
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
}
