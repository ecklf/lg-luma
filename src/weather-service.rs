//! Dedicated latest-job HTTP workers and an ordered cache writer. No request,
//! DNS/TLS work or cache write blocks the SDL thread.
use crate::i18n::Language;
use crate::weather::{Cache, Command, Location, Reading, parse_locations, parse_reading};
use serde_json::Value;
use std::{
    fs,
    io::Read,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const LIMIT: usize = 256 * 1024;

#[derive(Clone)]
pub struct Client {
    agent: ureq::Agent,
    geocoding: String,
    forecast: String,
}
impl Client {
    pub fn new(test_server: Option<&str>) -> Result<Self, String> {
        let (geocoding, forecast) = if let Some(server) = test_server {
            let uri: ureq::http::Uri = server
                .parse()
                .map_err(|e| format!("Invalid weather test server: {e}"))?;
            let address: SocketAddr = uri
                .authority()
                .ok_or("Weather test server needs a loopback address and port")?
                .as_str()
                .parse()
                .map_err(|_| "Weather tests require an IP-literal loopback address and port")?;
            if uri.scheme_str() != Some("http")
                || !address.ip().is_loopback()
                || address.port() == 0
                || uri.path() != "/"
                || uri.query().is_some()
            {
                return Err("Weather test server must be an HTTP loopback origin".into());
            }
            (
                format!("http://{address}/v1/search"),
                format!("http://{address}/v1/forecast"),
            )
        } else {
            (
                "https://geocoding-api.open-meteo.com/v1/search".into(),
                "https://api.open-meteo.com/v1/forecast".into(),
            )
        };
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(8)))
            .max_redirects(0)
            .proxy(None)
            .build()
            .new_agent();
        Ok(Self {
            agent,
            geocoding,
            forecast,
        })
    }
    fn request(&self, endpoint: &str, query: &[(&str, &str)]) -> Result<Value, String> {
        let mut request = self
            .agent
            .get(endpoint)
            .header("Accept", "application/json")
            .header("User-Agent", "LumaNative");
        for (key, value) in query {
            request = request.query(key, value);
        }
        let mut response = request
            .call()
            .map_err(|_| "Open-Meteo is unavailable. Try again shortly.")?;
        if !response.status().is_success() {
            return Err("Open-Meteo is unavailable. Try again shortly.".into());
        }
        let mut bytes = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(LIMIT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "The weather response could not be read")?;
        if bytes.len() > LIMIT {
            return Err("The weather response is too large".into());
        }
        serde_json::from_slice(&bytes)
            .map_err(|_| "The weather service returned unreadable data".into())
    }
    pub fn search(&self, query: &str, language: Language) -> Result<Vec<Location>, String> {
        let query = query.trim();
        if query.chars().count() < 2 {
            return Err("Enter at least two characters.".into());
        }
        parse_locations(&self.request(
            &self.geocoding,
            &[
                ("name", query),
                ("count", "6"),
                ("language", language.geocoding_code()),
                ("format", "json"),
            ],
        )?)
    }
    fn forecast(&self, location: &Location, extended: bool) -> Result<(Reading, Value), String> {
        let latitude = location.latitude.to_string();
        let longitude = location.longitude.to_string();
        let query = forecast_query(&latitude, &longitude, extended);
        parse_forecast(&self.request(&self.forecast, &query)?, extended)
    }
}

// Native and mirrored forecasts always request the same fields in the same units.
pub(crate) fn forecast_query<'a>(
    latitude: &'a str,
    longitude: &'a str,
    extended: bool,
) -> Vec<(&'static str, &'a str)> {
    let current = if extended {
        "temperature_2m,is_day,weather_code,relative_humidity_2m,wind_speed_10m,uv_index"
    } else {
        "temperature_2m,is_day,weather_code"
    };
    let mut query = vec![
        ("latitude", latitude),
        ("longitude", longitude),
        ("current", current),
        ("temperature_unit", "celsius"),
        ("timezone", "auto"),
    ];
    if extended {
        query.extend([
            ("daily", "weather_code,temperature_2m_min,temperature_2m_max,precipitation_sum,sunrise,sunset,uv_index_max"),
            ("hourly", "temperature_2m,weather_code,precipitation,precipitation_probability,relative_humidity_2m,wind_speed_10m,uv_index,is_day,sunshine_duration"),
            ("minutely_15", "precipitation"),
            ("forecast_days", "7"),
            ("forecast_hours", "24"),
            ("forecast_minutely_15", "12"),
        ]);
    }
    query
}

pub(crate) fn parse_forecast(raw: &Value, extended: bool) -> Result<(Reading, Value), String> {
    Ok((
        parse_reading(raw)?,
        if extended { details(raw) } else { Value::Null },
    ))
}

// Keep optional fields independent: a malformed interval must not discard current conditions.
fn details(raw: &Value) -> Value {
    use crate::weather::{condition_for_code, parse_day, parse_weather_code};
    use serde_json::json;
    use time::{Date, PrimitiveDateTime, format_description::parse_borrowed};

    // timezone=auto returns the location's calendar dates and wall clock, not the TV's.
    let date_format = parse_borrowed::<3>("[year]-[month]-[day]").unwrap();
    let time_format = parse_borrowed::<3>("[year]-[month]-[day]T[hour]:[minute]").unwrap();
    let mut result = json!({});
    for (group, limit) in [
        ("current", 1),
        ("daily", 7),
        ("hourly", 24),
        ("minutely_15", 12),
    ] {
        let input = &raw[group];
        let mut rows = vec![];
        for i in 0..limit {
            let get = |key: &str| {
                if group == "current" {
                    &input[key]
                } else {
                    &input[key][i]
                }
            };
            let timestamp = |key: &str| {
                get(key).as_str().filter(|s| {
                    s.len() == 16
                        && PrimitiveDateTime::parse(s, &time_format).is_ok_and(|t| t.year() > 0)
                })
            };
            let mut row = json!({});
            if group == "daily" {
                let Some(date) = get("time")
                    .as_str()
                    .filter(|s| s.len() == 10)
                    .and_then(|s| Date::parse(s, &date_format).ok())
                    .filter(|d| d.year() > 0)
                else {
                    continue;
                };
                row["time"] = get("time").clone();
                row["weekday"] = json!(date.weekday().number_from_monday());
                for key in ["sunrise", "sunset"] {
                    if let Some(value) = timestamp(key) {
                        row[key] = json!(value);
                    }
                }
            } else if let Some(time) = timestamp("time") {
                row["time"] = json!(time);
            } else if group != "current" {
                continue;
            }
            let daylight = match group {
                "daily" => Some(true),
                "hourly" => {
                    let day = parse_day(get("is_day"));
                    if let Some(is_day) = day {
                        row["is_day"] = json!(u8::from(is_day));
                    }
                    if let Some(seconds) = get("sunshine_duration")
                        .as_f64()
                        .filter(|s| (0.0..=3600.0).contains(s))
                    {
                        row["sunshine_duration"] = json!(seconds);
                    }
                    day
                }
                _ => None,
            };
            if let Some(code) = parse_weather_code(get("weather_code")) {
                row["weather_code"] = json!(code);
                if let Some(is_day) = daylight {
                    row["icon"] = json!(condition_for_code(code, is_day).icon);
                }
            }
            for (key, min, max) in [
                ("temperature_2m", -100., 70.),
                ("temperature_2m_min", -100., 70.),
                ("temperature_2m_max", -100., 70.),
                ("precipitation", 0., 2000.),
                ("precipitation_sum", 0., 4000.),
                ("precipitation_probability", 0., 100.),
                ("relative_humidity_2m", 0., 100.),
                ("wind_speed_10m", 0., 600.),
                ("uv_index", 0., 50.),
                ("uv_index_max", 0., 50.),
            ] {
                if let Some(n) = get(key).as_f64().filter(|n| (min..=max).contains(n)) {
                    row[key] = json!(n);
                }
            }
            rows.push(row);
        }
        result[group] = if group == "current" {
            rows.pop().unwrap()
        } else {
            Value::Array(rows)
        };
    }
    result
}

pub enum Response {
    Search {
        id: u64,
        result: Result<Vec<Location>, String>,
    },
    Forecast {
        id: u64,
        key: String,
        result: Result<(Reading, Value), String>,
    },
}
#[derive(Default)]
struct Pending {
    job: Option<Command>,
    closed: bool,
}
#[derive(Default)]
struct Queue {
    pending: Mutex<Pending>,
    ready: Condvar,
    generation: AtomicU64,
}
impl Queue {
    fn submit(&self, id: u64, job: Command) {
        self.generation.store(id, Ordering::SeqCst);
        self.pending.lock().unwrap().job = Some(job);
        self.ready.notify_one();
    }
    fn close(&self) {
        self.generation.store(u64::MAX, Ordering::SeqCst);
        let mut pending = self.pending.lock().unwrap();
        pending.closed = true;
        pending.job = None;
        self.ready.notify_one();
    }
}
pub struct Service {
    client: Client,
    path: PathBuf,
    search: Arc<Queue>,
    forecast: Arc<Queue>,
    pub receiver: mpsc::Receiver<Response>,
    cache: Option<mpsc::Sender<(Option<u8>, Option<Cache>)>>,
    cache_worker: Option<JoinHandle<()>>,
}
impl Service {
    pub fn new(client: Client, path: PathBuf) -> Self {
        let instance_client = client.clone();
        let instance_path = path.clone();
        let (sender, receiver) = mpsc::channel();
        let spawn = |client: Client, sender: mpsc::Sender<Response>| {
            let queue = Arc::new(Queue::default());
            let worker = queue.clone();
            thread::spawn(move || {
                loop {
                    let job = {
                        let mut pending = worker.pending.lock().unwrap();
                        while pending.job.is_none() && !pending.closed {
                            pending = worker.ready.wait(pending).unwrap();
                        }
                        if pending.closed {
                            break;
                        }
                        pending.job.take().unwrap()
                    };
                    let id = match &job {
                        Command::Search { id, .. }
                        | Command::Forecast { id, .. }
                        | Command::Extended { id, .. } => *id,
                        _ => continue,
                    };
                    if worker.generation.load(Ordering::SeqCst) != id {
                        continue;
                    }
                    let extended = matches!(job, Command::Extended { .. });
                    let response = match job {
                        Command::Search {
                            id,
                            query,
                            language,
                        } => Response::Search {
                            id,
                            result: client.search(&query, language),
                        },
                        Command::Forecast { id, location } | Command::Extended { id, location } => {
                            Response::Forecast {
                                id,
                                key: location.key(),
                                result: client.forecast(&location, extended),
                            }
                        }
                        _ => continue,
                    };
                    if worker.generation.load(Ordering::SeqCst) == id
                        && sender.send(response).is_err()
                    {
                        break;
                    }
                }
            });
            queue
        };
        let search = spawn(client.clone(), sender.clone());
        let forecast = spawn(client, sender);
        let (cache, writes) = mpsc::channel::<(Option<u8>, Option<Cache>)>();
        let cache_worker = thread::spawn(move || {
            for (index, cache) in writes {
                let path = index.map_or_else(
                    || path.clone(),
                    |index| path.with_extension(format!("widget-{index}.json")),
                );
                if let Some(cache) = cache {
                    let _ = save_cache(&path, &cache);
                } else {
                    let _ = fs::remove_file(&path);
                }
            }
        });
        Self {
            client: instance_client,
            path: instance_path,
            search,
            forecast,
            receiver,
            cache: Some(cache),
            cache_worker: Some(cache_worker),
        }
    }
    pub fn instance(&self, index: usize) -> Self {
        Self::new(
            self.client.clone(),
            self.path.with_extension(format!("widget-{index}.json")),
        )
    }
    pub fn cached(&self) -> Option<Cache> {
        load_cache(&self.path)
    }
    pub fn generations(&self, (search, forecast): (u64, u64)) {
        self.search.generation.store(search, Ordering::SeqCst);
        self.forecast.generation.store(forecast, Ordering::SeqCst);
    }
    pub fn send(&self, command: Command) {
        match command {
            job @ Command::Search { id, .. } => self.search.submit(id, job),
            job @ (Command::Forecast { id, .. } | Command::Extended { id, .. }) => {
                self.forecast.submit(id, job)
            }
            Command::Persist(cache) => {
                if let Some(sender) = &self.cache {
                    let _ = sender.send((None, Some(cache)));
                }
            }
            Command::ClearCache => {
                if let Some(sender) = &self.cache {
                    let _ = sender.send((None, None));
                }
            }
            Command::ClearWidgetCache(index) => {
                if let Some(sender) = &self.cache {
                    let _ = sender.send((Some(index), None));
                }
            }
        }
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        self.search.close();
        self.forecast.close();
        self.cache.take();
        if let Some(worker) = self.cache_worker.take() {
            let _ = worker.join();
        }
    }
}
pub fn cache_path(preferences: &Path) -> PathBuf {
    preferences.with_extension("weather.json")
}
pub fn load_cache(path: &Path) -> Option<Cache> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(64 * 1024 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 64 * 1024 {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}
pub(crate) fn save_cache(path: &Path, cache: &Cache) -> Result<(), String> {
    crate::storage::write_atomic(path, &serde_json::to_vec(cache).map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_forecast_data_is_bounded_and_tolerates_missing_values() {
        let value = details(&serde_json::json!({
            "current":{"relative_humidity_2m":101,"uv_index":4},
            "daily":{"time":["2026-12-19"],"sunset":["2026-12-19T16:58"]},
            "minutely_15":{"time":vec!["2026-12-19T15:00";40],"precipitation":[0.5,-1]}
        }));
        assert_eq!(value["current"]["uv_index"], 4.);
        assert!(value["current"]["relative_humidity_2m"].is_null());
        assert_eq!(value["daily"][0]["sunset"], "2026-12-19T16:58");
        assert_eq!(value["minutely_15"].as_array().unwrap().len(), 12);
        assert!(value["minutely_15"][1]["precipitation"].is_null());
    }

    #[test]
    fn forecast_validates_local_calendar_dates_and_clocks_without_losing_current() {
        let raw = serde_json::json!({
            "current":{"time":"2026-02-29T00:00","weather_code":0,"is_day":1,"temperature_2m":12},
            "daily":{
                "time":["2026-02-29","2024-02-29","2024-03-01T00:00","2024-W09-4","2024-04-31"],
                "sunrise":[null,"2024-02-29T06:18"],"sunset":[null,"2024-02-29T25:15"],
                "weather_code":[0,2.0]
            },
            "hourly":{
                "time":["2024-02-29","2024-02-29T24:00","2024-02-29T00:60","2024-02-29T01:00"],
                "weather_code":[0,0,0,2],"is_day":[1,1,1,0.0]
            },
            "minutely_15":{"time":["----------------","2024-02-29T01:15"],"precipitation":[0.5,1.5]}
        });
        let (reading, value) = parse_forecast(&raw, true).unwrap();
        assert_eq!(reading.temperature, 12.);
        assert!(value["current"].get("time").is_none());
        assert_eq!(
            value["daily"],
            serde_json::json!([{
                "time":"2024-02-29","weekday":4,"sunrise":"2024-02-29T06:18",
                "weather_code":2,"icon":"partly-cloudy"
            }])
        );
        assert_eq!(
            value["hourly"],
            serde_json::json!([{
                "time":"2024-02-29T01:00","weather_code":2,"is_day":0,"icon":"partly-cloudy-night"
            }])
        );
        assert_eq!(
            value["minutely_15"],
            serde_json::json!([{
                "time":"2024-02-29T01:15","precipitation":1.5
            }])
        );
        assert_eq!(parse_forecast(&raw, false).unwrap(), (reading, Value::Null));
    }

    #[test]
    fn invalid_intervals_do_not_imply_icons_or_hide_valid_measurements() {
        let value = details(&serde_json::json!({
            "hourly":{
                "time":vec!["2026-12-19T15:00";6],
                "weather_code":[0,1.5,100,2,3,0],"is_day":[1,1,0,0.5,true],
                "sunshine_duration":[3600,0.25,-1,3600.1,"123",null],
                "temperature_2m":[null,1,2,3,4,5]
            },
            "daily":{"time":["2026-12-19"],"weather_code":[-1],"icon":["sun"],"weekday":[1]}
        }));
        let hours = value["hourly"].as_array().unwrap();
        assert_eq!(hours[0]["icon"], "sun");
        assert_eq!(hours[0]["sunshine_duration"], 3600.);
        assert_eq!(hours[1]["sunshine_duration"], 0.25);
        for (i, row) in hours.iter().enumerate().skip(1) {
            assert_eq!(row["temperature_2m"], i as f64);
            assert!(row.get("icon").is_none());
            assert_eq!(row.get("sunshine_duration").is_some(), i == 1);
            assert_eq!(row.get("weather_code").is_some(), i >= 3);
            assert_eq!(row.get("is_day").is_some(), i < 3);
        }
        assert_eq!(
            value["daily"][0],
            serde_json::json!({"time":"2026-12-19","weekday":6})
        );
    }

    #[test]
    fn mock_origins_are_loopback_only_and_never_follow_redirects() {
        assert!(Client::new(Some("http://127.0.0.1:1234")).is_ok());
        assert!(Client::new(Some("http://[::1]:1234")).is_ok());
        for invalid in [
            "http://example.com:1234",
            "https://127.0.0.1:1234",
            "http://127.0.0.1:0",
            "http://127.0.0.1:1234/path",
            "http://user@127.0.0.1:1234",
            "http://127.0.0.1:1234?query=yes",
        ] {
            assert!(Client::new(Some(invalid)).is_err(), "{invalid}");
        }
    }
    #[test]
    fn cache_writes_are_ordered_and_flushed_before_shutdown() {
        let directory =
            std::env::temp_dir().join(format!("luma-weather-cache-{}", std::process::id()));
        let path = directory.join("preferences.weather.json");
        let cache = Cache {
            key: "48.2085,16.3721".into(),
            updated_at: 1000,
            reading: Reading {
                temperature: 14.2,
                code: 2,
                is_day: true,
            },
        };
        {
            let service = Service::new(
                Client::new(Some("http://127.0.0.1:1234")).unwrap(),
                path.clone(),
            );
            service.send(Command::Persist(cache.clone()));
            service.send(Command::ClearCache);
            service.send(Command::Persist(cache.clone()));
        }
        assert_eq!(load_cache(&path), Some(cache));
        {
            let service = Service::new(
                Client::new(Some("http://127.0.0.1:1234")).unwrap(),
                path.clone(),
            );
            service.send(Command::ClearCache);
        }
        assert!(!path.exists());
        fs::remove_dir_all(directory).unwrap();
    }
}
