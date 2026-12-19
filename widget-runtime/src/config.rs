use super::{invalid, label, validate_url};
use mlua::{Result, Table};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub type Size = [u8; 2];

pub(super) fn sizes(widget: &Table) -> Result<Vec<Size>> {
    let parse = |size: Table| {
        let w = size.raw_get::<f64>(1)?;
        let h = size.raw_get::<f64>(2)?;
        if size.raw_len() != 2
            || w.fract() != 0.
            || h.fract() != 0.
            || !(1.0..=4.0).contains(&w)
            || !(1.0..=2.0).contains(&h)
        {
            return Err(invalid("Expected size {1..4, 1..2}"));
        }
        Ok([w as u8, h as u8])
    };
    let Some(list) = widget.raw_get::<Option<Table>>("sizes")? else {
        return Ok(vec![parse(widget.raw_get("size")?)?]);
    };
    if !(1..=8).contains(&list.raw_len()) {
        return Err(invalid("Declare 1..8 sizes"));
    }
    let mut sizes = Vec::new();
    for i in 1..=list.raw_len() {
        let size = parse(list.raw_get(i)?)?;
        if sizes.contains(&size) {
            return Err(invalid("Duplicate widget size"));
        }
        sizes.push(size);
    }
    Ok(sizes)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Boolean,
    Number,
    Select,
    Text,
    Color,
    Date,
    Url,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub key: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub default: Value,
    pub min: f64,
    pub max: f64,
    pub options: Vec<String>,
}

impl Field {
    pub fn editable(&self) -> bool {
        !matches!(self.kind, Kind::Boolean | Kind::Select)
    }
    pub fn accepts(&self, value: &Value) -> bool {
        if self.kind == Kind::Boolean {
            return value.is_boolean();
        }
        if self.kind == Kind::Number {
            return value
                .as_f64()
                .is_some_and(|n| (self.min..=self.max).contains(&n));
        }
        let Some(s) = value.as_str() else {
            return false;
        };
        if s.contains(char::is_control) {
            return false;
        }
        match self.kind {
            Kind::Text => s.chars().count() <= 128,
            Kind::Select => self.options.iter().any(|o| o == s),
            Kind::Color => {
                s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
            }
            Kind::Url => validate_url(s, false),
            Kind::Date => {
                if s.is_empty() {
                    return true;
                }
                let mut parts = s.split('-');
                let date = (|| {
                    time::Date::from_calendar_date(
                        parts.next()?.parse().ok()?,
                        time::Month::try_from(parts.next()?.parse::<u8>().ok()?).ok()?,
                        parts.next()?.parse().ok()?,
                    )
                    .ok()
                })();
                date.is_some_and(|d| d.year() > 0 && d.to_string() == s)
            }
            _ => false,
        }
    }

    pub fn value<'a>(&'a self, settings: &'a Value) -> &'a Value {
        settings.get(&self.key).unwrap_or(&self.default)
    }
}

// Read only known scalar fields and bounded arrays, never arbitrary Lua tables.
pub(super) fn fields(widget: &Table, settings: &mut Value) -> Result<Vec<Field>> {
    let Some(list) = widget.raw_get::<Option<Table>>("settings")? else {
        return Ok(vec![]);
    };
    if !(1..=12).contains(&list.raw_len()) {
        return Err(invalid("Declare 1..12 settings"));
    }
    let mut result = Vec::new();
    for i in 1..=list.raw_len() {
        let t: Table = list.raw_get(i)?;
        let key = label(t.raw_get("key")?, 32)?;
        if !key.as_bytes()[0].is_ascii_alphabetic()
            || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || result.iter().any(|field: &Field| field.key == key)
        {
            return Err(invalid("Invalid or duplicate setting key"));
        }
        let kind: Kind = serde_json::from_value(Value::String(t.raw_get("type")?))
            .map_err(|_| invalid("Unknown setting type"))?;
        let mut options = vec![];
        if kind == Kind::Select {
            let choices: Table = t.raw_get("options")?;
            if !(1..=16).contains(&choices.raw_len()) {
                return Err(invalid("Expected 1..16 choices"));
            }
            for n in 1..=choices.raw_len() {
                let choice = label(choices.raw_get(n)?, 48)?;
                if options.contains(&choice) {
                    return Err(invalid("Duplicate choice"));
                }
                options.push(choice);
            }
        }
        let min = t.raw_get::<Option<f64>>("min")?.unwrap_or(-1e9);
        let max = t.raw_get::<Option<f64>>("max")?.unwrap_or(1e9);
        if !min.is_finite() || !max.is_finite() || min > max {
            return Err(invalid("Invalid setting range"));
        }
        let default = match t.raw_get::<mlua::Value>("default")? {
            mlua::Value::Boolean(v) => json!(v),
            mlua::Value::Integer(v) => json!(v),
            mlua::Value::Number(v) => json!(v),
            mlua::Value::String(v) => Value::String(v.to_str()?.to_owned()),
            _ => return Err(invalid("Each setting needs a scalar default")),
        };
        let field = Field {
            key,
            kind,
            label: label(t.raw_get("label")?, 48)?,
            default,
            options,
            min,
            max,
        };
        if !field.accepts(&field.default) || !field.accepts(field.value(settings)) {
            return Err(invalid(&format!("Invalid value for {}", field.key)));
        }
        if settings.get(&field.key).is_none() {
            settings[&field.key] = field.default.clone();
        }
        result.push(field);
    }
    Ok(result)
}
