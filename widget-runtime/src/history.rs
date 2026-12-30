use super::{
    invalid, label,
    layout::{self, keys},
};
use mlua::{Result, Table, Value};
use serde::Serialize;
use time::Month;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HistoryStyle {
    #[default]
    Bars,
    Curve,
}

impl HistoryStyle {
    fn is_bars(&self) -> bool {
        *self == Self::Bars
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct History {
    pub title: String,
    pub current: String,
    pub unit: String,
    pub color: String,
    #[serde(skip_serializing_if = "HistoryStyle::is_bars")]
    pub style: HistoryStyle,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<HistoryPrice>,
    pub months: Vec<HistoryMonth>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HistoryPrice {
    pub rate: f64,
    pub currency: String,
}

impl HistoryPrice {
    fn parse(table: Table) -> Result<Self> {
        keys(&table, 0, &["rate", "currency"])?;
        let rate = number(table.raw_get("rate")?)?;
        let currency = text(&table, "currency", 3)?;
        if rate <= 0.
            || rate > 1e6
            || currency.len() != 3
            || !currency.bytes().all(|b| b.is_ascii_uppercase())
        {
            return Err(invalid(
                "Expected a positive unit price up to 1e6 and a three-letter currency code",
            ));
        }
        Ok(Self { rate, currency })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HistoryMonth {
    pub year: i32,
    pub month: u8,
    /// Authoritative period total, independent of the availability of daily detail.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<f64>,
    pub days: Vec<Option<f64>>,
}

fn text(table: &Table, key: &str, limit: usize) -> Result<String> {
    let Value::String(s) = table.raw_get(key)? else {
        return Err(invalid(&format!("Expected a history {key} string")));
    };
    if s.as_bytes().len() > 4 * limit || s.to_str()?.contains(['\u{2028}', '\u{2029}']) {
        return Err(invalid("Expected a short, single-line history label"));
    }
    label(s.to_str()?.to_owned(), limit)
}

fn number(value: Value) -> Result<f64> {
    match value {
        Value::Integer(i) => Ok(i as f64),
        Value::Number(n) if n.is_finite() => Ok(n),
        _ => Err(invalid("Expected a finite history number")),
    }
}

impl HistoryMonth {
    fn parse(table: Table, newest: bool) -> Result<Self> {
        keys(&table, 0, &["year", "month", "days", "total"])?;
        let total = match table.raw_get::<Value>("total")? {
            Value::Nil => None,
            value => {
                let n = number(value)?;
                if !(0.0..=1e9).contains(&n) {
                    return Err(invalid("Expected a history total from 0 to 1e9"));
                }
                Some(n)
            }
        };
        let year = number(table.raw_get("year")?)?;
        let month = number(table.raw_get("month")?)?;
        if !(1970.0..=9999.0).contains(&year) || year.fract() != 0. || month.fract() != 0. {
            return Err(invalid(
                "Expected an integer year 1970..9999 and month 1..12",
            ));
        }
        let year = year as i32;
        let month = Month::try_from(month as u8).map_err(|_| invalid("Expected month 1..12"))?;
        let full = usize::from(month.length(year));
        let values: Table = table.raw_get("days")?;
        let len = values.raw_len();
        if !(1..=full).contains(&len) || (!newest && len != full) {
            return Err(invalid("Only the newest history month may be partial"));
        }
        keys(&values, len, &[])?;
        let mut days = Vec::with_capacity(len);
        for i in 1..=len {
            let value = values.raw_get::<Value>(i)?;
            if matches!(value, Value::Boolean(false)) {
                days.push(None);
            } else {
                let n = number(value)?;
                if !(0.0..=1e9).contains(&n) {
                    return Err(invalid("Expected history days from 0 to 1e9 or false"));
                }
                days.push(Some(n));
            }
        }
        Ok(Self {
            year,
            month: month as u8,
            total,
            days,
        })
    }
}

impl History {
    pub(super) fn parse(card: &Table, row: &Table) -> Result<Self> {
        keys(card, 1, &["state"])?;
        keys(row, 2, &[])?;
        let options: Table = row.raw_get(2)?;
        keys(
            &options,
            0,
            &[
                "title", "current", "unit", "color", "style", "price", "months",
            ],
        )?;
        let style = match options.raw_get::<Value>("style")? {
            Value::Nil => HistoryStyle::Bars,
            Value::String(s) if s == "bars" => HistoryStyle::Bars,
            Value::String(s) if s == "curve" => HistoryStyle::Curve,
            _ => return Err(invalid("Expected history style 'bars' or 'curve'")),
        };
        let title = text(&options, "title", 48)?;
        let current = text(&options, "current", 28)?;
        let unit = text(&options, "unit", 12)?;
        if let Value::String(s) = options.raw_get("color")?
            && s.as_bytes().len() > 9
        {
            return Err(invalid("Invalid history color"));
        }
        let color = layout::color(&options)?;
        let price = options
            .raw_get::<Option<Table>>("price")?
            .map(HistoryPrice::parse)
            .transpose()?;
        let values: Table = options.raw_get("months")?;
        let len = values.raw_len();
        if !(1..=36).contains(&len) {
            return Err(invalid("Expected 1..36 history months"));
        }
        keys(&values, len, &[])?;
        let mut months = Vec::with_capacity(len);
        let mut expected = None;
        for i in 1..=len {
            let month = HistoryMonth::parse(values.raw_get(i)?, i == len)?;
            let index = month.year * 12 + i32::from(month.month);
            if expected.is_some_and(|next| index != next) {
                return Err(invalid("Expected consecutive history months, oldest first"));
            }
            expected = Some(index + 1);
            months.push(month);
        }
        Ok(Self {
            title,
            current,
            unit,
            color,
            style,
            price,
            months,
        })
    }
}
