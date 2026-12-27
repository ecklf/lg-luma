//! SOLARMAN Smart international OpenAPI: account login and read-only station data.
//! Only the projected daily series and current power cross into the Lua sandbox.
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};
use time::{Date, Month, OffsetDateTime};

const STATIONS: usize = 50;
const MAX_TOKEN_AGE: i64 = 60 * 86400;
const MAX_REPLY: u64 = 128 * 1024;
const PAGE_DAYS: i32 = 30;
const BACKFILL_PAGES: usize = 2;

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
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Day {
    year: i32,
    month: u8,
    day: u8,
    generation_value: Option<f64>,
}

fn reading(n: f64) -> bool {
    (0.0..=1e9).contains(&n)
}

impl Cache {
    fn prepare(&mut self, session: &Session, first: i32, last: i32) {
        if self.uid != session.uid || self.station != session.station || self.days.len() > 1096 {
            self.days.clear();
            self.uid = session.uid;
            self.station = session.station;
        }
        self.days
            .retain(|day, value| (first..=last).contains(day) && value.is_none_or(reading));
    }

    fn snapshot(&self, today: Date, power: Option<f64>) -> Result<Value, Error> {
        let mut result = json!({
            "asOf": {"year":today.year(), "month":today.month() as u8, "day":today.day()},
            "realTime": {"success":true, "generationPower":power}
        });
        // Group by calendar interval, not number of readings: gaps are common.
        let mut pages = BTreeMap::<i32, Vec<Day>>::new();
        for (&key, &value) in &self.days {
            if value.is_some() {
                let date = calendar_day(key)?;
                let page = (today.to_julian_day() - key) / PAGE_DAYS;
                pages.entry(page).or_default().push(Day {
                    year: date.year(),
                    month: date.month() as u8,
                    day: date.day(),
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
        Ok(result)
    }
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

    fn page(
        &self,
        session: &Session,
        first: i32,
        last: i32,
    ) -> Result<BTreeMap<i32, Option<f64>>, Error> {
        let reply = self.post("station/v1.0/history", Access::Station(session), json!({
            "stationId":session.station, "timeType":2,
            "startTime":calendar_day(first)?.to_string(), "endTime":calendar_day(last)?.to_string()
        }))?;
        let rows: &[Value] = match reply.get("stationDataItems") {
            Some(Value::Array(rows)) if rows.len() <= PAGE_DAYS as usize => rows,
            Some(Value::Null) if reply["total"] == 0 => &[],
            _ => return Err(Error::Data),
        };
        // Validate the whole page before changing the cache or marking gaps as queried.
        let mut values = BTreeMap::new();
        for row in rows {
            if !row.is_object() {
                return Err(Error::Data);
            }
            let day = Day::deserialize(row).map_err(|_| Error::Data)?;
            let month = Month::try_from(day.month).map_err(|_| Error::Data)?;
            let date = Date::from_calendar_date(day.year, month, day.day)
                .map_err(|_| Error::Data)?
                .to_julian_day();
            if !(first..=last).contains(&date)
                || !day.generation_value.is_none_or(reading)
                || values.insert(date, day.generation_value).is_some()
            {
                return Err(Error::Data);
            }
        }
        for day in first..=last {
            values.entry(day).or_insert(None);
        }
        Ok(values)
    }

    pub(super) fn read(
        &self,
        session: &Session,
        cache: &mut Cache,
        now: OffsetDateTime,
    ) -> Result<Value, Error> {
        if !session.valid(now) {
            return Err(Error::Auth);
        }
        let today = now.date();
        if !(1972..=9999).contains(&today.year()) {
            return Err(Error::Data);
        }
        let first = Date::from_calendar_date(today.year() - 2, Month::January, 1)
            .map_err(|_| Error::Data)?
            .to_julian_day();
        let last = today.to_julian_day();
        let recent = last - PAGE_DAYS + 1;
        let page = self.page(session, recent, last)?;
        cache.prepare(session, first, last);
        cache.days.extend(page);
        let current = self
            .post(
                "station/v1.0/realTime",
                Access::Station(session),
                json!({"stationId":session.station}),
            )
            .ok()
            .and_then(|data| power(&data, now));

        // Always refresh the last 30 days. Fill earlier holes newest-first, at
        // most two extra requests per poll. Retry failed pages on the next poll.
        let mut end = recent - 1;
        for _ in 0..BACKFILL_PAGES {
            while end >= first && cache.days.contains_key(&end) {
                end -= 1;
            }
            if end < first {
                break;
            }
            let start = first.max(end - PAGE_DAYS + 1);
            let Ok(page) = self.page(session, start, end) else {
                break;
            };
            cache.days.extend(page);
            end = start - 1;
        }
        cache.snapshot(today, current)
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
