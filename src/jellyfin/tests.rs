use super::*;
use crate::discovery::home::JellyfinHomeRow;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

struct Fixture {
    dir: PathBuf,
    preferences: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "luma-jellyfin-tests-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let preferences = dir.join("preferences.json");
        Self { dir, preferences }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[derive(Clone)]
struct MockRequest {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
    at: Instant,
    order: usize,
}

impl MockRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    fn path(&self) -> &str {
        self.target
            .split('?')
            .next()
            .unwrap_or(self.target.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}

struct MockResponse {
    status: u16,
    content_type: Option<&'static str>,
    body: Vec<u8>,
}

impl MockResponse {
    fn json(status: u16, value: Value) -> Self {
        Self {
            status,
            content_type: Some("application/json"),
            body: serde_json::to_vec(&value).unwrap(),
        }
    }

    fn empty(status: u16) -> Self {
        Self {
            status,
            content_type: None,
            body: Vec::new(),
        }
    }

    fn text(status: u16, content_type: &'static str, body: &str) -> Self {
        Self {
            status,
            content_type: Some(content_type),
            body: body.as_bytes().to_vec(),
        }
    }
}

type Responder = Box<dyn Fn(&MockRequest) -> MockResponse + Send>;

struct MockState {
    requests: Mutex<Vec<MockRequest>>,
    responder: Mutex<Responder>,
    next_order: AtomicUsize,
}

struct MockServer {
    addr: SocketAddr,
    state: Arc<MockState>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MockServer {
    fn new<F>(responder: F) -> Self
    where
        F: Fn(&MockRequest) -> MockResponse + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(MockState {
            requests: Mutex::new(Vec::new()),
            responder: Mutex::new(Box::new(responder)),
            next_order: AtomicUsize::new(0),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let loop_state = state.clone();
        let loop_stop = stop.clone();
        let thread = thread::spawn(move || {
            while !loop_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let order = loop_state.next_order.fetch_add(1, Ordering::SeqCst);
                        let state = loop_state.clone();
                        thread::spawn(move || handle_connection(stream, &state, order));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            state,
            stop,
            thread: Some(thread),
        }
    }

    fn origin(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn respond<F>(&self, responder: F)
    where
        F: Fn(&MockRequest) -> MockResponse + Send + 'static,
    {
        *self.state.responder.lock().unwrap() = Box::new(responder);
    }

    fn requests(&self) -> Vec<MockRequest> {
        let mut requests = self.state.requests.lock().unwrap().clone();
        requests.sort_by_key(|request| request.order);
        requests
    }

    fn clear_requests(&self) {
        self.state.requests.lock().unwrap().clear();
    }

    fn wait_for_request(&self, method: &str, path: &str, timeout: Duration) -> Option<MockRequest> {
        let start = Instant::now();
        loop {
            if let Some(request) = self
                .requests()
                .into_iter()
                .find(|request| request.method == method && request.path() == path)
            {
                return Some(request);
            }
            if start.elapsed() >= timeout {
                return None;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn handle_connection(mut stream: TcpStream, state: &MockState, order: usize) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let header_end = loop {
        if let Some(index) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break index;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
        }
    };
    let header_text = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut lines = header_text.split("\r\n");
    let Some(first_line) = lines.next() else {
        return;
    };
    let mut parts = first_line.split_whitespace();
    let Some(method) = parts.next() else {
        return;
    };
    let Some(target) = parts.next() else {
        return;
    };
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let content_length = headers
        .get("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let body_start = header_end + 4;
    let mut body = buffer[body_start.min(buffer.len())..].to_vec();
    while body.len() < content_length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => body.extend_from_slice(&chunk[..read]),
        }
    }
    body.truncate(content_length);
    let request = MockRequest {
        method: method.to_string(),
        target: target.to_string(),
        headers,
        body,
        at: Instant::now(),
        order,
    };
    state.requests.lock().unwrap().push(request.clone());
    let response = (state.responder.lock().unwrap())(&request);
    let reason = match response.status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        503 => "Service Unavailable",
        _ => "Status",
    };
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status,
        reason,
        response.body.len()
    );
    if let Some(content_type) = response.content_type {
        head.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&response.body);
    let _ = stream.flush();
}

fn public_info(name: &str, product: &str, id: &str) -> Value {
    json!({
        "ServerName": name,
        "Version": "10.9.11",
        "ProductName": product,
        "Id": id,
    })
}

fn quick_connect_value(authenticated: bool, secret: &str, code: &str) -> Value {
    json!({
        "Authenticated": authenticated,
        "Secret": secret,
        "Code": code,
        "DeviceId": "server-device",
        "DeviceName": "Luma",
        "AppName": "Luma",
        "AppVersion": "3.17.0",
        "DateAdded": "2026-12-16T00:00:00Z",
    })
}

fn auth_result_value(user_id: &str, name: &str, token: &str, server_id: &str) -> Value {
    json!({
        "User": { "Id": user_id, "Name": name },
        "AccessToken": token,
        "ServerId": server_id,
    })
}

fn expected_identity(preferences: &std::path::Path) -> String {
    format!(
        "MediaBrowser Client=\"Luma\", Device=\"Luma\", DeviceId=\"{}\", Version=\"{}\"",
        client::device_id_for(preferences).unwrap(),
        env!("CARGO_PKG_VERSION")
    )
}

fn fast_config() -> ServiceConfig {
    ServiceConfig {
        quick_connect_poll_initial: Duration::from_millis(15),
        quick_connect_poll_backoff: Duration::from_millis(40),
        quick_connect_max_duration: Duration::from_secs(2),
    }
}

fn recv(service: &Service, timeout: Duration) -> Event {
    service
        .receiver
        .recv_timeout(timeout)
        .expect("expected worker event")
}

fn assert_no_event(service: &Service, wait: Duration) {
    match service.receiver.recv_timeout(wait) {
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        Ok(event) => panic!("unexpected event: {event:?}"),
        Err(error) => panic!("unexpected channel error: {error}"),
    }
}

fn wait_events<F>(service: &Service, timeout: Duration, mut done: F) -> Vec<Event>
where
    F: FnMut(&[Event]) -> bool,
{
    let started = Instant::now();
    let mut events = Vec::new();
    while !done(&events) {
        let Some(remaining) = timeout.checked_sub(started.elapsed()) else {
            panic!("timed out waiting for events: {events:?}");
        };
        let event = service
            .receiver
            .recv_timeout(remaining)
            .expect("expected event");
        events.push(event);
    }
    events
}

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_fn(width, height, |_, _| image::Rgb([32, 64, 128]))
        .write_to(&mut cursor, image::ImageFormat::Png)
        .unwrap();
    cursor.into_inner()
}

fn library_auth_header(preferences: &std::path::Path, token: &str) -> String {
    format!("{}, Token=\"{token}\"", expected_identity(preferences))
}

fn sample_resume_items() -> Value {
    json!({
        "Items": [
            {
                "Id": "movie-1",
                "Name": "The Matrix",
                "Type": "Movie",
                "RunTimeTicks": 8_160_i64 * 10_000_000,
                "Overview": "  A hacker   learns the truth.\n",
                "ProductionYear": 1999,
                "OfficialRating": "R",
                "Genres": ["Sci-Fi", "Action"],
                "ImageTags": { "Primary": "tag-movie" },
                "UserData": { "PlaybackPositionTicks": 4_080_i64 * 10_000_000 }
            },
            {
                "Id": "unstarted",
                "Name": "Not Started",
                "Type": "Movie",
                "RunTimeTicks": 3_600_i64 * 10_000_000,
                "ImageTags": { "Primary": "tag-unstarted" },
                "UserData": { "PlaybackPositionTicks": 0 }
            },
            {
                "Id": "ep-shared",
                "Name": "Fishes",
                "Type": "Episode",
                "SeriesName": "The Bear",
                "SeriesId": "series-bear",
                "ParentIndexNumber": 2,
                "IndexNumber": 7,
                "RunTimeTicks": 1_560_i64 * 10_000_000,
                "Overview": "Chaos in the kitchen.",
                "ProductionYear": 2023,
                "OfficialRating": "TV-MA",
                "Genres": ["Comedy", "Drama"],
                "ImageTags": { "Primary": "tag-ep" },
                "UserData": { "PlaybackPositionTicks": 390_i64 * 10_000_000 }
            }
        ],
        "TotalRecordCount": 3
    })
}

fn sample_next_up_items() -> Value {
    json!({
        "Items": [
            {
                "Id": "ep-shared",
                "Name": "Fishes",
                "Type": "Episode",
                "SeriesName": "The Bear",
                "SeriesId": "series-bear",
                "ParentIndexNumber": 2,
                "IndexNumber": 7,
                "RunTimeTicks": 1_560_i64 * 10_000_000,
                "Genres": ["Comedy", "Drama"],
                "OfficialRating": "TV-MA",
                "ImageTags": { "Primary": "tag-ep" }
            },
            {
                "Id": "ep-2",
                "Name": "Forks",
                "Type": "Episode",
                "SeriesName": "The Bear",
                "SeriesId": "series-bear",
                "ParentIndexNumber": 2,
                "IndexNumber": 8,
                "RunTimeTicks": 1_620_i64 * 10_000_000,
                "Genres": ["Comedy"],
                "OfficialRating": "TV-MA",
                "ImageTags": { "Primary": "tag-ep2" }
            }
        ],
        "TotalRecordCount": 2
    })
}

fn sample_recent_items() -> Value {
    json!({
        "Items": [
            {
                "Id": "movie-2",
                "Name": "Dune",
                "Type": "Movie",
                "RunTimeTicks": 9_300_i64 * 10_000_000,
                "ProductionYear": 2021,
                "OfficialRating": "PG-13",
                "Genres": ["Sci-Fi", "Adventure"]
            }
        ],
        "TotalRecordCount": 1
    })
}

#[cfg(unix)]
fn mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn url_normalization_contract_and_test_origin_validation() {
    let fixture = Fixture::new();
    let default = normalize_server_url("example.com:8096/jellyfin/").unwrap();
    assert_eq!(default.url, "http://example.com:8096/jellyfin");
    assert_eq!(default.scheme, "http");
    assert_eq!(default.host, "example.com");
    assert_eq!(default.port, Some(8096));
    assert_eq!(default.base_path, "/jellyfin");
    assert!(default.used_http_default);
    assert!(default.needs_http_consent);

    let secure = normalize_server_url("https://Jellyfin.Example.com/jf/").unwrap();
    assert_eq!(secure.url, "https://jellyfin.example.com/jf");
    assert!(!secure.used_http_default);
    assert!(!secure.needs_http_consent);

    let bare = normalize_server_url("192.168.1.5").unwrap();
    assert_eq!(bare.url, "http://192.168.1.5:8096");
    assert_eq!(bare.port, Some(8096));
    assert!(bare.used_http_default);
    assert!(bare.needs_http_consent);

    let bare_path = normalize_server_url("nas.local/jellyfin/").unwrap();
    assert_eq!(bare_path.url, "http://nas.local:8096/jellyfin");
    assert_eq!(bare_path.base_path, "/jellyfin");

    let explicit_ipv4 = normalize_server_url("http://192.168.1.5").unwrap();
    assert_eq!(explicit_ipv4.url, "http://192.168.1.5");
    assert_eq!(explicit_ipv4.port, None);
    assert!(!explicit_ipv4.used_http_default);
    assert!(explicit_ipv4.needs_http_consent);

    let ipv6 = normalize_server_url("http://[::1]:8096/").unwrap();
    assert_eq!(ipv6.url, "http://[::1]:8096");
    assert_eq!(ipv6.host, "::1");

    let long = format!("http://{}.example", "a".repeat(2040));
    for invalid in [
        "",
        "ftp://example.com",
        "http://user:pass@example.com",
        "http://example.com?x=1",
        "http://example.com#frag",
        "http://example.com/\u{0001}",
        "http://-bad.example",
        "http://bad..example",
        "http://999.1.1.1",
        "http://example.com:0",
        "http://example.com:99999",
        "http://example.com:abc",
        "http://example.com/a/../b",
        "http://example.com/a//b",
        "http://example.com with space",
        "http://",
        long.as_str(),
    ] {
        assert_eq!(
            normalize_server_url(invalid).unwrap_err().kind(),
            ErrorKind::InvalidUrl,
            "{invalid}"
        );
    }

    for valid in [
        "http://127.0.0.1:1234",
        "http://localhost:1234",
        "http://[::1]:1234",
    ] {
        assert!(
            Client::new(&fixture.preferences, Some(valid)).is_ok(),
            "{valid}"
        );
    }
    for invalid in [
        "http://example.com:1234",
        "http://127.0.0.1",
        "http://127.0.0.1:0",
        "https://127.0.0.1:1234",
        "http://user@127.0.0.1:1234",
        "http://127.0.0.1:1234/path",
        "http://127.0.0.1:1234?query=yes",
    ] {
        assert_eq!(
            Client::new(&fixture.preferences, Some(invalid))
                .err()
                .unwrap()
                .kind(),
            ErrorKind::InvalidUrl,
            "{invalid}"
        );
    }

    let first = client::device_id_for(&fixture.preferences).unwrap();
    assert_eq!(first.len(), 32);
    assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(
        fs::read_to_string(credentials::device_id_path(&fixture.preferences)).unwrap(),
        first
    );
    assert_eq!(first, client::device_id_for(&fixture.preferences).unwrap());
    assert_ne!(
        first,
        client::device_id_for(&fixture.dir.join("other.json")).unwrap()
    );
    credentials::save(
        &credentials_path(&fixture.preferences),
        "https://jellyfin.example",
        None,
        "user-1",
        &first,
        "token-1",
    )
    .unwrap();
    credentials::delete(&credentials_path(&fixture.preferences)).unwrap();
    assert_eq!(client::device_id_for(&fixture.preferences).unwrap(), first);
}

#[test]
fn existing_credentials_device_id_migrates_to_device_file() {
    let fixture = Fixture::new();
    let legacy_id = "legacy-device-id";
    credentials::save(
        &credentials_path(&fixture.preferences),
        "https://jellyfin.example",
        None,
        "user-1",
        legacy_id,
        "token-1",
    )
    .unwrap();
    let device_path = credentials::device_id_path(&fixture.preferences);
    assert!(!device_path.exists());
    assert_eq!(
        client::device_id_for(&fixture.preferences).unwrap(),
        legacy_id
    );
    assert_eq!(fs::read_to_string(&device_path).unwrap(), legacy_id);
    credentials::delete(&credentials_path(&fixture.preferences)).unwrap();
    assert_eq!(
        client::device_id_for(&fixture.preferences).unwrap(),
        legacy_id
    );
}

#[test]
fn device_id_storage_failure_does_not_block_client_startup() {
    let fixture = Fixture::new();
    let device_path = credentials::device_id_path(&fixture.preferences);
    fs::create_dir_all(device_path.parent().unwrap()).unwrap();
    fs::write(&device_path, "x".repeat(300)).unwrap();
    let client = Client::new(&fixture.preferences, Some("http://127.0.0.1:1234")).unwrap();
    assert!(!client.device_id().is_empty());
    assert_eq!(fs::read_to_string(&device_path).unwrap().len(), 300);
}

#[test]
fn unreadable_legacy_credentials_do_not_persist_a_new_device_id() {
    let fixture = Fixture::new();
    let credentials_path = credentials_path(&fixture.preferences);
    credentials::save(
        &credentials_path,
        "https://jellyfin.example",
        None,
        "user-1",
        "legacy-device-id",
        "token-1",
    )
    .unwrap();
    fs::write(&credentials_path, b"not json").unwrap();
    let device_path = credentials::device_id_path(&fixture.preferences);
    assert!(client::device_id_for(&fixture.preferences).is_err());
    assert!(!device_path.exists());
    let client = Client::new(&fixture.preferences, Some("http://127.0.0.1:1234")).unwrap();
    assert!(!client.device_id().is_empty());
    assert!(!device_path.exists());
}

#[test]
fn validate_server_public_endpoint_success_not_jellyfin_503_oversized() {
    let fixture = Fixture::new();
    let server = MockServer::new(|_| {
        MockResponse::json(
            200,
            public_info("Living Room", "Jellyfin Server", "server-1"),
        )
    });
    let client = Client::new(&fixture.preferences, Some(&server.origin())).unwrap();
    let normalized = normalize_server_url("http://jellyfin.local:8096/jellyfin").unwrap();
    let info = client.validate_server(&normalized).unwrap();
    assert_eq!(info.server_url, "http://jellyfin.local:8096/jellyfin");
    assert_eq!(info.server_id, "server-1");
    assert_eq!(info.server_name, "Living Room");
    assert_eq!(info.version, "10.9.11");
    assert_eq!(info.product_name, "Jellyfin Server");
    assert!(info.needs_http_consent);
    assert!(!info.used_http_default);
    let request = server.requests().remove(0);
    assert_eq!(request.method, "GET");
    assert_eq!(request.path(), "/jellyfin/System/Info/Public");
    assert_eq!(request.header("accept"), Some("application/json"));
    assert!(request.header("authorization").is_none());
    assert!(request.body.is_empty());

    server.respond(|_| MockResponse::json(200, public_info("Plex", "Plex Media Server", "p")));
    assert_eq!(
        client.validate_server(&normalized).unwrap_err().kind(),
        ErrorKind::NotJellyfin
    );

    server.respond(|_| MockResponse::empty(503));
    assert_eq!(
        client.validate_server(&normalized).unwrap_err().kind(),
        ErrorKind::ServerError
    );

    server.respond(|_| {
        let mut body = vec![b'a'; 2 * 1024 * 1024 + 10];
        body[0] = b'{';
        MockResponse {
            status: 200,
            content_type: Some("application/json"),
            body,
        }
    });
    assert_eq!(
        client.validate_server(&normalized).unwrap_err().kind(),
        ErrorKind::ResponseTooLarge
    );

    server.respond(|_| MockResponse::text(200, "text/html", "<html>not jellyfin</html>"));
    assert_eq!(
        client.validate_server(&normalized).unwrap_err().kind(),
        ErrorKind::NotJellyfin
    );
}

#[test]
fn discovery_validates_a_saved_server_through_the_loopback_seam_without_lan_probing() {
    let fixture = Fixture::new();
    let server = MockServer::new(|_| {
        MockResponse::json(
            200,
            public_info("Living Room", "Jellyfin Server", "server-1"),
        )
    });
    let client = Client::new(&fixture.preferences, Some(&server.origin())).unwrap();
    let found =
        discover_servers(&client, "http://jellyfin.local:8096/jellyfin", &|| false).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].server_name, "Living Room");
    assert_eq!(found[0].server_url, "http://jellyfin.local:8096/jellyfin");
    assert_eq!(server.requests().len(), 1);

    // An unconfigured television never touches real LAN sockets in test mode.
    let empty = discover_servers(&client, "", &|| false).unwrap();
    assert!(empty.is_empty());
    assert_eq!(server.requests().len(), 1);
    let cancelled = discover_servers(&client, "", &|| true).unwrap_err();
    assert_eq!(cancelled.kind(), ErrorKind::Cancelled);

    let service = Service::with_config(client, &fixture.preferences, fast_config());
    service.send(Command::DiscoverServers {
        generation: 1,
        saved_url: "http://jellyfin.local:8096/jellyfin".into(),
    });
    let Event::ServersDiscovered {
        generation: 1,
        result,
    } = recv(&service, Duration::from_secs(2))
    else {
        panic!("expected discovery result");
    };
    let servers = result.unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].server_name, "Living Room");
}

#[test]
fn discovery_reports_network_validation_failures_through_the_worker() {
    let fixture = Fixture::new();
    let server = MockServer::new(|_| MockResponse::json(200, public_info("Bad", "Other", "s")));
    let client = Client::new(&fixture.preferences, Some(&server.origin())).unwrap();
    assert_eq!(
        discover_servers(&client, "not a url", &|| false)
            .unwrap_err()
            .kind(),
        ErrorKind::Unreachable
    );
    let service = Service::with_config(client, &fixture.preferences, fast_config());
    service.send(Command::DiscoverServers {
        generation: 1,
        saved_url: "not a url".into(),
    });
    let Event::ServersDiscovered {
        generation: 1,
        result,
    } = recv(&service, Duration::from_secs(2))
    else {
        panic!("expected discovery failure event");
    };
    assert_eq!(result.unwrap_err().kind(), ErrorKind::Unreachable);

    let client = Client::new(&fixture.preferences, Some(&server.origin())).unwrap();
    let service = Service::with_config(client, &fixture.preferences, fast_config());
    service.send(Command::DiscoverServers {
        generation: 1,
        saved_url: "http://jellyfin.local:8096".into(),
    });
    let Event::ServersDiscovered { result, .. } = recv(&service, Duration::from_secs(2)) else {
        panic!("expected validation failure event");
    };
    assert_eq!(result.unwrap_err().kind(), ErrorKind::NotJellyfin);
}

#[test]
fn bare_host_urls_default_to_jellyfin_port_through_the_loopback_client() {
    let normalized = normalize_server_url("192.168.1.40").unwrap();
    assert_eq!(normalized.url, "http://192.168.1.40:8096");
    assert_eq!(normalized.port, Some(8096));
    assert!(normalized.needs_http_consent);
}

#[test]
fn quick_connect_approval_flow_saves_token_durably_and_redacts_secrets() {
    let fixture = Fixture::new();
    let polls = Arc::new(AtomicUsize::new(0));
    let poll_counter = polls.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/jellyfin/System/Info/Public" => MockResponse::json(
            200,
            public_info("Media Server", "Jellyfin Server", "server-1"),
        ),
        "/jellyfin/QuickConnect/Enabled" => MockResponse::json(200, json!(true)),
        "/jellyfin/QuickConnect/Initiate" => {
            MockResponse::json(200, quick_connect_value(false, "qc-secret-xyz", "123456"))
        }
        "/jellyfin/QuickConnect/Connect" => {
            let count = poll_counter.fetch_add(1, Ordering::SeqCst) + 1;
            MockResponse::json(
                200,
                quick_connect_value(count >= 2, "qc-secret-xyz", "123456"),
            )
        }
        "/jellyfin/Users/AuthenticateWithQuickConnect" => MockResponse::json(
            200,
            auth_result_value("user-1", "Alice", "tok-secret-abc", "server-1"),
        ),
        _ => MockResponse::empty(404),
    });
    let client = Client::new(&fixture.preferences, Some(&server.origin())).unwrap();
    let service = Service::with_config(client, &fixture.preferences, fast_config());
    let url = "http://jellyfin.local:8096/jellyfin/";

    service.send(Command::ValidateServer {
        generation: 1,
        url: url.into(),
    });
    let validated = recv(&service, Duration::from_secs(2));
    let Event::ServerValidated {
        generation: 1,
        result,
    } = validated
    else {
        panic!("unexpected event: {validated:?}");
    };
    let info = result.unwrap();
    assert_eq!(info.server_name, "Media Server");
    assert!(info.needs_http_consent);

    service.send(Command::BeginQuickConnect {
        generation: 2,
        url: url.into(),
        allow_http: true,
    });
    let started = recv(&service, Duration::from_secs(2));
    let Event::QuickConnectStarted {
        generation: 2,
        server_url,
        code,
    } = started.clone()
    else {
        panic!("unexpected event: {started:?}");
    };
    assert_eq!(server_url, "http://jellyfin.local:8096/jellyfin");
    assert_eq!(code, "123456");
    let started_debug = format!("{started:?}");
    assert!(!started_debug.contains("123456"));
    assert!(!started_debug.contains("qc-secret-xyz"));

    let connected = recv(&service, Duration::from_secs(3));
    let Event::Connected {
        generation: 2,
        session,
    } = connected.clone()
    else {
        panic!("unexpected event: {connected:?}");
    };
    assert_eq!(session.server_url, "http://jellyfin.local:8096/jellyfin");
    assert_eq!(session.server_id, "server-1");
    assert_eq!(session.account_id, "user-1");
    assert_eq!(session.account_name, "Alice");
    let connected_debug = format!("{connected:?}");
    assert!(!connected_debug.contains("tok-secret-abc"));
    assert!(!connected_debug.contains("qc-secret-xyz"));

    let requests = server.requests();
    let enabled = requests
        .iter()
        .find(|request| request.path() == "/jellyfin/QuickConnect/Enabled")
        .unwrap();
    assert_eq!(enabled.method, "GET");
    assert_eq!(
        enabled.header("authorization"),
        Some(expected_identity(&fixture.preferences).as_str())
    );
    let initiate = requests
        .iter()
        .find(|request| request.path() == "/jellyfin/QuickConnect/Initiate")
        .unwrap();
    assert_eq!(initiate.method, "POST");
    assert!(initiate.body.is_empty());
    assert_eq!(
        initiate.header("authorization"),
        Some(expected_identity(&fixture.preferences).as_str())
    );
    assert!(!initiate.header("authorization").unwrap().contains("Token="));
    assert!(initiate.header("x-emby-token").is_none());
    let polls: Vec<_> = requests
        .iter()
        .filter(|request| request.path() == "/jellyfin/QuickConnect/Connect")
        .collect();
    assert!(polls.len() >= 2);
    assert!(
        polls
            .iter()
            .all(|request| request.target.contains("secret=qc-secret-xyz"))
    );
    let exchange = requests
        .iter()
        .find(|request| request.path() == "/jellyfin/Users/AuthenticateWithQuickConnect")
        .unwrap();
    assert_eq!(exchange.method, "POST");
    assert_eq!(exchange.json(), json!({ "Secret": "qc-secret-xyz" }));
    assert!(exchange.header("authorization").is_none());

    let credentials_path = credentials_path(&fixture.preferences);
    assert!(credentials_path.exists());
    #[cfg(unix)]
    {
        assert_eq!(mode(&credentials_path), 0o600);
        assert_eq!(mode(credentials_path.parent().unwrap()), 0o700);
    }
    let raw = fs::read_to_string(&credentials_path).unwrap();
    let stored: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(stored["server_url"], "http://jellyfin.local:8096/jellyfin");
    assert_eq!(stored["server_id"], "server-1");
    assert_eq!(stored["account_id"], "user-1");
    assert_eq!(stored["access_token"], "tok-secret-abc");
    assert_eq!(
        stored["device_id"],
        client::device_id_for(&fixture.preferences).unwrap()
    );
    assert!(!raw.contains("qc-secret-xyz"));
    assert!(!raw.contains("123456"));
    assert!(!raw.contains("Alice"));
    assert!(!cache_path(&fixture.preferences).exists());

    let restored = restored_session(&fixture.preferences).unwrap().unwrap();
    assert_eq!(restored.server_id, "server-1");
    assert_eq!(restored.account_id, "user-1");
    assert_eq!(restored.server_url, "http://jellyfin.local:8096/jellyfin");
    let restored_debug = format!("{restored:?}");
    assert!(!restored_debug.contains("tok-secret-abc"));

    let initiate_count = requests
        .iter()
        .filter(|request| request.path() == "/jellyfin/QuickConnect/Initiate")
        .count();
    service.send(Command::BeginQuickConnect {
        generation: 2,
        url: url.into(),
        allow_http: true,
    });
    assert_no_event(&service, Duration::from_millis(100));
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|request| request.path() == "/jellyfin/QuickConnect/Initiate")
            .count(),
        initiate_count
    );
}

#[test]
fn quick_connect_disabled_expired_and_cancel_ignores_late_approval() {
    let fixture = Fixture::new();
    let server = MockServer::new(|_| MockResponse::empty(404));
    let client = Client::new(&fixture.preferences, Some(&server.origin())).unwrap();
    let service = Service::with_config(client, &fixture.preferences, fast_config());
    let url = "https://jellyfin.example";

    // Disabled: disabled response maps to a stable error and never initiates.
    server.respond(|request| match request.path() {
        "/QuickConnect/Enabled" => MockResponse::json(200, json!(false)),
        _ => MockResponse::empty(404),
    });
    service.send(Command::BeginQuickConnect {
        generation: 1,
        url: url.into(),
        allow_http: false,
    });
    let event = recv(&service, Duration::from_secs(2));
    let Event::QuickConnectFailed {
        generation: 1,
        error,
    } = event
    else {
        panic!("unexpected event: {event:?}");
    };
    assert_eq!(error.kind(), ErrorKind::QuickConnectDisabled);
    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.path() != "/QuickConnect/Initiate")
    );
    assert!(!credentials_path(&fixture.preferences).exists());

    // Expired: poll 404 translates to QuickConnectExpired.
    server.respond(|request| match request.path() {
        "/QuickConnect/Enabled" => MockResponse::json(200, json!(true)),
        "/QuickConnect/Initiate" => {
            MockResponse::json(200, quick_connect_value(false, "expired-secret", "654321"))
        }
        "/QuickConnect/Connect" => MockResponse::empty(404),
        _ => MockResponse::empty(404),
    });
    server.clear_requests();
    service.send(Command::BeginQuickConnect {
        generation: 2,
        url: url.into(),
        allow_http: false,
    });
    let started = recv(&service, Duration::from_secs(2));
    assert!(matches!(
        started,
        Event::QuickConnectStarted { generation: 2, .. }
    ));
    let expired = recv(&service, Duration::from_secs(2));
    assert!(matches!(
        expired,
        Event::QuickConnectExpired { generation: 2 }
    ));
    assert!(!credentials_path(&fixture.preferences).exists());

    // Cancel while a poll request is in flight: approval must be ignored.
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let release_responder = release.clone();
    server.respond(move |request| match request.path() {
        "/QuickConnect/Enabled" => MockResponse::json(200, json!(true)),
        "/QuickConnect/Initiate" => {
            MockResponse::json(200, quick_connect_value(false, "late-secret", "111222"))
        }
        "/QuickConnect/Connect" => {
            let (lock, condvar) = &*release_responder;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = condvar.wait(released).unwrap();
            }
            MockResponse::json(200, quick_connect_value(true, "late-secret", "111222"))
        }
        "/Users/AuthenticateWithQuickConnect" => MockResponse::json(
            200,
            auth_result_value("user-late", "Late", "late-token", "server-1"),
        ),
        _ => MockResponse::empty(404),
    });
    server.clear_requests();
    let config = ServiceConfig {
        quick_connect_poll_initial: Duration::from_millis(10),
        quick_connect_poll_backoff: Duration::from_millis(20),
        quick_connect_max_duration: Duration::from_secs(2),
    };
    let fixture_cancel = Fixture::new();
    let service2 = Service::with_config(
        Client::new(&fixture_cancel.preferences, Some(&server.origin())).unwrap(),
        &fixture_cancel.preferences,
        config,
    );
    service2.send(Command::BeginQuickConnect {
        generation: 1,
        url: url.into(),
        allow_http: false,
    });
    let started = recv(&service2, Duration::from_secs(2));
    assert!(matches!(
        started,
        Event::QuickConnectStarted { generation: 1, .. }
    ));
    let deadline = Instant::now() + Duration::from_secs(2);
    while server
        .requests()
        .iter()
        .all(|request| request.path() != "/QuickConnect/Connect")
    {
        assert!(Instant::now() < deadline, "poll request did not start");
        thread::sleep(Duration::from_millis(5));
    }
    service2.send(Command::CancelAuth { generation: 2 });
    // The worker must stay responsive while the poll HTTP request is blocked.
    let cancelled = recv(&service2, Duration::from_secs(2));
    assert_eq!(cancelled, Event::AuthCancelled { generation: 2 });
    {
        let (lock, condvar) = &*release;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }
    assert_no_event(&service2, Duration::from_millis(150));
    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.path() != "/Users/AuthenticateWithQuickConnect")
    );
    assert!(!credentials_path(&fixture_cancel.preferences).exists());

    // HTTP consent is required before Quick Connect requests.
    let fixture_http = Fixture::new();
    let server_http = MockServer::new(|_| MockResponse::empty(404));
    let service_http = Service::with_config(
        Client::new(&fixture_http.preferences, Some(&server_http.origin())).unwrap(),
        &fixture_http.preferences,
        fast_config(),
    );
    service_http.send(Command::BeginQuickConnect {
        generation: 1,
        url: "http://plain.example".into(),
        allow_http: false,
    });
    let denied = recv(&service_http, Duration::from_secs(2));
    let Event::QuickConnectFailed { error, .. } = denied else {
        panic!("unexpected event: {denied:?}");
    };
    assert_eq!(error.kind(), ErrorKind::HttpNotAllowed);
    assert!(server_http.requests().is_empty());
}

#[test]
fn password_authentication_outcomes_and_password_redaction() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => {
            let body = request.json();
            match body["Username"].as_str().unwrap_or("") {
                "alice" => MockResponse::json(
                    200,
                    auth_result_value("user-alice", "Alice", "tok-password-123", "server-1"),
                ),
                "bad" => MockResponse::empty(401),
                "forbidden" => MockResponse::empty(403),
                "unavailable" => MockResponse::empty(503),
                _ => MockResponse::empty(401),
            }
        }
        _ => MockResponse::empty(404),
    });
    let client = Client::new(&fixture.preferences, Some(&server.origin())).unwrap();
    let service = Service::with_config(client, &fixture.preferences, fast_config());
    let url = "https://jellyfin.example";

    let command = Command::AuthenticatePassword {
        generation: 1,
        url: url.into(),
        allow_http: false,
        username: "alice".into(),
        password: "hunter2".into(),
    };
    let command_debug = format!("{command:?}");
    assert!(!command_debug.contains("hunter2"));
    service.send(command);
    let connected = recv(&service, Duration::from_secs(2));
    let Event::Connected {
        generation: 1,
        session,
    } = connected.clone()
    else {
        panic!("unexpected event: {connected:?}");
    };
    assert_eq!(session.account_id, "user-alice");
    assert_eq!(session.account_name, "Alice");
    assert!(!format!("{connected:?}").contains("tok-password-123"));
    let request = server
        .requests()
        .into_iter()
        .find(|request| request.path() == "/Users/AuthenticateByName")
        .unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.body, br#"{"Username":"alice","Pw":"hunter2"}"#);
    assert_eq!(
        request.header("authorization"),
        Some(expected_identity(&fixture.preferences).as_str())
    );
    assert!(!request.header("authorization").unwrap().contains("Token="));
    let raw_credentials = fs::read_to_string(credentials_path(&fixture.preferences)).unwrap();
    assert!(!raw_credentials.contains("hunter2"));
    assert!(!raw_credentials.contains("Alice"));
    assert!(raw_credentials.contains("tok-password-123"));
    let cache_file = cache_path(&fixture.preferences);
    if cache_file.exists() {
        assert!(!fs::read_to_string(cache_file).unwrap().contains("hunter2"));
    }

    // Invalid credentials, forbidden, server error and duplicate same generation.
    for (index, (username, expected)) in [
        ("bad", ErrorKind::Unauthorized),
        ("forbidden", ErrorKind::Forbidden),
        ("unavailable", ErrorKind::ServerError),
    ]
    .into_iter()
    .enumerate()
    {
        let generation = 10 + index as u64;
        service.send(Command::AuthenticatePassword {
            generation,
            url: url.into(),
            allow_http: false,
            username: username.into(),
            password: "hunter2".into(),
        });
        let event = recv(&service, Duration::from_secs(2));
        let Event::PasswordFailed {
            generation: got,
            error,
        } = event
        else {
            panic!("unexpected event: {event:?}");
        };
        assert_eq!(got, generation);
        assert_eq!(error.kind(), expected);
        let before = server.requests().len();
        service.send(Command::AuthenticatePassword {
            generation,
            url: url.into(),
            allow_http: false,
            username: username.into(),
            password: "hunter2".into(),
        });
        assert_no_event(&service, Duration::from_millis(80));
        assert_eq!(server.requests().len(), before);
    }

    // HTTP consent is required before sending a password.
    let fixture_http = Fixture::new();
    let server_http = MockServer::new(|_| MockResponse::empty(404));
    let service_http = Service::with_config(
        Client::new(&fixture_http.preferences, Some(&server_http.origin())).unwrap(),
        &fixture_http.preferences,
        fast_config(),
    );
    service_http.send(Command::AuthenticatePassword {
        generation: 1,
        url: "http://plain.example".into(),
        allow_http: false,
        username: "alice".into(),
        password: "hunter2".into(),
    });
    let event = recv(&service_http, Duration::from_secs(2));
    let Event::PasswordFailed { error, .. } = event else {
        panic!("unexpected event: {event:?}");
    };
    assert_eq!(error.kind(), ErrorKind::HttpNotAllowed);
    assert!(server_http.requests().is_empty());
    assert!(!credentials_path(&fixture_http.preferences).exists());
}

fn authenticate_by_password(
    service: &Service,
    generation: u64,
    url: &str,
    username: &str,
    password: &str,
) -> Event {
    service.send(Command::AuthenticatePassword {
        generation,
        url: url.into(),
        allow_http: false,
        username: username.into(),
        password: password.into(),
    });
    recv(service, Duration::from_secs(2))
}

#[test]
fn signout_logout_and_local_delete_failure_retry() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-a", "Alice", "tok-logout-1", "server-1"),
        ),
        "/Sessions/Logout" => MockResponse::empty(204),
        _ => MockResponse::empty(404),
    });
    let client = Client::new(&fixture.preferences, Some(&server.origin())).unwrap();
    let service = Service::with_config(client, &fixture.preferences, fast_config());
    let url = "https://jellyfin.example";
    let event = authenticate_by_password(&service, 1, url, "alice", "pw");
    assert!(matches!(event, Event::Connected { generation: 1, .. }));
    service.send(Command::SaveCache {
        generation: 1,
        server_url: url.into(),
        account_id: "user-a".into(),
        items: vec![CachedItem {
            id: "item-1".into(),
            row: "continue_watching".into(),
            kind: "movie".into(),
            title: "First".into(),
            subtitle: String::new(),
            metadata: String::new(),
            description: String::new(),
            progress: None,
            missing_artwork: false,
            has_thumb: false,
            has_backdrop: false,
            has_primary: false,
            backdrop_id: None,
            thumb_id: None,
            card_backdrop_id: None,
            reference_id: None,
            updated_at: 100,
        }],
    });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::CacheSaved {
            generation: 1,
            result: Ok(())
        }
    );
    assert!(cache_path(&fixture.preferences).exists());

    service.send(Command::SignOut { generation: 2 });
    let signed_out = recv(&service, Duration::from_secs(2));
    assert_eq!(
        signed_out,
        Event::SignedOut {
            generation: 2,
            cache_stale: false
        }
    );
    assert!(!credentials_path(&fixture.preferences).exists());
    assert!(!cache_path(&fixture.preferences).exists());
    let logout = server
        .wait_for_request("POST", "/Sessions/Logout", Duration::from_secs(2))
        .expect("logout request");
    assert!(logout.body.is_empty());
    let expected = format!(
        "{}, Token=\"tok-logout-1\"",
        expected_identity(&fixture.preferences)
    );
    assert_eq!(logout.header("authorization"), Some(expected.as_str()));
    assert!(logout.header("x-emby-token").is_none());

    service.send(Command::SignOut { generation: 3 });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::SignedOut {
            generation: 3,
            cache_stale: false
        }
    );

    // Local token deletion failure: keep session/cache and report signout_delete_failed.
    let fixture_retry = Fixture::new();
    let server_retry = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-r", "Retry", "tok-retry", "server-1"),
        ),
        "/Sessions/Logout" => MockResponse::empty(204),
        _ => MockResponse::empty(404),
    });
    let service_retry = Service::with_config(
        Client::new(&fixture_retry.preferences, Some(&server_retry.origin())).unwrap(),
        &fixture_retry.preferences,
        fast_config(),
    );
    assert!(matches!(
        authenticate_by_password(&service_retry, 1, url, "retry", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service_retry.send(Command::SaveCache {
        generation: 1,
        server_url: url.into(),
        account_id: "user-r".into(),
        items: vec![CachedItem {
            id: "cached".into(),
            row: "continue_watching".into(),
            kind: "episode".into(),
            title: "Cached".into(),
            subtitle: String::new(),
            metadata: String::new(),
            description: String::new(),
            progress: None,
            missing_artwork: false,
            has_thumb: false,
            has_backdrop: false,
            has_primary: false,
            backdrop_id: None,
            thumb_id: None,
            card_backdrop_id: None,
            reference_id: None,
            updated_at: 1,
        }],
    });
    assert!(matches!(
        recv(&service_retry, Duration::from_secs(2)),
        Event::CacheSaved { result: Ok(()), .. }
    ));
    let credentials = credentials_path(&fixture_retry.preferences);
    fs::remove_file(&credentials).unwrap();
    fs::create_dir(&credentials).unwrap();
    service_retry.send(Command::SignOut { generation: 2 });
    let failed = recv(&service_retry, Duration::from_secs(2));
    let Event::SignOutFailed {
        generation: 2,
        error,
    } = failed
    else {
        panic!("unexpected event: {failed:?}");
    };
    assert_eq!(error.kind(), ErrorKind::SignoutDeleteFailed);
    assert_no_event(&service_retry, Duration::from_millis(80));
    assert!(credentials.is_dir());
    assert!(cache_path(&fixture_retry.preferences).exists());
    service_retry.send(Command::LoadCache {
        generation: 2,
        server_url: url.into(),
        account_id: "user-r".into(),
    });
    let loaded = recv(&service_retry, Duration::from_secs(2));
    let Event::CacheLoaded {
        generation: 2,
        result: Ok(Some(snapshot)),
    } = loaded
    else {
        panic!("unexpected cache state");
    };
    assert_eq!(snapshot.items[0].id, "cached");

    fs::remove_dir(&credentials).unwrap();
    service_retry.send(Command::SignOut { generation: 3 });
    assert_eq!(
        recv(&service_retry, Duration::from_secs(2)),
        Event::SignedOut {
            generation: 3,
            cache_stale: false
        }
    );
    assert!(!credentials.exists());
    assert!(!cache_path(&fixture_retry.preferences).exists());
}

#[test]
fn signout_cache_clear_failure_marks_cache_stale() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-c", "Cache", "tok-cache", "server-1"),
        ),
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "cache", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    let cache = cache_path(&fixture.preferences);
    fs::write(&cache, b"placeholder").unwrap();
    service.send(Command::SaveCache {
        generation: 1,
        server_url: url.into(),
        account_id: "user-c".into(),
        items: Vec::new(),
    });
    // SaveCache overwrites the file; replace it with a directory to force clear failure.
    assert!(matches!(
        recv(&service, Duration::from_secs(2)),
        Event::CacheSaved { result: Ok(()), .. }
    ));
    fs::remove_file(&cache).unwrap();
    fs::create_dir(&cache).unwrap();
    service.send(Command::SignOut { generation: 2 });
    let event = recv(&service, Duration::from_secs(2));
    assert_eq!(
        event,
        Event::SignedOut {
            generation: 2,
            cache_stale: true
        }
    );
    assert!(!credentials_path(&fixture.preferences).exists());
}

#[test]
fn restore_and_token_rejection_cache_lifecycle() {
    let fixture = Fixture::new();
    let responder = move |request: &MockRequest| match request.path() {
        "/Users/AuthenticateByName" => {
            let body = request.json();
            let username = body["Username"].as_str().unwrap_or("");
            let (id, name, token) = if username == "alice" {
                ("user-a", "Alice", "tok-a")
            } else {
                ("user-b", "Bob", "tok-b")
            };
            MockResponse::json(200, auth_result_value(id, name, token, "server-1"))
        }
        "/Users/Me" => {
            if request
                .header("authorization")
                .is_some_and(|value| value.contains("Token=\"tok-a\""))
            {
                MockResponse::json(
                    200,
                    json!({ "Id": "user-a", "Name": "Alice", "ServerId": "server-1" }),
                )
            } else {
                MockResponse::empty(401)
            }
        }
        _ => MockResponse::empty(404),
    };
    let server = MockServer::new(responder);
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    let key_a = CacheKey {
        server_url: url.into(),
        account_id: "user-a".into(),
    };
    let item = CachedItem {
        id: "resume-1".into(),
        row: "continue_watching".into(),
        kind: "movie".into(),
        title: "Resume".into(),
        subtitle: String::new(),
        metadata: String::new(),
        description: String::new(),
        progress: Some(0.5),
        missing_artwork: false,
        has_thumb: false,
        has_backdrop: false,
        has_primary: false,
        backdrop_id: None,
        thumb_id: None,
        card_backdrop_id: None,
        reference_id: None,
        updated_at: 10,
    };
    service.send(Command::SaveCache {
        generation: 1,
        server_url: url.into(),
        account_id: "user-a".into(),
        items: vec![item.clone()],
    });
    assert!(matches!(
        recv(&service, Duration::from_secs(2)),
        Event::CacheSaved { result: Ok(()), .. }
    ));
    drop(service);

    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    service.send(Command::RestoreSession { generation: 1 });
    let restored = recv(&service, Duration::from_secs(2));
    let Event::SessionRestored {
        generation: 1,
        result: Ok(Some(restored)),
    } = restored
    else {
        panic!("unexpected restore event");
    };
    assert_eq!(restored.account_id, "user-a");
    assert_eq!(
        restored_session(&fixture.preferences)
            .unwrap()
            .unwrap()
            .account_id,
        "user-a"
    );
    service.send(Command::LoadCache {
        generation: 2,
        server_url: url.into(),
        account_id: "user-a".into(),
    });
    let loaded = recv(&service, Duration::from_secs(2));
    let Event::CacheLoaded {
        result: Ok(Some(snapshot)),
        ..
    } = loaded
    else {
        panic!("expected cache after restore");
    };
    assert_eq!(snapshot.items, vec![item.clone()]);

    service.send(Command::TokenRejected { generation: 3 });
    let expired = recv(&service, Duration::from_secs(2));
    assert_eq!(
        expired,
        Event::SessionExpired {
            generation: 3,
            credential_delete_failed: false,
            cache_stale: false
        }
    );
    assert!(!credentials_path(&fixture.preferences).exists());
    assert!(cache_path(&fixture.preferences).exists());
    let store = CacheStore::new(&fixture.preferences);
    assert!(store.load(&key_a).unwrap().is_none());
    service.send(Command::LoadCache {
        generation: 4,
        server_url: url.into(),
        account_id: "user-a".into(),
    });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::CacheLoaded {
            generation: 4,
            result: Ok(None)
        }
    );

    // A revoked cache is discarded on re-auth; it must not be resurrected.
    assert!(matches!(
        authenticate_by_password(&service, 5, url, "alice", "pw"),
        Event::Connected { generation: 5, .. }
    ));
    service.send(Command::LoadCache {
        generation: 6,
        server_url: url.into(),
        account_id: "user-a".into(),
    });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::CacheLoaded {
            generation: 6,
            result: Ok(None)
        }
    );
    assert!(store.load(&key_a).unwrap().is_none());
    service.send(Command::SaveCache {
        generation: 6,
        server_url: url.into(),
        account_id: "user-a".into(),
        items: vec![item.clone()],
    });
    assert!(matches!(
        recv(&service, Duration::from_secs(2)),
        Event::CacheSaved { result: Ok(()), .. }
    ));
    assert!(store.load(&key_a).unwrap().is_some());

    // Token rejection then a different account clears the old cache.
    service.send(Command::TokenRejected { generation: 7 });
    assert!(matches!(
        recv(&service, Duration::from_secs(2)),
        Event::SessionExpired { generation: 7, .. }
    ));
    assert!(matches!(
        authenticate_by_password(&service, 8, url, "bob", "pw"),
        Event::Connected { generation: 8, .. }
    ));
    assert!(store.load(&key_a).unwrap().is_none());
    service.send(Command::LoadCache {
        generation: 9,
        server_url: url.into(),
        account_id: "user-b".into(),
    });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::CacheLoaded {
            generation: 9,
            result: Ok(None)
        }
    );
}

#[test]
fn token_rejection_cache_invalidate_failure_reports_stale() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-gate", "Gate", "tok-gate", "server-1"),
        ),
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    assert!(matches!(
        authenticate_by_password(&service, 1, "https://jellyfin.example", "gate", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    let cache = cache_path(&fixture.preferences);
    fs::create_dir(&cache).unwrap();
    service.send(Command::TokenRejected { generation: 2 });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::SessionExpired {
            generation: 2,
            credential_delete_failed: false,
            cache_stale: true
        }
    );
    assert!(
        cache.is_dir(),
        "the blocked cache path remains gated for ClearCache"
    );
    assert!(!credentials_path(&fixture.preferences).exists());
}

#[test]
fn cache_store_caps_eviction_gating_clear_order_and_atomicity() {
    let fixture = Fixture::new();
    let store = CacheStore::new(&fixture.preferences);
    let key = CacheKey {
        server_url: "https://jellyfin.example/jf".into(),
        account_id: "account-1".into(),
    };
    let other = CacheKey {
        server_url: "https://jellyfin.example/jf".into(),
        account_id: "account-2".into(),
    };
    let item = |id: usize, updated_at: i64, description_len: usize| CachedItem {
        id: format!("item-{id}"),
        row: "continue_watching".into(),
        kind: "movie".into(),
        title: format!("Title {id}"),
        subtitle: String::new(),
        metadata: String::new(),
        description: "x".repeat(description_len),
        progress: None,
        missing_artwork: false,
        has_thumb: false,
        has_backdrop: false,
        has_primary: false,
        backdrop_id: None,
        thumb_id: None,
        card_backdrop_id: None,
        reference_id: None,
        updated_at,
    };

    let items: Vec<CachedItem> = (0..260).map(|index| item(index, index as i64, 0)).collect();
    store.save(&key, &items).unwrap();
    let snapshot = store.load(&key).unwrap().unwrap();
    assert_eq!(snapshot.items.len(), CACHE_MAX_ITEMS);
    assert_eq!(snapshot.items.first().unwrap().id, "item-4");
    assert_eq!(snapshot.items.last().unwrap().id, "item-259");
    assert!(
        !snapshot
            .items
            .iter()
            .any(|item| matches!(item.id.as_str(), "item-0" | "item-1" | "item-2" | "item-3"))
    );
    assert!(
        fs::metadata(cache_path(&fixture.preferences))
            .unwrap()
            .len()
            <= CACHE_MAX_BYTES as u64
    );

    // 2 MiB cap evicts oldest entries until the encoded file fits.
    let heavy: Vec<CachedItem> = (0..12)
        .map(|index| item(index, index as i64, 220 * 1024))
        .collect();
    store.save(&key, &heavy).unwrap();
    let snapshot = store.load(&key).unwrap().unwrap();
    assert!(!snapshot.items.is_empty());
    assert!(snapshot.items.len() < heavy.len());
    assert!(!snapshot.items.iter().any(|item| item.id == "item-0"));
    assert_eq!(snapshot.items.last().unwrap().id, "item-11");
    let file_len = fs::metadata(cache_path(&fixture.preferences))
        .unwrap()
        .len();
    assert!(file_len <= CACHE_MAX_BYTES as u64);

    // Key gating, invalidation, activation and clear.
    store.save(&key, &[item(1, 1, 0)]).unwrap();
    assert!(store.load(&other).unwrap().is_none());
    assert!(store.load(&key).unwrap().is_some());
    store.invalidate().unwrap();
    assert!(cache_path(&fixture.preferences).exists());
    assert!(store.load(&key).unwrap().is_none());
    store.activate(&other).unwrap();
    assert!(!cache_path(&fixture.preferences).exists());
    assert!(store.load(&other).unwrap().is_none());
    store.save(&key, &[item(2, 2, 0)]).unwrap();
    store.invalidate().unwrap();
    assert!(
        fs::symlink_metadata(format!(
            "{}.revoked",
            cache_path(&fixture.preferences).display()
        ))
        .is_ok(),
        "revocation marker must persist while the cache is gated"
    );
    store.activate(&key).unwrap();
    assert!(
        store.load(&key).unwrap().is_none(),
        "revoked cache must not be resurrected by same-account activation"
    );
    assert!(!cache_path(&fixture.preferences).exists());
    store.save(&key, &[item(3, 3, 0)]).unwrap();
    store.save(&key, &[item(4, 4, 0)]).unwrap();
    assert_eq!(store.load(&key).unwrap().unwrap().items[0].id, "item-4");
    store.clear().unwrap();
    assert!(!cache_path(&fixture.preferences).exists());
    store.clear().unwrap();

    // Malformed JSON is tolerated as an empty cache and overwritten by a save.
    fs::write(cache_path(&fixture.preferences), b"not json").unwrap();
    assert!(store.load(&key).unwrap().is_none());
    store.save(&key, &[item(5, 5, 0)]).unwrap();
    assert_eq!(store.load(&key).unwrap().unwrap().items[0].id, "item-5");
    let leftovers: Vec<_> = fs::read_dir(&fixture.dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name.contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty());

    // Clear failure gates reads in memory and reports an error.
    let cache = cache_path(&fixture.preferences);
    fs::remove_file(&cache).unwrap();
    fs::create_dir(&cache).unwrap();
    assert_eq!(store.clear().unwrap_err().kind(), ErrorKind::CacheError);
    assert!(store.load(&key).unwrap().is_none());
}

#[test]
fn worker_cache_writes_are_ordered_gated_by_generation_and_account() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => {
            let body = request.json();
            let username = body["Username"].as_str().unwrap_or("");
            let (id, name, token) = if username == "alice" {
                ("user-a", "Alice", "tok-a")
            } else {
                ("user-b", "Bob", "tok-b")
            };
            MockResponse::json(200, auth_result_value(id, name, token, "server-1"))
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    let make = |id: &str| CachedItem {
        id: id.into(),
        row: "continue_watching".into(),
        kind: "movie".into(),
        title: id.into(),
        subtitle: String::new(),
        metadata: String::new(),
        description: String::new(),
        progress: None,
        missing_artwork: false,
        has_thumb: false,
        has_backdrop: false,
        has_primary: false,
        backdrop_id: None,
        thumb_id: None,
        card_backdrop_id: None,
        reference_id: None,
        updated_at: 1,
    };
    service.send(Command::SaveCache {
        generation: 1,
        server_url: url.into(),
        account_id: "user-a".into(),
        items: vec![make("first")],
    });
    assert!(matches!(
        recv(&service, Duration::from_secs(2)),
        Event::CacheSaved { result: Ok(()), .. }
    ));
    service.send(Command::SaveCache {
        generation: 1,
        server_url: url.into(),
        account_id: "user-a".into(),
        items: vec![make("second")],
    });
    assert!(matches!(
        recv(&service, Duration::from_secs(2)),
        Event::CacheSaved { result: Ok(()), .. }
    ));
    service.send(Command::LoadCache {
        generation: 1,
        server_url: url.into(),
        account_id: "user-a".into(),
    });
    let Event::CacheLoaded {
        result: Ok(Some(snapshot)),
        ..
    } = recv(&service, Duration::from_secs(2))
    else {
        panic!("expected ordered cache write");
    };
    assert_eq!(snapshot.items[0].id, "second");

    // Mismatched account write is rejected and leaves cache intact.
    service.send(Command::SaveCache {
        generation: 1,
        server_url: url.into(),
        account_id: "user-b".into(),
        items: vec![make("wrong")],
    });
    let rejected = recv(&service, Duration::from_secs(2));
    let Event::CacheSaved {
        result: Err(error), ..
    } = rejected
    else {
        panic!("unexpected event: {rejected:?}");
    };
    assert_eq!(error.kind(), ErrorKind::Stale);
    let store = CacheStore::new(&fixture.preferences);
    assert_eq!(
        store
            .load(&CacheKey {
                server_url: url.into(),
                account_id: "user-a".into()
            })
            .unwrap()
            .unwrap()
            .items[0]
            .id,
        "second"
    );

    // A stale generation write is ignored entirely (no file change, no event).
    service.send(Command::SaveCache {
        generation: 0,
        server_url: url.into(),
        account_id: "user-a".into(),
        items: vec![make("stale-generation")],
    });
    assert_no_event(&service, Duration::from_millis(80));
    assert_eq!(
        store
            .load(&CacheKey {
                server_url: url.into(),
                account_id: "user-a".into()
            })
            .unwrap()
            .unwrap()
            .items[0]
            .id,
        "second"
    );

    // Account change clears the old account cache and rejects old-account writes.
    assert!(matches!(
        authenticate_by_password(&service, 2, url, "bob", "pw"),
        Event::Connected { generation: 2, .. }
    ));
    assert!(
        store
            .load(&CacheKey {
                server_url: url.into(),
                account_id: "user-a".into()
            })
            .unwrap()
            .is_none()
    );
    service.send(Command::SaveCache {
        generation: 2,
        server_url: url.into(),
        account_id: "user-a".into(),
        items: vec![make("old-account")],
    });
    let rejected = recv(&service, Duration::from_secs(2));
    let Event::CacheSaved {
        result: Err(error), ..
    } = rejected
    else {
        panic!("unexpected event: {rejected:?}");
    };
    assert_eq!(error.kind(), ErrorKind::Stale);
    service.send(Command::ClearCache { generation: 2 });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::CacheCleared {
            generation: 2,
            result: Ok(())
        }
    );
}

#[test]
fn poll_cadence_backoff_expiry_and_default_config() {
    let defaults = ServiceConfig::default();
    assert_eq!(defaults.quick_connect_poll_initial, Duration::from_secs(2));
    assert_eq!(defaults.quick_connect_poll_backoff, Duration::from_secs(5));
    assert_eq!(
        defaults.quick_connect_max_duration,
        Duration::from_secs(15 * 60)
    );

    let fixture = Fixture::new();
    let polls = Arc::new(AtomicUsize::new(0));
    let poll_counter = polls.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/QuickConnect/Enabled" => MockResponse::json(200, json!(true)),
        "/QuickConnect/Initiate" => {
            MockResponse::json(200, quick_connect_value(false, "cadence-secret", "222333"))
        }
        "/QuickConnect/Connect" => {
            let count = poll_counter.fetch_add(1, Ordering::SeqCst) + 1;
            if count == 1 {
                MockResponse::empty(503)
            } else {
                MockResponse::json(200, quick_connect_value(true, "cadence-secret", "222333"))
            }
        }
        "/Users/AuthenticateWithQuickConnect" => MockResponse::json(
            200,
            auth_result_value("user-cadence", "Cadence", "tok-cadence", "server-1"),
        ),
        _ => MockResponse::empty(404),
    });
    let config = ServiceConfig {
        quick_connect_poll_initial: Duration::from_millis(10),
        quick_connect_poll_backoff: Duration::from_millis(80),
        quick_connect_max_duration: Duration::from_secs(3),
    };
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        config,
    );
    service.send(Command::BeginQuickConnect {
        generation: 1,
        url: "https://jellyfin.example".into(),
        allow_http: false,
    });
    assert!(matches!(
        recv(&service, Duration::from_secs(2)),
        Event::QuickConnectStarted { generation: 1, .. }
    ));
    assert!(matches!(
        recv(&service, Duration::from_secs(3)),
        Event::Connected { generation: 1, .. }
    ));
    let requests = server.requests();
    let connect_times: Vec<Instant> = requests
        .iter()
        .filter(|request| request.path() == "/QuickConnect/Connect")
        .map(|request| request.at)
        .collect();
    assert_eq!(connect_times.len(), 2);
    assert!(
        connect_times[1].duration_since(connect_times[0]) >= Duration::from_millis(55),
        "backoff should delay the retry"
    );

    // Polling cap: pending forever expires without waiting the real 15 minutes.
    let fixture_exp = Fixture::new();
    let server_exp = MockServer::new(|request| match request.path() {
        "/QuickConnect/Enabled" => MockResponse::json(200, json!(true)),
        "/QuickConnect/Initiate" => {
            MockResponse::json(200, quick_connect_value(false, "expire-secret", "333444"))
        }
        "/QuickConnect/Connect" => {
            MockResponse::json(200, quick_connect_value(false, "expire-secret", "333444"))
        }
        _ => MockResponse::empty(404),
    });
    let service_exp = Service::with_config(
        Client::new(&fixture_exp.preferences, Some(&server_exp.origin())).unwrap(),
        &fixture_exp.preferences,
        ServiceConfig {
            quick_connect_poll_initial: Duration::from_millis(25),
            quick_connect_poll_backoff: Duration::from_millis(40),
            quick_connect_max_duration: Duration::from_millis(250),
        },
    );
    service_exp.send(Command::BeginQuickConnect {
        generation: 1,
        url: "https://jellyfin.example".into(),
        allow_http: false,
    });
    assert!(matches!(
        recv(&service_exp, Duration::from_secs(2)),
        Event::QuickConnectStarted { generation: 1, .. }
    ));
    let expired = recv(&service_exp, Duration::from_secs(2));
    assert_eq!(expired, Event::QuickConnectExpired { generation: 1 });
    let polls = server_exp
        .requests()
        .iter()
        .filter(|request| request.path() == "/QuickConnect/Connect")
        .count();
    assert!(polls >= 2);
    assert!(!credentials_path(&fixture_exp.preferences).exists());
}

#[test]
fn token_persist_failure_is_retryable_and_leaves_no_session() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-p", "Persist", "tok-persist", "server-1"),
        ),
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    // A file where the credentials directory belongs forces a durable-save failure.
    let parent = fixture.dir.join("credentials");
    fs::remove_dir_all(&parent).unwrap();
    fs::write(&parent, b"blocked").unwrap();
    service.send(Command::AuthenticatePassword {
        generation: 1,
        url: "https://jellyfin.example".into(),
        allow_http: false,
        username: "persist".into(),
        password: "pw".into(),
    });
    let event = recv(&service, Duration::from_secs(2));
    let Event::PasswordFailed {
        generation: 1,
        error,
    } = event
    else {
        panic!("unexpected event: {event:?}");
    };
    assert_eq!(error.kind(), ErrorKind::CredentialError);
    assert_no_event(&service, Duration::from_millis(80));
    assert!(parent.is_file());
    assert!(!credentials_path(&fixture.preferences).exists());
    service.send(Command::SaveCache {
        generation: 1,
        server_url: "https://jellyfin.example".into(),
        account_id: "user-p".into(),
        items: Vec::new(),
    });
    let failed = recv(&service, Duration::from_secs(2));
    let Event::CacheSaved {
        result: Err(error), ..
    } = failed
    else {
        panic!("unexpected event: {failed:?}");
    };
    assert_eq!(error.kind(), ErrorKind::Stale);
    assert!(!cache_path(&fixture.preferences).exists());
}

#[test]
fn credentials_are_private_atomic_and_reject_symlinks() {
    let fixture = Fixture::new();
    let path = credentials_path(&fixture.preferences);
    credentials::save(
        &path,
        "https://jellyfin.example",
        Some("server-1"),
        "account-1",
        "device-1",
        "token-secret",
    )
    .unwrap();
    #[cfg(unix)]
    {
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
    }
    let stored = credentials::load(&path).unwrap().unwrap();
    assert_eq!(stored.server_url, "https://jellyfin.example");
    assert_eq!(stored.server_id.as_deref(), Some("server-1"));
    assert_eq!(stored.account_id, "account-1");
    assert_eq!(stored.access_token.expose(), "token-secret");
    assert!(!format!("{stored:?}").contains("token-secret"));

    // Overwrite atomically keeps 0600 and removes temporary files.
    credentials::save(
        &path,
        "https://jellyfin.example",
        None,
        "account-2",
        "device-1",
        "token-2",
    )
    .unwrap();
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);
    assert_eq!(
        credentials::load(&path).unwrap().unwrap().account_id,
        "account-2"
    );
    let entries: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(entries, vec!["jellyfin.json".to_string()]);

    // Malformed JSON is a credential error, not a crash or token disclosure.
    fs::write(&path, b"{not json").unwrap();
    assert_eq!(
        credentials::load(&path).unwrap_err().kind(),
        ErrorKind::CredentialError
    );
    fs::write(
        &path,
        br#"{"server_url":"https://x","account_id":"a","access_token":""}"#,
    )
    .unwrap();
    assert_eq!(
        credentials::load(&path).unwrap_err().kind(),
        ErrorKind::CredentialError
    );

    // File symlinks are rejected on load.
    let target = fixture.dir.join("target.json");
    fs::write(&target, b"{}").unwrap();
    let symlink = fixture.dir.join("credentials").join("link.json");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&target, &symlink).unwrap();
        assert_eq!(
            credentials::load(&symlink).unwrap_err().kind(),
            ErrorKind::CredentialError
        );
    }

    // Directory symlinks are rejected on save.
    let fixture_link = Fixture::new();
    let real = fixture_link.dir.join("real-credentials");
    fs::create_dir(&real).unwrap();
    let credentials_dir = fixture_link.dir.join("credentials");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&real, &credentials_dir).unwrap();
        assert_eq!(
            credentials::save(
                &credentials_path(&fixture_link.preferences),
                "https://jellyfin.example",
                None,
                "account",
                "device",
                "token",
            )
            .unwrap_err()
            .kind(),
            ErrorKind::CredentialError
        );
    }

    // Deletion is idempotent; a directory at the file path reports delete failure.
    credentials::delete(&path).unwrap();
    credentials::delete(&path).unwrap();
    assert!(!path.exists());
    fs::create_dir(&path).unwrap();
    assert_eq!(
        credentials::delete(&path).unwrap_err().kind(),
        ErrorKind::SignoutDeleteFailed
    );
}

#[test]
fn preference_scoped_paths_keep_preview_and_real_credentials_separate() {
    let fixture = Fixture::new();
    let default = fixture.dir.join("preferences.json");
    let preview = fixture.dir.join("scroll-preview-preferences.json");
    let other = fixture.dir.join("other settings.json");
    assert_eq!(
        credentials_path(&default),
        fixture.dir.join("credentials/jellyfin.json")
    );
    assert_eq!(
        cache_path(&default),
        fixture.dir.join("jellyfin-cache.json")
    );
    let preview_credentials = credentials_path(&preview);
    let preview_cache = cache_path(&preview);
    assert_ne!(preview_credentials, credentials_path(&default));
    assert_ne!(preview_cache, cache_path(&default));
    assert_ne!(credentials_path(&other), credentials_path(&default));
    assert_ne!(cache_path(&other), cache_path(&default));
    assert_ne!(credentials_path(&preview), credentials_path(&other));

    credentials::save(
        &credentials_path(&default),
        "https://jellyfin.example",
        Some("server-real"),
        "real-account",
        "device",
        "real-token",
    )
    .unwrap();
    assert!(
        credentials::load(&credentials_path(&default))
            .unwrap()
            .is_some()
    );
    assert!(
        credentials::load(&preview_credentials).unwrap().is_none(),
        "preview preferences must not see the real app credentials"
    );
    let real_cache = CacheStore::new(&default);
    let preview_store = CacheStore::new(&preview);
    let key = CacheKey {
        server_url: "https://jellyfin.example".into(),
        account_id: "real-account".into(),
    };
    real_cache
        .save(
            &key,
            &[CachedItem {
                id: "real".into(),
                row: "continue_watching".into(),
                kind: "movie".into(),
                title: "Real".into(),
                subtitle: String::new(),
                metadata: String::new(),
                description: String::new(),
                progress: None,
                missing_artwork: false,
                has_thumb: false,
                has_backdrop: false,
                has_primary: false,
                backdrop_id: None,
                thumb_id: None,
                card_backdrop_id: None,
                reference_id: None,
                updated_at: 1,
            }],
        )
        .unwrap();
    assert!(real_cache.load(&key).unwrap().is_some());
    assert!(preview_store.load(&key).unwrap().is_none());
}

#[test]
fn credentials_validate_private_metadata_lengths_and_secret_cleanup() {
    let fixture = Fixture::new();
    let path = credentials_path(&fixture.preferences);
    credentials::save(
        &path,
        "https://jellyfin.example",
        Some("server-1"),
        "account-1",
        "device-1",
        "token-secret",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            credentials::load(&path).unwrap_err().kind(),
            ErrorKind::CredentialError
        );
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        let directory = path.parent().unwrap();
        fs::set_permissions(directory, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            credentials::load(&path).unwrap_err().kind(),
            ErrorKind::CredentialError
        );
        // Saving repairs a private directory owned by the app user whose mode drifted.
        fs::set_permissions(directory, fs::Permissions::from_mode(0o755)).unwrap();
        credentials::save(
            &path,
            "https://jellyfin.example",
            Some("server-1"),
            "account-1",
            "device-1",
            "token-secret",
        )
        .unwrap();
        assert_eq!(mode(directory), 0o700);
        assert!(credentials::load(&path).unwrap().is_some());
    }
    let long = "x".repeat(5000);
    for (server_id, account_id, device_id, token) in [
        (Some("x".repeat(129).as_str()), "a", "d", "t"),
        (None, long.as_str(), "d", "t"),
        (None, "a", long.as_str(), "t"),
        (None, "a", "d", long.as_str()),
        (None, "a", "d", "bad\ncontrol"),
    ] {
        assert_eq!(
            credentials::save(
                &path,
                "https://jellyfin.example",
                server_id,
                account_id,
                device_id,
                token,
            )
            .unwrap_err()
            .kind(),
            ErrorKind::CredentialError
        );
    }
    let mut secret = SecretString::new("sensitive");
    assert_eq!(secret.expose(), "sensitive");
    assert!(!format!("{secret:?}").contains("sensitive"));
    secret.clear();
    assert!(secret.is_empty());
}

#[test]
fn server_controlled_auth_fields_are_capped_and_rejected() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/System/Info/Public" => MockResponse::json(
            200,
            public_info("Room", "Jellyfin Server", &"i".repeat(500)),
        ),
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-1", "Alice", &"t".repeat(5000), "server-1"),
        ),
        "/QuickConnect/Enabled" => MockResponse::json(200, json!(true)),
        "/QuickConnect/Initiate" => {
            MockResponse::json(200, quick_connect_value(false, &"s".repeat(2000), "123456"))
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    service.send(Command::ValidateServer {
        generation: 1,
        url: "https://jellyfin.example".into(),
    });
    assert!(matches!(
        recv(&service, Duration::from_secs(2)),
        Event::ServerValidated { result: Err(error), .. } if error.kind() == ErrorKind::NotJellyfin
    ));
    service.send(Command::AuthenticatePassword {
        generation: 2,
        url: "https://jellyfin.example".into(),
        allow_http: false,
        username: "alice".into(),
        password: "pw".into(),
    });
    assert!(matches!(
        recv(&service, Duration::from_secs(2)),
        Event::PasswordFailed { error, .. } if error.kind() == ErrorKind::InvalidResponse
    ));
    service.send(Command::BeginQuickConnect {
        generation: 3,
        url: "https://jellyfin.example".into(),
        allow_http: false,
    });
    assert!(matches!(
        recv(&service, Duration::from_secs(2)),
        Event::QuickConnectFailed { error, .. } if error.kind() == ErrorKind::InvalidResponse
    ));
    assert!(!credentials_path(&fixture.preferences).exists());
}

#[test]
fn quick_connect_initiate_401_maps_to_disabled() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/QuickConnect/Enabled" => MockResponse::json(200, json!(true)),
        "/QuickConnect/Initiate" => MockResponse::empty(401),
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    service.send(Command::BeginQuickConnect {
        generation: 1,
        url: "https://jellyfin.example".into(),
        allow_http: false,
    });
    let event = recv(&service, Duration::from_secs(2));
    let Event::QuickConnectFailed { error, .. } = event else {
        panic!("unexpected event: {event:?}");
    };
    assert_eq!(error.kind(), ErrorKind::QuickConnectDisabled);
    assert!(!credentials_path(&fixture.preferences).exists());
}

#[test]
fn blocking_validate_and_quick_connect_enabled_cancel_without_delaying_worker() {
    let fixture = Fixture::new();
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let release_responder = release.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/System/Info/Public" => {
            let (lock, condvar) = &*release_responder;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = condvar.wait(released).unwrap();
            }
            MockResponse::json(200, public_info("Room", "Jellyfin Server", "server-1"))
        }
        "/QuickConnect/Enabled" => {
            let (lock, condvar) = &*release_responder;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = condvar.wait(released).unwrap();
            }
            MockResponse::json(200, json!(true))
        }
        "/QuickConnect/Initiate" => {
            MockResponse::json(200, quick_connect_value(false, "blocked-secret", "123456"))
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    service.send(Command::ValidateServer {
        generation: 1,
        url: "https://jellyfin.example".into(),
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while server
        .requests()
        .iter()
        .all(|request| request.path() != "/System/Info/Public")
    {
        assert!(Instant::now() < deadline, "validate request did not start");
        thread::sleep(Duration::from_millis(5));
    }
    service.send(Command::CancelAuth { generation: 2 });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::AuthCancelled { generation: 2 }
    );
    {
        let (lock, condvar) = &*release;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }
    assert_no_event(&service, Duration::from_millis(120));
    assert!(!credentials_path(&fixture.preferences).exists());

    let release_qc = Arc::new((Mutex::new(false), Condvar::new()));
    let release_qc_responder = release_qc.clone();
    server.respond(move |request| match request.path() {
        "/QuickConnect/Enabled" => {
            let (lock, condvar) = &*release_qc_responder;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = condvar.wait(released).unwrap();
            }
            MockResponse::json(200, json!(true))
        }
        "/QuickConnect/Initiate" => {
            MockResponse::json(200, quick_connect_value(false, "blocked-qc", "123456"))
        }
        _ => MockResponse::empty(404),
    });
    server.clear_requests();
    service.send(Command::BeginQuickConnect {
        generation: 3,
        url: "https://jellyfin.example".into(),
        allow_http: false,
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while server
        .requests()
        .iter()
        .all(|request| request.path() != "/QuickConnect/Enabled")
    {
        assert!(
            Instant::now() < deadline,
            "QC enabled request did not start"
        );
        thread::sleep(Duration::from_millis(5));
    }
    service.send(Command::CancelAuth { generation: 4 });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::AuthCancelled { generation: 4 }
    );
    {
        let (lock, condvar) = &*release_qc;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }
    assert_no_event(&service, Duration::from_millis(120));
    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.path() != "/QuickConnect/Initiate"),
        "cancelled Quick Connect must not initiate after Enabled returns"
    );
    let release_pw = Arc::new((Mutex::new(false), Condvar::new()));
    let release_pw_responder = release_pw.clone();
    server.respond(move |request| match request.path() {
        "/Users/AuthenticateByName" => {
            let (lock, condvar) = &*release_pw_responder;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = condvar.wait(released).unwrap();
            }
            MockResponse::json(
                200,
                auth_result_value("blocked-user", "Blocked", "blocked-token", "server-1"),
            )
        }
        _ => MockResponse::empty(404),
    });
    server.clear_requests();
    service.send(Command::AuthenticatePassword {
        generation: 5,
        url: "https://jellyfin.example".into(),
        allow_http: false,
        username: "alice".into(),
        password: "pw".into(),
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while server
        .requests()
        .iter()
        .all(|request| request.path() != "/Users/AuthenticateByName")
    {
        assert!(Instant::now() < deadline, "password request did not start");
        thread::sleep(Duration::from_millis(5));
    }
    service.send(Command::CancelAuth { generation: 6 });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::AuthCancelled { generation: 6 }
    );
    {
        let (lock, condvar) = &*release_pw;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }
    assert_no_event(&service, Duration::from_millis(120));
    assert!(!credentials_path(&fixture.preferences).exists());
}

#[test]
fn shutdown_invalidates_blocked_quick_connect_before_joining() {
    let fixture = Fixture::new();
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let release_responder = release.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/QuickConnect/Enabled" => MockResponse::json(200, json!(true)),
        "/QuickConnect/Initiate" => {
            MockResponse::json(200, quick_connect_value(false, "shutdown-secret", "135790"))
        }
        "/QuickConnect/Connect" => {
            let (lock, condvar) = &*release_responder;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = condvar.wait(released).unwrap();
            }
            MockResponse::json(200, quick_connect_value(true, "shutdown-secret", "135790"))
        }
        "/Users/AuthenticateWithQuickConnect" => MockResponse::json(
            200,
            auth_result_value("user-shutdown", "Shutdown", "tok-shutdown", "server-1"),
        ),
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        ServiceConfig {
            quick_connect_poll_initial: Duration::from_millis(10),
            quick_connect_poll_backoff: Duration::from_millis(20),
            quick_connect_max_duration: Duration::from_secs(2),
        },
    );
    service.send(Command::BeginQuickConnect {
        generation: 1,
        url: "https://jellyfin.example".into(),
        allow_http: false,
    });
    assert!(matches!(
        recv(&service, Duration::from_secs(2)),
        Event::QuickConnectStarted { generation: 1, .. }
    ));
    let deadline = Instant::now() + Duration::from_secs(2);
    while server
        .requests()
        .iter()
        .all(|request| request.path() != "/QuickConnect/Connect")
    {
        assert!(
            Instant::now() < deadline,
            "Quick Connect poll did not start"
        );
        thread::sleep(Duration::from_millis(5));
    }
    let watcher = service.cancellation_watcher();
    let before = watcher();
    let finished = Arc::new(AtomicBool::new(false));
    let drop_finished = finished.clone();
    let dropper = thread::spawn(move || {
        drop(service);
        drop_finished.store(true, Ordering::SeqCst);
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while watcher() == before {
        assert!(Instant::now() < deadline, "drop did not cancel active work");
        thread::sleep(Duration::from_millis(2));
    }
    assert!(
        !finished.load(Ordering::SeqCst),
        "drop must wait for the blocked Quick Connect request"
    );
    {
        let (lock, condvar) = &*release;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }
    dropper.join().unwrap();
    assert!(finished.load(Ordering::SeqCst));
    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.path() != "/Users/AuthenticateWithQuickConnect"),
        "shutdown must invalidate a blocked Quick Connect approval before it exchanges a token"
    );
    assert!(!credentials_path(&fixture.preferences).exists());
}

#[test]
fn logout_is_tracked_off_command_loop_and_drop_joins_tasks() {
    let fixture = Fixture::new();
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let release_responder = release.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-logout", "Logout", "tok-logout", "server-1"),
        ),
        "/Sessions/Logout" => {
            let (lock, condvar) = &*release_responder;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = condvar.wait(released).unwrap();
            }
            MockResponse::empty(204)
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    assert!(matches!(
        authenticate_by_password(&service, 1, "https://jellyfin.example", "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::SignOut { generation: 2 });
    let signed_out = recv(&service, Duration::from_secs(2));
    assert_eq!(
        signed_out,
        Event::SignedOut {
            generation: 2,
            cache_stale: false
        }
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    while server
        .requests()
        .iter()
        .all(|request| request.path() != "/Sessions/Logout")
    {
        assert!(Instant::now() < deadline, "logout request did not start");
        thread::sleep(Duration::from_millis(5));
    }
    // The command loop stays responsive while logout is blocked.
    service.send(Command::SignOut { generation: 3 });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::SignedOut {
            generation: 3,
            cache_stale: false
        }
    );
    let watcher = service.cancellation_watcher();
    let before = watcher();
    let finished = Arc::new(AtomicBool::new(false));
    let drop_finished = finished.clone();
    let dropper = thread::spawn(move || {
        drop(service);
        drop_finished.store(true, Ordering::SeqCst);
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while watcher() == before {
        assert!(Instant::now() < deadline, "drop did not cancel active work");
        thread::sleep(Duration::from_millis(2));
    }
    assert!(
        !finished.load(Ordering::SeqCst),
        "drop must join the blocked logout task"
    );
    {
        let (lock, condvar) = &*release;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }
    dropper.join().unwrap();
    assert!(finished.load(Ordering::SeqCst));
}

#[test]
fn cache_revocation_marker_survives_restart_and_clear_failure() {
    let fixture = Fixture::new();
    let store = CacheStore::new(&fixture.preferences);
    let key = CacheKey {
        server_url: "https://jellyfin.example".into(),
        account_id: "account-1".into(),
    };
    let item = CachedItem {
        id: "revoked".into(),
        row: "continue_watching".into(),
        kind: "movie".into(),
        title: "Revoked".into(),
        subtitle: String::new(),
        metadata: String::new(),
        description: String::new(),
        progress: None,
        missing_artwork: false,
        has_thumb: false,
        has_backdrop: false,
        has_primary: false,
        backdrop_id: None,
        thumb_id: None,
        card_backdrop_id: None,
        reference_id: None,
        updated_at: 1,
    };
    store.save(&key, std::slice::from_ref(&item)).unwrap();
    store.invalidate().unwrap();
    let marker = PathBuf::from(format!(
        "{}.revoked",
        cache_path(&fixture.preferences).display()
    ));
    assert!(marker.exists());
    drop(store);
    let restarted = CacheStore::new(&fixture.preferences);
    assert!(restarted.load(&key).unwrap().is_none());

    // Clear failure keeps a durable marker across another restart.
    let cache = cache_path(&fixture.preferences);
    fs::remove_file(&cache).unwrap();
    fs::create_dir(&cache).unwrap();
    assert_eq!(restarted.clear().unwrap_err().kind(), ErrorKind::CacheError);
    assert!(marker.exists());
    drop(restarted);
    let restarted = CacheStore::new(&fixture.preferences);
    assert!(restarted.load(&key).unwrap().is_none());
    assert!(matches!(restarted.cleanup_revoked(), Some(Err(_))));
    assert!(marker.exists());
    fs::remove_dir(&cache).unwrap();
    assert!(restarted.cleanup_revoked().unwrap().is_ok());
    assert!(!marker.exists());
    assert!(restarted.load(&key).unwrap().is_none());
    restarted.save(&key, &[item]).unwrap();
    assert_eq!(restarted.load(&key).unwrap().unwrap().items.len(), 1);
}

#[test]
fn library_fetch_normalizes_rows_artwork_and_cache_contract() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let responder_png = png.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-1", "Alice", "tok-lib", "server-1"),
        ),
        "/Users/user-1/Items/Resume" => MockResponse::json(200, sample_resume_items()),
        "/Shows/NextUp" => MockResponse::json(200, sample_next_up_items()),
        "/Items" => MockResponse::json(200, sample_recent_items()),
        path if path.starts_with("/Items/") && path.contains("/Images/Primary") => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: responder_png.clone(),
        },
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    server.clear_requests();
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [true, true, true],
        refresh: false,
    });
    let events = wait_events(&service, Duration::from_secs(5), |events| {
        let rows = events
            .iter()
            .filter(|event| matches!(event, Event::RowLoaded { generation: 1, .. }))
            .count();
        let artwork = events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    Event::ArtworkReady {
                        generation: 1,
                        kind: ArtworkKind::Primary,
                        ..
                    }
                )
            })
            .count();
        rows >= 3 && artwork >= 3
    });
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::RowFailed { .. } | Event::ArtworkFailed { .. }))
    );

    let mut rows = HashMap::new();
    let mut artwork = HashMap::new();
    for event in &events {
        match event {
            Event::RowLoaded {
                row,
                items,
                total,
                append,
                ..
            } => {
                assert!(!append);
                rows.insert(*row, (items.clone(), *total));
            }
            Event::ArtworkReady {
                item_id,
                kind,
                path,
                ..
            } => {
                artwork.insert((item_id.clone(), *kind), path.clone());
            }
            _ => {}
        }
    }
    let (resume_items, resume_total) = rows.get(&JellyfinHomeRow::ContinueWatching).unwrap();
    assert_eq!(*resume_total, Some(3));
    assert_eq!(
        resume_items.len(),
        2,
        "zero-progress resume item is skipped"
    );
    let movie = resume_items
        .iter()
        .find(|item| item.id == "movie-1")
        .unwrap();
    assert_eq!(movie.provider, crate::discovery::model::Provider::Jellyfin);
    assert_eq!(movie.kind, crate::discovery::model::ContentKind::Movie);
    assert_eq!(movie.title, "The Matrix");
    assert_eq!(movie.subtitle, "1999 · 2h 16m · R");
    assert_eq!(movie.metadata, "Sci-Fi · Action");
    assert_eq!(movie.description, "A hacker learns the truth.");
    assert!((movie.progress.unwrap() - 0.5).abs() < 0.001);
    assert!(!movie.missing_artwork);
    assert_eq!(movie.backdrop_id, None);
    assert_eq!(
        movie.reference,
        crate::discovery::model::ContentRef::Jellyfin("movie-1".into())
    );
    let resume_episode = resume_items
        .iter()
        .find(|item| item.id == "ep-shared")
        .unwrap();
    assert!((resume_episode.progress.unwrap() - 0.25).abs() < 0.001);
    assert_eq!(resume_episode.backdrop_id.as_deref(), Some("series-bear"));

    let (next_items, next_total) = rows.get(&JellyfinHomeRow::NextUp).unwrap();
    assert_eq!(*next_total, Some(2));
    assert_eq!(next_items.len(), 2);
    let episode = next_items.iter().find(|item| item.id == "ep-2").unwrap();
    assert_eq!(episode.kind, crate::discovery::model::ContentKind::Episode);
    assert_eq!(episode.title, "The Bear");
    assert_eq!(episode.subtitle, "S2 E8 · 27m");
    assert_eq!(episode.metadata, "Comedy · TV-MA");
    assert_eq!(episode.progress, None);
    assert_eq!(episode.backdrop_id.as_deref(), Some("series-bear"));

    let (recent_items, recent_total) = rows.get(&JellyfinHomeRow::RecentlyAdded).unwrap();
    assert_eq!(*recent_total, Some(1));
    let recent = &recent_items[0];
    assert_eq!(recent.title, "Dune");
    assert_eq!(recent.subtitle, "2021 · 2h 35m · PG-13");
    assert_eq!(recent.metadata, "Sci-Fi · Adventure");
    assert!(recent.missing_artwork);
    assert_eq!(recent.progress, None);

    for item_id in ["movie-1", "ep-shared", "ep-2"] {
        let event = artwork.get(&(item_id.to_string(), ArtworkKind::Primary));
        let path = event.expect("primary artwork should be notified");
        let path = std::path::Path::new(path);
        assert!(path.exists(), "artwork path must exist: {}", path.display());
        assert!(image::open(path).is_ok(), "artwork must decode");
        assert!(path.starts_with(fixture.dir.join("jellyfin-artwork")));
    }

    let requests = server.requests();
    let expected_auth = library_auth_header(&fixture.preferences, "tok-lib");
    let resume_request = requests
        .iter()
        .find(|request| request.path() == "/Users/user-1/Items/Resume")
        .expect("resume request");
    assert_eq!(resume_request.method, "GET");
    assert_eq!(
        resume_request.header("authorization"),
        Some(expected_auth.as_str())
    );
    assert_eq!(
        resume_request.target,
        "/Users/user-1/Items/Resume?Limit=12&StartIndex=0&MediaTypes=Video&Fields=Overview,SeriesName,SeasonNumber,EpisodeNumber,RunTimeTicks"
    );
    let next_request = requests
        .iter()
        .find(|request| request.path() == "/Shows/NextUp")
        .expect("next up request");
    assert_eq!(next_request.method, "GET");
    assert_eq!(
        next_request.header("authorization"),
        Some(expected_auth.as_str())
    );
    assert_eq!(
        next_request.target,
        "/Shows/NextUp?UserId=user-1&Limit=12&StartIndex=0&Fields=Overview,SeriesName,SeasonNumber,EpisodeNumber,RunTimeTicks"
    );
    let recent_request = requests
        .iter()
        .find(|request| request.path() == "/Items")
        .expect("recent request");
    assert_eq!(recent_request.method, "GET");
    assert_eq!(
        recent_request.header("authorization"),
        Some(expected_auth.as_str())
    );
    assert_eq!(
        recent_request.target,
        "/Items?Recursive=true&IncludeItemTypes=Movie,Episode&SortBy=DateCreated&SortOrder=Descending&Limit=12&StartIndex=0&Fields=Overview,SeriesName,SeasonNumber,EpisodeNumber,RunTimeTicks,SeasonId"
    );
    let primary_requests: Vec<_> = requests
        .iter()
        .filter(|request| request.target.contains("/Images/Primary"))
        .collect();
    assert_eq!(
        primary_requests.len(),
        3,
        "shared episode artwork is deduped"
    );
    for request in &primary_requests {
        assert_eq!(request.method, "GET");
        assert_eq!(
            request.header("authorization"),
            Some(expected_auth.as_str())
        );
        assert!(request.target.ends_with("?maxWidth=640&quality=80"));
    }
    assert_eq!(
        primary_requests
            .iter()
            .filter(|request| request.path() == "/Items/ep-shared/Images/Primary")
            .count(),
        1
    );

    let store = CacheStore::new(&fixture.preferences);
    let snapshot = store
        .load(&CacheKey {
            server_url: url.into(),
            account_id: "user-1".into(),
        })
        .unwrap()
        .unwrap();
    assert_eq!(snapshot.items.len(), 5);
    assert_eq!(
        snapshot
            .items
            .iter()
            .filter(|item| item.row == "continue_watching")
            .count(),
        2
    );
    assert_eq!(
        snapshot
            .items
            .iter()
            .filter(|item| item.row == "next_up")
            .count(),
        2
    );
    assert_eq!(
        snapshot
            .items
            .iter()
            .filter(|item| item.row == "recently_added")
            .count(),
        1
    );
    assert!(
        snapshot
            .items
            .iter()
            .any(|item| item.id == "movie-1" && item.kind == "movie" && item.progress == Some(0.5))
    );
    assert!(snapshot.items.iter().any(|item| {
        item.id == "ep-shared" && item.backdrop_id.as_deref() == Some("series-bear")
    }));

    let encoded = library::row_path(JellyfinHomeRow::NextUp, "user/1?x y", 0);
    assert!(encoded.starts_with("/Shows/NextUp?UserId=user%2F1%3Fx%20y&"));
}

#[test]
fn library_enabled_rows_paging_dedup_and_without_session_failure() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-1", "Alice", "tok-page", "server-1"),
        ),
        "/Users/user-1/Items/Resume" => {
            if request.target.contains("StartIndex=12") {
                MockResponse::json(
                    200,
                    json!({
                        "Items": [{
                            "Id": "movie-page2",
                            "Name": "Page Two",
                            "Type": "Movie",
                            "RunTimeTicks": 3_600_i64 * 10_000_000,
                            "UserData": { "PlaybackPositionTicks": 300_i64 * 10_000_000 }
                        }],
                        "TotalRecordCount": 24
                    }),
                )
            } else {
                MockResponse::json(
                    200,
                    json!({
                        "Items": [{
                            "Id": "movie-page1",
                            "Name": "Page One",
                            "Type": "Movie",
                            "RunTimeTicks": 3_600_i64 * 10_000_000,
                            "UserData": { "PlaybackPositionTicks": 600_i64 * 10_000_000 }
                        }],
                        "TotalRecordCount": 24
                    }),
                )
            }
        }
        path if path == "/Shows/NextUp" || path == "/Items" => MockResponse::empty(500),
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";

    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [true, false, false],
        refresh: false,
    });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::LibraryFailed {
            generation: 1,
            error: err(ErrorKind::Unavailable)
        }
    );
    service.send(Command::LoadRowPage {
        generation: 1,
        row: JellyfinHomeRow::ContinueWatching,
        offset: 12,
    });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::LibraryFailed {
            generation: 1,
            error: err(ErrorKind::Unavailable)
        }
    );
    service.send(Command::FetchArtwork {
        generation: 1,
        item_id: "movie-1".into(),
        kind: ArtworkKind::Primary,
    });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::LibraryFailed {
            generation: 1,
            error: err(ErrorKind::Unavailable)
        }
    );
    assert!(server.requests().is_empty());

    assert!(matches!(
        authenticate_by_password(&service, 2, url, "alice", "pw"),
        Event::Connected { generation: 2, .. }
    ));
    server.clear_requests();
    service.send(Command::FetchLibrary {
        generation: 2,
        rows: [true, false, false],
        refresh: false,
    });
    let loaded = recv(&service, Duration::from_secs(2));
    let Event::RowLoaded {
        generation: 2,
        row: JellyfinHomeRow::ContinueWatching,
        items,
        total,
        next_offset: _,
        append: false,
    } = loaded
    else {
        panic!("unexpected event: {loaded:?}");
    };
    assert_eq!(total, Some(24));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "movie-page1");
    assert!((items[0].progress.unwrap() - 1.0 / 6.0).abs() < 0.001);
    let resume_requests = || {
        server
            .requests()
            .into_iter()
            .filter(|request| request.path() == "/Users/user-1/Items/Resume")
            .count()
    };
    assert_eq!(resume_requests(), 1);
    assert!(
        server
            .requests()
            .iter()
            .all(|request| !matches!(request.path(), "/Shows/NextUp" | "/Items")),
        "disabled rows must not be fetched"
    );

    // Repeating the same FetchLibrary generation is deduped.
    service.send(Command::FetchLibrary {
        generation: 2,
        rows: [true, false, false],
        refresh: false,
    });
    assert_no_event(&service, Duration::from_millis(80));
    assert_eq!(resume_requests(), 1);

    service.send(Command::LoadRowPage {
        generation: 2,
        row: JellyfinHomeRow::ContinueWatching,
        offset: 12,
    });
    let loaded = recv(&service, Duration::from_secs(2));
    let Event::RowLoaded {
        generation: 2,
        row: JellyfinHomeRow::ContinueWatching,
        items,
        total,
        next_offset: _,
        append: true,
    } = loaded
    else {
        panic!("unexpected event: {loaded:?}");
    };
    assert_eq!(total, Some(24));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "movie-page2");
    let page_two = server
        .requests()
        .into_iter()
        .find(|request| request.target.contains("StartIndex=12"))
        .expect("page two request");
    assert!(
        page_two.target.starts_with(
            "/Users/user-1/Items/Resume?Limit=12&StartIndex=12&MediaTypes=Video&Fields="
        )
    );

    service.send(Command::LoadRowPage {
        generation: 2,
        row: JellyfinHomeRow::ContinueWatching,
        offset: 12,
    });
    assert_no_event(&service, Duration::from_millis(80));
    assert_eq!(resume_requests(), 2);

    let snapshot = CacheStore::new(&fixture.preferences)
        .load(&CacheKey {
            server_url: url.into(),
            account_id: "user-1".into(),
        })
        .unwrap()
        .unwrap();
    assert_eq!(snapshot.items.len(), 2);
    assert!(
        snapshot
            .items
            .iter()
            .all(|item| item.row == "continue_watching")
    );
    assert!(snapshot.items.iter().any(|item| item.id == "movie-page2"));
    assert!(
        snapshot
            .items
            .iter()
            .all(|item| item.row != "next_up" && item.row != "recently_added")
    );
}

#[test]
fn library_page_offset_uses_raw_server_count_when_items_are_filtered() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/Users/user-1/Items/Resume" => MockResponse::json(
            200,
            json!({
                "Items": [
                    {
                        "Id": "kept",
                        "Name": "Kept",
                        "Type": "Movie",
                        "RunTimeTicks": 3_600_i64 * 10_000_000,
                        "UserData": { "PlaybackPositionTicks": 1_800_i64 * 10_000_000 }
                    },
                    {
                        "Id": "filtered",
                        "Name": "Finished",
                        "Type": "Movie",
                        "RunTimeTicks": 3_600_i64 * 10_000_000,
                        "UserData": { "PlaybackPositionTicks": 0 }
                    }
                ],
                "TotalRecordCount": 10
            }),
        ),
        _ => MockResponse::empty(404),
    });
    let client = Client::new(&fixture.preferences, Some(&server.origin())).unwrap();
    let server_url = crate::jellyfin::normalize_server_url("https://jellyfin.example").unwrap();
    let page = library::fetch_row_page(
        &client,
        &server_url,
        false,
        "token",
        "user-1",
        JellyfinHomeRow::ContinueWatching,
        0,
    )
    .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.next_offset, Some(2));
}

#[test]
fn library_cache_offline_restore_and_network_error_keep_session_and_artwork() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let responder_png = png.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-1", "Alice", "tok-restore", "server-1"),
        ),
        "/Users/user-1/Items/Resume" => MockResponse::json(
            200,
            json!({
                "Items": [{
                    "Id": "movie-cache",
                    "Name": "Cached Movie",
                    "Type": "Movie",
                    "RunTimeTicks": 3_600_i64 * 10_000_000,
                    "ImageTags": { "Primary": "tag-cache" },
                    "UserData": { "PlaybackPositionTicks": 1_800_i64 * 10_000_000 }
                }],
                "TotalRecordCount": 1
            }),
        ),
        "/Shows/NextUp" => MockResponse::json(
            200,
            json!({
                "Items": [{
                    "Id": "ep-cache",
                    "Name": "Cached Episode",
                    "Type": "Episode",
                    "SeriesName": "Show",
                    "SeriesId": "series-cache",
                    "ParentIndexNumber": 1,
                    "IndexNumber": 3,
                    "RunTimeTicks": 1_200_i64 * 10_000_000,
                    "ImageTags": { "Primary": "tag-cache-ep" }
                }],
                "TotalRecordCount": 1
            }),
        ),
        "/Items" => MockResponse::json(
            200,
            json!({
                "Items": [{
                    "Id": "movie-cache-2",
                    "Name": "Cached Recent",
                    "Type": "Movie",
                    "RunTimeTicks": 4_200_i64 * 10_000_000,
                    "ImageTags": { "Primary": "tag-cache-recent" }
                }],
                "TotalRecordCount": 1
            }),
        ),
        path if path.starts_with("/Items/") && path.contains("/Images/Primary") => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: responder_png.clone(),
        },
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [true, true, true],
        refresh: false,
    });
    let events = wait_events(&service, Duration::from_secs(5), |events| {
        let rows = events
            .iter()
            .filter(|event| matches!(event, Event::RowLoaded { generation: 1, .. }))
            .count();
        let artwork = events
            .iter()
            .filter(|event| matches!(event, Event::ArtworkReady { generation: 1, .. }))
            .count();
        rows >= 3 && artwork >= 3
    });
    let mut cached_artwork = Vec::new();
    for event in &events {
        if let Event::ArtworkReady { path, .. } = event {
            cached_artwork.push(path.clone());
        }
    }
    cached_artwork.sort();
    assert_eq!(cached_artwork.len(), 3);
    drop(service);

    let server_offline = MockServer::new(|request| match request.path() {
        "/Users/Me" | "/Users/user-1/Items/Resume" | "/Shows/NextUp" | "/Items" => {
            MockResponse::empty(503)
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server_offline.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    service.send(Command::RestoreSession { generation: 1 });
    let restored = recv(&service, Duration::from_secs(3));
    let Event::SessionRestored {
        generation: 1,
        result: Ok(Some(restored)),
    } = restored
    else {
        panic!("restore should survive probe network failure: {restored:?}");
    };
    assert_eq!(restored.account_id, "user-1");
    assert!(credentials_path(&fixture.preferences).exists());
    let probe = server_offline
        .requests()
        .into_iter()
        .find(|request| request.path() == "/Users/Me")
        .expect("restore live probe request");
    assert_eq!(probe.method, "GET");
    assert_eq!(
        probe.header("authorization"),
        Some(library_auth_header(&fixture.preferences, "tok-restore").as_str())
    );

    server_offline.clear_requests();
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [true, true, true],
        refresh: true,
    });
    let events = wait_events(&service, Duration::from_secs(5), |events| {
        let rows = events
            .iter()
            .filter(|event| matches!(event, Event::RowFailed { generation: 1, .. }))
            .count();
        let artwork = events
            .iter()
            .filter(|event| matches!(event, Event::ArtworkReady { generation: 1, .. }))
            .count();
        rows >= 3
            && artwork >= 3
            && events
                .iter()
                .any(|event| matches!(event, Event::LibraryLoaded { generation: 1, .. }))
    });
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::SessionExpired { .. }))
    );
    let library_loaded = events
        .iter()
        .find_map(|event| match event {
            Event::LibraryLoaded {
                generation: 1,
                rows,
            } => Some(rows.clone()),
            _ => None,
        })
        .expect("cached rows emitted");
    assert_eq!(library_loaded.len(), 3);
    assert_eq!(
        library_loaded.iter().map(|row| row.row).collect::<Vec<_>>(),
        vec![
            JellyfinHomeRow::ContinueWatching,
            JellyfinHomeRow::NextUp,
            JellyfinHomeRow::RecentlyAdded
        ]
    );
    assert!(library_loaded.iter().any(|row| {
        row.row == JellyfinHomeRow::NextUp
            && row.items.iter().any(|item| {
                item.id == "ep-cache" && item.backdrop_id.as_deref() == Some("series-cache")
            })
    }));
    for event in &events {
        if let Event::ArtworkReady { path, .. } = event {
            assert!(cached_artwork.contains(path));
            assert!(std::path::Path::new(path).exists());
        }
        if let Event::RowFailed {
            row, error, append, ..
        } = event
        {
            assert!(!append);
            assert_eq!(error.kind(), ErrorKind::ServerError);
            assert!(matches!(
                row,
                JellyfinHomeRow::ContinueWatching
                    | JellyfinHomeRow::NextUp
                    | JellyfinHomeRow::RecentlyAdded
            ));
        }
    }
    assert!(credentials_path(&fixture.preferences).exists());
    assert!(
        CacheStore::new(&fixture.preferences)
            .load(&CacheKey {
                server_url: url.into(),
                account_id: "user-1".into(),
            })
            .unwrap()
            .is_some()
    );
    let requests = server_offline.requests();
    for path in ["/Users/user-1/Items/Resume", "/Shows/NextUp", "/Items"] {
        let request = requests
            .iter()
            .find(|request| request.path() == path)
            .unwrap_or_else(|| panic!("missing request {path}"));
        assert_eq!(
            request.header("authorization"),
            Some(library_auth_header(&fixture.preferences, "tok-restore").as_str())
        );
    }
}

#[test]
fn library_and_artwork_auth_rejection_expire_session_and_clear_artwork() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let responder_png = png.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-1", "Alice", "tok-rej", "server-1"),
        ),
        "/Users/user-1/Items/Resume" => {
            if request.target.contains("StartIndex=12") {
                MockResponse::empty(401)
            } else {
                MockResponse::json(
                    200,
                    json!({
                        "Items": [{
                            "Id": "movie-rej",
                            "Name": "Rejected Later",
                            "Type": "Movie",
                            "RunTimeTicks": 3_600_i64 * 10_000_000,
                            "ImageTags": { "Primary": "tag-rej" },
                            "UserData": { "PlaybackPositionTicks": 1_800_i64 * 10_000_000 }
                        }],
                        "TotalRecordCount": 24
                    }),
                )
            }
        }
        path if path.starts_with("/Items/") && path.contains("/Images/Primary") => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: responder_png.clone(),
        },
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [true, false, false],
        refresh: false,
    });
    let events = wait_events(&service, Duration::from_secs(4), |events| {
        events
            .iter()
            .any(|event| matches!(event, Event::RowLoaded { generation: 1, .. }))
            && events
                .iter()
                .any(|event| matches!(event, Event::ArtworkReady { generation: 1, .. }))
    });
    let artwork_path = events
        .iter()
        .find_map(|event| match event {
            Event::ArtworkReady { path, .. } => Some(path.clone()),
            _ => None,
        })
        .unwrap();
    assert!(std::path::Path::new(&artwork_path).exists());

    service.send(Command::LoadRowPage {
        generation: 1,
        row: JellyfinHomeRow::ContinueWatching,
        offset: 12,
    });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::SessionExpired {
            generation: 1,
            credential_delete_failed: false,
            cache_stale: false
        }
    );
    assert_no_event(&service, Duration::from_millis(80));
    assert!(!credentials_path(&fixture.preferences).exists());
    assert!(!std::path::Path::new(&artwork_path).exists());
    assert!(
        CacheStore::new(&fixture.preferences)
            .load(&CacheKey {
                server_url: url.into(),
                account_id: "user-1".into()
            })
            .unwrap()
            .is_none()
    );

    // Artwork 403 takes the same token-rejection path without ArtworkFailed.
    let artwork_fixture = Fixture::new();
    let artwork_server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-art", "Art", "tok-art-403", "server-1"),
        ),
        "/Items/art-403/Images/Backdrop/0" => MockResponse::empty(403),
        _ => MockResponse::empty(404),
    });
    let artwork_service = Service::with_config(
        Client::new(&artwork_fixture.preferences, Some(&artwork_server.origin())).unwrap(),
        &artwork_fixture.preferences,
        fast_config(),
    );
    assert!(matches!(
        authenticate_by_password(&artwork_service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    artwork_service.send(Command::FetchArtwork {
        generation: 1,
        item_id: "art-403".into(),
        kind: ArtworkKind::Backdrop,
    });
    assert_eq!(
        recv(&artwork_service, Duration::from_secs(2)),
        Event::SessionExpired {
            generation: 1,
            credential_delete_failed: false,
            cache_stale: false
        }
    );
    assert_no_event(&artwork_service, Duration::from_millis(80));
    assert!(!credentials_path(&artwork_fixture.preferences).exists());
}

#[test]
fn restored_plain_http_session_fetches_library_without_reasking_consent() {
    let fixture = Fixture::new();
    let url = "http://jellyfin.local:8096";
    credentials::save(
        &credentials_path(&fixture.preferences),
        url,
        Some("server-1"),
        "user-a",
        &client::device_id_for(&fixture.preferences).unwrap(),
        "tok-http-restore",
    )
    .unwrap();
    let server = MockServer::new(|request| match request.path() {
        "/Users/Me" => MockResponse::json(
            200,
            json!({ "Id": "user-a", "Name": "Alice", "ServerId": "server-1" }),
        ),
        "/Users/user-a/Items/Resume" => {
            MockResponse::json(200, json!({ "Items": [], "TotalRecordCount": 0 }))
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    service.send(Command::RestoreSession { generation: 1 });
    let event = recv(&service, Duration::from_secs(2));
    assert!(
        matches!(
            event,
            Event::SessionRestored {
                generation: 1,
                result: Ok(Some(_))
            }
        ),
        "unexpected restore event: {event:?}"
    );
    service.send(Command::FetchLibrary {
        generation: 2,
        rows: [true, false, false],
        refresh: true,
    });
    let mut row_loaded = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline && !row_loaded {
        let event = recv(
            &service,
            deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1)),
        );
        assert!(!matches!(event, Event::SessionExpired { .. }));
        assert!(
            !matches!(event, Event::RowFailed { .. }),
            "restored HTTP fetch must not require consent again: {event:?}"
        );
        if matches!(
            event,
            Event::RowLoaded {
                generation: 2,
                row: JellyfinHomeRow::ContinueWatching,
                append: false,
                ..
            }
        ) {
            row_loaded = true;
        }
    }
    assert!(row_loaded, "expected row loaded after restored HTTP fetch");
}

#[test]
fn restore_probe_rejection_clears_credentials_cache_and_artwork() {
    let fixture = Fixture::new();
    let url = "https://jellyfin.example";
    credentials::save(
        &credentials_path(&fixture.preferences),
        url,
        Some("server-1"),
        "user-a",
        &client::device_id_for(&fixture.preferences).unwrap(),
        "tok-probe-rejected",
    )
    .unwrap();
    let key = CacheKey {
        server_url: url.into(),
        account_id: "user-a".into(),
    };
    let store = CacheStore::new(&fixture.preferences);
    store
        .save(
            &key,
            &[CachedItem {
                id: "movie-a".into(),
                row: "continue_watching".into(),
                kind: "movie".into(),
                title: "Movie".into(),
                progress: Some(0.5),
                thumb_id: None,
                card_backdrop_id: None,
                reference_id: None,
                updated_at: 1,
                ..Default::default()
            }],
        )
        .unwrap();
    let artwork = ArtworkStore::new(&fixture.preferences);
    let image_path = artwork
        .save_image(
            url,
            "user-a",
            "movie-a",
            ArtworkKind::Primary,
            &png_bytes(4, 4),
        )
        .unwrap()
        .0;
    assert!(image_path.exists());

    let server = MockServer::new(|request| match request.path() {
        "/Users/Me" => MockResponse::empty(401),
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    service.send(Command::RestoreSession { generation: 1 });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::SessionExpired {
            generation: 1,
            credential_delete_failed: false,
            cache_stale: false
        }
    );
    assert_no_event(&service, Duration::from_millis(80));
    let probe = server
        .wait_for_request("GET", "/Users/Me", Duration::from_secs(1))
        .expect("restore probe request");
    assert_eq!(
        probe.header("authorization"),
        Some(library_auth_header(&fixture.preferences, "tok-probe-rejected").as_str())
    );
    assert!(!credentials_path(&fixture.preferences).exists());
    assert!(store.load(&key).unwrap().is_none());
    assert!(!image_path.exists());
}

#[test]
fn artwork_thumb_url_and_cache_key_contract() {
    let fixture = Fixture::new();
    let thumb_png = png_bytes(8, 4);
    let primary_png = png_bytes(4, 8);
    let server_thumb = thumb_png.clone();
    let server_primary = primary_png.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-thumb", "Thumb", "tok-thumb", "server-1"),
        ),
        "/Items/thumb-1/Images/Thumb/0" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: server_thumb.clone(),
        },
        "/Items/thumb-1/Images/Primary" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: server_primary.clone(),
        },
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchArtwork {
        generation: 1,
        item_id: "thumb-1".into(),
        kind: ArtworkKind::Thumb,
    });
    let Event::ArtworkReady {
        item_id,
        kind: ArtworkKind::Thumb,
        path: thumb_path,
        ..
    } = recv(&service, Duration::from_secs(2))
    else {
        panic!("expected thumb artwork ready");
    };
    assert_eq!(item_id, "thumb-1");
    let request = server
        .requests()
        .into_iter()
        .find(|request| request.path() == "/Items/thumb-1/Images/Thumb/0")
        .expect("thumb request");
    assert_eq!(
        request.target,
        "/Items/thumb-1/Images/Thumb/0?maxWidth=640&quality=80"
    );
    assert_eq!(
        request.header("authorization"),
        Some(library_auth_header(&fixture.preferences, "tok-thumb").as_str())
    );
    let thumb_path = PathBuf::from(thumb_path);
    assert!(thumb_path.exists());
    assert!(image::open(&thumb_path).is_ok());

    service.send(Command::FetchArtwork {
        generation: 1,
        item_id: "thumb-1".into(),
        kind: ArtworkKind::Primary,
    });
    let Event::ArtworkReady {
        kind: ArtworkKind::Primary,
        path: primary_path,
        ..
    } = recv(&service, Duration::from_secs(2))
    else {
        panic!("expected primary artwork ready");
    };
    let primary_path = PathBuf::from(primary_path);
    assert_ne!(
        thumb_path, primary_path,
        "Thumb and Primary must use distinct cache keys"
    );
    assert!(primary_path.exists());
    let store = ArtworkStore::new(&fixture.preferences);
    assert_eq!(
        store.existing_path(url, "user-thumb", "thumb-1", ArtworkKind::Thumb),
        Some(thumb_path)
    );
    assert_eq!(
        store.existing_path(url, "user-thumb", "thumb-1", ArtworkKind::Primary),
        Some(primary_path)
    );
}

#[test]
fn recently_added_auto_home_art_prefers_thumb_falls_back_and_skips_missing_tags() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let responder_png = png.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-home-art", "Art", "tok-home-art", "server-1"),
        ),
        "/Items" => MockResponse::json(
            200,
            json!({
                "Items": [
                    {
                        "Id": "thumb-movie",
                        "Name": "Thumb Movie",
                        "Type": "Movie",
                        "ImageTags": { "Thumb": "t", "Backdrop": "b", "Primary": "p" }
                    },
                    {
                        "Id": "fallback-movie",
                        "Name": "Fallback Movie",
                        "Type": "Movie",
                        "ImageTags": { "Thumb": "t", "Backdrop": "b", "Primary": "p" }
                    },
                    {
                        "Id": "primary-movie",
                        "Name": "Primary Movie",
                        "Type": "Movie",
                        "ImageTags": { "Thumb": "t", "Backdrop": "b", "Primary": "p" }
                    },
                    {
                        "Id": "no-art-movie",
                        "Name": "No Art Movie",
                        "Type": "Movie"
                    },
                    {
                        "Id": "real-backdrop-movie",
                        "Name": "Real Backdrop Movie",
                        "Type": "Movie",
                        "BackdropImageTags": ["backdrop-hash"]
                    },
                    {
                        "Id": "ep-season-new",
                        "Name": "Season Episode",
                        "Type": "Episode",
                        "SeriesName": "Season Show",
                        "SeriesId": "series-season",
                        "SeasonId": "season-thumb",
                        "ParentIndexNumber": 1,
                        "IndexNumber": 2,
                        "ImageTags": { "Thumb": "t", "Backdrop": "b", "Primary": "p" }
                    }
                ],
                "TotalRecordCount": 6
            }),
        ),
        "/Items/thumb-movie/Images/Thumb/0" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: responder_png.clone(),
        },
        "/Items/fallback-movie/Images/Thumb/0" => MockResponse::empty(500),
        "/Items/fallback-movie/Images/Backdrop/0" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: responder_png.clone(),
        },
        "/Items/primary-movie/Images/Thumb/0" => MockResponse::empty(500),
        "/Items/primary-movie/Images/Backdrop/0" => MockResponse::empty(404),
        "/Items/primary-movie/Images/Primary" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: responder_png.clone(),
        },
        "/Items/ep-season-new/Images/Thumb/0" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: responder_png.clone(),
        },
        "/Items/real-backdrop-movie/Images/Backdrop/0" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: responder_png.clone(),
        },
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    server.clear_requests();
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [false, false, true],
        refresh: false,
    });
    let events = wait_events(&service, Duration::from_secs(6), |events| {
        let ready = |id: &str, kind: ArtworkKind| {
            events.iter().any(|event| {
                matches!(
                    event,
                    Event::ArtworkReady { item_id, kind: event_kind, .. }
                        if item_id == id && *event_kind == kind
                )
            })
        };
        ready("thumb-movie", ArtworkKind::Thumb)
            && ready("fallback-movie", ArtworkKind::Backdrop)
            && ready("primary-movie", ArtworkKind::Primary)
            && ready("ep-season-new", ArtworkKind::Thumb)
            && ready("real-backdrop-movie", ArtworkKind::Backdrop)
    });
    assert!(events.iter().any(|event| matches!(
        event,
        Event::ArtworkFailed { item_id, kind: ArtworkKind::Thumb, .. }
            if item_id == "fallback-movie"
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        Event::ArtworkFailed { item_id, kind: ArtworkKind::Thumb, .. }
            if item_id == "primary-movie"
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        Event::ArtworkFailed { item_id, kind: ArtworkKind::Backdrop, .. }
            if item_id == "primary-movie"
    )));
    let requests = server.requests();
    let count = |path: &str| {
        requests
            .iter()
            .filter(|request| request.path() == path)
            .count()
    };
    assert_eq!(count("/Items/thumb-movie/Images/Thumb/0"), 1);
    assert_eq!(count("/Items/thumb-movie/Images/Backdrop/0"), 0);
    assert_eq!(count("/Items/thumb-movie/Images/Primary"), 0);
    assert_eq!(count("/Items/fallback-movie/Images/Thumb/0"), 1);
    assert_eq!(count("/Items/fallback-movie/Images/Backdrop/0"), 1);
    assert_eq!(count("/Items/fallback-movie/Images/Primary"), 0);
    assert_eq!(count("/Items/primary-movie/Images/Thumb/0"), 1);
    assert_eq!(count("/Items/primary-movie/Images/Backdrop/0"), 1);
    assert_eq!(count("/Items/primary-movie/Images/Primary"), 1);
    assert!(
        requests
            .iter()
            .all(|request| !request.path().starts_with("/Items/no-art-movie/")),
        "DTO tags absent must not queue unconditional 404 requests"
    );
    assert_eq!(count("/Items/ep-season-new/Images/Thumb/0"), 1);
    assert_eq!(count("/Items/season-thumb/Images/Thumb/0"), 0);
    assert_eq!(count("/Items/season-thumb/Images/Primary"), 0);
    assert_eq!(count("/Items/real-backdrop-movie/Images/Backdrop/0"), 1);
    assert_eq!(count("/Items/real-backdrop-movie/Images/Thumb/0"), 0);
    assert_eq!(count("/Items/real-backdrop-movie/Images/Primary"), 0);
    let request_index = |path: &str| {
        requests
            .iter()
            .position(|request| request.path() == path)
            .unwrap_or_else(|| panic!("missing request {path}"))
    };
    assert!(
        request_index("/Items/primary-movie/Images/Thumb/0")
            < request_index("/Items/primary-movie/Images/Backdrop/0")
            && request_index("/Items/primary-movie/Images/Backdrop/0")
                < request_index("/Items/primary-movie/Images/Primary")
    );
    assert_eq!(
        requests
            .iter()
            .find(|request| request.path() == "/Items/primary-movie/Images/Primary")
            .unwrap()
            .target,
        "/Items/primary-movie/Images/Primary?maxWidth=640&quality=80"
    );
    let snapshot = CacheStore::new(&fixture.preferences)
        .load(&CacheKey {
            server_url: url.into(),
            account_id: "user-home-art".into(),
        })
        .unwrap()
        .unwrap();
    let cached = |id: &str| {
        snapshot
            .items
            .iter()
            .find(|item| item.id == id)
            .unwrap_or_else(|| panic!("missing cached {id}"))
    };
    assert!(cached("thumb-movie").has_thumb);
    assert!(!cached("no-art-movie").has_thumb);
    assert!(!cached("no-art-movie").has_backdrop);
    assert!(!cached("no-art-movie").has_primary);
    assert!(cached("real-backdrop-movie").has_backdrop);
    assert_eq!(
        cached("real-backdrop-movie").card_backdrop_id.as_deref(),
        Some("real-backdrop-movie")
    );
    assert!(cached("season-thumb").has_thumb);
    assert_eq!(
        cached("season-thumb").reference_id.as_deref(),
        Some("ep-season-new")
    );
}

#[test]
fn season_home_art_fallback_uses_resolved_backdrop_owner_and_poster_urls() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let responder_png = png.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-season-art", "Art", "tok-season-art", "server-1"),
        ),
        "/Items" => MockResponse::json(
            200,
            json!({
                "Items": [{
                    "Id": "ep-season-fb",
                    "Name": "Season Episode",
                    "Type": "Episode",
                    "SeriesName": "Fallback Show",
                    "SeriesId": "series-fallback",
                    "SeasonId": "season-fallback",
                    "ParentIndexNumber": 1,
                    "IndexNumber": 2,
                    "ParentBackdropItemId": "series-backdrop-owner",
                    "ParentBackdropImageTags": ["parent-backdrop"],
                    "ImageTags": { "Primary": "poster", "Thumb": "thumb" }
                }],
                "TotalRecordCount": 1
            }),
        ),
        "/Items/ep-season-fb/Images/Thumb/0" => MockResponse::empty(500),
        "/Items/series-backdrop-owner/Images/Backdrop/0" => MockResponse::empty(404),
        "/Items/season-fallback/Images/Primary" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: responder_png.clone(),
        },
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    server.clear_requests();
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [false, false, true],
        refresh: false,
    });
    let events = wait_events(&service, Duration::from_secs(5), |events| {
        events.iter().any(|event| {
            matches!(
                event,
                Event::ArtworkReady { item_id, kind: ArtworkKind::Primary, .. }
                    if item_id == "season-fallback"
            )
        })
    });
    assert!(events.iter().any(|event| matches!(
        event,
        Event::ArtworkFailed { item_id, kind: ArtworkKind::Thumb, .. }
            if item_id == "ep-season-fb"
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        Event::ArtworkFailed { item_id, kind: ArtworkKind::Backdrop, .. }
            if item_id == "series-backdrop-owner"
    )));
    let requests: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.path() != "/Items")
        .collect();
    let paths: Vec<_> = requests.iter().map(|request| request.path()).collect();
    assert_eq!(
        paths,
        vec![
            "/Items/ep-season-fb/Images/Thumb/0",
            "/Items/series-backdrop-owner/Images/Backdrop/0",
            "/Items/season-fallback/Images/Primary",
        ]
    );
    assert_eq!(
        requests[0].target,
        "/Items/ep-season-fb/Images/Thumb/0?maxWidth=640&quality=80"
    );
    assert_eq!(
        requests[1].target,
        "/Items/series-backdrop-owner/Images/Backdrop/0?maxWidth=1920&quality=80"
    );
    assert_eq!(
        requests[2].target,
        "/Items/season-fallback/Images/Primary?maxWidth=640&quality=80"
    );
    assert!(
        requests
            .iter()
            .all(|request| request.path() != "/Items/ep-season-fb/Images/Backdrop/0"),
        "a grouped season must never request Backdrop from the newest episode ID"
    );
}

#[test]
fn artwork_fetch_saves_decodes_limits_dedups_and_signout_clears() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let big = vec![0u8; 8 * 1024 * 1024 + 1];
    let responder_png = png.clone();
    let responder_big = big.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-art", "Art", "tok-art", "server-1"),
        ),
        "/Items/backdrop-1/Images/Backdrop/0" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: responder_png.clone(),
        },
        "/Items/bad-type/Images/Backdrop/0" => MockResponse {
            status: 200,
            content_type: Some("application/octet-stream"),
            body: responder_png.clone(),
        },
        "/Items/bad-image/Images/Backdrop/0" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: b"not an image".to_vec(),
        },
        "/Items/big/Images/Backdrop/0" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: responder_big.clone(),
        },
        "/Sessions/Logout" => MockResponse::empty(204),
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    server.clear_requests();
    service.send(Command::FetchArtwork {
        generation: 1,
        item_id: "backdrop-1".into(),
        kind: ArtworkKind::Backdrop,
    });
    let ready = recv(&service, Duration::from_secs(3));
    let Event::ArtworkReady {
        generation: 1,
        item_id,
        kind: ArtworkKind::Backdrop,
        path,
    } = ready
    else {
        panic!("unexpected artwork event: {ready:?}");
    };
    assert_eq!(item_id, "backdrop-1");
    let path = std::path::PathBuf::from(path);
    assert!(path.exists());
    assert!(path.starts_with(fixture.dir.join("jellyfin-artwork")));
    assert!(image::open(&path).is_ok());
    let request = server
        .requests()
        .into_iter()
        .find(|request| request.path() == "/Items/backdrop-1/Images/Backdrop/0")
        .expect("backdrop request");
    assert_eq!(request.method, "GET");
    assert_eq!(
        request.target,
        "/Items/backdrop-1/Images/Backdrop/0?maxWidth=1920&quality=80"
    );
    assert_eq!(
        request.header("authorization"),
        Some(library_auth_header(&fixture.preferences, "tok-art").as_str())
    );

    service.send(Command::FetchArtwork {
        generation: 1,
        item_id: "backdrop-1".into(),
        kind: ArtworkKind::Backdrop,
    });
    assert_no_event(&service, Duration::from_millis(80));
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|request| request.path() == "/Items/backdrop-1/Images/Backdrop/0")
            .count(),
        1
    );

    for item_id in ["bad-type", "bad-image", "big"] {
        service.send(Command::FetchArtwork {
            generation: 1,
            item_id: item_id.into(),
            kind: ArtworkKind::Backdrop,
        });
        let event = recv(&service, Duration::from_secs(4));
        let Event::ArtworkFailed {
            generation: 1,
            item_id: failed_id,
            kind: ArtworkKind::Backdrop,
        } = event
        else {
            panic!("unexpected artwork failure for {item_id}: {event:?}");
        };
        assert_eq!(failed_id, item_id);
        assert!(
            ArtworkStore::new(&fixture.preferences)
                .existing_path(url, "user-art", item_id, ArtworkKind::Backdrop)
                .is_none()
        );
    }

    service.send(Command::SignOut { generation: 2 });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::SignedOut {
            generation: 2,
            cache_stale: false
        }
    );
    assert!(!path.exists());
    let directory = fixture.dir.join("jellyfin-artwork");
    assert!(!directory.exists() || fs::read_dir(&directory).unwrap().next().is_none());
}

#[test]
fn cancelled_artwork_discard_keeps_a_published_path() {
    let fixture = Fixture::new();
    let store = ArtworkStore::new(&fixture.preferences);
    let png = png_bytes(4, 4);
    let (path, identity, _) = store
        .save_image(
            "https://jellyfin.example",
            "user-1",
            "published",
            ArtworkKind::Primary,
            &png,
        )
        .unwrap();
    assert_eq!(
        store.existing_path(
            "https://jellyfin.example",
            "user-1",
            "published",
            ArtworkKind::Primary,
        ),
        Some(path.clone())
    );
    store.discard_unpublished(&path, identity);
    assert!(
        path.is_file(),
        "a cancelled download must not unlink a path published by the next refresh"
    );
    let error = store
        .save_image_if_current(
            "https://jellyfin.example",
            "user-1",
            "cancelled",
            ArtworkKind::Primary,
            &png,
            || false,
        )
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Cancelled);
    assert!(
        store
            .existing_path(
                "https://jellyfin.example",
                "user-1",
                "cancelled",
                ArtworkKind::Primary,
            )
            .is_none()
    );
}

#[test]
fn artwork_cancel_discards_in_flight_request_without_emit_or_file() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let release_responder = release.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-c", "Cancel", "tok-cancel", "server-1"),
        ),
        "/Items/blocked/Images/Primary" => {
            let (lock, condvar) = &*release_responder;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = condvar.wait(released).unwrap();
            }
            MockResponse {
                status: 200,
                content_type: Some("image/png"),
                body: png.clone(),
            }
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchArtwork {
        generation: 1,
        item_id: "blocked".into(),
        kind: ArtworkKind::Primary,
    });
    assert!(
        server
            .wait_for_request(
                "GET",
                "/Items/blocked/Images/Primary",
                Duration::from_secs(2)
            )
            .is_some(),
        "artwork request should start"
    );
    service.send(Command::CancelAuth { generation: 2 });
    assert_eq!(
        recv(&service, Duration::from_secs(2)),
        Event::AuthCancelled { generation: 2 }
    );
    {
        let (lock, condvar) = &*release;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }
    assert_no_event(&service, Duration::from_millis(150));
    assert!(
        ArtworkStore::new(&fixture.preferences)
            .existing_path(url, "user-c", "blocked", ArtworkKind::Primary)
            .is_none()
    );
}

#[test]
fn restore_probe_account_change_updates_stored_credentials() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/Users/Me" => MockResponse::json(
            200,
            json!({"Id": "new-account", "Name": "New Name", "ServerId": "server-1"}),
        ),
        _ => MockResponse::empty(404),
    });
    let url = "https://jellyfin.example";
    credentials::save(
        &credentials_path(&fixture.preferences),
        url,
        Some("server-1"),
        "old-account",
        "device-1",
        "tok-stable",
    )
    .unwrap();
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    service.send(Command::RestoreSession { generation: 1 });
    assert!(matches!(
        recv(&service, Duration::from_secs(3)),
        Event::SessionRestored {
            generation: 1,
            result: Ok(Some(restored))
        } if restored.account_id == "new-account"
    ));
    let stored = credentials::load(&credentials_path(&fixture.preferences))
        .unwrap()
        .unwrap();
    assert_eq!(stored.account_id, "new-account");
    assert_eq!(stored.device_id, "device-1");
    assert_eq!(stored.access_token.expose(), "tok-stable");
}

#[test]
fn first_page_refresh_keeps_cached_tail_items() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-1", "Alice", "tok-tail", "server-1"),
        ),
        "/Items" => {
            let start = if request.target.contains("StartIndex=12") {
                12
            } else {
                0
            };
            let items: Vec<Value> = (start..(start + 12).min(20))
                .map(|index| {
                    json!({
                        "Id": format!("item-{index}"),
                        "Name": format!("Item {index}"),
                        "Type": "Movie",
                        "RunTimeTicks": 36_000_000_000_i64
                    })
                })
                .collect();
            MockResponse::json(200, json!({"Items": items, "TotalRecordCount": 20}))
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [false, false, true],
        refresh: false,
    });
    wait_events(&service, Duration::from_secs(4), |events| {
        events
            .iter()
            .any(|event| matches!(event, Event::RowLoaded { generation: 1, .. }))
    });
    service.send(Command::LoadRowPage {
        generation: 1,
        row: JellyfinHomeRow::RecentlyAdded,
        offset: 12,
    });
    wait_events(&service, Duration::from_secs(4), |events| {
        events.iter().any(|event| {
            matches!(
                event,
                Event::RowLoaded {
                    generation: 1,
                    append: true,
                    ..
                }
            )
        })
    });
    let key = CacheKey {
        server_url: url.into(),
        account_id: "user-1".into(),
    };
    assert_eq!(
        CacheStore::new(&fixture.preferences)
            .load(&key)
            .unwrap()
            .unwrap()
            .items
            .len(),
        20
    );
    // A new generation reloads the cached 20, then the network refresh returns
    // only page one; saving must retain the cached tail beyond page one.
    service.send(Command::FetchLibrary {
        generation: 2,
        rows: [false, false, true],
        refresh: true,
    });
    wait_events(&service, Duration::from_secs(4), |events| {
        events
            .iter()
            .any(|event| matches!(event, Event::RowLoaded { generation: 2, .. }))
    });
    assert_eq!(
        CacheStore::new(&fixture.preferences)
            .load(&key)
            .unwrap()
            .unwrap()
            .items
            .len(),
        20
    );
}

#[test]
fn first_page_refresh_discards_cached_tail_when_server_has_no_more_pages() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-1", "Alice", "tok-tail-empty", "server-1"),
        ),
        "/Items" => {
            let start = if request.target.contains("StartIndex=12") {
                12
            } else {
                0
            };
            let items: Vec<Value> = (start..(start + 12).min(20))
                .map(|index| {
                    json!({
                        "Id": format!("item-{index}"),
                        "Name": format!("Item {index}"),
                        "Type": "Movie",
                        "RunTimeTicks": 36_000_000_000_i64
                    })
                })
                .collect();
            MockResponse::json(200, json!({"Items": items, "TotalRecordCount": 20}))
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [false, false, true],
        refresh: false,
    });
    wait_events(&service, Duration::from_secs(4), |events| {
        events
            .iter()
            .any(|event| matches!(event, Event::RowLoaded { generation: 1, .. }))
    });
    service.send(Command::LoadRowPage {
        generation: 1,
        row: JellyfinHomeRow::RecentlyAdded,
        offset: 12,
    });
    wait_events(&service, Duration::from_secs(4), |events| {
        events.iter().any(|event| {
            matches!(
                event,
                Event::RowLoaded {
                    generation: 1,
                    append: true,
                    ..
                }
            )
        })
    });
    let key = CacheKey {
        server_url: url.into(),
        account_id: "user-1".into(),
    };
    assert_eq!(
        CacheStore::new(&fixture.preferences)
            .load(&key)
            .unwrap()
            .unwrap()
            .items
            .len(),
        20
    );
    server.respond(|request| match request.path() {
        "/Items" => MockResponse::json(200, json!({"Items": [], "TotalRecordCount": 0})),
        _ => MockResponse::empty(404),
    });
    service.send(Command::FetchLibrary {
        generation: 2,
        rows: [false, false, true],
        refresh: true,
    });
    wait_events(&service, Duration::from_secs(4), |events| {
        events
            .iter()
            .any(|event| matches!(event, Event::RowLoaded { generation: 2, .. }))
    });
    assert_eq!(
        CacheStore::new(&fixture.preferences)
            .load(&key)
            .unwrap()
            .map_or(0, |snapshot| snapshot.items.len()),
        0,
        "removed titles must not survive in the offline cache tail"
    );
}

#[test]
fn empty_normalized_row_page_advances_to_next_server_page() {
    let fixture = Fixture::new();
    let server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-1", "Alice", "tok-skip-empty", "server-1"),
        ),
        "/Users/user-1/Items/Resume" => {
            if request.target.contains("StartIndex=12") {
                MockResponse::json(
                    200,
                    json!({
                        "Items": [{
                            "Id": "movie-page2",
                            "Name": "Page Two",
                            "Type": "Movie",
                            "RunTimeTicks": 3_600_i64 * 10_000_000,
                            "UserData": { "PlaybackPositionTicks": 600_i64 * 10_000_000 }
                        }],
                        "TotalRecordCount": 24
                    }),
                )
            } else {
                let items: Vec<Value> = (0..12)
                    .map(|index| {
                        json!({
                            "Id": format!("audio-{index}"),
                            "Name": format!("Track {index}"),
                            "Type": "Audio"
                        })
                    })
                    .collect();
                MockResponse::json(200, json!({"Items": items, "TotalRecordCount": 24}))
            }
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [true, false, false],
        refresh: false,
    });
    let events = wait_events(&service, Duration::from_secs(4), |events| {
        events.iter().any(|event| {
            matches!(
                event,
                Event::RowLoaded {
                    generation: 1,
                    row: JellyfinHomeRow::ContinueWatching,
                    items,
                    append: false,
                    ..
                } if items.iter().any(|item| item.id == "movie-page2")
            )
        })
    });
    assert!(events.iter().any(|event| matches!(
        event,
        Event::RowLoaded {
            generation: 1,
            row: JellyfinHomeRow::ContinueWatching,
            items,
            append: false,
            ..
        } if items.len() == 1 && items[0].id == "movie-page2"
    )));
    let requests: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.path() == "/Users/user-1/Items/Resume")
        .collect();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].target.contains("MediaTypes=Video"));
    assert!(requests[1].target.contains("StartIndex=12"));
}

#[test]
fn cache_version_four_rejects_old_and_round_trips_artwork_sources() {
    let fixture = Fixture::new();
    let store = CacheStore::new(&fixture.preferences);
    let key = CacheKey {
        server_url: "https://jellyfin.example".into(),
        account_id: "user-1".into(),
    };
    for version in [1, 2, 3] {
        let legacy = json!({
            "version": version,
            "server_url": key.server_url,
            "account_id": key.account_id,
            "items": [{
                "id": "season-body-1",
                "row": "recently_added",
                "kind": "episode",
                "title": "The Body",
                "subtitle": "S1 E2",
                "updated_at": 1
            }]
        });
        fs::write(cache_path(&fixture.preferences), legacy.to_string()).unwrap();
        assert!(
            store.load(&key).unwrap().is_none(),
            "cache version {version} must be invalidated by version 4"
        );
    }

    store
        .save(
            &key,
            &[CachedItem {
                id: "season-body-1".into(),
                row: "recently_added".into(),
                kind: "season".into(),
                title: "The Body Show".into(),
                subtitle: "S1".into(),
                metadata: "Drama".into(),
                description: String::new(),
                progress: None,
                missing_artwork: false,
                has_thumb: true,
                has_backdrop: true,
                has_primary: true,
                backdrop_id: Some("series-body".into()),
                thumb_id: Some("ep-newest".into()),
                card_backdrop_id: Some("series-parent".into()),
                reference_id: Some("ep-newest".into()),
                updated_at: 2,
            }],
        )
        .unwrap();
    let snapshot = store.load(&key).unwrap().unwrap();
    assert_eq!(snapshot.items.len(), 1);
    assert_eq!(snapshot.items[0].kind, "season");
    assert!(snapshot.items[0].has_thumb);
    assert!(snapshot.items[0].has_backdrop);
    assert!(snapshot.items[0].has_primary);
    assert_eq!(
        snapshot.items[0].backdrop_id.as_deref(),
        Some("series-body")
    );
    assert_eq!(snapshot.items[0].thumb_id.as_deref(), Some("ep-newest"));
    assert_eq!(
        snapshot.items[0].card_backdrop_id.as_deref(),
        Some("series-parent")
    );
    assert_eq!(snapshot.items[0].reference_id.as_deref(), Some("ep-newest"));
    let raw: Value =
        serde_json::from_slice(&fs::read(cache_path(&fixture.preferences)).unwrap()).unwrap();
    assert_eq!(raw["version"], 4);
}

#[test]
fn recently_added_append_dedups_split_season_and_advances_pages() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let responder_png = png.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-1", "Alice", "tok-season-pages", "server-1"),
        ),
        "/Items" => {
            let items = if request.target.contains("StartIndex=3") {
                json!([{
                    "Id": "ep-b1",
                    "Name": "Season B Episode",
                    "Type": "Episode",
                    "SeriesName": "Show B",
                    "SeriesId": "series-b",
                    "SeasonId": "season-b",
                    "ParentIndexNumber": 2,
                    "IndexNumber": 1,
                    "Genres": ["Drama"],
                    "ImageTags": { "Primary": "ep-b1-primary" }
                }])
            } else if request.target.contains("StartIndex=2") {
                json!([{
                    "Id": "ep-a-older",
                    "Name": "Older Episode",
                    "Type": "Episode",
                    "SeriesName": "Show A",
                    "SeriesId": "series-a",
                    "SeasonId": "season-a",
                    "ParentIndexNumber": 1,
                    "IndexNumber": 1,
                    "Genres": ["Comedy"],
                    "Overview": "Older overview must not replace the newest card."
                }])
            } else {
                json!([
                    {
                        "Id": "ep-a-newer",
                        "Name": "Newest Episode",
                        "Type": "Episode",
                        "SeriesName": "Show A",
                        "SeriesId": "series-a",
                        "SeasonId": "season-a",
                        "ParentIndexNumber": 1,
                        "IndexNumber": 2,
                        "Genres": ["Drama"],
                        "OfficialRating": "TV-MA",
                        "ImageTags": { "Primary": "ep-a-newer-primary" }
                    },
                    {
                        "Id": "movie-m1",
                        "Name": "Page Movie",
                        "Type": "Movie",
                        "ProductionYear": 2024
                    }
                ])
            };
            MockResponse::json(200, json!({"Items": items, "TotalRecordCount": 14}))
        }
        path if path.starts_with("/Items/") && path.contains("/Images/Primary") => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: responder_png.clone(),
        },
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [false, false, true],
        refresh: false,
    });
    let first = wait_events(&service, Duration::from_secs(5), |events| {
        events.iter().any(|event| {
            matches!(
                event,
                Event::RowLoaded {
                    generation: 1,
                    row: JellyfinHomeRow::RecentlyAdded,
                    append: false,
                    ..
                }
            )
        })
    });
    let page_one = first
        .iter()
        .find_map(|event| match event {
            Event::RowLoaded {
                items,
                total,
                next_offset,
                append: false,
                ..
            } => Some((items.clone(), *total, *next_offset)),
            _ => None,
        })
        .expect("first recently added page");
    assert_eq!(page_one.1, Some(14));
    assert_eq!(page_one.2, Some(2));
    assert_eq!(
        page_one
            .0
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        vec!["season-a", "movie-m1"]
    );
    let season_a = &page_one.0[0];
    assert_eq!(season_a.kind, crate::discovery::model::ContentKind::Season);
    assert_eq!(season_a.title, "Show A");
    assert_eq!(season_a.subtitle, "S1");
    assert_eq!(
        season_a.reference,
        crate::discovery::model::ContentRef::Jellyfin("ep-a-newer".into())
    );
    assert_eq!(season_a.backdrop_id.as_deref(), Some("series-a"));
    assert!(
        server
            .wait_for_request(
                "GET",
                "/Items/season-a/Images/Primary",
                Duration::from_secs(2)
            )
            .is_some(),
        "grouped season card auto-fetches Primary by its season card ID"
    );
    assert!(
        !server
            .requests()
            .iter()
            .any(|request| request.path() == "/Items/ep-a-newer/Images/Primary")
    );

    let key = CacheKey {
        server_url: url.into(),
        account_id: "user-1".into(),
    };
    let cached_ids = || -> Vec<String> {
        CacheStore::new(&fixture.preferences)
            .load(&key)
            .unwrap()
            .unwrap()
            .items
            .into_iter()
            .map(|item| item.id)
            .collect()
    };
    assert_eq!(cached_ids(), vec!["season-a", "movie-m1"]);

    service.send(Command::LoadRowPage {
        generation: 1,
        row: JellyfinHomeRow::RecentlyAdded,
        offset: 2,
    });
    let second = wait_events(&service, Duration::from_secs(5), |events| {
        events.iter().any(|event| {
            matches!(
                event,
                Event::RowLoaded {
                    generation: 1,
                    row: JellyfinHomeRow::RecentlyAdded,
                    append: true,
                    ..
                }
            )
        })
    });
    let page_two = second
        .iter()
        .find_map(|event| match event {
            Event::RowLoaded {
                total,
                next_offset,
                append: true,
                ..
            } => Some((*total, *next_offset)),
            _ => None,
        })
        .expect("second recently added page");
    assert_eq!(page_two, (Some(14), Some(3)));
    assert_eq!(
        cached_ids(),
        vec!["season-a", "movie-m1"],
        "a page collapsing to duplicate season cards must not duplicate stored cards"
    );

    service.send(Command::LoadRowPage {
        generation: 1,
        row: JellyfinHomeRow::RecentlyAdded,
        offset: 3,
    });
    let third = wait_events(&service, Duration::from_secs(5), |events| {
        events.iter().any(|event| {
            matches!(
                event,
                Event::RowLoaded {
                    generation: 1,
                    row: JellyfinHomeRow::RecentlyAdded,
                    append: true,
                    ..
                }
            )
        })
    });
    let page_three = third
        .iter()
        .find_map(|event| match event {
            Event::RowLoaded {
                total,
                next_offset,
                append: true,
                ..
            } => Some((*total, *next_offset)),
            _ => None,
        })
        .expect("third recently added page");
    assert_eq!(page_three, (Some(14), Some(4)));
    assert_eq!(cached_ids(), vec!["season-a", "movie-m1", "season-b"]);
}

#[test]
fn artwork_eviction_clears_requested_maps_so_item_can_refetch() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let png_a = png.clone();
    let png_b = png.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-e", "Evict", "tok-evict", "server-1"),
        ),
        "/Items/a/Images/Primary" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: png_a.clone(),
        },
        "/Items/b/Images/Primary" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: png_b.clone(),
        },
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchArtwork {
        generation: 1,
        item_id: "a".into(),
        kind: ArtworkKind::Primary,
    });
    let path_a = loop {
        if let Event::ArtworkReady { item_id, path, .. } = recv(&service, Duration::from_secs(4))
            && item_id == "a"
        {
            break PathBuf::from(path);
        }
    };
    let file = fs::OpenOptions::new().write(true).open(&path_a).unwrap();
    file.set_modified(std::time::SystemTime::now() - Duration::from_secs(60))
        .unwrap();
    let directory = fixture.dir.join("jellyfin-artwork");
    for index in 0..256 {
        fs::write(directory.join(format!("dummy-{index}.jpg")), &png).unwrap();
    }
    service.send(Command::FetchArtwork {
        generation: 1,
        item_id: "b".into(),
        kind: ArtworkKind::Primary,
    });
    let events = wait_events(&service, Duration::from_secs(5), |events| {
        events
            .iter()
            .any(|event| matches!(event, Event::ArtworkReady { item_id, .. } if item_id == "b"))
            && events
                .iter()
                .any(|event| matches!(event, Event::ArtworkEvicted { .. }))
    });
    assert!(events.iter().any(|event| matches!(
        event,
        Event::ArtworkEvicted { paths, .. }
            if paths.iter().any(|path| std::path::Path::new(path) == path_a.as_path())
    )));
    assert!(!path_a.exists());
    server.clear_requests();
    service.send(Command::FetchArtwork {
        generation: 1,
        item_id: "a".into(),
        kind: ArtworkKind::Primary,
    });
    let started = Instant::now();
    loop {
        let remaining = Duration::from_secs(4)
            .checked_sub(started.elapsed())
            .expect("refetched artwork should arrive");
        match recv(&service, remaining) {
            Event::ArtworkReady { item_id, .. } if item_id == "a" => break,
            Event::ArtworkEvicted { .. } => continue,
            event => panic!("unexpected refetch event: {event:?}"),
        }
    }
    assert!(path_a.exists());
    assert!(
        server
            .requests()
            .iter()
            .any(|request| request.path() == "/Items/a/Images/Primary")
    );
}

#[test]
fn deferred_eviction_keeps_a_path_rewritten_after_candidates_were_chosen() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let url = "https://jellyfin.example";
    let artwork = ArtworkStore::new(&fixture.preferences);
    let (path_a, _, _) = artwork
        .save_image(url, "user-e", "a", ArtworkKind::Primary, &png)
        .unwrap();
    let file = fs::OpenOptions::new().write(true).open(&path_a).unwrap();
    file.set_modified(std::time::SystemTime::now() - Duration::from_secs(60))
        .unwrap();
    let directory = fixture.dir.join("jellyfin-artwork");
    for index in 0..256 {
        fs::write(directory.join(format!("dummy-{index}.jpg")), &png).unwrap();
    }
    let (_, _, candidates) = artwork
        .save_image(url, "user-e", "b", ArtworkKind::Primary, &png)
        .unwrap();
    assert!(candidates.iter().any(|candidate| candidate.path == path_a));
    let (rewritten, _, _) = artwork
        .save_image(url, "user-e", "a", ArtworkKind::Primary, &png)
        .unwrap();
    assert_eq!(rewritten, path_a);
    let removed = artwork.remove_evicted(&candidates);
    assert!(
        removed.iter().all(|path| Path::new(path) != path_a),
        "a rewritten file must not be deleted using stale eviction metadata"
    );
    assert!(path_a.exists());
}

#[test]
fn cached_library_load_notifies_existing_backdrop_artwork() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let url = "https://jellyfin.example";
    CacheStore::new(&fixture.preferences)
        .save(
            &CacheKey {
                server_url: url.into(),
                account_id: "user-1".into(),
            },
            &[CachedItem {
                id: "cached-ep".into(),
                row: "next_up".into(),
                kind: "episode".into(),
                title: "Cached Episode".into(),
                subtitle: String::new(),
                metadata: String::new(),
                description: String::new(),
                progress: None,
                missing_artwork: false,
                has_thumb: false,
                has_backdrop: false,
                has_primary: false,
                backdrop_id: Some("series-cached".into()),
                thumb_id: None,
                card_backdrop_id: None,
                reference_id: None,
                updated_at: 1,
            }],
        )
        .unwrap();
    let server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-1", "Alice", "tok-cached-backdrop", "server-1"),
        ),
        "/Shows/NextUp" | "/Users/user-1/Items/Resume" | "/Items" => {
            MockResponse::json(200, json!({"Items": [], "TotalRecordCount": 0}))
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    let path = ArtworkStore::new(&fixture.preferences)
        .save_image(url, "user-1", "series-cached", ArtworkKind::Backdrop, &png)
        .unwrap()
        .0;
    server.clear_requests();
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [false, true, false],
        refresh: false,
    });
    let events = wait_events(&service, Duration::from_secs(4), |events| {
        events
            .iter()
            .any(|event| matches!(event, Event::ArtworkReady { generation: 1, item_id, kind: ArtworkKind::Backdrop, .. } if item_id == "series-cached"))
    });
    assert!(events.iter().any(|event| matches!(
        event,
        Event::LibraryLoaded { generation: 1, rows }
            if rows.iter().any(|row| row.row == JellyfinHomeRow::NextUp)
    )));
    let ready_path = events
        .iter()
        .find_map(|event| match event {
            Event::ArtworkReady {
                item_id,
                kind: ArtworkKind::Backdrop,
                path,
                ..
            } if item_id == "series-cached" => Some(PathBuf::from(path)),
            _ => None,
        })
        .expect("cached backdrop path notified");
    assert_eq!(ready_path, path);
    assert!(
        server
            .requests()
            .iter()
            .all(|request| !request.path().contains("/Images/Backdrop")),
        "cached backdrop must not trigger a worker round-trip"
    );
}

#[test]
fn cached_library_load_notifies_existing_thumb_and_home_backdrop_sources() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let url = "https://jellyfin.example";
    CacheStore::new(&fixture.preferences)
        .save(
            &CacheKey {
                server_url: url.into(),
                account_id: "user-1".into(),
            },
            &[CachedItem {
                id: "season-cache".into(),
                row: "recently_added".into(),
                kind: "season".into(),
                title: "Cached Season".into(),
                subtitle: "S1".into(),
                metadata: String::new(),
                description: String::new(),
                progress: None,
                missing_artwork: false,
                has_thumb: true,
                has_backdrop: true,
                has_primary: true,
                backdrop_id: Some("series-cache".into()),
                thumb_id: Some("ep-cache".into()),
                card_backdrop_id: Some("ep-cache".into()),
                reference_id: Some("ep-cache".into()),
                updated_at: 1,
            }],
        )
        .unwrap();
    let server = MockServer::new(|request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-1", "Alice", "tok-cached-thumb", "server-1"),
        ),
        "/Shows/NextUp" | "/Users/user-1/Items/Resume" | "/Items" => {
            MockResponse::json(200, json!({"Items": [], "TotalRecordCount": 0}))
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    let artwork = ArtworkStore::new(&fixture.preferences);
    for (item_id, kind) in [
        ("ep-cache", ArtworkKind::Thumb),
        ("ep-cache", ArtworkKind::Backdrop),
        ("series-cache", ArtworkKind::Backdrop),
        ("season-cache", ArtworkKind::Primary),
    ] {
        artwork
            .save_image(url, "user-1", item_id, kind, &png)
            .unwrap();
    }
    server.clear_requests();
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [false, false, true],
        refresh: false,
    });
    let events = wait_events(&service, Duration::from_secs(4), |events| {
        let ready = |id: &str, kind: ArtworkKind| {
            events.iter().any(|event| {
                matches!(
                    event,
                    Event::ArtworkReady { item_id, kind: event_kind, .. }
                        if item_id == id && *event_kind == kind
                )
            })
        };
        ready("ep-cache", ArtworkKind::Thumb)
            && ready("ep-cache", ArtworkKind::Backdrop)
            && ready("series-cache", ArtworkKind::Backdrop)
            && ready("season-cache", ArtworkKind::Primary)
    });
    assert!(events.iter().any(|event| matches!(
        event,
        Event::LibraryLoaded { rows, .. }
            if rows.iter().any(|row| row.items.iter().any(|item| {
                item.id == "season-cache"
                    && item.has_thumb
                    && item.has_backdrop
                    && item.has_primary
                    && item.thumb_source_id() == "ep-cache"
                    && item.home_backdrop_source_id() == "ep-cache"
                    && item.backdrop_source_id() == "series-cache"
            }))
    )));
    assert!(
        server
            .requests()
            .iter()
            .all(|request| !request.path().contains("/Images/")),
        "cache reload notification must not issue unconditional artwork requests"
    );
}

#[test]
fn preview_superseding_drops_stale_queued_jobs_and_ignores_stale_results() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let release_responder = release.clone();
    let server_png = png.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-p", "Preview", "tok-preview", "server-1"),
        ),
        "/Items/preview-a/Images/Backdrop/0" => {
            let (lock, condvar) = &*release_responder;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = condvar.wait(released).unwrap();
            }
            MockResponse {
                status: 200,
                content_type: Some("image/png"),
                body: server_png.clone(),
            }
        }
        path if path.starts_with("/Items/preview-") && path.contains("/Images/Backdrop/0") => {
            MockResponse {
                status: 200,
                content_type: Some("image/png"),
                body: server_png.clone(),
            }
        }
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchArtworkPreview {
        generation: 1,
        item_id: "preview-a".into(),
    });
    assert!(
        server
            .wait_for_request(
                "GET",
                "/Items/preview-a/Images/Backdrop/0",
                Duration::from_secs(2)
            )
            .is_some(),
        "first preview request should start"
    );
    service.send(Command::FetchArtworkPreview {
        generation: 1,
        item_id: "preview-b".into(),
    });
    service.send(Command::FetchArtworkPreview {
        generation: 1,
        item_id: "preview-c".into(),
    });
    service.send(Command::FetchArtworkPreview {
        generation: 1,
        item_id: "preview-d".into(),
    });
    let early = wait_events(&service, Duration::from_secs(2), |events| {
        events.iter().any(|event| {
            matches!(
                event,
                Event::ArtworkFailed { item_id, .. } if item_id == "preview-c"
            )
        })
    });
    {
        let (lock, condvar) = &*release;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }
    let events = wait_events(&service, Duration::from_secs(5), |events| {
        events
            .iter()
            .filter(|event| matches!(event, Event::ArtworkReady { .. }))
            .count()
            >= 3
            && events.iter().any(|event| {
                matches!(
                    event,
                    Event::ArtworkReady { item_id, .. } if item_id == "preview-d"
                )
            })
    });
    let all: Vec<Event> = early.into_iter().chain(events).collect();
    for item_id in ["preview-a", "preview-b", "preview-d"] {
        assert!(
            all.iter().any(|event| matches!(
                event,
                Event::ArtworkReady { item_id: ready, .. } if ready == item_id
            )),
            "active preview success is published even if superseded: {all:?}"
        );
    }
    assert!(!all.iter().any(|event| matches!(
        event,
        Event::ArtworkReady { item_id, .. } if item_id == "preview-c"
    )));
    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.path() != "/Items/preview-c/Images/Backdrop/0"),
        "queued stale preview must be dropped before fetching"
    );
}

#[test]
fn preview_artwork_preempts_queued_bulk_primary_jobs() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let release_responder = release.clone();
    let server_png = png.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-q", "Queue", "tok-queue", "server-1"),
        ),
        "/Users/user-q/Items/Resume" => {
            let items: Vec<_> = (0..6)
                .map(|index| {
                    json!({
                        "Id": format!("bulk-{index}"),
                        "Name": format!("Bulk {index}"),
                        "Type": "Movie",
                        "RunTimeTicks": 3_600_i64 * 10_000_000,
                        "ImageTags": { "Primary": format!("tag-{index}") },
                        "UserData": { "PlaybackPositionTicks": 1_800_i64 * 10_000_000 }
                    })
                })
                .collect();
            MockResponse::json(200, json!({"Items": items, "TotalRecordCount": 6}))
        }
        "/Items/bulk-0/Images/Primary" => {
            let (lock, condvar) = &*release_responder;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = condvar.wait(released).unwrap();
            }
            MockResponse {
                status: 200,
                content_type: Some("image/png"),
                body: server_png.clone(),
            }
        }
        path if path.starts_with("/Items/") && path.contains("/Images/") => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: server_png.clone(),
        },
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [true, false, false],
        refresh: false,
    });
    assert!(
        server
            .wait_for_request(
                "GET",
                "/Items/bulk-0/Images/Primary",
                Duration::from_secs(2)
            )
            .is_some(),
        "first bulk job should hold the single bulk slot"
    );
    service.send(Command::FetchArtworkPreview {
        generation: 1,
        item_id: "preview-1".into(),
    });
    assert!(
        server
            .wait_for_request(
                "GET",
                "/Items/preview-1/Images/Backdrop/0",
                Duration::from_secs(2)
            )
            .is_some(),
        "interactive preview request should start while bulk-0 is blocked"
    );
    {
        let (lock, condvar) = &*release;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }
    let events = wait_events(&service, Duration::from_secs(5), |events| {
        events
            .iter()
            .filter(|event| matches!(event, Event::ArtworkReady { .. }))
            .count()
            >= 7
    });
    for ready in ["bulk-0", "preview-1", "bulk-1"] {
        assert!(
            events.iter().any(|event| matches!(
                event,
                Event::ArtworkReady { item_id, .. } if item_id == ready
            )),
            "missing ready event for {ready}: {events:?}"
        );
    }
    let requests: Vec<_> = server.requests();
    let path_index = |needle: &str| {
        requests
            .iter()
            .position(|request| request.path() == needle)
            .unwrap_or_else(|| panic!("missing request {needle}"))
    };
    assert!(
        path_index("/Items/preview-1/Images/Backdrop/0")
            < path_index("/Items/bulk-1/Images/Primary"),
        "interactive preview request must start before queued bulk jobs"
    );
}

#[test]
fn interactive_primary_artwork_preempts_queued_bulk_primary_jobs() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let release_responder = release.clone();
    let server_png = png.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-r", "Priority", "tok-priority", "server-1"),
        ),
        "/Users/user-r/Items/Resume" => {
            let items: Vec<_> = (0..5)
                .map(|index| {
                    json!({
                        "Id": format!("bulk-{index}"),
                        "Name": format!("Bulk {index}"),
                        "Type": "Movie",
                        "RunTimeTicks": 3_600_i64 * 10_000_000,
                        "ImageTags": { "Primary": format!("tag-{index}") },
                        "UserData": { "PlaybackPositionTicks": 1_800_i64 * 10_000_000 }
                    })
                })
                .collect();
            MockResponse::json(200, json!({"Items": items, "TotalRecordCount": 5}))
        }
        "/Items/bulk-0/Images/Primary" => {
            let (lock, condvar) = &*release_responder;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = condvar.wait(released).unwrap();
            }
            MockResponse {
                status: 200,
                content_type: Some("image/png"),
                body: server_png.clone(),
            }
        }
        path if path.starts_with("/Items/") && path.contains("/Images/") => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: server_png.clone(),
        },
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchLibrary {
        generation: 1,
        rows: [true, false, false],
        refresh: false,
    });
    assert!(
        server
            .wait_for_request(
                "GET",
                "/Items/bulk-0/Images/Primary",
                Duration::from_secs(2)
            )
            .is_some(),
        "bulk prefetch should hold the reserved bulk slot"
    );
    service.send(Command::FetchArtwork {
        generation: 1,
        item_id: "interactive-primary".into(),
        kind: ArtworkKind::Primary,
    });
    assert!(
        server
            .wait_for_request(
                "GET",
                "/Items/interactive-primary/Images/Primary",
                Duration::from_secs(2)
            )
            .is_some(),
        "interactive primary request should start while bulk-0 is blocked"
    );
    {
        let (lock, condvar) = &*release;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }
    let events = wait_events(&service, Duration::from_secs(5), |events| {
        events
            .iter()
            .filter(|event| matches!(event, Event::ArtworkReady { .. }))
            .count()
            >= 6
    });
    assert!(events.iter().any(|event| matches!(
        event,
        Event::ArtworkReady { item_id, .. } if item_id == "interactive-primary"
    )));
    let requests = server.requests();
    let path_index = |needle: &str| {
        requests
            .iter()
            .position(|request| request.path() == needle)
            .unwrap_or_else(|| panic!("missing request {needle}"))
    };
    assert!(
        path_index("/Items/interactive-primary/Images/Primary")
            < path_index("/Items/bulk-1/Images/Primary"),
        "activation/details Primary artwork must preempt queued bulk jobs"
    );
}

#[test]
fn active_preview_failure_notifies_and_refetch_recovers() {
    let fixture = Fixture::new();
    let png = png_bytes(4, 4);
    let attempts = Arc::new(AtomicUsize::new(0));
    let release = Arc::new((Mutex::new(false), Condvar::new()));
    let release_responder = release.clone();
    let attempts_responder = attempts.clone();
    let server_png = png.clone();
    let server = MockServer::new(move |request| match request.path() {
        "/Users/AuthenticateByName" => MockResponse::json(
            200,
            auth_result_value("user-s", "Failure", "tok-failure", "server-1"),
        ),
        "/Items/preview-fail/Images/Backdrop/0" => {
            if attempts_responder.fetch_add(1, Ordering::SeqCst) == 0 {
                if attempts_responder.load(Ordering::SeqCst) == 1 {
                    let (lock, condvar) = &*release_responder;
                    let mut released = lock.lock().unwrap();
                    while !*released {
                        released = condvar.wait(released).unwrap();
                    }
                }
                MockResponse::empty(500)
            } else {
                MockResponse {
                    status: 200,
                    content_type: Some("image/png"),
                    body: server_png.clone(),
                }
            }
        }
        "/Items/preview-b/Images/Backdrop/0" => MockResponse {
            status: 200,
            content_type: Some("image/png"),
            body: server_png.clone(),
        },
        _ => MockResponse::empty(404),
    });
    let service = Service::with_config(
        Client::new(&fixture.preferences, Some(&server.origin())).unwrap(),
        &fixture.preferences,
        fast_config(),
    );
    let url = "https://jellyfin.example";
    assert!(matches!(
        authenticate_by_password(&service, 1, url, "alice", "pw"),
        Event::Connected { generation: 1, .. }
    ));
    service.send(Command::FetchArtworkPreview {
        generation: 1,
        item_id: "preview-fail".into(),
    });
    assert!(
        server
            .wait_for_request(
                "GET",
                "/Items/preview-fail/Images/Backdrop/0",
                Duration::from_secs(2)
            )
            .is_some(),
        "first failing preview request should start"
    );
    service.send(Command::FetchArtworkPreview {
        generation: 1,
        item_id: "preview-b".into(),
    });
    {
        let (lock, condvar) = &*release;
        *lock.lock().unwrap() = true;
        condvar.notify_all();
    }
    let events = wait_events(&service, Duration::from_secs(5), |events| {
        events.iter().any(|event| {
            matches!(
                event,
                Event::ArtworkFailed { item_id, .. } if item_id == "preview-fail"
            )
        }) && events.iter().any(|event| {
            matches!(
                event,
                Event::ArtworkReady { item_id, .. } if item_id == "preview-b"
            )
        })
    });
    assert!(events.iter().any(|event| matches!(
        event,
        Event::ArtworkFailed { item_id, .. } if item_id == "preview-fail"
    )));
    service.send(Command::FetchArtworkPreview {
        generation: 1,
        item_id: "preview-fail".into(),
    });
    let retry = wait_events(&service, Duration::from_secs(5), |events| {
        events.iter().any(|event| {
            matches!(
                event,
                Event::ArtworkReady { item_id, .. } if item_id == "preview-fail"
            )
        })
    });
    assert!(retry.iter().any(|event| matches!(
        event,
        Event::ArtworkReady { item_id, .. } if item_id == "preview-fail"
    )));
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|request| request.path() == "/Items/preview-fail/Images/Backdrop/0")
            .count(),
        2
    );
}
