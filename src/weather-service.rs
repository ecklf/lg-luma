//! Dedicated latest-job HTTP workers and an ordered cache writer. No request,
//! DNS/TLS work or cache write blocks the SDL thread.
use crate::i18n::Language;
use crate::model::HomeWidget;
use crate::weather::{Cache, Command, Location, Reading, parse_locations, parse_reading};
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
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
    lookup: String,
    forecast: String,
}
impl Client {
    pub fn new(test_server: Option<&str>) -> Result<Self, String> {
        let (geocoding, lookup, forecast) = if let Some(server) = test_server {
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
                format!("http://{address}/v1/get"),
                format!("http://{address}/v1/forecast"),
            )
        } else {
            (
                "https://geocoding-api.open-meteo.com/v1/search".into(),
                "https://geocoding-api.open-meteo.com/v1/get".into(),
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
            lookup,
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
    /// The saved place named in `to`, looked up by its Open-Meteo id. A place saved without
    /// one is first found by name: geocoding only matches a name in the language it is written
    /// in (a German spelling can find nothing in an English search), so it searches in `from`,
    /// then `to` or English, for the same coordinates. None when no search finds them.
    #[cfg(test)]
    pub fn rename(
        &self,
        location: &Location,
        from: Language,
        to: Language,
    ) -> Result<Option<Location>, String> {
        self.rename_while(location, from, to, || true)
    }
    fn rename_while(
        &self,
        location: &Location,
        from: Language,
        to: Language,
        mut current: impl FnMut() -> bool,
    ) -> Result<Option<Location>, String> {
        if let Some(id) = location.id {
            if !current() {
                return Ok(None);
            }
            return self.lookup(id, to);
        }
        let key = location.key();
        let target = to.geocoding_code();
        let mut tried = Vec::new();
        for language in [from, to, Language::En] {
            let code = language.geocoding_code();
            if tried.contains(&code) {
                continue;
            }
            tried.push(code);
            if !current() {
                return Ok(None);
            }
            let found = self.request(
                &self.geocoding,
                &[
                    ("name", location.name.trim()),
                    ("count", "20"),
                    ("language", code),
                    ("format", "json"),
                ],
            )?;
            if !found.is_object()
                || found["error"] == true
                || found.get("results").is_some_and(|v| !v.is_array())
            {
                return Err("The location service returned an unreadable response.".into());
            }
            let matched = found["results"].as_array().and_then(|places| {
                places
                    .iter()
                    .filter_map(Location::parse)
                    .find(|place| place.key() == key)
            });
            if let Some(place) = matched {
                if code == target {
                    return Ok(Some(place));
                }
                if let Some(id) = place.id {
                    if !current() {
                        return Ok(None);
                    }
                    return self.lookup(id, to);
                }
            }
        }
        Ok(None)
    }
    fn lookup(&self, id: u64, language: Language) -> Result<Option<Location>, String> {
        let place = self.request(
            &self.lookup,
            &[
                ("id", &id.to_string()),
                ("language", language.geocoding_code()),
            ],
        )?;
        if !place.is_object() || place["error"] == true {
            return Err("The location service returned an unreadable response.".into());
        }
        Ok(Location::parse(&place)
            .filter(|place| place.id.is_none_or(|returned| returned == id))
            .map(|mut place| {
                place.id.get_or_insert(id);
                place
            }))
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
            ("hourly", "temperature_2m,weather_code,precipitation,precipitation_probability,relative_humidity_2m,wind_speed_10m,uv_index"),
            ("minutely_15", "precipitation"),
            ("forecast_days", "4"),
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
    use serde_json::json;
    let mut result = json!({});
    for (group, limit) in [
        ("current", 1),
        ("daily", 4),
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
                    matches!(s.len(), 10 | 16)
                        && s.bytes()
                            .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b':' | b'T'))
                })
            };
            let mut row = json!({});
            if let Some(time) = timestamp("time") {
                row["time"] = json!(time);
            } else if group != "current" {
                continue;
            }
            for key in ["sunrise", "sunset"] {
                if let Some(value) = timestamp(key) {
                    row[key] = json!(value);
                }
            }
            for (key, min, max) in [
                ("temperature_2m", -100., 70.),
                ("temperature_2m_min", -100., 70.),
                ("temperature_2m_max", -100., 70.),
                ("weather_code", 0., 99.),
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
    Renamed {
        widget: HomeWidget,
        id: u64,
        result: Result<Option<Location>, String>,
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
#[derive(Default)]
struct RenamePending {
    jobs: VecDeque<(HomeWidget, Command)>,
    generations: HashMap<HomeWidget, u64>,
    closed: bool,
}
#[derive(Default)]
struct RenameQueue {
    pending: Mutex<RenamePending>,
    ready: Condvar,
}
impl RenameQueue {
    fn submit(&self, widget: HomeWidget, id: u64, job: Command) {
        let mut pending = self.pending.lock().unwrap();
        pending.generations.insert(widget, id);
        if let Some(existing) = pending.jobs.iter_mut().find(|(w, _)| *w == widget) {
            existing.1 = job;
        } else {
            pending.jobs.push_back((widget, job));
        }
        self.ready.notify_one();
    }
    fn generation(&self, widget: HomeWidget, id: u64) {
        let mut pending = self.pending.lock().unwrap();
        pending.generations.insert(widget, id);
        pending.jobs.retain(|(w, job)| {
            *w != widget || matches!(job, Command::Rename { id: job_id, .. } if *job_id == id)
        });
    }
    fn current(&self, widget: HomeWidget, id: u64) -> bool {
        let pending = self.pending.lock().unwrap();
        !pending.closed && pending.generations.get(&widget) == Some(&id)
    }
    fn close(&self) {
        let mut pending = self.pending.lock().unwrap();
        pending.closed = true;
        pending.jobs.clear();
        pending.generations.clear();
        self.ready.notify_one();
    }
}
pub struct Service {
    client: Client,
    path: PathBuf,
    search: Arc<Queue>,
    forecast: Arc<Queue>,
    rename: Option<Arc<RenameQueue>>,
    pub receiver: mpsc::Receiver<Response>,
    cache: Option<mpsc::Sender<(Option<u8>, Option<Cache>)>>,
    cache_worker: Option<JoinHandle<()>>,
}
impl Service {
    pub fn new(client: Client, path: PathBuf) -> Self {
        Self::create(client, path, true)
    }
    fn create(client: Client, path: PathBuf, with_rename: bool) -> Self {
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
        let rename = with_rename.then(|| {
            let queue = Arc::new(RenameQueue::default());
            let worker = queue.clone();
            let client = client.clone();
            let sender = sender.clone();
            thread::spawn(move || {
                loop {
                    let job = {
                        let mut pending = worker.pending.lock().unwrap();
                        while pending.jobs.is_empty() && !pending.closed {
                            pending = worker.ready.wait(pending).unwrap();
                        }
                        if pending.closed {
                            break;
                        }
                        let Some((widget, job)) = pending.jobs.pop_front() else {
                            continue;
                        };
                        let Command::Rename { id, .. } = &job else {
                            continue;
                        };
                        if pending.generations.get(&widget) != Some(id) {
                            continue;
                        }
                        job
                    };
                    let Command::Rename {
                        widget,
                        id,
                        location,
                        from,
                        to,
                    } = job
                    else {
                        continue;
                    };
                    let response = Response::Renamed {
                        widget,
                        id,
                        result: client
                            .rename_while(&location, from, to, || worker.current(widget, id)),
                    };
                    if worker.current(widget, id) && sender.send(response).is_err() {
                        break;
                    }
                }
            });
            queue
        });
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
            rename,
            receiver,
            cache: Some(cache),
            cache_worker: Some(cache_worker),
        }
    }
    pub fn instance(&self, index: usize) -> Self {
        Self::create(
            self.client.clone(),
            self.path.with_extension(format!("widget-{index}.json")),
            false,
        )
    }
    pub fn cached(&self) -> Option<Cache> {
        load_cache(&self.path)
    }
    pub fn generations(&self, (search, forecast): (u64, u64)) {
        self.search.generation.store(search, Ordering::SeqCst);
        self.forecast.generation.store(forecast, Ordering::SeqCst);
    }
    pub fn rename_generation(&self, widget: HomeWidget, id: u64) {
        if let Some(rename) = &self.rename {
            rename.generation(widget, id);
        }
    }
    pub fn send(&self, command: Command) {
        match command {
            job @ Command::Search { id, .. } => self.search.submit(id, job),
            job @ Command::Rename { widget, id, .. } => {
                if let Some(rename) = &self.rename {
                    rename.submit(widget, id, job);
                }
            }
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
        if let Some(rename) = &self.rename {
            rename.close();
        }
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

    /// Serves canned Open-Meteo answers on loopback, chosen by request path and query,
    /// and records every incoming request line.
    fn serve(answers: Vec<(&'static str, &'static str)>) -> (String, Arc<Mutex<Vec<String>>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = requests.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                recorded.lock().unwrap().push(line.clone());
                let body = answers
                    .iter()
                    .find(|(needle, _)| line.contains(needle))
                    .map_or(r#"{"generationtime_ms":0.1}"#, |(_, body)| body);
                let mut stream = stream;
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (format!("http://{address}"), requests)
    }

    #[test]
    fn rename_finds_the_place_in_its_own_language_and_looks_its_id_up() {
        // The English search finds nothing; the German one finds the id, which gives English names.
        let (server, requests) = serve(vec![
            (
                "/v1/search?name=K%C3%B6ln&count=20&language=en&format=json",
                r#"{"generationtime_ms":0.1}"#,
            ),
            (
                "/v1/search?name=K%C3%B6ln&count=20&language=de&format=json",
                r#"{"results":[{"id":2886242,"name":"Köln","latitude":50.93333,"longitude":6.95,"admin1":"Nordrhein-Westfalen","country":"Deutschland"}]}"#,
            ),
            (
                "/v1/get?id=2886242&language=en",
                r#"{"id":2886242,"name":"Cologne","latitude":50.93333,"longitude":6.95,"admin1":"North Rhine-Westphalia","country":"Germany"}"#,
            ),
            (
                "/v1/get?id=2886242&language=zh",
                r#"{"id":2886242,"name":"科隆","latitude":50.93333,"longitude":6.95,"admin1":"北莱茵-威斯特法伦","country":"德国"}"#,
            ),
        ]);
        let client = Client::new(Some(&format!("{server}/"))).unwrap();
        let saved = Location {
            name: "Köln".into(),
            region: "Nordrhein-Westfalen".into(),
            country: "Deutschland".into(),
            latitude: 50.93333,
            longitude: 6.95,
            id: None,
        };
        let renamed = client
            .rename(&saved, Language::De, Language::En)
            .unwrap()
            .expect("found by name");
        assert_eq!(
            (
                renamed.name.as_str(),
                renamed.region.as_str(),
                renamed.country.as_str(),
                renamed.id
            ),
            (
                "Cologne",
                "North Rhine-Westphalia",
                "Germany",
                Some(2886242)
            )
        );
        assert_eq!(renamed.key(), saved.key());

        // When the fallback search matches in the target language, return it directly without /v1/get.
        requests.lock().unwrap().clear();
        let direct = client
            .rename(&saved, Language::Fr, Language::De)
            .unwrap()
            .expect("found directly in target language");
        assert_eq!((direct.name.as_str(), direct.id), ("Köln", Some(2886242)));
        assert!(
            !requests
                .lock()
                .unwrap()
                .iter()
                .any(|line| line.contains("/v1/get")),
            "matching in the target language must skip /v1/get"
        );

        let elsewhere = Location {
            latitude: 50.,
            ..saved.clone()
        };
        assert!(
            client
                .rename(&elsewhere, Language::De, Language::En)
                .unwrap()
                .is_none()
        );
        // With the id saved, no name search: /v1/search must not be called at all.
        requests.lock().unwrap().clear();
        let unsearchable = Location {
            name: "nowhere".into(),
            id: Some(2886242),
            ..saved
        };
        let renamed = client
            .rename(&unsearchable, Language::De, Language::En)
            .unwrap()
            .expect("looked up by id");
        assert_eq!(renamed.name, "Cologne");
        assert!(
            !requests
                .lock()
                .unwrap()
                .iter()
                .any(|line| line.contains("/v1/search")),
            "saved id must not call /v1/search"
        );
        // Traditional Chinese uses the shared Open-Meteo geocoding locale ("zh").
        requests.lock().unwrap().clear();
        let chinese = client
            .rename(&unsearchable, Language::En, Language::ZhTw)
            .unwrap()
            .expect("looked up with geocoding_code");
        assert_eq!(chinese.name, "科隆");
        assert!(
            !requests
                .lock()
                .unwrap()
                .iter()
                .any(|line| line.contains("/v1/search")),
            "saved id must not call /v1/search"
        );
    }

    #[test]
    fn rename_worker_handles_multiple_widgets_without_dropping_either() {
        let (server, _) = serve(vec![
            (
                "/v1/get?id=2886242&language=de",
                r#"{"id":2886242,"name":"Köln","latitude":50.93333,"longitude":6.95,"admin1":"Nordrhein-Westfalen","country":"Deutschland"}"#,
            ),
            (
                "/v1/get?id=2761369&language=de",
                r#"{"id":2761369,"name":"Wien","latitude":48.2085,"longitude":16.3721,"admin1":"Wien","country":"Österreich"}"#,
            ),
        ]);
        let client = Client::new(Some(&format!("{server}/"))).unwrap();
        let directory =
            std::env::temp_dir().join(format!("luma-weather-rename-worker-{}", std::process::id()));
        let service = Service::new(client, directory.join("preferences.weather.json"));
        let cologne = Location {
            name: "Cologne".into(),
            region: "North Rhine-Westphalia".into(),
            country: "Germany".into(),
            latitude: 50.93333,
            longitude: 6.95,
            id: Some(2886242),
        };
        let vienna = Location {
            name: "Vienna".into(),
            region: "Vienna".into(),
            country: "Austria".into(),
            latitude: 48.2085,
            longitude: 16.3721,
            id: Some(2761369),
        };
        service.send(Command::Rename {
            widget: HomeWidget::Weather,
            id: 1,
            location: cologne,
            from: Language::En,
            to: Language::De,
        });
        service.send(Command::Rename {
            widget: HomeWidget::ExtraWeather(0),
            id: 1,
            location: vienna,
            from: Language::En,
            to: Language::De,
        });
        let mut results = HashMap::new();
        for _ in 0..2 {
            let Response::Renamed { widget, id, result } = service
                .receiver
                .recv_timeout(Duration::from_secs(5))
                .expect("rename reply")
            else {
                panic!("expected Renamed response");
            };
            assert_eq!(id, 1);
            results.insert(widget, result.unwrap().unwrap().name);
        }
        assert_eq!(
            results.get(&HomeWidget::Weather).map(String::as_str),
            Some("Köln")
        );
        assert_eq!(
            results
                .get(&HomeWidget::ExtraWeather(0))
                .map(String::as_str),
            Some("Wien")
        );
    }

    #[test]
    fn rename_rejects_conflicting_ids_and_api_errors() {
        let (server, _) = serve(vec![
            (
                "/v1/get?id=123&language=de",
                r#"{"id":456,"name":"Köln","latitude":50.93333,"longitude":6.95,"admin1":"Nordrhein-Westfalen","country":"Deutschland"}"#,
            ),
            (
                "/v1/get?id=789&language=de",
                r#"{"error":true,"reason":"invalid id"}"#,
            ),
            (
                "/v1/search?name=Broken&count=20&language=en&format=json",
                r#"{"error":true,"reason":"bad request"}"#,
            ),
        ]);
        let client = Client::new(Some(&format!("{server}/"))).unwrap();
        let saved = Location {
            name: "Cologne".into(),
            region: "North Rhine-Westphalia".into(),
            country: "Germany".into(),
            latitude: 50.93333,
            longitude: 6.95,
            id: Some(123),
        };
        assert!(
            client
                .rename(&saved, Language::En, Language::De)
                .unwrap()
                .is_none(),
            "conflicting id at matching coordinates must be rejected"
        );
        let api_error = Location {
            id: Some(789),
            ..saved.clone()
        };
        assert!(
            client
                .rename(&api_error, Language::En, Language::De)
                .is_err(),
            "explicit API error on /v1/get must fail"
        );
        let search_error = Location {
            name: "Broken".into(),
            id: None,
            ..saved
        };
        assert!(
            client
                .rename(&search_error, Language::En, Language::De)
                .is_err(),
            "explicit API error on /v1/search must fail"
        );
    }

    #[test]
    fn rename_cancellation_stops_legacy_fallback_and_rapid_changes_drop_stale_replies() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let (first_hit_tx, first_hit_rx) = mpsc::channel();
        let (search_release_tx, search_release_rx) = mpsc::channel();
        let (slow_de_tx, slow_de_rx) = mpsc::channel();
        let (de_release_tx, de_release_rx) = mpsc::channel();
        let server_requests = requests.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                server_requests.lock().unwrap().push(line.clone());
                let body = if line.contains("/v1/search?name=K%C3%B6ln&count=20&language=de") {
                    let _ = first_hit_tx.send(());
                    let _ = search_release_rx.recv();
                    r#"{"results":[{"id":2886242,"name":"Köln","latitude":50.93333,"longitude":6.95,"admin1":"Nordrhein-Westfalen","country":"Deutschland"}]}"#
                } else if line.contains("/v1/get?id=2886242&language=de") {
                    let _ = slow_de_tx.send(());
                    let _ = de_release_rx.recv();
                    r#"{"id":2886242,"name":"Köln","latitude":50.93333,"longitude":6.95,"admin1":"Nordrhein-Westfalen","country":"Deutschland"}"#
                } else if line.contains("/v1/get?id=2886242&language=fr") {
                    r#"{"id":2886242,"name":"Cologne","latitude":50.93333,"longitude":6.95,"admin1":"Rhénanie-du-Nord-Westphalie","country":"Allemagne"}"#
                } else if line.contains("/v1/get?id=2761369&language=de") {
                    r#"{"id":2761369,"name":"Wien","latitude":48.2085,"longitude":16.3721,"admin1":"Wien","country":"Österreich"}"#
                } else {
                    r#"{"generationtime_ms":0.1}"#
                };
                let mut stream = stream;
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });

        let client = Client::new(Some(&format!("http://{address}/"))).unwrap();
        let directory =
            std::env::temp_dir().join(format!("luma-weather-rename-cancel-{}", std::process::id()));
        let service = Service::new(client, directory.join("preferences.weather.json"));
        let legacy = Location {
            name: "Köln".into(),
            region: "Nordrhein-Westfalen".into(),
            country: "Deutschland".into(),
            latitude: 50.93333,
            longitude: 6.95,
            id: None,
        };
        let barrier_place = Location {
            name: "Vienna".into(),
            region: "Vienna".into(),
            country: "Austria".into(),
            latitude: 48.2085,
            longitude: 16.3721,
            id: Some(2761369),
        };

        // 1. Cancel a legacy lookup while its first /v1/search is in flight: must not issue /v1/get.
        service.send(Command::Rename {
            widget: HomeWidget::Weather,
            id: 1,
            location: legacy.clone(),
            from: Language::De,
            to: Language::En,
        });
        first_hit_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("first fallback search started");
        service.rename_generation(HomeWidget::Weather, 2);
        // Queue a barrier job on the same FIFO worker so we deterministically wait for job 1 to finish.
        service.send(Command::Rename {
            widget: HomeWidget::ExtraWeather(0),
            id: 1,
            location: barrier_place,
            from: Language::En,
            to: Language::De,
        });
        search_release_tx.send(()).unwrap();
        let Response::Renamed { widget, id, result } = service
            .receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("barrier rename reply")
        else {
            panic!("expected Renamed response");
        };
        assert_eq!((widget, id), (HomeWidget::ExtraWeather(0), 1));
        assert_eq!(result.unwrap().unwrap().name, "Wien");
        assert!(
            service.receiver.try_recv().is_err(),
            "canceled legacy lookup must not deliver a response"
        );
        let seen = requests.lock().unwrap().clone();
        assert!(
            !seen.iter().any(|line| line.contains("/v1/get?id=2886242")),
            "canceled lookup must stop before /v1/get"
        );

        // 2. Rapid language change: slow first reply (id=3, De) is discarded; latest (id=4, Fr) wins.
        let with_id = Location {
            id: Some(2886242),
            ..legacy
        };
        service.send(Command::Rename {
            widget: HomeWidget::Weather,
            id: 3,
            location: with_id.clone(),
            from: Language::En,
            to: Language::De,
        });
        slow_de_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("first rename started");
        service.send(Command::Rename {
            widget: HomeWidget::Weather,
            id: 4,
            location: with_id,
            from: Language::En,
            to: Language::Fr,
        });
        de_release_tx.send(()).unwrap();
        let Response::Renamed { widget, id, result } = service
            .receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("latest rename reply")
        else {
            panic!("expected Renamed response");
        };
        assert_eq!((widget, id), (HomeWidget::Weather, 4));
        assert_eq!(result.unwrap().unwrap().country, "Allemagne");
        assert!(
            service.receiver.try_recv().is_err(),
            "stale first reply must not be delivered"
        );
    }
}
