//! A hosted GoatCounter site's cumulative visitor count and daily history.
use crate::{app_artwork::Artwork, model::WidgetPosition};
use image::{Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};
use time::{Date, OffsetDateTime};

const LIMIT: usize = 4 * 1024 * 1024;
const REFRESH: i64 = 300;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub position: WidgetPosition,
    pub site: String,
    pub title: String,
    pub since: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            position: WidgetPosition { column: 0, row: 3 },
            site: String::new(),
            title: String::new(),
            since: String::new(),
        }
    }
}

pub fn site(value: &str) -> Option<String> {
    let value = value.trim().to_ascii_lowercase();
    (!value.is_empty()
        && value.len() <= 63
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        && !value.starts_with('-')
        && !value.ends_with('-'))
    .then_some(value)
}

fn date(value: &str) -> Option<Date> {
    Date::parse(
        value,
        &time::format_description::parse_borrowed::<2>("[year]-[month]-[day]").unwrap(),
    )
    .ok()
}

pub fn valid_config(site_name: &str, title: &str, since: &str) -> bool {
    site(site_name).is_some()
        && title.chars().count() <= 48
        && !title.chars().any(char::is_control)
        && date(since).is_some_and(|day| day <= OffsetDateTime::now_utc().date())
}

#[derive(Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Token(String);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

impl Token {
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        // Printable, header-safe tokens only. Empty is the explicit clear action.
        (value.len() <= 512 && value.bytes().all(|c| c.is_ascii_graphic()))
            .then(|| Self(value.to_owned()))
    }
}

#[derive(Deserialize, Serialize)]
struct Credentials {
    site: String,
    token: Token,
}

fn credential_path(preferences: &Path) -> PathBuf {
    preferences.with_extension("goatcounter-token.json")
}

fn load_credentials(path: &Path) -> Result<Option<Credentials>, &'static str> {
    match std::fs::File::open(path) {
        Ok(file) => {
            let mut bytes = Vec::new();
            file.take(4097)
                .read_to_end(&mut bytes)
                .map_err(|_| "goatTokenReadError")?;
            if bytes.len() > 4096 {
                return Err("goatTokenReadError");
            }
            let credentials: Credentials =
                serde_json::from_slice(&bytes).map_err(|_| "goatTokenReadError")?;
            if Token::parse(&credentials.token.0).as_ref() != Some(&credentials.token)
                || (!credentials.token.0.is_empty()
                    && site(&credentials.site).as_ref() != Some(&credentials.site))
            {
                return Err("goatTokenReadError");
            }
            Ok((!credentials.token.0.is_empty()).then_some(credentials))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("goatTokenReadError"),
    }
}

#[derive(Deserialize)]
struct Response {
    total: u64,
    stats: Vec<Day>,
}

#[derive(Clone, Deserialize)]
pub struct Day {
    pub day: String,
    pub daily: u64,
}

pub struct Reading {
    pub total: u64,
    pub days: Vec<Day>,
    pub chart: Arc<Artwork>,
    pub ceiling: u64,
}

pub fn number(value: u64) -> String {
    let digits = value.to_string();
    let mut result = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(digit);
    }
    result
}

fn parse(bytes: &[u8]) -> Result<Reading, &'static str> {
    let response: Response = serde_json::from_slice(bytes).map_err(|_| "goatInvalidResponse")?;
    let days: Vec<_> = response.stats.into_iter().rev().take(30).rev().collect();
    if days.is_empty()
        || days.iter().any(|day| date(&day.day).is_none())
        || days
            .windows(2)
            .any(|pair| date(&pair[0].day).and_then(Date::next_day) != date(&pair[1].day))
    {
        return Err("goatInvalidResponse");
    }
    let maximum = days.iter().map(|day| day.daily).max().unwrap_or(0).max(1);
    let ceiling = maximum.checked_add(9).ok_or("goatInvalidResponse")? / 10 * 10;
    let chart = chart(&days, ceiling);
    Ok(Reading {
        total: response.total,
        days,
        chart,
        ceiling,
    })
}

fn chart(days: &[Day], ceiling: u64) -> Arc<Artwork> {
    // Prepared off-thread, then uploaded once through the renderer's texture cache.
    let mut pixels = RgbaImage::new(900, 150);
    for y in [4, 74, 145] {
        for x in 0..900 {
            pixels.put_pixel(x, y, Rgba([245, 245, 245, 35]));
        }
    }
    let points: Vec<_> = days
        .iter()
        .enumerate()
        .map(|(i, day)| {
            (
                4. + i as f32 * 890. / (days.len() - 1).max(1) as f32,
                145. - day.daily as f32 / ceiling as f32 * 141.,
            )
        })
        .collect();
    for (i, point) in points.iter().enumerate() {
        let (x0, y0) = if i == 0 { *point } else { points[i - 1] };
        let (x1, y1) = *point;
        let steps = ((x1 - x0).abs().max((y1 - y0).abs()) * 2.).ceil().max(1.) as usize;
        for step in 0..=steps {
            if i == points.len() - 1 && (step / 14) % 2 == 1 {
                continue;
            }
            let t = step as f32 / steps as f32;
            let (x, y) = ((x0 + (x1 - x0) * t) as i32, (y0 + (y1 - y0) * t) as i32);
            for dy in -3..=3 {
                for dx in -3..=3 {
                    if dx * dx + dy * dy <= 9
                        && (0..900).contains(&(x + dx))
                        && (0..150).contains(&(y + dy))
                    {
                        pixels.put_pixel(
                            (x + dx) as u32,
                            (y + dy) as u32,
                            Rgba([160, 213, 250, 255]),
                        );
                    }
                }
            }
        }
    }
    let key = format!(
        "goatcounter-{}-{}",
        days.last().unwrap().day,
        days.iter()
            .map(|day| day.daily.to_string())
            .collect::<Vec<_>>()
            .join("-")
    );
    Arc::new(Artwork {
        key,
        pixels,
        backdrop: [[0; 3]; 2],
    })
}

fn fetch(
    agent: &ureq::Agent,
    settings: &Settings,
    credentials: Option<&Credentials>,
) -> Result<Reading, &'static str> {
    let credentials = credentials
        .filter(|credentials| credentials.site == settings.site)
        .ok_or("goatTokenRequired")?;
    let end = OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|_| "goatInvalidResponse")?;
    let url = format!(
        "https://{}.goatcounter.com/api/v0/stats/total?start={}T00:00:00Z&end={end}",
        settings.site, settings.since
    );
    request(agent, &url, &credentials.token)
}

fn request(agent: &ureq::Agent, url: &str, token: &Token) -> Result<Reading, &'static str> {
    let mut response = agent
        .get(url)
        .header("Authorization", format!("Bearer {}", token.0))
        .header("Content-Type", "application/json")
        .header("User-Agent", "LumaNative")
        .call()
        .map_err(|error| match error {
            ureq::Error::StatusCode(401 | 403) => "goatUnauthorized",
            _ => "goatUnavailable",
        })?;
    if !response.status().is_success() {
        return Err("goatUnavailable");
    }
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "goatUnavailable")?;
    if bytes.len() > LIMIT {
        return Err("goatInvalidResponse");
    }
    parse(&bytes)
}

enum Job {
    Fetch(u64, Settings),
    Token(String, Token),
}

enum Reply {
    Reading(u64, Result<Reading, &'static str>),
    Token(Result<Option<String>, &'static str>),
}

pub struct Service {
    sender: Option<mpsc::SyncSender<Job>>,
    receiver: mpsc::Receiver<Reply>,
}

impl Service {
    pub fn new(preferences: &Path, enabled: bool) -> Result<Self, String> {
        let (sender, jobs) = mpsc::sync_channel(2);
        let (results, receiver) = mpsc::channel();
        if enabled {
            let path = credential_path(preferences);
            thread::Builder::new()
                .name("goatcounter".into())
                .spawn(move || {
                    let loaded = load_credentials(&path);
                    let status = loaded
                        .as_ref()
                        .map(|credentials| credentials.as_ref().map(|c| c.site.clone()))
                        .map_err(|error| *error);
                    let mut credentials = loaded.ok().flatten();
                    if results.send(Reply::Token(status)).is_err() {
                        return;
                    }
                    let agent = ureq::Agent::config_builder()
                        .timeout_global(Some(Duration::from_secs(12)))
                        .max_redirects(0)
                        .proxy(None)
                        .build()
                        .new_agent();
                    while let Ok(job) = jobs.recv() {
                        let reply = match job {
                            Job::Fetch(generation, settings) => Reply::Reading(
                                generation,
                                fetch(&agent, &settings, credentials.as_ref()),
                            ),
                            Job::Token(site, token) => {
                                let next = Credentials { site, token };
                                let saved = serde_json::to_vec(&next)
                                    .map_err(|_| "goatTokenSaveError")
                                    .and_then(|bytes| {
                                        crate::storage::write_atomic(&path, &bytes)
                                            .map_err(|_| "goatTokenSaveError")
                                    });
                                if saved.is_ok() {
                                    credentials = (!next.token.0.is_empty()).then_some(next);
                                }
                                Reply::Token(
                                    saved.map(|_| credentials.as_ref().map(|c| c.site.clone())),
                                )
                            }
                        };
                        if results.send(reply).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|error| error.to_string())?;
            Ok(Self {
                sender: Some(sender),
                receiver,
            })
        } else {
            Ok(Self {
                sender: None,
                receiver,
            })
        }
    }
}

#[derive(Default)]
pub struct Widget {
    pub reading: Option<Reading>,
    pub error: Option<&'static str>,
    pub token_site: Option<String>,
    pub notice: Option<&'static str>,
    pending_token: Option<(String, Token)>,
    key: Option<Settings>,
    generation: u64,
    pending: bool,
    next_refresh: i64,
}

impl Widget {
    pub fn set_token(&mut self, site: String, token: Token) {
        self.generation = self.generation.wrapping_add(1);
        self.reading = None;
        self.pending_token = Some((site, token));
        self.next_refresh = 0;
    }

    pub fn tick(
        &mut self,
        service: &Service,
        settings: &Settings,
        visible: bool,
        now: i64,
    ) -> bool {
        let key = (settings.enabled
            && valid_config(&settings.site, &settings.title, &settings.since))
        .then(|| settings.clone());
        let mut changed = false;
        if self.key != key {
            self.key = key;
            self.generation = self.generation.wrapping_add(1);
            self.reading = None;
            self.error = None;
            self.next_refresh = 0;
            changed = true;
        }
        while let Ok(reply) = service.receiver.try_recv() {
            match reply {
                Reply::Reading(generation, result) => {
                    self.pending = false;
                    if generation != self.generation {
                        continue;
                    }
                    self.next_refresh = now + REFRESH;
                    match result {
                        Ok(reading) => {
                            self.reading = Some(reading);
                            self.error = None;
                        }
                        Err(error) => {
                            eprintln!("Luma GoatCounter: {error}");
                            self.error = Some(error);
                        }
                    }
                }
                Reply::Token(result) => match result {
                    Ok(site) => {
                        self.token_site = site;
                        self.next_refresh = 0;
                    }
                    Err(error) => {
                        eprintln!("Luma GoatCounter: {error}");
                        self.notice = Some(error);
                        self.next_refresh = now + REFRESH;
                    }
                },
            }
            changed = true;
        }
        if let Some(sender) = &service.sender {
            if let Some((site, token)) = self.pending_token.take() {
                match sender.try_send(Job::Token(site, token)) {
                    Ok(()) => self.next_refresh = i64::MAX,
                    Err(mpsc::TrySendError::Full(Job::Token(site, token))) => {
                        self.pending_token = Some((site, token))
                    }
                    Err(_) => {
                        eprintln!("Luma GoatCounter: credential worker disconnected");
                        self.notice = Some("goatTokenSaveError");
                        changed = true;
                    }
                }
            } else if visible
                && !self.pending
                && now >= self.next_refresh
                && let Some(settings) = &self.key
            {
                match sender.try_send(Job::Fetch(self.generation, settings.clone())) {
                    Ok(()) => self.pending = true,
                    Err(mpsc::TrySendError::Full(_)) => {}
                    Err(mpsc::TrySendError::Disconnected(_)) => {
                        eprintln!("Luma GoatCounter: statistics worker disconnected");
                        self.error = Some("goatUnavailable");
                        self.next_refresh = now + REFRESH;
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn response() -> Vec<u8> {
        serde_json::to_vec(&json!({
            "total": 1234,
            "stats": (1..=31).map(|day| json!({"day":format!("2025-01-{day:02}"),"daily":day})).collect::<Vec<_>>()
        })).unwrap()
    }

    #[test]
    #[ignore = "Requires generated assets and an SDL/OpenGL display (use xvfb-run on Linux)"]
    fn goatcounter_native_capture() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let assets = crate::view::Assets::load(root.join(".build/assets"), false).unwrap();
        let sdl = sdl2::init().unwrap();
        let video = sdl.video().unwrap();
        video
            .gl_attr()
            .set_context_profile(sdl2::video::GLProfile::Core);
        video.gl_attr().set_context_version(3, 3);
        let window = video
            .window("GoatCounter test", 1920, 1080)
            .opengl()
            .hidden()
            .build()
            .unwrap();
        let _context = window.gl_create_context().unwrap();
        gl::load_with(|name| video.gl_get_proc_address(name) as *const _);
        let mut renderer =
            crate::renderer::Renderer::new(&assets.root.join("font.ttf"), false, 0.).unwrap();
        let mut state = crate::state::State::new(crate::model::Preferences::default());
        state.set_inventory(crate::model::demo_inventory(), None);
        state.preferences.reduced_motion = true;
        state.preferences.goatcounter = Settings {
            enabled: true,
            site: "example".into(),
            title: "Example visitors".into(),
            since: "2025-01-01".into(),
            ..Default::default()
        };
        state.goatcounter.reading = Some(parse(&response()).unwrap());
        let now = OffsetDateTime::parse(
            "2025-01-31T12:00:00Z",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        let scene = crate::view::scene(&state, &assets, now);
        assert!(scene.draw.iter().any(|draw| matches!(
            draw, crate::renderer::Draw::Text(value, ..) if value == "1,234"
        )));
        assert!(
            scene
                .draw
                .iter()
                .any(|draw| matches!(draw, crate::renderer::Draw::DecodedImage(..)))
        );
        let stats = renderer
            .capture(&scene.draw, &root.join(".build/goatcounter-home.png"))
            .unwrap();
        assert_eq!(stats.missing_images, 0);
        assert_eq!(stats.missing_glyphs, 0);
        assert_eq!(stats.glyph_failures, 0);
        state.open(2);
        state.focus = crate::state::Target::ConfigureWidget(crate::model::HomeWidget::GoatCounter);
        state.activate();
        let scene = crate::view::scene(&state, &assets, now);
        let stats = renderer
            .capture(&scene.draw, &root.join(".build/goatcounter-settings.png"))
            .unwrap();
        assert_eq!(stats.missing_images, 0);
        assert_eq!(stats.missing_glyphs, 0);
        assert_eq!(stats.glyph_failures, 0);
    }

    #[test]
    fn keeps_the_server_total_and_thirty_consecutive_daily_counts() {
        let reading = parse(&response()).unwrap();
        assert_eq!(reading.total, 1234);
        assert_eq!(reading.days.len(), 30);
        assert_eq!(reading.days[0].day, "2025-01-02");
        assert_eq!(reading.ceiling, 40);
        assert_eq!(number(reading.total), "1,234");
        assert!(parse(br#"{"total":0,"stats":[]}"#).is_err());
        assert!(parse(br#"{"total":0,"stats":[{"day":"2025-01-01","daily":0},{"day":"2025-01-03","daily":0}]}"#).is_err());
        assert_eq!(
            parse(br#"{"total":0,"stats":[{"day":"2025-01-01","daily":0}]}"#)
                .unwrap()
                .total,
            0
        );
    }

    #[test]
    fn sites_cannot_change_the_origin_or_inject_a_header() {
        for invalid in [
            "",
            "localhost:80",
            "a.b",
            "a/b",
            "a@evil.test",
            "-a",
            "a-",
            "a?b",
            "a\nb",
        ] {
            assert!(site(invalid).is_none(), "{invalid:?}");
        }
        assert_eq!(site(" EXAMPLE-1 ").as_deref(), Some("example-1"));
        assert!(Token::parse("a\r\nX-Header: b").is_none());
        assert!(
            !format!("{:?}", Token::parse("private-test-token").unwrap())
                .contains("private-test-token")
        );
        assert!(!valid_config("example", "Title", "not a date"));
    }

    #[test]
    fn credential_worker_saves_privately_clears_and_reports_failures() {
        let root = std::env::temp_dir().join(format!(
            "luma-goatcounter-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let preferences = root.join("preferences.json");
        let path = credential_path(&preferences);
        let service = Service::new(&preferences, true).unwrap();
        let reply = || {
            service
                .receiver
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
        };
        assert!(matches!(reply(), Reply::Token(Ok(None))));
        service
            .sender
            .as_ref()
            .unwrap()
            .send(Job::Token(
                "example".into(),
                Token::parse("test-credential").unwrap(),
            ))
            .unwrap();
        assert!(matches!(reply(), Reply::Token(Ok(Some(site))) if site == "example"));
        assert_eq!(
            load_credentials(&path).unwrap().unwrap().token.0,
            "test-credential"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        service
            .sender
            .as_ref()
            .unwrap()
            .send(Job::Token(String::new(), Token::parse("").unwrap()))
            .unwrap();
        assert!(matches!(reply(), Reply::Token(Ok(None))));
        assert!(load_credentials(&path).unwrap().is_none());
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("test-credential")
        );
        std::fs::write(&path, b"not json").unwrap();
        assert!(matches!(load_credentials(&path), Err("goatTokenReadError")));
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        service
            .sender
            .as_ref()
            .unwrap()
            .send(Job::Token(
                "example".into(),
                Token::parse("replacement").unwrap(),
            ))
            .unwrap();
        assert!(matches!(reply(), Reply::Token(Err("goatTokenSaveError"))));
        drop(service);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn http_errors_are_redacted_and_redirects_are_not_followed() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
        };
        for (status, body, error) in [
            ("200 OK", String::from_utf8(response()).unwrap(), None),
            (
                "401 Unauthorized",
                "secret from server".into(),
                Some("goatUnauthorized"),
            ),
            ("403 Forbidden", String::new(), Some("goatUnauthorized")),
            ("302 Found", String::new(), Some("goatUnavailable")),
            ("503 Unavailable", String::new(), Some("goatUnavailable")),
            ("200 OK", "not json".into(), Some("goatInvalidResponse")),
            ("200 OK", "x".repeat(LIMIT + 1), Some("goatInvalidResponse")),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let origin = format!("http://{}", listener.local_addr().unwrap());
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut headers = String::new();
                loop {
                    let mut line = String::new();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    headers.push_str(&line);
                }
                assert!(
                    headers
                        .to_ascii_lowercase()
                        .contains("authorization: bearer test-token")
                );
                write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nLocation: http://127.0.0.1:1/not-allowed\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            });
            let agent = ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(3)))
                .max_redirects(0)
                .proxy(None)
                .build()
                .new_agent();
            let result = request(&agent, &origin, &Token::parse("test-token").unwrap());
            assert_eq!(result.err(), error);
            server.join().unwrap();
        }
    }

    #[test]
    fn late_site_replies_are_discarded_and_offline_keeps_the_last_reading() {
        let (sender, jobs) = mpsc::sync_channel(2);
        let (results, receiver) = mpsc::channel();
        let service = Service {
            sender: Some(sender),
            receiver,
        };
        let mut widget = Widget::default();
        let mut settings = Settings {
            enabled: true,
            site: "example".into(),
            since: "2025-01-01".into(),
            ..Default::default()
        };
        widget.tick(&service, &settings, true, 0);
        let Job::Fetch(generation, _) = jobs.recv().unwrap() else {
            panic!()
        };
        settings.site = "another".into();
        widget.tick(&service, &settings, true, 1);
        results
            .send(Reply::Reading(generation, Ok(parse(&response()).unwrap())))
            .unwrap();
        widget.tick(&service, &settings, true, 2);
        assert!(widget.reading.is_none());
        let Job::Fetch(generation, _) = jobs.recv().unwrap() else {
            panic!()
        };
        results
            .send(Reply::Reading(generation, Ok(parse(&response()).unwrap())))
            .unwrap();
        widget.tick(&service, &settings, false, 3);
        results
            .send(Reply::Reading(generation, Err("goatUnavailable")))
            .unwrap();
        widget.tick(&service, &settings, false, 4);
        assert_eq!(widget.reading.as_ref().unwrap().total, 1234);
        assert_eq!(widget.error, Some("goatUnavailable"));
    }
}
