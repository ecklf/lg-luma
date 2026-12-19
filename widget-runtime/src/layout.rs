//! Decode only the expected fields. Never recursively deserialize a script's
//! tables: they can contain cycles and shared subtrees.
use super::{invalid, label};
use mlua::{Result, Table};
use serde::Serialize;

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
    pub gap: f32,
    pub fit: bool,
    pub center: bool,
    pub items: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Span {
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
        if !(1..=6).contains(&t.raw_len()) {
            return Err(invalid("Expected 1..6 row items"));
        }
        Ok(Self {
            top: number(&t, "top", 0., 280.)?,
            left: number(&t, "left", 0., 1752.)?.unwrap_or_default(),
            gap: number(&t, "gap", 0., 128.)?.unwrap_or(8.),
            fit: t.raw_get("fit")?,
            center: t.raw_get("center")?,
            items: (1..=t.raw_len())
                .map(|i| Span::parse(t.raw_get(i)?))
                .collect::<Result<_>>()?,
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
            "icon"
                if matches!(
                    value.as_str(),
                    "market-up" | "market-down" | "heart" | "grid" | "settings"
                ) =>
            {
                18.
            }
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
        Ok(Self {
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
