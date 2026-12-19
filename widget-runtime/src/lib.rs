//! Luma's read-only widget runtime.
mod feed;
mod layout;
pub use feed::{fetch, validate_url};
pub use layout::{Row, Span};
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
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub feeds: BTreeMap<String, Feed>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feed {
    pub url: String,
    #[serde(default)]
    pub lan: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub width: u8,
    pub height: u8,
    pub refresh: u32,
    #[serde(default)]
    pub provider: Option<Provider>,
    #[serde(default)]
    pub instance: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Greeting,
    Weather,
    Crypto,
    Stocks,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Line {
    Text(String),
    Headline(String),
    Caption(String),
    Row(Row),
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
}

struct Program {
    lua: Lua,
    manifest: Manifest,
    render: Function,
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

impl Source {
    pub fn bounded(&self) -> bool {
        !self.code.is_empty()
            && self.code.len() <= 32768
            && self.settings.len() <= 4096
            && validate_url(&self.url, self.lan)
            && self.feeds.len() <= 3
            && self.feeds.iter().all(|(name, feed)| {
                (1..=32).contains(&name.len())
                    && name.as_bytes()[0].is_ascii_alphabetic()
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && !feed.url.is_empty()
                    && validate_url(&feed.url, feed.lan)
            })
    }

    fn program(&self) -> mlua::Result<Program> {
        if !self.bounded() {
            return Err(invalid(
                "Check Lua size, settings and feed URLs (up to 3 named feeds)",
            ));
        }
        let settings = serde_json::from_str::<Value>(if self.settings.is_empty() {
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
        let size: Table = widget.raw_get("size")?;
        let (width, height) = (size.raw_get::<u8>(1)?, size.raw_get::<u8>(2)?);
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
            },
            render: widget.raw_get("render")?,
            settings,
        })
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
        self.program()
            .and_then(|p| p.run(time, data, context))
            .map_err(diagnostic)
    }
}

fn diagnostic(error: mlua::Error) -> String {
    error.to_string().chars().take(400).collect()
}

impl Program {
    fn run(
        self,
        time: &Value,
        data: &Value,
        context: &Value,
    ) -> mlua::Result<(Manifest, Vec<Line>)> {
        let ctx = self.lua.create_table()?;
        self.lua
            .load(include_str!("context.lua"))
            .call::<()>((ctx.clone(), self.lua.to_value(context)?))?;
        ctx.set("time", self.lua.to_value(time)?)?;
        ctx.set("settings", self.lua.to_value(&self.settings)?)?;
        ctx.set("data", self.lua.to_value(data)?)?;
        let card: Table = self.render.call(ctx)?;
        let len = card.raw_len();
        if !(1..=6).contains(&len) {
            return Err(invalid("Use one to three rows per grid row"));
        }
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
                "headline" => Line::Headline(label(row.raw_get(2)?, 96)?),
                "caption" => Line::Caption(label(row.raw_get(2)?, 96)?),
                "text" => Line::Text(label(row.raw_get(2)?, 96)?),
                "row" => Line::Row(Row::parse(row.raw_get(2)?)?),
                kind @ ("progress" | "bars" | "sparkline") => {
                    let color = match row.raw_get::<Option<Table>>(3)? {
                        Some(options) => layout::color(&options)?,
                        None => "white".into(),
                    };
                    let series = if kind == "progress" {
                        Series::Progress(fraction(row.raw_get(2)?)?)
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
        if len > usize::from(self.manifest.height) * 3
            && !lines
                .iter()
                .all(|line| matches!(line,Line::Row(row) if row.top.is_some()))
        {
            return Err(invalid("Use one to three rows per grid row"));
        }
        Ok((self.manifest, lines))
    }
}
