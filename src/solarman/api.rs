//! SOLARMAN Smart international OpenAPI: account login and read-only station data.
//! Project daily readings, monthly totals and current power separately. Never
//! pass raw replies, cache coverage or account information into the Lua sandbox.
use super::{Period, Plant};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};
use time::{Date, Month, OffsetDateTime};

const STATIONS: usize = 50;
const MAX_TOKEN_AGE: i64 = 60 * 86400;
const MAX_REPLY: u64 = 128 * 1024;
const PAGE_DAYS: i32 = 30;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Error {
    Invalid,
    Auth,
    NoPlants,
    Network,
    Data,
}

#[derive(Default)]
pub(super) struct Credentials {
    pub email: String,
    pub password: String,
    pub app_id: String,
    pub app_secret: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Session {
    token: String,
    expires: i64,
    uid: Option<u64>,
    // The chooser lives only until sign-in completes. Persist only its selection.
    #[serde(skip)]
    stations: Vec<u64>,
    station: u64,
}

impl Session {
    fn valid_token(&self, now: OffsetDateTime) -> bool {
        let now = now.unix_timestamp();
        // Leave enough time for the entire poll before the token expires.
        (now + 61..=now + MAX_TOKEN_AGE).contains(&self.expires)
            && self.uid != Some(0)
            && (1..=8192).contains(&self.token.len())
            && self
                .token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
    }

    pub(super) fn valid(&self, now: OffsetDateTime) -> bool {
        self.valid_token(now) && self.station != 0
    }

    pub(super) fn select(&mut self, index: usize) -> bool {
        let Some(&station) = self.stations.get(index) else {
            return false;
        };
        self.station = station;
        true
    }
}

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cache {
    uid: Option<u64>,
    station: u64,
    // Julian day -> kWh. A present null marks a queried day with no reading;
    // it isn't zero, and we needn't continually re-query an empty date range.
    days: BTreeMap<i32, Option<f64>>,
    // Older cache files have only daily readings. The last open day needs a
    // final query once it closes, even if it was the last day of the month.
    #[serde(default)]
    open_day: Option<i32>,
    #[serde(default)]
    years: BTreeMap<i32, Summary>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    queried: i32,
    months: [Option<f64>; 12],
    // Compare against the reading at query time, not a rounded sum that may
    // legitimately differ from SOLARMAN's monthly total.
    day_at_query: Option<f64>,
}

impl Summary {
    fn loaded(&self, year: i32, today: Date) -> bool {
        self.queried == today.to_julian_day()
            || Date::from_julian_day(self.queried).is_ok_and(|d| d.year() > year)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    year: i32,
    month: u8,
    day: Option<u8>,
    generation_value: Option<f64>,
}

fn reading(n: f64) -> bool {
    (0.0..=1e9).contains(&n)
}

impl Cache {
    fn prepare(&mut self, session: &Session, now: OffsetDateTime) -> Result<Date, Error> {
        if !session.valid(now) {
            return Err(Error::Auth);
        }
        let today = now.date();
        if !(1972..=9999).contains(&today.year()) {
            return Err(Error::Data);
        }
        if self.uid != session.uid || self.station != session.station {
            *self = Self {
                uid: session.uid,
                station: session.station,
                ..Self::default()
            };
        }
        let first = Date::from_calendar_date(today.year() - 2, Month::January, 1)
            .map_err(|_| Error::Data)?
            .to_julian_day();
        let last = today.to_julian_day();
        if let Some(open) = self.open_day
            && open != last
        {
            self.days.remove(&open);
            self.open_day = None;
        }
        self.days
            .retain(|day, value| (first..=last).contains(day) && value.is_none_or(reading));
        self.years.retain(|&year, summary| {
            let Ok(date) = Date::from_julian_day(summary.queried) else {
                return false;
            };
            if !(today.year() - 2..=today.year()).contains(&year)
                || date.year() < year
                || date > today
                || !summary.day_at_query.is_none_or(reading)
                || !summary.months.iter().flatten().copied().all(reading)
            {
                return false;
            }
            // A year queried while in progress isn't a complete historical year.
            // Keep closed months, but don't carry a provisional total into a new day.
            if date.year() == year {
                let closed = date.month() as usize - usize::from(date != today);
                summary.months[closed..].fill(None);
            }
            true
        });
        Ok(today)
    }

    fn snapshot(&self, today: Date, power: Option<f64>) -> Result<Plant, Error> {
        let mut result = json!({
            "asOf": {"year":today.year(), "month":today.month() as u8, "day":today.day()},
            "realTime": {"success":true, "generationPower":power}
        });
        // Group by calendar interval, not number of readings: gaps are common.
        let mut pages = BTreeMap::<i32, Vec<Item>>::new();
        for (&key, &value) in &self.days {
            if value.is_some() {
                let date = calendar_day(key)?;
                let page = (today.to_julian_day() - key) / PAGE_DAYS;
                pages.entry(page).or_default().push(Item {
                    year: date.year(),
                    month: date.month() as u8,
                    day: Some(date.day()),
                    generation_value: value,
                });
            }
        }
        result["history"] = Value::Array(
            pages
                .into_values()
                .rev()
                .map(|page| json!({"success":true, "stationDataItems":page}))
                .collect(),
        );
        let mut monthly = BTreeMap::new();
        let mut loaded = Vec::new();
        for year in today.year() - 2..=today.year() {
            if let Some(summary) = self.years.get(&year) {
                monthly.insert(year, summary.months);
                if summary.loaded(year, today) {
                    loaded.push(Period::Year(year));
                }
            }
            let last = if year == today.year() {
                today.month() as u8
            } else {
                12
            };
            for month in 1..=last {
                if month_days(year, month, today)?.all(|d| self.days.contains_key(&d)) {
                    loaded.push(Period::Month(year, month));
                }
            }
        }
        // Prefer the provider's actual total. Later daily polls can advance it
        // only when every day has a reading; never sum across unknown days.
        let year = today.year();
        let index = today.month() as usize - 1;
        let latest = self.days.get(&today.to_julian_day()).copied().flatten();
        if self
            .years
            .get(&year)
            .is_none_or(|s| s.day_at_query != latest || s.months[index].is_none())
            && let Some(total) = month_days(year, today.month() as u8, today)?
                .map(|d| self.days.get(&d).copied().flatten())
                .sum::<Option<f64>>()
            && reading(total)
        {
            monthly.entry(year).or_default()[index] = Some(total);
        }
        Ok(Plant {
            readings: result,
            monthly,
            loaded,
        })
    }
}

fn month_days(year: i32, month: u8, today: Date) -> Result<std::ops::RangeInclusive<i32>, Error> {
    let month = Month::try_from(month).map_err(|_| Error::Invalid)?;
    let first = Date::from_calendar_date(year, month, 1).map_err(|_| Error::Invalid)?;
    if first > today || year < today.year() - 2 {
        return Err(Error::Invalid);
    }
    let start = first.to_julian_day();
    let last = (start + i32::from(month.length(year)) - 1).min(today.to_julian_day());
    Ok(start..=last)
}

fn calendar_day(day: i32) -> Result<Date, Error> {
    Date::from_julian_day(day).map_err(|_| Error::Data)
}

// `expires_in` and error codes are strings in the docs, numbers in some replies.
fn integer(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn power(data: &Value, now: OffsetDateTime) -> Option<f64> {
    let updated = &data["lastUpdateTime"];
    let seconds = updated
        .as_f64()
        .or_else(|| updated.as_str()?.parse::<f64>().ok())?;
    let age = now.unix_timestamp_nanos() as f64 / 1e9 - seconds;
    if !(0.0..=900.0).contains(&age) {
        return None;
    }
    data["generationPower"].as_f64().filter(|&n| reading(n))
}

enum Access<'a> {
    Login(&'a str),
    Station(&'a Session),
}

pub(super) struct Client {
    agent: ureq::Agent,
    #[cfg(test)]
    port: Option<u16>,
}

impl Client {
    pub(super) fn new() -> Self {
        Self {
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(5)))
                .max_redirects(0)
                .proxy(None)
                .http_status_as_error(false)
                .build()
                .new_agent(),
            #[cfg(test)]
            port: None,
        }
    }

    fn post(&self, path: &str, access: Access<'_>, mut body: Value) -> Result<Value, Error> {
        #[cfg(not(test))]
        let url = format!("https://globalapi.solarmanpv.com/{path}");
        #[cfg(test)]
        let url = format!(
            "http://127.0.0.1:{}/{path}",
            self.port.ok_or(Error::Network)?
        );
        let mut request = self
            .agent
            .post(url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .header("User-Agent", "LumaNative");
        request = match access {
            Access::Login(app_id) => request.query("appId", app_id),
            Access::Station(session) => {
                if let Some(uid) = session.uid {
                    body["userId"] = uid.into();
                }
                let mut auth =
                    ureq::http::HeaderValue::from_str(&format!("bearer {}", session.token))
                        .map_err(|_| Error::Auth)?;
                auth.set_sensitive(true);
                request.header("Authorization", auth)
            }
        };
        let mut reply = request
            .query("language", "en")
            .send(body.to_string().as_bytes())
            .map_err(|_| Error::Network)?;
        match reply.status().as_u16() {
            200..=299 => {}
            401 | 403 => return Err(Error::Auth),
            _ => return Err(Error::Network),
        }
        let bytes = reply
            .body_mut()
            .with_config()
            .limit(MAX_REPLY)
            .read_to_vec()
            .map_err(|error| match error {
                ureq::Error::BodyExceedsLimit(_) => Error::Data,
                _ => Error::Network,
            })?;
        let data: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Data)?;
        if data["success"] != true {
            return Err(match integer(&data["code"]) {
                Some(2101017..=2101021 | 2101023 | 2101025) => Error::Auth,
                Some(2101002 | 3201001 | 3501004) => Error::Network,
                None if matches!(access, Access::Login(_)) && data["success"] == false => {
                    Error::Auth
                }
                _ => Error::Data,
            });
        }
        Ok(data)
    }

    pub(super) fn login(
        &self,
        credentials: Credentials,
        now: OffsetDateTime,
    ) -> Result<(Session, Vec<String>), Error> {
        let Credentials {
            email,
            password,
            app_id,
            app_secret,
        } = credentials;
        for (value, limit) in [
            (&email, 320),
            (&password, 1024),
            (&app_id, 128),
            (&app_secret, 512),
        ] {
            if value.len() > limit || value.trim().is_empty() || value.contains(char::is_control) {
                return Err(Error::Invalid);
            }
        }
        let email = email.trim();
        if email.contains(char::is_whitespace)
            || !email.split_once('@').is_some_and(|(local, host)| {
                !local.is_empty() && !host.is_empty() && !host.contains('@')
            })
        {
            return Err(Error::Invalid);
        }
        let hash: String = digest(&SHA256, password.as_bytes())
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        drop(password);
        let reply = self.post(
            "account/v1.0/token",
            Access::Login(app_id.trim()),
            json!({"email":email, "appSecret":app_secret.trim(), "password":hash}),
        )?;
        let seconds = integer(&reply["expires_in"])
            .filter(|&n| n <= MAX_TOKEN_AGE as u64)
            .ok_or(Error::Data)?;
        let mut session = Session {
            token: reply["access_token"]
                .as_str()
                .ok_or(Error::Data)?
                .to_owned(),
            expires: now.unix_timestamp() + seconds as i64,
            uid: if reply["uid"].is_null() {
                None
            } else {
                Some(integer(&reply["uid"]).ok_or(Error::Data)?)
            },
            stations: Vec::new(),
            station: 0,
        };
        if !session.valid_token(now) {
            return Err(Error::Data);
        }
        let reply = self.post(
            "station/v1.0/list",
            Access::Station(&session),
            json!({"page":1, "size":STATIONS}),
        )?;
        let stations = match reply.get("stationList") {
            Some(Value::Array(list)) => list,
            Some(Value::Null) => return Err(Error::NoPlants),
            _ => return Err(Error::Data),
        };
        let mut names = Vec::new();
        for station in stations.iter().take(STATIONS) {
            let id = station["id"]
                .as_u64()
                .filter(|&id| id > 0)
                .ok_or(Error::Data)?;
            if session.stations.contains(&id) {
                return Err(Error::Data);
            }
            session.stations.push(id);
            let name: String = station["name"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .chars()
                .filter(|c| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}'))
                .take(48)
                .collect();
            names.push(if name.trim().is_empty() {
                format!("#{}", names.len() + 1)
            } else {
                name
            });
        }
        if !session.select(0) {
            return Err(Error::NoPlants);
        }
        Ok((session, names))
    }

    // Both history endpoints return a sparse, unordered subset of the requested
    // interval. Validate the entire page before recording even an empty result.
    fn page(
        &self,
        session: &Session,
        period: Period,
        first: u8,
        last: u8,
    ) -> Result<BTreeMap<u8, Option<f64>>, Error> {
        let (kind, prefix) = match period {
            Period::Year(y) => (3, format!("{y:04}")),
            Period::Month(y, m) => (2, format!("{y:04}-{m:02}")),
        };
        let reply = self.post(
            "station/v1.0/history",
            Access::Station(session),
            json!({
                "stationId":session.station, "timeType":kind,
                "startTime":format!("{prefix}-{first:02}"), "endTime":format!("{prefix}-{last:02}")
            }),
        )?;
        let rows: &[Value] = match reply.get("stationDataItems") {
            Some(Value::Array(rows)) if rows.len() <= usize::from(last - first + 1) => rows,
            Some(Value::Null) if reply["total"] == 0 => &[],
            _ => return Err(Error::Data),
        };
        let mut values = BTreeMap::new();
        for row in rows {
            if !row.is_object() {
                return Err(Error::Data);
            }
            let item = Item::deserialize(row).map_err(|_| Error::Data)?;
            let index = match period {
                Period::Year(y) if y == item.year => item.month,
                Period::Month(y, m) if y == item.year && m == item.month => {
                    item.day.ok_or(Error::Data)?
                }
                _ => return Err(Error::Data),
            };
            if !(first..=last).contains(&index)
                || !item.generation_value.is_none_or(reading)
                || values.insert(index, item.generation_value).is_some()
            {
                return Err(Error::Data);
            }
        }
        for index in first..=last {
            values.entry(index).or_insert(None);
        }
        Ok(values)
    }

    fn load(
        &self,
        session: &Session,
        cache: &mut Cache,
        today: Date,
        period: Period,
        refresh: bool,
    ) -> Result<(), Error> {
        match period {
            Period::Year(year) => {
                if !(today.year() - 2..=today.year()).contains(&year) {
                    return Err(Error::Invalid);
                }
                if cache
                    .years
                    .get(&year)
                    .is_some_and(|s| s.loaded(year, today))
                {
                    return Ok(());
                }
                let last = if year == today.year() {
                    today.month() as u8
                } else {
                    12
                };
                let mut months = [None; 12];
                for (month, value) in self.page(session, period, 1, last)? {
                    months[usize::from(month - 1)] = value;
                }
                let queried = today.to_julian_day();
                let day_at_query = if year == today.year() {
                    cache.days.get(&queried).copied().flatten()
                } else {
                    None
                };
                cache.years.insert(
                    year,
                    Summary {
                        queried,
                        months,
                        day_at_query,
                    },
                );
            }
            Period::Month(year, month) => {
                let days = month_days(year, month, today)?;
                let base = *days.start() - 1;
                let mut missing = days.filter(|d| {
                    !cache.days.contains_key(d) || (refresh && *d == today.to_julian_day())
                });
                let Some(first) = missing.next() else {
                    return Ok(());
                };
                let last = missing.next_back().unwrap_or(first);
                for start in (first..=last).step_by(PAGE_DAYS as usize) {
                    let end = (start + PAGE_DAYS - 1).min(last);
                    let page =
                        self.page(session, period, (start - base) as u8, (end - base) as u8)?;
                    for (day, value) in page {
                        let key = base + i32::from(day);
                        if key == today.to_julian_day() {
                            cache.days.insert(key, value);
                            cache.open_day = Some(key);
                        } else {
                            cache.days.entry(key).or_insert(value);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn read(
        &self,
        session: &Session,
        cache: &mut Cache,
        now: OffsetDateTime,
    ) -> Result<Plant, Error> {
        let today = cache.prepare(session, now)?;
        let month = Period::Month(today.year(), today.month() as u8);
        let previous = cache.days.len();
        let daily = self.load(session, cache, today, month, true);
        if daily == Err(Error::Auth) {
            return Err(Error::Auth);
        }
        let yearly = self.load(session, cache, today, Period::Year(today.year()), false);
        if yearly == Err(Error::Auth) {
            return Err(Error::Auth);
        }
        let current = match self.post(
            "station/v1.0/realTime",
            Access::Station(session),
            json!({"stationId":session.station}),
        ) {
            Ok(data) => power(&data, now),
            Err(Error::Auth) => return Err(Error::Auth),
            Err(_) => None,
        };
        if let Err(error) = daily
            && yearly.is_err()
            && current.is_none()
            && cache.days.len() == previous
        {
            return Err(error);
        }
        cache.snapshot(today, current)
    }

    pub(super) fn detail(
        &self,
        session: &Session,
        cache: &mut Cache,
        now: OffsetDateTime,
        period: Period,
        power: Option<f64>,
    ) -> Result<Plant, Error> {
        let today = cache.prepare(session, now)?;
        self.load(session, cache, today, period, false)?;
        cache.snapshot(today, power.filter(|&n| reading(n)))
    }
}

#[cfg(test)]
pub(super) fn test_session(now: OffsetDateTime) -> Session {
    Session {
        token: "sample-token".into(),
        expires: now.unix_timestamp() + 86400,
        uid: Some(42),
        stations: vec![10, 20],
        station: 10,
    }
}

#[cfg(test)]
mod tests;
