//! Decode only the expected fields. Never recursively deserialize a script's
//! tables: they can contain cycles and shared subtrees.
use super::{invalid, label};
use mlua::{Result, Table, Value};
use serde::Serialize;

pub const ICONS: &[&str] = include!(concat!(env!("OUT_DIR"), "/icons.rs"));

// Lua's raw length is only a border. Reject outlying keys here; the indexed
// reads in each parser reject holes. Only a bounded set of keys can pass.
pub(super) fn keys(table: &Table, len: usize, fields: &[&str]) -> Result<()> {
    table.for_each::<Value, Value>(|key, _| match key {
        Value::Integer(i) if (1..=len as mlua::Integer).contains(&i) => Ok(()),
        Value::String(s) if fields.iter().any(|field| s == *field) => Ok(()),
        _ => Err(invalid("Unexpected field or array index")),
    })
}

pub(super) fn curve(values: Table) -> Result<Vec<f32>> {
    let len = values.raw_len();
    if !(1..=32).contains(&len) {
        return Err(invalid("Expected 1..32 curve samples"));
    }
    keys(&values, len, &[])?;
    (1..=len)
        .map(|i| match values.raw_get::<Value>(i)? {
            Value::Integer(n @ 0..=1) => Ok(n as f32),
            Value::Number(n) if (0.0..=1.0).contains(&n) => Ok(n as f32),
            _ => Err(invalid("Expected a curve sample from 0 to 1")),
        })
        .collect()
}

pub(super) fn widths(list: &Table, limit: usize) -> Result<Vec<f32>> {
    let len = list.raw_len();
    keys(list, len, &[])?;
    let widths = (1..=len)
        .map(|i| list.raw_get(i))
        .collect::<Result<Vec<f32>>>()?;
    if !(1..=limit).contains(&len) || !widths.iter().all(|w| (0.1..=10.).contains(w)) {
        return Err(invalid("widths lists 1 to 7 numbers from 0.1 to 10"));
    }
    Ok(widths)
}

pub(super) fn color(options: &Table) -> Result<String> {
    let value = options
        .raw_get::<Option<String>>("color")?
        .unwrap_or_else(|| "white".into());
    if matches!(value.as_str(), "white" | "secondary" | "danger" | "success") {
        return Ok(value);
    }
    if let Some(hex) = value.strip_prefix('#')
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        match hex.as_bytes() {
            &[r, g, b] => {
                let (r, g, b) = (r as char, g as char, b as char);
                return Ok(format!("#{r}{r}{g}{g}{b}{b}"));
            }
            _ if matches!(hex.len(), 6 | 8) => return Ok(value),
            _ => {}
        }
    }
    Err(invalid(
        "Expected a theme color, #RGB, #RRGGBB or #RRGGBBAA",
    ))
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub top: Option<f32>,
    pub left: f32,
    pub right: f32,
    pub gap: f32,
    pub fit: bool,
    pub center: bool,
    pub equal: bool,
    pub items: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Band {
    pub upper: f32,
    pub lower: f32,
    pub point: Option<f32>,
    pub footer: f32,
    pub highlight: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Span {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub band: Option<Band>,
    pub kind: String,
    pub value: String,
    pub size: f32,
    pub weight: u16,
    pub tracking: f32,
    pub leading: f32,
    pub color: String,
    pub opacity: f32,
    pub min: f32,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub offset: f32,
    pub wrap: bool,
    pub icons: String,
}

fn number(t: &Table, key: &str, low: f32, high: f32) -> Result<Option<f32>> {
    let value = t.raw_get::<Option<f32>>(key)?;
    if value.is_some_and(|v| !(low..=high).contains(&v)) {
        return Err(invalid(&format!("Invalid {key}")));
    }
    Ok(value)
}

impl Row {
    pub fn parse(t: Table) -> Result<Self> {
        let equal = t.raw_get::<bool>("equal")?;
        let limit = if equal { 12 } else { 6 };
        if !(1..=limit).contains(&t.raw_len()) {
            return Err(invalid(&format!("Expected 1..{limit} row items")));
        }
        let items = (1..=t.raw_len())
            .map(|i| Span::parse(t.raw_get(i)?))
            .collect::<Result<Vec<_>>>()?;
        let fit = t.raw_get("fit")?;
        if equal
            && (fit
                || items
                    .iter()
                    .any(|s| s.wrap || matches!(s.kind.as_str(), "image" | "badge")))
        {
            return Err(invalid(
                "Equal columns require single-line text, icons, spacers or bands",
            ));
        }
        if !equal && items.iter().any(|s| s.band.is_some()) {
            return Err(invalid("Bands require an equal-column row"));
        }
        Ok(Self {
            top: number(&t, "top", 0., 280.)?,
            left: number(&t, "left", 0., 1752.)?.unwrap_or_default(),
            right: number(&t, "right", 0., 1752.)?.unwrap_or_default(),
            gap: number(&t, "gap", 0., 128.)?.unwrap_or(8.),
            fit,
            center: t.raw_get("center")?,
            equal,
            items,
        })
    }
}

impl Span {
    fn parse(item: Table) -> Result<Self> {
        let options = item.raw_get::<Option<Table>>(3)?;
        let t = options.as_ref().unwrap_or(&item);
        let kind: String = item.raw_get(1)?;
        let value: String = item.raw_get(2)?;
        let default_size = match kind.as_str() {
            "text" => 24.,
            "caption" => 18.,
            "headline" => 48.,
            "icon" if ICONS.binary_search(&value.as_str()).is_ok() => 18.,
            "badge" => 16.,
            "band" => 48.,
            "image" => 64.,
            "weather"
                if matches!(
                    value.as_str(),
                    "sun"
                        | "moon"
                        | "partly-cloudy"
                        | "partly-cloudy-night"
                        | "cloud"
                        | "fog"
                        | "drizzle"
                        | "rain"
                        | "snow"
                        | "storm"
                ) =>
            {
                32.
            }
            "spacer" => {
                let width: f32 = item.raw_get(2)?;
                if !(1.0..=512.).contains(&width) {
                    return Err(invalid("Invalid spacer width"));
                }
                width
            }
            _ => return Err(invalid("Unknown row item or icon")),
        };
        let color = color(t)?;
        let icons = t
            .raw_get::<Option<String>>("icons")?
            .unwrap_or_else(|| "kuankuan".into());
        if !matches!(
            icons.as_str(),
            "kuankuan" | "lucide" | "kickstand" | "breezy"
        ) {
            return Err(invalid("Unknown icon set"));
        }
        let size = number(t, "size", 10., 144.)?.unwrap_or(default_size);
        let band = if kind == "band" {
            Some(Band {
                upper: number(t, "upper", 0., 1.)?.unwrap_or_default(),
                lower: number(t, "lower", 0., 1.)?.unwrap_or_default(),
                point: number(t, "point", 0., 1.)?,
                footer: number(t, "footer", 0., 280.)?.unwrap_or_default(),
                highlight: t.raw_get("highlight")?,
            })
        } else {
            None
        };
        Ok(Self {
            band,
            kind,
            value: label(value, 160)?,
            size,
            weight: number(t, "weight", 100., 900.)?.unwrap_or(500.) as u16,
            tracking: number(t, "tracking", -0.1, 0.2)?.unwrap_or(-0.02),
            leading: number(t, "leading", 1., 2.)?.unwrap_or(1.2),
            opacity: number(t, "opacity", 0., 1.)?.unwrap_or(1.),
            min: number(t, "min", 8., 144.)?.unwrap_or(14.).min(size),
            width: number(t, "width", 1., 1752.)?,
            height: number(t, "height", 1., 280.)?,
            offset: number(t, "offset", 0., 280.)?.unwrap_or_default(),
            wrap: t.raw_get("wrap")?,
            color,
            icons,
        })
    }
}
