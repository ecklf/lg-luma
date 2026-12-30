use super::*;
use std::io::{Read, Write};

fn http_bytes(request: &str) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", PORT)).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).unwrap();
    let end = bytes.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = std::str::from_utf8(&bytes[..end]).unwrap().to_owned();
    let status = head[9..12].parse().unwrap();
    (status, head, bytes.split_off(end + 4))
}

fn http(request: &str) -> (u16, String, String) {
    let (status, head, body) = http_bytes(request);
    (status, head, String::from_utf8_lossy(&body).into_owned())
}

fn get_request(route: &str, cookie: &str) -> String {
    format!("GET {route} HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nCookie: {cookie}\r\n\r\n")
}

fn get(route: &str, cookie: &str) -> (u16, String, String) {
    http(&get_request(route, cookie))
}

fn post(route: &str, cookie: &str, body: &str) -> (u16, String, String) {
    let with_epoch;
    let body = if (route.ends_with("/playback") || route.ends_with("/home-rows"))
        && body.starts_with('{')
        && body.ends_with('}')
        && !body.contains("\"epoch\"")
    {
        with_epoch = format!(
            "{{\"epoch\":\"{}\",{}",
            crate::web_settings::content_epoch(),
            &body[1..]
        );
        with_epoch.as_str()
    } else {
        body
    };
    http(&format!(
        "POST {route} HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nOrigin: http://127.0.0.1:{PORT}\r\nCookie: {cookie}\r\nX-Luma-Request: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    ))
}

fn paired_guide(cookie: &str, lang: crate::i18n::Language) -> serde_json::Value {
    let (status, _, body) = get("/api/whats-new", cookie);
    assert_eq!(status, 200);
    let guide: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(guide["version"], crate::update::CURRENT);
    assert_eq!(guide["finishTitle"], lang.t("whatsNewFinishTitle"));
    let slides = guide["slides"].as_array().unwrap();
    assert_eq!(slides.len(), crate::whats_new::SLIDES.len());
    for (i, slide) in slides.iter().enumerate() {
        let tv = crate::whats_new::SLIDES[i].localized(lang);
        assert_eq!(slide["title"], tv.title);
        assert_eq!(slide["body"], serde_json::json!(tv.body));
        assert_eq!(slide["note"], serde_json::json!(tv.note));
        assert_eq!(slide["credit"], serde_json::json!(tv.credit));
        assert_eq!(slide["image"], format!("api/whats-new/{i}"));
    }
    assert_eq!(guide["replayHint"], slides.last().unwrap()["note"]);
    let lines = guide["replayLines"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(
        lines[0]["label"],
        format!(
            "{} › {} › {}",
            lang.t("settings"),
            lang.t("system"),
            lang.t("whatsNew")
        )
    );
    assert_eq!(lines[1]["label"], lang.t("whatsNewAutomatic"));
    guide
}

fn next_event(service: &Service) -> Event {
    let delivery = service
        .receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("web access event");
    service.accept(delivery).expect("authorized event").0
}

fn assert_no_content_secrets(body: &str) {
    let json: serde_json::Value = serde_json::from_str(body).unwrap();
    if let Some(content) = json.get("content") {
        let text = content.to_string();
        for forbidden in [
            "accountId",
            "account_id",
            "serverUrl",
            "server_url",
            "token",
            "password",
            "secret",
            "code",
            "credentials",
            "cache",
        ] {
            assert!(
                !text.contains(forbidden),
                "content leaked {forbidden}: {text}"
            );
        }
    }
    for forbidden in [
        "http://jellyfin.local",
        "demo-account",
        "test-token",
        "test-password",
    ] {
        assert!(!body.contains(forbidden), "body leaked {forbidden}: {body}");
    }
    assert!(!body.contains("\"serverUrl\""));
    assert!(!body.contains("\"server_url\""));
}

fn pairing(service: &Service) -> Pairing {
    loop {
        if let Event::Pairing(_, result) = next_event(service) {
            return result.unwrap();
        }
    }
}

#[test]
fn pin_digits_are_uniform_width() {
    for _ in 0..200 {
        let pin = new_pin().unwrap();
        assert_eq!(pin.len(), 6);
        assert!(pin.bytes().all(|byte| byte.is_ascii_digit()));
    }
}

#[test]
fn secrets_compare_by_content_and_length() {
    assert!(same(b"123456", b"123456"));
    assert!(!same(b"123456", b"123457"));
    assert!(!same(b"123456", b"12345"));
}

#[test]
fn cookie_must_match_a_stored_key_hash() {
    let mut devices = Shared {
        enabled: true,
        devices: vec![Device {
            verified: false,
            id: "abc".into(),
            name: "Phone".into(),
            hash: key_hash("secret"),
            paired: unix_now(),
            last_seen: 0,
            last_ip: None,
        }],
        ..Shared::default()
    };
    let request = |cookie: &str| Request {
        method: "GET".into(),
        target: "/".into(),
        headers: [("cookie".to_owned(), cookie.to_owned())].into(),
        length: 0,
    };
    assert!(device(&request("luma_device=abc.secret"), &devices).is_some());
    assert!(device(&request("other=1; luma_device=abc.secret"), &devices).is_some());
    assert!(device(&request("luma_device=abc.wrong"), &devices).is_none());
    assert!(device(&request("luma_device=xyz.secret"), &devices).is_none());
    assert!(device(&request("luma_device=abc"), &devices).is_none());
    // A request still arriving when web access is turned off is no longer trusted.
    devices.devices[0].paired = unix_now() - INACTIVITY;
    assert!(device(&request("luma_device=abc.secret"), &devices).is_none());
    devices.devices[0].last_seen = unix_now();
    assert!(device(&request("luma_device=abc.secret"), &devices).is_some());
    // A file cannot serve as a parent directory. Failure must not falsely report success.
    let invalid = std::env::current_exe().unwrap().join("devices.json");
    assert!(devices.revoke(&invalid, None, None).is_err());
    assert_eq!(devices.devices.len(), 1);
    assert!(!devices.devices_changed);
    devices.enabled = false;
    assert!(device(&request("luma_device=abc.secret"), &devices).is_none());
}

#[test]
fn one_address_cannot_take_every_connection() {
    let peers = Mutex::default();
    let phone: IpAddr = [192, 168, 1, 20].into();
    let laptop: IpAddr = [192, 168, 1, 21].into();
    for _ in 0..PEER_LIMIT {
        assert!(take_slot(&peers, phone));
    }
    assert!(!take_slot(&peers, phone));
    assert!(take_slot(&peers, laptop));
    give_slot(&peers, phone);
    assert!(take_slot(&peers, phone));
    const { assert!(PEER_LIMIT < CONNECTION_LIMIT) };
}

#[test]
fn an_older_settings_revision_never_replaces_a_newer_one() {
    let weather = crate::weather_service::Client::new(None).unwrap();
    let path = std::env::temp_dir().join(format!("luma-web-order-{}.json", std::process::id()));
    let mut service = Service::new(path, None, true, weather, None).unwrap();
    assert!(service.newer(2));
    assert!(!service.newer(1));
    assert!(!service.newer(2));
    assert!(service.newer(3));
}

/// The whole flow over loopback: pair with the PIN, change a setting, unpair.
#[test]
fn pairs_once_and_then_changes_settings() {
    let path = std::env::temp_dir().join(format!("luma-web-devices-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let weather = crate::weather_service::Client::new(None).unwrap();
    let prefs = std::path::Path::new("/media/internal/.com.ecklf.luma/preferences.json");
    let mut service = Service::new(path.clone(), Some(prefs), true, weather, None).unwrap();
    let settings = Settings::of(&crate::model::Preferences {
        web_access: true,
        ..Default::default()
    });
    let thumbnail = path.with_extension("jpg");
    std::fs::write(&thumbnail, b"jpeg").unwrap();
    let backgrounds = vec![crate::web_settings::Background {
        id: "dunes".into(),
        name: "Monument Valley".into(),
        thumbnail: thumbnail.clone(),
    }];
    let mut catalog = Catalog {
        assets_root: std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"),
        backgrounds,
        tv_remote_error: Some("wss://127.0.0.1:3001: connect/upgrade: test failure".into()),
        inputs: vec![crate::web_settings::WebInput {
            id: "com.webos.app.hdmi1".into(),
            port: "HDMI 1".into(),
            name: String::new(),
            mode: crate::model::InputMode::Auto,
            icon: String::new(),
            auto_icon: "hdmi".into(),
        }],
        ..Catalog::default()
    };
    catalog.content = crate::web_settings::Content {
        status: ContentStatus::Connected,
        server_name: "Media".into(),
        account_name: "Alex".into(),
        playback_app: String::new(),
        playback_missing: false,
        playback_apps: vec![
            crate::web_settings::ContentApp {
                id: "org.litefin.app".into(),
                name: "Litefin".into(),
                handoff: crate::discovery::playback::Handoff::Item,
            },
            crate::web_settings::ContentApp {
                id: "org.jellyfin.webos".into(),
                name: "Jellyfin for webOS".into(),
                handoff: crate::discovery::playback::Handoff::AppOnly,
            },
        ],
        home_rows: crate::model::JellyfinHomeRows::default(),
    };
    let initial_content = catalog.content.clone();

    service.sync(true, true, &settings, &catalog);
    let first = pairing(&service);
    assert!(first.session.url.ends_with(&format!("/#pin={}", first.pin)));

    // Mobile launchers can fetch metadata without the browser cookie. A shortcut
    // must reopen the plain address rather than replay the pairing fragment.
    let (status, headers, _) = get("/", "");
    assert_eq!(status, 200);
    assert!(headers.contains("manifest-src 'self'"));
    let (status, headers, body) = get("/manifest.webmanifest", "");
    assert_eq!(status, 200);
    assert!(headers.contains("application/manifest+json"));
    let manifest: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(manifest["start_url"], "/");
    for path in ["/icon-180.png", "/icon-192.png", "/icon-512.png"] {
        let (status, headers, _) = get(path, "");
        assert_eq!(status, 200);
        assert!(headers.contains("Content-Type: image/png"));
    }

    // Unpaired browsers are still asked to pair for settings.
    let (status, _, body) = get("/api/settings", "");
    assert_eq!(status, 401);
    assert!(body.contains("\"pair\":true"));
    assert!(!body.contains("preferences.json"));
    let (status, _, body) = get("/api/tv-status", "");
    assert_eq!(status, 401);
    assert!(!body.contains("test failure"));

    // Another site, a rebinding host name, and writes without the custom header are refused.
    let (status, _, _) = http(&format!(
        "GET /api/settings HTTP/1.1\r\nHost: evil.example:{PORT}\r\n\r\n"
    ));
    assert_eq!(status, 403);
    let (status, _, _) = http(&format!(
        "POST /api/pair HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"
    ));
    assert_eq!(status, 403);

    // Guessing is capped: after the fifth wrong PIN pairing locks, even for the right PIN, until
    // someone at the TV reopens the dialog.
    let wrong = if first.pin == "000000" {
        "111111"
    } else {
        "000000"
    };
    for _ in 0..PIN_ATTEMPTS {
        let (status, _, _) = post("/api/pair", "", &format!(r#"{{"pin":"{wrong}"}}"#));
        assert_eq!(status, 403);
    }
    loop {
        if let Event::Pairing(_, result) = next_event(&service) {
            assert_eq!(result.err().as_deref(), Some(LOCKED));
            break;
        }
    }
    let (status, _, _) = post("/api/pair", "", &format!(r#"{{"pin":"{}"}}"#, first.pin));
    assert_eq!(status, 409, "locked until the dialog is reopened");
    service.sync(true, false, &settings, &catalog);
    service.sync(true, true, &settings, &catalog);
    let first = pairing(&service);

    let (status, head, _) = post(
        "/api/pair",
        "",
        &format!(
            r#"{{"pin":"{} {}","name":"Test phone"}}"#,
            &first.pin[..3],
            &first.pin[3..]
        ),
    );
    assert_eq!(status, 200);
    let cookie = head
        .lines()
        .find_map(|line| line.strip_prefix("Set-Cookie: "))
        .unwrap();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
    let cookie = cookie.split(';').next().unwrap().to_owned();
    // The key itself is never stored, only its hash.
    let stored = std::fs::read_to_string(&path).unwrap();
    assert!(stored.contains("Test phone"));
    assert!(!stored.contains(cookie.split('.').nth(1).unwrap()));
    assert_eq!(service.devices().len(), 1);

    // A PIN pairs one device only.
    let (status, _, _) = post("/api/pair", "", &format!(r#"{{"pin":"{}"}}"#, first.pin));
    assert_eq!(status, 409);

    // Pairing is done; the page now works with the dialog closed.
    // Verify Service::sync propagates inputs_ready independently of input-list equality.
    let mut pending_catalog = Catalog {
        inputs: vec![],
        inputs_ready: false,
        ..catalog.clone()
    };
    service.sync(true, false, &settings, &pending_catalog);
    let (status, _, body) = get("/api/settings", &cookie);
    assert_eq!(status, 200);
    let reply: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(reply["inputsReady"], false);
    assert_eq!(reply["inputs"], serde_json::json!([]));

    pending_catalog.inputs_ready = true;
    service.sync(true, false, &settings, &pending_catalog);
    let (status, _, body) = get("/api/settings", &cookie);
    assert_eq!(status, 200);
    let reply: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(reply["inputsReady"], true);
    assert_eq!(reply["inputs"], serde_json::json!([]));

    let mut catalog = Catalog {
        inputs_ready: true,
        ..catalog
    };
    service.sync(true, false, &settings, &catalog);
    service.shared.lock().unwrap().devices = load_devices(&path);
    assert!(!service.devices()[0].verified);
    let (status, headers, body) = get("/api/settings", &cookie);
    assert!(headers.contains(&format!("Set-Cookie: {cookie}; Path=/; Max-Age=")));
    assert!(service.devices()[0].verified);
    assert!(!load_devices(&path)[0].verified);
    assert!(body.contains("test failure"));
    let settings_reply: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(settings_reply["inputsReady"], true);
    assert_eq!(settings_reply["inputs"].as_array().unwrap().len(), 1);
    let runtime = settings_reply["runtime"].as_str().unwrap();
    assert!(runtime.contains(env!("CARGO_PKG_VERSION")));
    assert!(runtime.contains(prefs.to_str().unwrap()));
    assert!(runtime.contains(std::env::current_exe().unwrap().to_str().unwrap()));
    let preview = serde_json::json!({
        "action": "preview",
        "source": {"code":include_str!("../skills/luma-widget/examples/forecast.lua"),"url":"https://mirror.invalid/forecast"},
        "sample":r#"{"daily":{"time":["Mon","Tue","Wed"],"temperature_2m_min":[1,2,3],"temperature_2m_max":[7,8,9]}}"#
    }).to_string();
    assert_eq!(post("/api/lua", "", &preview).0, 401);
    let connection = r#"{"action":"read","revision":"first"}"#;
    assert_eq!(post("/api/connection", "", connection).0, 401);
    // Nothing here approves a changed script. Only the TV can.
    let allow = r#"{"action":"allow","revision":"first"}"#;
    assert_eq!(post("/api/connection", &cookie, allow).0, 422);
    let (code, _, card) = post("/api/lua", &cookie, &preview);
    assert_eq!(code, 200);
    assert!(card.contains("1° – 7°"));
    {
        // Even when URLs and permissions exist, preview uses only supplied data,
        // never calls an action, and never returns the owner configuration.
        let (code, _, body) = post("/api/lua", &cookie, r#"{"action":"examples"}"#);
        assert_eq!(code, 200);
        let examples: serde_json::Value = serde_json::from_str(&body).unwrap();
        for (key, expected) in [
            ("lights", "living_room_off"),
            ("media", "Night Trains"),
            ("visitors", "1234"),
        ] {
            let sample = &examples[format!("{key}Sample")];
            let request = serde_json::json!({
                "action":"preview", "source":{
                    "code": examples[key], "url":"https://example.invalid/data",
                    "actions":{"living_room_off":{"method":"POST","url":"https://example.invalid/off"}}
                }, "sample":sample.to_string()
            });
            let (status, _, reply) = post("/api/lua", &cookie, &request.to_string());
            assert_eq!(status, 200, "{reply}");
            assert!(!reply.contains("example.invalid"));
            assert!(reply.contains(expected));
        }
        let connection = |code: &str| {
            let sample = examples["homeAssistantSample"].to_string();
            let source = serde_json::json!({"code":code});
            let request = serde_json::json!({"action":"preview","source":source,"sample":sample});
            post("/api/lua", &cookie, &request.to_string())
        };
        let code = examples["homeAssistant"].as_str().unwrap();
        let (status, _, reply) = connection(code);
        assert_eq!(status, 200, "{reply}");
        assert!(reply.contains("14.2 °C") && reply.contains(r#""connection":{"server":"lan"}"#));
        let (status, _, reply) = connection(&code.replace("\"/api/states/\"", "\"api/states/\""));
        assert_eq!(status, 422);
        assert!(reply.contains("path must start with /"));
        // Sample messages take the way real ones would, and nothing is ever connected to.
        let live = |sample: &str| {
            let code = include_str!("../skills/luma-widget/examples/zigbee2mqtt-lights.lua");
            let source = serde_json::json!({"code":code});
            let request = serde_json::json!({"action":"preview","source":source,"sample":sample});
            post("/api/lua", &cookie, &request.to_string())
        };
        let sample = include_str!("../skills/luma-widget/examples/zigbee2mqtt-lights.json");
        let (status, _, reply) = live(sample);
        assert_eq!(status, 200, "{reply}");
        assert!(
            reply.contains(r#""label":"living_room""#) && reply.contains(r#""protocol":"mqtt""#)
        );
        assert!(reply.contains(r#""state":"on""#));
        assert!(live("").2.contains(r#""state":"unknown""#));
        let (status, _, reply) = live(r#"{"living_room":"ON"}"#);
        assert_eq!(status, 422);
        assert!(reply.contains("messages"));
        let solar = serde_json::json!({
            "action":"preview", "source":{
                "code":examples["solarman"],
                "settings":r##"{"pricePerKwh":0.35,"currency":"GBP","barColor":"#60a5fa","chartStyle":"Curve"}"##
            }, "sample":include_str!("../skills/luma-widget/examples/solarman.json")
        });
        let (status, _, reply) = post("/api/lua", &cookie, &solar.to_string());
        assert_eq!(status, 200, "{reply}");
        let preview: serde_json::Value = serde_json::from_str(&reply).unwrap();
        assert!(preview["rows"][0]["history"]["months"].is_array());
        assert!(preview["manifest"]["connection"]["login"].is_object());
        assert_eq!(preview["rows"][0]["history"]["title"], "Solarman");
        assert_eq!(preview["manifest"]["settings"][0]["default"], 0.28);
        assert_eq!(preview["manifest"]["settings"][1]["default"], "EUR");
        assert_eq!(preview["manifest"]["settings"][2]["type"], "color");
        assert_eq!(preview["manifest"]["settings"][2]["default"], "#FFFFFF");
        assert_eq!(preview["manifest"]["settings"][3]["default"], "Bars");
        assert_eq!(preview["rows"][0]["history"]["style"], "curve");
        assert_eq!(preview["rows"][0]["history"]["color"], "#60a5fa");
        assert_eq!(
            preview["rows"][0]["history"]["price"],
            serde_json::json!({"rate":0.35,"currency":"GBP"})
        );
        let inventory = serde_json::json!({
            "action":"preview", "source":{
                "code":"return {name='Apps',provider='apps',size={1,1},render=function(c) return ui.card{ui.number(#c.data.apps)} end}", "inventory":true
            }, "sample":r#"{"apps":[]}"#
        });
        let (status, _, preview) = post("/api/lua", &cookie, &inventory.to_string());
        assert_eq!(status, 200);
        assert!(preview.contains(r#""headline":"0""#));
    }
    {
        let state = crate::state::State::new(crate::model::Preferences {
            greeting_name: "Mira".into(),
            ..Default::default()
        });
        service.shared.lock().unwrap().catalog.widgets =
            crate::web_settings::WebWidget::all(&state.preferences);
        let (status, _, body) = post(
            "/api/lua",
            &cookie,
            r#"{"action":"export","widget":"weather_forecast"}"#,
        );
        assert_eq!(status, 200);
        assert!(body.contains("Weather Forecast"));
        let (status, _, body) = post(
            "/api/lua",
            &cookie,
            r#"{"action":"export","widget":"greeting"}"#,
        );
        assert_eq!(status, 200);
        assert!(!body.contains("Mira"));
        let export: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(export.as_object().unwrap().len(), 1);
        let code = export["code"].as_str().unwrap().replace(
            "ctx.format.date()",
            r#"ctx.format.isoDate() .. " " .. ctx.format.monthDay() .. " " .. ctx.locale.language .. " " .. ctx.feeds.calendar.name_day"#,
        );
        let preview = serde_json::json!({
            "action":"preview",
            "source":{"code":code,"feeds":{"calendar":{"url":"https://example.invalid/calendar"}}},
            "sample":r#"{"feeds":{"calendar":{"name_day":"Štěpán"}}}"#
        });
        let cookie = cookie.clone();
        let browser = thread::spawn(move || post("/api/lua", &cookie, &preview.to_string()));
        let (manifest, reply) = loop {
            if let Event::LuaSnapshot(manifest, reply) = next_event(&service) {
                break (manifest, reply);
            }
        };
        assert!(
            reply
                .send(crate::widgets::Snapshot::for_script(&state, &manifest))
                .is_ok()
        );
        let (status, _, card) = browser.join().unwrap();
        assert_eq!(status, 200);
        assert!(card.contains("Mira"));
        assert!(card.contains("Štěpán"));
        service.shared.lock().unwrap().catalog.widgets.clear();
    }
    let (tv_status, _, tv_body) = get("/api/tv-status", &cookie);
    assert_eq!(tv_status, 200);
    assert!(tv_body.contains("test failure"));
    let tv_status_reply: serde_json::Value = serde_json::from_str(&tv_body).unwrap();
    assert_eq!(tv_status_reply["runtime"], settings_reply["runtime"]);
    assert_eq!(status, 200);
    assert!(body.contains("\"device\":\"Test phone\""));

    // Replay is read-only, localized, and never exposes the TV's acknowledgement.
    assert_eq!(settings_reply["settings"]["show_whats_new"], true);
    assert!(settings_reply["settings"].get("whats_new").is_none());
    assert_eq!(settings_reply["labels"]["whatsNew"], "What’s new");
    assert_eq!(
        settings_reply["labels"]["whatsNewAutomatic"],
        "Show What’s new updates"
    );
    assert_eq!(get("/icon/bell.svg", "").0, 200);
    assert_eq!(get("/api/whats-new", "").0, 401);
    let guide = paired_guide(&cookie, settings.language);
    let slides = &guide["slides"];
    assert_eq!(slides[0]["note"], "Settings › General › App Switcher");
    assert!(slides[1]["body"].as_str().unwrap().contains("Down"));
    assert_eq!(slides[1]["credit"], "Inspired by webOS Quick Menu.");
    assert!(slides[1]["note"].is_null() && slides[2]["note"].is_null());
    assert_eq!(
        slides[3]["note"],
        "Settings › Widgets › Add widget › Weather Forecast"
    );
    assert_eq!(
        guide["replayHint"],
        "You can revisit this guide in Settings › System › What’s new.\nTo stop seeing guides, turn off “Show What’s new updates”."
    );
    for (i, path) in [
        "whats-new/app-switcher.jpg",
        "whats-new/quick-settings.jpg",
        "whats-new/advanced-settings.jpg",
        "whats-new/weather-forecast.jpg",
        "ui-icons/signature.svg",
    ]
    .into_iter()
    .enumerate()
    {
        let route = format!("/api/whats-new/{i}");
        assert_eq!(get(&route, "").0, 401);
        let (status, headers, bytes) = http_bytes(&get_request(&route, &cookie));
        assert_eq!(status, 200, "{route}");
        let mime = if i == 4 {
            "image/svg+xml"
        } else {
            "image/jpeg"
        };
        assert!(headers.contains(&format!("Content-Type: {mime}")));
        let expected = std::fs::read(catalog.assets_root.join(path)).unwrap();
        assert!(
            !bytes.is_empty() && bytes == expected,
            "{route} must serve {path}"
        );
    }
    assert_eq!(get("/api/whats-new/5", &cookie).0, 404);
    assert_eq!(get("/api/whats-new/9999", &cookie).0, 404);
    assert_eq!(get("/api/whats-new/../preferences.json", &cookie).0, 404);

    // Pictures need pairing too: a custom wallpaper can be a private photo.
    assert_eq!(get("/api/thumbnail/dunes", "").0, 401);
    let (status, head, body) = get("/api/thumbnail/dunes", &cookie);
    assert_eq!(status, 200);
    assert!(head.contains("image/jpeg") && body == "jpeg");
    assert_eq!(get("/api/thumbnail/..%2Fpreferences", &cookie).0, 404);
    assert_eq!(get("/inter.woff2", "").0, 200);
    {
        let (status, head, body) = get("/pip.js", "");
        assert_eq!(status, 200);
        assert!(head.contains("text/javascript"));
        assert!(!body.is_empty());
    }
    assert_eq!(get("/glass.js", "").0, 404);
    assert_eq!(get("/vendor/liquidGL.js", "").0, 404);
    assert_eq!(
        post("/api/launch", &cookie, r#"{"id":"example.not.installed"}"#).0,
        422
    );
    assert!(get("/api/strings", "").2.contains("\"pairTitle\""));

    {
        // App tiles are drawn by the launcher thread; an unchanged sheet is not drawn again.
        assert_eq!(get("/api/apps.jpg?page=0", "").0, 401);
        let ask = |known: &str, answer: Frame| {
            let cookie = cookie.clone();
            let route = format!("/api/apps.jpg?page=0&known={known}");
            let request = thread::spawn(move || get(&route, &cookie));
            let mut answer = Some(answer);
            loop {
                if let Event::AppSheet { page, known, reply } = next_event(&service) {
                    assert_eq!(page, 0);
                    let frame = answer.take().unwrap();
                    if frame.image.is_none() {
                        assert_eq!(known, Some(frame.key), "the server offers its cached sheet");
                    }
                    reply.send(Ok(frame)).unwrap();
                    break;
                }
            }
            request.join().unwrap()
        };
        let pixels = || {
            Some(image::RgbaImage::from_pixel(
                4,
                4,
                image::Rgba([200, 30, 30, 255]),
            ))
        };
        let (status, head, body) = ask(
            "",
            Frame {
                key: 7,
                on_screen: true,
                image: pixels(),
            },
        );
        assert_eq!(status, 200);
        assert!(head.contains("X-Luma-Frame: 7") && body.len() > 100);
        // The page already shows sheet 7 and nothing changed: nothing to send.
        let (status, _, body) = ask(
            "7",
            Frame {
                key: 7,
                on_screen: true,
                image: None,
            },
        );
        assert_eq!((status, body.len()), (204, 0));
        // Another device without the sheet gets the cached one without a new drawing.
        let (status, head, _) = ask(
            "",
            Frame {
                key: 7,
                on_screen: true,
                image: None,
            },
        );
        assert!(status == 200 && head.contains("X-Luma-Frame: 7"));
        let (status, head, _) = ask(
            "7",
            Frame {
                key: 8,
                on_screen: true,
                image: pixels(),
            },
        );
        assert!(status == 200 && head.contains("X-Luma-Frame: 8"));
    }

    // The live preview is drawn by the launcher thread; an unchanged scene is not drawn again.
    assert_eq!(get("/api/preview.jpg", "").0, 401);
    assert_eq!(post("/api/key", "", r#"{"key":"ok"}"#).0, 401);
    assert_eq!(post("/api/key", &cookie, r#"{"key":"unknown"}"#).0, 422);
    let switcher = r#"{"key":"switcher"}"#;
    let quick = r#"{"key":"quick"}"#;
    let advanced = r#"{"key":"advanced"}"#;
    assert_eq!(post("/api/key", "", advanced).0, 401);
    assert_eq!(post("/api/key", &cookie, advanced).0, 403);
    assert_eq!(post("/api/key", "", quick).0, 401);
    assert_eq!(post("/api/key", &cookie, quick).0, 403);
    assert_eq!(post("/api/key", "", switcher).0, 401);
    assert_eq!(post("/api/key", &cookie, switcher).0, 403);
    assert!(service.next_event().is_none());
    assert_eq!(post("/api/tap", &cookie, r#"{"x":-1,"y":0}"#).0, 422);
    assert_eq!(post("/api/key", &cookie, r#"{"key":"back"}"#).0, 200);
    assert!(matches!(next_event(&service), Event::Key("back")));
    let ask = |known: &str, answer: Frame| {
        // Past the shared check interval, so the server asks the launcher again.
        thread::sleep(PREVIEW_CHECK);
        let cookie = cookie.clone();
        let route = format!("/api/preview.jpg?known={known}");
        let request = thread::spawn(move || get(&route, &cookie));
        let mut answer = Some(answer);
        loop {
            if let Event::Preview { known, reply } = next_event(&service) {
                let frame = answer.take().unwrap();
                if frame.image.is_none() {
                    assert_eq!(known, Some(frame.key), "the server offers its cached frame");
                }
                reply.send(Ok(Preview::Luma(frame))).unwrap();
                break;
            }
        }
        request.join().unwrap()
    };
    let pixels = || {
        Some(image::RgbaImage::from_pixel(
            4,
            4,
            image::Rgba([200, 30, 30, 255]),
        ))
    };
    let (status, head, body) = ask(
        "",
        Frame {
            key: 7,
            on_screen: true,
            image: pixels(),
        },
    );
    assert_eq!(status, 200);
    assert!(head.contains("X-Luma-Frame: 7") && body.len() > 100);
    // The page already shows frame 7 and nothing changed: nothing to send.
    let (status, _, body) = ask(
        "7",
        Frame {
            key: 7,
            on_screen: true,
            image: None,
        },
    );
    assert_eq!((status, body.len()), (204, 0));
    // Another device without the frame gets the cached picture without a new drawing.
    let (status, head, _) = ask(
        "",
        Frame {
            key: 7,
            on_screen: true,
            image: None,
        },
    );
    assert!(status == 200 && head.contains("X-Luma-Frame: 7"));
    let (status, head, _) = ask(
        "7",
        Frame {
            key: 8,
            on_screen: false,
            image: pixels(),
        },
    );
    assert!(status == 200 && head.contains("X-Luma-Frame: 8"));
    assert!(head.contains("X-Luma-On-Screen: false"));

    // Long polling: held while the screen is unchanged, answered when it changes.
    thread::sleep(PREVIEW_CHECK);
    let started = Instant::now();
    let request = {
        let cookie = cookie.clone();
        thread::spawn(move || get("/api/preview.jpg?known=8&wait=1", &cookie))
    };
    let mut answers = 0;
    loop {
        if let Event::Preview { reply, .. } = next_event(&service) {
            answers += 1;
            // Unchanged twice, then the screen changes.
            let frame = if answers < 3 {
                Frame {
                    key: 8,
                    on_screen: false,
                    image: None,
                }
            } else {
                Frame {
                    key: 9,
                    on_screen: true,
                    image: pixels(),
                }
            };
            reply.send(Ok(Preview::Luma(frame))).unwrap();
            if answers == 3 {
                break;
            }
        }
    }
    let (status, head, _) = request.join().unwrap();
    assert!(status == 200 && head.contains("X-Luma-Frame: 9"));
    assert!(
        started.elapsed() >= PREVIEW_CHECK * 2,
        "held while unchanged"
    );

    // Two pages waiting for the same change share one capture.
    thread::sleep(PREVIEW_CHECK);
    let waiting: Vec<_> = (0..2)
        .map(|_| {
            let cookie = cookie.clone();
            thread::spawn(move || get("/api/preview.jpg?known=9&wait=1", &cookie))
        })
        .collect();
    loop {
        if let Event::Preview { reply, .. } = next_event(&service) {
            let frame = Frame {
                key: 10,
                on_screen: true,
                image: pixels(),
            };
            reply.send(Ok(Preview::Luma(frame))).unwrap();
            break;
        }
    }
    for page in waiting {
        let (status, head, _) = page.join().unwrap();
        assert!(status == 200 && head.contains("X-Luma-Frame: 10"));
    }
    assert!(service.next_event().is_none(), "one capture for both pages");

    assert_eq!(post("/api/tv", &cookie, r#"{"volume":101}"#).0, 422);
    assert_eq!(get("/api/tv-status", "").0, 401);
    assert_eq!(post("/api/text", "", r#"{"text":"hello"}"#).0, 401);
    // Volume, picture and sleep timer go to the launcher, which answers with the TV's state.
    assert_eq!(post("/api/tv", &cookie, r#"{"sleep":999}"#).0, 422);
    assert_eq!(post("/api/tv", &cookie, r#"{"brightness":3}"#).0, 422);
    assert_eq!(post("/api/tv", "", r#"{"volume":20}"#).0, 401);
    let request = {
        let cookie = cookie.clone();
        thread::spawn(move || post("/api/tv", &cookie, r#"{"volume":20,"sleep":30}"#))
    };
    loop {
        if let Event::Tv(change, reply) = next_event(&service) {
            assert_eq!(
                (change.volume, change.screen, change.sleep),
                (Some(20), None, Some(30))
            );
            let (reading, answer) = mpsc::channel();
            reading
                .send(crate::tv_remote::Reading {
                    volume: 20,
                    max_volume: 100,
                    muted: false,
                    screen_off: false,
                })
                .unwrap();
            reply
                .send(TvAnswer {
                    sleep_left: Some(Duration::from_secs(1800)),
                    reading: answer,
                })
                .unwrap();
            break;
        }
    }
    let (status, _, body) = request.join().unwrap();
    assert_eq!(status, 200);
    assert!(body.contains("\"volume\":20") && body.contains("\"sleepLeft\":1800"));

    let mut changed = settings.clone();
    changed.hour_24 = Some(true);
    changed.tv_remote = true;
    changed.web_access = false;
    changed.guest_wifi = true;
    let (status, _, _) = post(
        "/api/settings?change=hour_24",
        &cookie,
        &serde_json::to_string(&changed).unwrap(),
    );
    assert_eq!(status, 200);
    let applied = loop {
        if let Event::Settings(revision, settings) = next_event(&service) {
            service.acknowledge(revision);
            break settings;
        }
    };
    assert_eq!(applied.hour_24, Some(true));
    changed.hour_24 = None;
    assert!(!applied.tv_remote, "a stale snapshot cannot opt in");
    assert!(
        applied.web_access,
        "a stale snapshot cannot disconnect everyone"
    );
    assert!(!applied.guest_wifi, "sharing requires an explicit change");
    assert_eq!(
        post(
            "/api/settings?change=tv_remote",
            &cookie,
            &serde_json::to_string(&changed).unwrap()
        )
        .0,
        200
    );
    let Event::Settings(revision, enabled) = next_event(&service) else {
        panic!("expected TV opt-in")
    };
    assert!(enabled.tv_remote);
    assert_eq!(
        enabled.hour_24,
        Some(true),
        "unrelated saves preserve the clock choice"
    );
    assert!(enabled.web_access);
    assert!(!enabled.guest_wifi);
    service.acknowledge(revision);

    // Opting in is not enough until the TV accepts the remote. No mapper
    // assignment, preview request or remote-interface button is needed.
    assert_eq!(post("/api/key", &cookie, switcher).0, 403);
    let ready = Catalog {
        tv_remote: crate::tv_remote::Status::Ready,
        ..catalog.clone()
    };
    service.sync(true, false, &enabled, &ready);
    assert_eq!(post("/api/key", &cookie, quick).0, 200);
    assert!(
        matches!(service.next_event(),Some((Event::Key("quick"),Some(owner))) if owner.full_control())
    );
    assert!(crate::tv_remote::button("quick").is_none());
    assert_eq!(post("/api/key", &cookie, advanced).0, 200);
    assert!(
        matches!(service.next_event(),Some((Event::Key("advanced"),Some(owner))) if owner.full_control())
    );
    assert_eq!(post("/api/key", &cookie, switcher).0, 200);
    let (Event::Key("switcher"), Some(owner)) = service.next_event().unwrap() else {
        panic!("expected a paired switcher request")
    };
    assert!(crate::tv_remote::button("switcher").is_none());
    let mut launcher = crate::state::State::new(crate::model::Preferences {
        web_access: true,
        tv_remote: true,
        ..Default::default()
    });
    let allowed = crate::switcher::Remote::allowed;
    assert!(!allowed(&launcher, &owner));
    launcher.tv_remote = crate::tv_remote::Status::Ready;
    assert!(allowed(&launcher, &owner));
    launcher.overlay = Some(crate::state::Overlay::WebAccessPair);
    assert!(!allowed(&launcher, &owner));
    launcher.overlay = None;
    service.sync(true, false, &enabled, &catalog);
    assert!(owner.valid() && !allowed(&launcher, &owner));
    assert!(service.next_event().is_none());

    let (status, _, body) = post(
        "/api/settings?change=guest_wifi",
        &cookie,
        &serde_json::to_string(&changed).unwrap(),
    );
    assert_eq!(status, 200);
    assert!(body.contains("\"guest_wifi\":true"));
    let Event::Settings(revision, enabled) = next_event(&service) else {
        panic!("expected sharing opt-in")
    };
    assert!(enabled.guest_wifi);
    assert!(enabled.web_access);
    assert!(enabled.tv_remote);
    service.acknowledge(revision);
    // A cached page predating Control Center omits the fields entirely.
    let mut legacy = serde_json::to_value(&enabled).unwrap();
    legacy.as_object_mut().unwrap().remove("web_access");
    legacy.as_object_mut().unwrap().remove("guest_wifi");
    let (status, _, body) = post("/api/settings", &cookie, &legacy.to_string());
    assert_eq!(status, 200);
    assert!(body.contains("\"web_access\":true"));
    assert!(body.contains("\"guest_wifi\":true"));
    assert!(
        service.receiver.try_recv().is_err(),
        "legacy save is a no-op"
    );

    // Paired Content status is read-only in /api/settings and never carries secrets.
    let full_snapshot = get("/api/settings", &cookie).2;
    assert!(!full_snapshot.contains("serverUrl"));
    assert!(!full_snapshot.contains("server_url"));
    let snapshot: serde_json::Value = serde_json::from_str(&full_snapshot).unwrap();
    let mut revision = snapshot["content"]["revision"].as_u64().unwrap();
    assert_eq!(snapshot["content"]["status"], "connected");
    assert_eq!(snapshot["content"]["serverName"], "Media");
    assert_eq!(snapshot["content"]["accountName"], "Alex");
    assert_eq!(snapshot["content"]["playbackApp"], "org.litefin.app");
    assert_eq!(
        snapshot["content"]["playbackApps"][0]["handoffLabel"],
        "Opens selected item"
    );
    assert_eq!(
        snapshot["content"]["playbackApps"][1]["handoffLabel"],
        "Opens app only (no item handoff)"
    );
    assert_eq!(snapshot["content"]["homeRows"]["continueWatching"], true);
    let content = snapshot["content"].as_object().unwrap();
    for forbidden in [
        "accountId",
        "account_id",
        "serverUrl",
        "server_url",
        "token",
        "accessToken",
        "secret",
        "password",
        "cache",
        "credentials",
    ] {
        assert!(!content.contains_key(forbidden), "leaked {forbidden}");
    }
    assert!(!snapshot["content"].to_string().contains("demo-account"));

    // Content routes need a paired device, the custom header, origin checks and JSON.
    assert_eq!(
        post(
            "/api/content/jellyfin/playback",
            "",
            &format!(r#"{{"appId":"org.litefin.app","revision":{revision}}}"#)
        )
        .0,
        401
    );
    assert_eq!(
        post(
            "/api/content/jellyfin/home-rows",
            "",
            &format!(r#"{{"continueWatching":true,"nextUp":true,"recentlyAdded":true,"revision":{revision}}}"#)
        )
        .0,
        401
    );
    assert_eq!(post("/api/content/jellyfin/signout", "", "{}").0, 401);
    let (status, _, _) = http(&format!(
        "GET /api/settings HTTP/1.1\r\nHost: evil.example:{PORT}\r\nCookie: {cookie}\r\n\r\n"
    ));
    assert_eq!(status, 403);
    let playback_body = format!(r#"{{"appId":"org.litefin.app","revision":{revision}}}"#);
    for extra in [
        "Origin: http://evil.example\r\n",
        "Sec-Fetch-Site: cross-site\r\n",
    ] {
        let (status, _, _) = http(&format!(
            "POST /api/content/jellyfin/playback HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\n{extra}Cookie: {cookie}\r\nX-Luma-Request: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{playback_body}",
            playback_body.len()
        ));
        assert_eq!(status, 403, "CSRF guard: {extra:?}");
    }
    let (status, _, _) = http(&format!(
        "POST /api/content/jellyfin/playback HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nOrigin: http://127.0.0.1:{PORT}\r\nCookie: {cookie}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{playback_body}",
        playback_body.len()
    ));
    assert_eq!(status, 403, "missing X-Luma-Request");
    let (status, _, _) = http(&format!(
        "POST /api/content/jellyfin/playback HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nOrigin: http://127.0.0.1:{PORT}\r\nCookie: {cookie}\r\nX-Luma-Request: 1\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{playback_body}",
        playback_body.len()
    ));
    assert_eq!(status, 415);
    let huge = format!("{{\"pad\":\"{}\"}}", "x".repeat(MAX_BODY));
    let (status, _, _) = post("/api/content/jellyfin/playback", &cookie, &huge);
    assert_eq!(status, 413);

    // Malformed, unknown, wrong-typed and unusable Content bodies are refused.
    assert_eq!(post("/api/content/jellyfin/playback", &cookie, "{").0, 422);
    assert_eq!(
        post(
            "/api/content/jellyfin/playback",
            &cookie,
            &format!(r#"{{"appId":"org.litefin.app","revision":{revision},"extra":1}}"#)
        )
        .0,
        422
    );
    assert_eq!(
        post(
            "/api/content/jellyfin/playback",
            &cookie,
            &format!(r#"{{"appId":"not.installed","revision":{revision}}}"#)
        )
        .0,
        422
    );
    assert_eq!(
        post(
            "/api/content/jellyfin/playback",
            &cookie,
            r#"{"appId":"org.litefin.app"}"#
        )
        .0,
        422
    );
    assert_eq!(
        post(
            "/api/content/jellyfin/home-rows",
            &cookie,
            &format!(r#"{{"continueWatching":"yes","nextUp":true,"recentlyAdded":true,"revision":{revision}}}"#)
        )
        .0,
        422
    );
    assert_eq!(
        post(
            "/api/content/jellyfin/home-rows",
            &cookie,
            &format!(r#"{{"continueWatching":true,"nextUp":true,"recentlyAdded":true,"revision":{revision},"extra":1}}"#)
        )
        .0,
        422
    );
    assert_eq!(
        post("/api/content/jellyfin/signout", &cookie, "not json").0,
        422
    );

    // A TV-originated Jellyfin change advances the content revision and refreshes status.
    let tv_revision = revision;
    catalog.content.home_rows.next_up = false;
    service.sync(true, false, &settings, &catalog);
    let snapshot: serde_json::Value =
        serde_json::from_str(&get("/api/settings", &cookie).2).unwrap();
    revision = snapshot["content"]["revision"].as_u64().unwrap();
    assert!(revision > tv_revision);
    assert_eq!(snapshot["content"]["homeRows"]["nextUp"], false);

    // Old snapshots are refused with the refreshed status.
    let (status, _, body) = post(
        "/api/content/jellyfin/playback",
        &cookie,
        &format!(r#"{{"appId":"org.litefin.app","revision":{tv_revision}}}"#),
    );
    assert_eq!(status, 409);
    let conflict: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(conflict["stale"], true);
    assert_eq!(conflict["content"]["revision"], revision);
    assert_eq!(conflict["content"]["playbackApp"], "org.litefin.app");
    assert_eq!(conflict["content"]["homeRows"]["nextUp"], false);
    assert!(conflict["error"].as_str().is_some());
    assert_no_content_secrets(&body);
    let (status, _, _) = post(
        "/api/content/jellyfin/playback",
        &cookie,
        &format!(r#"{{"appId":"org.litefin.app","epoch":"stale-boot","revision":{revision}}}"#),
    );
    assert_eq!(
        status, 409,
        "a request from an older launcher process is stale"
    );
    assert!(service.receiver.try_recv().is_err());
    assert_eq!(
        post(
            "/api/content/jellyfin/home-rows",
            &cookie,
            &format!(r#"{{"continueWatching":true,"nextUp":true,"recentlyAdded":true,"revision":{tv_revision}}}"#)
        )
        .0,
        409
    );
    assert!(service.receiver.try_recv().is_err());

    // Playback default persists through the launcher and bumps the revision once.
    let mut content_state = crate::state::State::new(crate::model::Preferences {
        jellyfin_server_name: "Media".into(),
        jellyfin_server_url: "http://jellyfin.local".into(),
        jellyfin_account_name: "Alex".into(),
        jellyfin_account_id: "demo-account".into(),
        jellyfin_home_rows: crate::model::JellyfinHomeRows {
            continue_watching: true,
            next_up: false,
            recently_added: true,
        },
        ..Default::default()
    });
    content_state.set_inventory(crate::model::demo_inventory(), None);
    content_state
        .inventory
        .apps
        .push(crate::model::App::new("org.litefin.app", "Litefin"));
    assert_eq!(crate::web_content(&content_state), catalog.content);
    let playback_revision = revision;
    let playback_request = {
        let cookie = cookie.clone();
        let body = format!(r#"{{"appId":"org.jellyfin.webos","revision":{playback_revision}}}"#);
        thread::spawn(move || post("/api/content/jellyfin/playback", &cookie, &body))
    };
    let Event::JellyfinPlayback {
        app_id,
        expected,
        reply,
    } = next_event(&service)
    else {
        panic!("expected Jellyfin playback event");
    };
    assert_eq!(expected, crate::web_content(&content_state));
    assert_eq!(
        content_state.apply_web_jellyfin_playback(&app_id),
        vec![crate::state::Effect::Save]
    );
    assert_eq!(
        content_state.preferences.jellyfin_playback_app,
        "org.jellyfin.webos"
    );
    service.content_synced(&crate::web_content(&content_state));
    reply.send(ContentReply::Updated).unwrap();
    let (status, _, body) = playback_request.join().unwrap();
    assert_eq!(status, 200);
    assert_no_content_secrets(&body);
    let reply: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(reply["content"]["playbackApp"], "org.jellyfin.webos");
    revision = reply["content"]["revision"].as_u64().unwrap();
    assert_eq!(revision, playback_revision + 1);
    assert!(service.receiver.try_recv().is_err(), "one sync per change");
    catalog.content = crate::web_content(&content_state);

    // Home row toggles persist the exact flags once and bump the revision once.
    let rows_revision = revision;
    let rows_request = {
        let cookie = cookie.clone();
        let body = format!(
            r#"{{"continueWatching":true,"nextUp":true,"recentlyAdded":false,"revision":{rows_revision}}}"#
        );
        thread::spawn(move || post("/api/content/jellyfin/home-rows", &cookie, &body))
    };
    let Event::JellyfinHomeRows {
        rows,
        expected,
        reply,
    } = next_event(&service)
    else {
        panic!("expected Jellyfin Home rows event");
    };
    assert_eq!(expected, crate::web_content(&content_state));
    assert!(!rows.recently_added && rows.next_up && rows.continue_watching);
    assert_eq!(
        content_state.apply_web_jellyfin_home_rows(rows),
        vec![crate::state::Effect::Save]
    );
    assert_eq!(content_state.preferences.jellyfin_home_rows, rows);
    service.content_synced(&crate::web_content(&content_state));
    reply.send(ContentReply::Updated).unwrap();
    let (status, _, body) = rows_request.join().unwrap();
    assert_eq!(status, 200);
    assert_no_content_secrets(&body);
    let reply: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(reply["content"]["homeRows"]["recentlyAdded"], false);
    revision = reply["content"]["revision"].as_u64().unwrap();
    assert_eq!(revision, rows_revision + 1);
    assert!(service.receiver.try_recv().is_err(), "one sync per change");
    catalog.content = crate::web_content(&content_state);

    // A worker local-delete failure keeps the session Connected and returns an error, retryable.
    let failure_revision = revision;
    let failure_request = {
        let cookie = cookie.clone();
        thread::spawn(move || post("/api/content/jellyfin/signout", &cookie, "{}"))
    };
    let Event::JellyfinSignOut { reply } = next_event(&service) else {
        panic!("expected Jellyfin sign-out event");
    };
    let effects = content_state.apply_web_jellyfin_sign_out();
    let [crate::state::Effect::Jellyfin(crate::jellyfin::Command::SignOut { generation })] =
        effects.as_slice()
    else {
        panic!("expected worker sign-out command");
    };
    let failure_generation = *generation;
    assert!(content_state.jellyfin_signout_pending());
    assert_eq!(
        content_state.jellyfin_event(crate::jellyfin::Event::SignOutFailed {
            generation: failure_generation,
            error: crate::jellyfin::JellyfinError::new(
                crate::jellyfin::ErrorKind::SignoutDeleteFailed
            ),
        }),
        vec![]
    );
    assert_eq!(
        content_state.jellyfin_status(),
        crate::state::JellyfinStatus::Connected
    );
    assert!(!content_state.jellyfin_signout_pending());
    assert_eq!(
        content_state.preferences.jellyfin_account_id,
        "demo-account"
    );
    service.content_synced(&crate::web_content(&content_state));
    reply.send(ContentReply::SignOutFailed).unwrap();
    let (status, _, body) = failure_request.join().unwrap();
    assert_eq!(status, 503);
    assert!(!body.contains("not_connected"));
    let error: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(error["error"], settings.language.t("jellyfinSignOutFailed"));
    assert_no_content_secrets(&body);
    let snapshot: serde_json::Value =
        serde_json::from_str(&get("/api/settings", &cookie).2).unwrap();
    assert_eq!(snapshot["content"]["status"], "connected");
    assert_eq!(snapshot["content"]["revision"], failure_revision);
    revision = failure_revision;

    // A queued playback mutation is refused when the TV switches account before applying it.
    let race_revision = revision;
    let race_request = {
        let cookie = cookie.clone();
        let body = format!(r#"{{"appId":"org.litefin.app","revision":{race_revision}}}"#);
        thread::spawn(move || post("/api/content/jellyfin/playback", &cookie, &body))
    };
    let Event::JellyfinPlayback {
        expected, reply, ..
    } = next_event(&service)
    else {
        panic!("expected queued Jellyfin playback event");
    };
    assert_eq!(expected, crate::web_content(&content_state));
    let effects = content_state.jellyfin_event(crate::jellyfin::Event::Connected {
        generation: content_state.jellyfin_generation(),
        session: crate::jellyfin::SessionInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            account_id: "new-account".into(),
            account_name: "Sam".into(),
        },
    });
    assert!(matches!(
        effects.as_slice(),
        [
            crate::state::Effect::Save,
            crate::state::Effect::Jellyfin(crate::jellyfin::Command::FetchLibrary { .. })
        ]
    ));
    let current = crate::web_content(&content_state);
    assert_ne!(current, expected);
    service.content_synced(&current);
    reply.send(ContentReply::Conflict).unwrap();
    let (status, _, body) = race_request.join().unwrap();
    assert_eq!(status, 409);
    assert_no_content_secrets(&body);
    let conflict: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(conflict["stale"], true);
    assert_eq!(conflict["content"]["accountName"], "Sam");
    assert_eq!(conflict["content"]["revision"], race_revision + 1);
    assert_eq!(
        content_state.preferences.jellyfin_playback_app, "org.jellyfin.webos",
        "stale in-flight playback default is not applied"
    );
    revision = race_revision + 1;

    // A TV session expiry is visible and advances the revision; sign-out is idempotent.
    let live_revision = revision;
    assert_eq!(
        content_state.jellyfin_event(crate::jellyfin::Event::SessionExpired {
            generation: content_state.jellyfin_generation(),
            credential_delete_failed: false,
            cache_stale: true,
        }),
        vec![crate::state::Effect::Save]
    );
    service.content_synced(&crate::web_content(&content_state));
    let snapshot: serde_json::Value =
        serde_json::from_str(&get("/api/settings", &cookie).2).unwrap();
    revision = snapshot["content"]["revision"].as_u64().unwrap();
    assert!(revision > live_revision);
    assert_eq!(snapshot["content"]["status"], "session_expired");
    assert_no_content_secrets(&get("/api/settings", &cookie).2);
    let expired_revision = revision;
    assert_eq!(
        post(
            "/api/content/jellyfin/playback",
            &cookie,
            &format!(r#"{{"appId":"org.litefin.app","revision":{expired_revision}}}"#)
        )
        .0,
        422
    );
    assert_eq!(
        post(
            "/api/content/jellyfin/home-rows",
            &cookie,
            &format!(
                r#"{{"continueWatching":true,"nextUp":true,"recentlyAdded":true,"revision":{expired_revision}}}"#
            )
        )
        .0,
        422
    );
    assert!(service.receiver.try_recv().is_err());
    let signout_revision = revision;
    let signout_request = {
        let cookie = cookie.clone();
        thread::spawn(move || post("/api/content/jellyfin/signout", &cookie, "{}"))
    };
    let Event::JellyfinSignOut { reply } = next_event(&service) else {
        panic!("expected Jellyfin sign-out event");
    };
    let effects = content_state.apply_web_jellyfin_sign_out();
    let [crate::state::Effect::Jellyfin(crate::jellyfin::Command::SignOut { generation })] =
        effects.as_slice()
    else {
        panic!("expected worker sign-out command");
    };
    let signout_generation = *generation;
    assert_eq!(
        content_state.jellyfin_event(crate::jellyfin::Event::SignedOut {
            generation: signout_generation,
            cache_stale: false,
        }),
        vec![crate::state::Effect::Save]
    );
    assert!(content_state.preferences.jellyfin_signed_out);
    assert_eq!(
        content_state.jellyfin_status(),
        crate::state::JellyfinStatus::NotConnected
    );
    assert!(content_state.preferences.jellyfin_account_id.is_empty());
    assert!(!content_state.preferences.jellyfin_session_expired);
    assert_eq!(
        content_state.preferences.jellyfin_playback_app,
        "org.jellyfin.webos"
    );
    service.content_synced(&crate::web_content(&content_state));
    reply.send(ContentReply::Updated).unwrap();
    let (status, _, body) = signout_request.join().unwrap();
    assert_eq!(status, 200);
    assert_no_content_secrets(&body);
    let reply: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(reply["content"]["status"], "not_connected");
    assert_eq!(reply["content"]["serverName"], "Media");
    assert_eq!(reply["content"]["accountName"], "");
    assert_eq!(reply["content"]["playbackApp"], "org.jellyfin.webos");
    assert_eq!(reply["content"]["homeRows"]["recentlyAdded"], false);
    assert_eq!(reply["content"]["playbackMissing"], false);
    revision = reply["content"]["revision"].as_u64().unwrap();
    assert_eq!(revision, signout_revision + 1);
    assert!(service.receiver.try_recv().is_err());
    catalog.content = crate::web_content(&content_state);
    service.sync(true, false, &settings, &catalog);
    let signed_out_snapshot: serde_json::Value =
        serde_json::from_str(&get("/api/settings", &cookie).2).unwrap();
    revision = signed_out_snapshot["content"]["revision"].as_u64().unwrap();
    assert_eq!(revision, signout_revision + 1);
    assert_no_content_secrets(&get("/api/settings", &cookie).2);
    assert_eq!(signed_out_snapshot["content"]["status"], "not_connected");
    assert_eq!(signed_out_snapshot["content"]["serverName"], "Media");
    assert_eq!(signed_out_snapshot["content"]["accountName"], "");
    assert_eq!(
        signed_out_snapshot["content"]["playbackApp"],
        "org.jellyfin.webos"
    );
    assert_eq!(
        signed_out_snapshot["content"]["homeRows"]["recentlyAdded"],
        false
    );
    assert_eq!(
        signed_out_snapshot["content"]["playbackApps"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(signed_out_snapshot["content"]["playbackMissing"], false);
    assert_eq!(
        post(
            "/api/content/jellyfin/playback",
            &cookie,
            &format!(r#"{{"appId":"org.litefin.app","revision":{revision}}}"#)
        )
        .0,
        422
    );
    assert_eq!(
        post(
            "/api/content/jellyfin/home-rows",
            &cookie,
            &format!(
                r#"{{"continueWatching":true,"nextUp":true,"recentlyAdded":true,"revision":{revision}}}"#
            )
        )
        .0,
        422
    );
    assert!(service.receiver.try_recv().is_err());
    let repeat_request = {
        let cookie = cookie.clone();
        thread::spawn(move || post("/api/content/jellyfin/signout", &cookie, ""))
    };
    let Event::JellyfinSignOut { reply } = next_event(&service) else {
        panic!("expected idempotent Jellyfin sign-out event");
    };
    assert!(content_state.apply_web_jellyfin_sign_out().is_empty());
    service.content_synced(&crate::web_content(&content_state));
    reply.send(ContentReply::Updated).unwrap();
    let (status, _, body) = repeat_request.join().unwrap();
    assert_eq!(status, 200);
    assert_no_content_secrets(&body);
    let repeat: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(repeat["content"]["status"], "not_connected");
    assert_eq!(repeat["content"]["revision"], revision);
    assert!(service.receiver.try_recv().is_err());

    // Old clients can still load and save /api/settings, but cannot change Content.
    let snapshot: serde_json::Value =
        serde_json::from_str(&get("/api/settings", &cookie).2).unwrap();
    let mut injected = snapshot["settings"].clone();
    injected["jellyfin_playback_app"] = serde_json::json!("org.litefin.app");
    assert_eq!(post("/api/settings", &cookie, &injected.to_string()).0, 422);
    let mut injected = snapshot["settings"].clone();
    injected["content"] = serde_json::json!({"status":"connected"});
    assert_eq!(post("/api/settings", &cookie, &injected.to_string()).0, 422);
    let (status, _, body) = post("/api/settings", &cookie, &snapshot["settings"].to_string());
    assert_eq!(status, 200);
    let after: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(after["content"], snapshot["content"]);
    assert!(service.receiver.try_recv().is_err());
    // Only an explicit, boolean opt-out may change automatic guide display.
    let route = "/api/settings?change=show_whats_new";
    legacy.as_object_mut().unwrap().remove("show_whats_new");
    assert_eq!(post(route, &cookie, &legacy.to_string()).0, 422);
    legacy["show_whats_new"] = serde_json::json!("false");
    assert_eq!(post(route, &cookie, &legacy.to_string()).0, 422);
    legacy["show_whats_new"] = serde_json::json!(false);
    assert_eq!(post(route, &cookie, &legacy.to_string()).0, 200);
    let Event::Settings(revision, updated) = next_event(&service) else {
        panic!("expected automatic guide opt-out")
    };
    assert_eq!(updated.show_whats_new, Some(false));
    service.acknowledge(revision);
    // Opting out affects automatic display only. Replays follow the TV's current
    // language without changing that preference or creating a launcher event.
    let mut translated = updated.clone();
    translated.language = crate::i18n::Language::De;
    service.sync(true, false, &translated, &catalog);
    let replay = paired_guide(&cookie, translated.language);
    assert_ne!(replay["slides"][1]["body"], guide["slides"][1]["body"]);
    service.sync(true, false, &updated, &catalog);
    assert!(service.receiver.try_recv().is_err());
    legacy["show_whats_new"] = serde_json::json!(true);
    let (status, _, body) = post("/api/settings", &cookie, &legacy.to_string());
    assert_eq!(status, 200);
    assert!(body.contains("\"show_whats_new\":false"));
    assert!(service.receiver.try_recv().is_err());

    let route = "/api/settings?change=update_notifications";
    legacy
        .as_object_mut()
        .unwrap()
        .remove("update_notifications");
    assert_eq!(post(route, &cookie, &legacy.to_string()).0, 422);
    legacy["update_notifications"] = serde_json::json!("false");
    assert_eq!(post(route, &cookie, &legacy.to_string()).0, 422);
    legacy["update_notifications"] = serde_json::json!(false);
    assert_eq!(post(route, &cookie, &legacy.to_string()).0, 200);
    let Event::Settings(revision, updated) = next_event(&service) else {
        panic!("expected update notification opt-out")
    };
    assert_eq!(updated.update_notifications, Some(false));
    service.acknowledge(revision);
    legacy["update_notifications"] = serde_json::json!(true);
    let (status, _, body) = post("/api/settings", &cookie, &legacy.to_string());
    assert_eq!(status, 200);
    assert!(body.contains("\"update_notifications\":false"));
    assert!(service.receiver.try_recv().is_err());

    // Only an explicit, valid animation choice can change the saved style.
    assert_eq!(settings_reply["settings"]["switcher_style"], "tvos");
    let route = "/api/settings?change=switcher_style";
    let mut edit = legacy.clone();
    edit.as_object_mut().unwrap().remove("switcher_style");
    assert_eq!(post(route, &cookie, &edit.to_string()).0, 422);
    for invalid in [serde_json::Value::Null, "unknown".into(), 1.into()] {
        edit["switcher_style"] = invalid;
        assert_eq!(post(route, &cookie, &edit.to_string()).0, 422);
    }
    edit["switcher_style"] = "cover_flow".into();
    assert_eq!(post(route, &cookie, &edit.to_string()).0, 200);
    let Event::Settings(revision, updated) = next_event(&service) else {
        panic!("expected a switcher animation change")
    };
    assert_eq!(
        updated.switcher_style,
        Some(crate::model::SwitcherStyle::CoverFlow)
    );
    service.acknowledge(revision);

    // Enabling the clock from a stale snapshot must not reset the animation.
    assert_eq!(settings_reply["settings"]["switcher_clock"], false);
    let route = "/api/settings?change=switcher_clock";
    let mut edit = legacy.clone();
    edit.as_object_mut().unwrap().remove("switcher_clock");
    assert_eq!(post(route, &cookie, &edit.to_string()).0, 422);
    for invalid in [serde_json::Value::Null, "true".into()] {
        edit["switcher_clock"] = invalid;
        assert_eq!(post(route, &cookie, &edit.to_string()).0, 422);
    }
    edit["switcher_clock"] = true.into();
    assert_eq!(post(route, &cookie, &edit.to_string()).0, 200);
    let Event::Settings(revision, updated) = next_event(&service) else {
        panic!("expected switcher clock opt-in")
    };
    assert_eq!(updated.switcher_clock, Some(true));
    service.acknowledge(revision);

    // Both stale and older pages preserve the saved values on unrelated edits.
    for omitted in [false, true] {
        if omitted {
            legacy.as_object_mut().unwrap().remove("switcher_style");
            legacy.as_object_mut().unwrap().remove("switcher_clock");
        }
        let (status, _, body) = post("/api/settings", &cookie, &legacy.to_string());
        assert_eq!(status, 200);
        let reply: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(reply["settings"]["switcher_style"], "cover_flow");
        assert_eq!(reply["settings"]["switcher_clock"], true);
        assert!(service.receiver.try_recv().is_err());
    }

    // The sharing switch does not open a write path for private credentials.
    for key in ["guest_wifi_ssid", "guest_wifi_password"] {
        let mut private = legacy.clone();
        private[key] = serde_json::json!("must stay on the TV");
        assert_eq!(
            post(
                "/api/settings?change=guest_wifi",
                &cookie,
                &private.to_string()
            )
            .0,
            422
        );
    }

    // An input change reaches the launcher cleaned; unknown icons and inputs are refused.
    let (status, _, body) = post(
        "/api/inputs",
        &cookie,
        r#"{"id":"com.webos.app.hdmi1","name":"  PS5\u0007 ","mode":"On","icon":"playstation"}"#,
    );
    assert_eq!(status, 200);
    assert!(body.contains("\"name\":\"PS5\""));
    let change = loop {
        if let Event::Input(change) = next_event(&service) {
            break change;
        }
    };
    assert_eq!(change.name, "PS5");
    assert_eq!(change.mode, crate::model::InputMode::On);
    let bad_icon = r#"{"id":"com.webos.app.hdmi1","name":"","mode":"On","icon":"../x"}"#;
    assert_eq!(post("/api/inputs", &cookie, bad_icon).0, 422);
    let unknown = r#"{"id":"com.webos.app.hdmi9","name":"","mode":"On","icon":""}"#;
    assert_eq!(post("/api/inputs", &cookie, unknown).0, 422);
    assert_eq!(get("/icon/input-playstation.svg", "").0, 200);
    assert_eq!(get("/icon/input-..%2Fx.svg", "").0, 404);

    // A stock lookup is paired and read-only. Never pass an unchecked query
    // through to the provider, even if a companion does not enforce limits.
    let lookup = r#"{"query":"brk.b"}"#;
    assert_eq!(post("/api/stocks", "", lookup).0, 401);
    for invalid in [
        r#"{"query":" "}"#,
        r#"{"query":"A","url":"https://example.test"}"#,
    ] {
        assert_eq!(post("/api/stocks", &cookie, invalid).0, 422);
    }
    assert_eq!(post("/api/stocks", &cookie, lookup).0, 502);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    service.shared.lock().unwrap().stock_search =
        crate::markets::Service::new(Some(&origin), false)
            .unwrap()
            .search;
    let mock = thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        let mut request = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(&client), &mut request).unwrap();
        assert!(
            request.starts_with("GET /v1/finance/search?q=BRK-B&"),
            "{request}"
        );
        let reply = r#"{"quotes":[{"symbol":"BRK-B","quoteType":"EQUITY","shortname":"Berkshire","exchange":"NYSE"}]}"#;
        write!(
            client,
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{reply}",
            reply.len()
        )
        .unwrap();
    });
    let (status, _, body) = post("/api/stocks", &cookie, lookup);
    assert_eq!(status, 200, "{body}");
    mock.join().unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&body).unwrap(),
        serde_json::json!({"results":[{"symbol":"BRK-B","name":"Berkshire","exchange":"NYSE"}]})
    );

    // A market symbol the TV would not accept is refused with the TV's own explanation.
    let symbol =
        r#"{"action":"market","widget":"stocks","symbol":"not a symbol!","currency":"USD"}"#;
    let (status, _, body) = post("/api/widgets", &cookie, symbol);
    assert_eq!(status, 422);
    assert!(
        body.contains(
            &crate::i18n::Language::En
                .t("invalidMarketSymbol")
                .replace('"', "\\\"")
        )
    );
    // Further widgets are named like { "extra_weather": 0 }, and an unknown field is refused.
    let extra = r#"{"action":"remove","widget":{"extra_weather":0},"x":1}"#;
    assert_eq!(post("/api/widgets", &cookie, extra).0, 422);

    // A place is chosen by position in the last search, never by coordinates from the page.
    assert_eq!(post("/api/location", &cookie, r#"{"index":0}"#).0, 422);
    assert_eq!(post("/api/places", &cookie, r#"{"query":"a"}"#).0, 422);
    let (status, _, _) = post("/api/location", &cookie, r#"{"index":null}"#);
    assert_eq!(status, 200);
    loop {
        if let Event::WeatherLocation(widget, place) = next_event(&service) {
            assert_eq!(widget, crate::model::HomeWidget::Weather);
            assert!(place.is_none());
            break;
        }
    }

    // Shortcut tiles follow the TV tile editor's rules and reach the launcher as a full list.
    let tile = r#"{"id":"","title":"Lights","url":"http://homeassistant.local:8123/api/webhook/x","method":"POST","icon":"sparkles"}"#;
    let (status, _, body) = post("/api/tiles/save", &cookie, tile);
    assert_eq!(status, 200);
    let tiles = loop {
        if let Event::Tiles(tiles) = next_event(&service) {
            break tiles;
        }
    };
    assert_eq!(tiles.len(), 1);
    assert!(!body.contains("/api/webhook/x"));
    assert!(!get("/api/settings", &cookie).2.contains("/api/webhook/x"));
    let mut renamed = serde_json::from_str::<serde_json::Value>(tile).unwrap();
    renamed["id"] = tiles[0].id.clone().into();
    renamed["url"] = "".into();
    renamed["title"] = "Hall".into();
    assert_eq!(
        post("/api/tiles/save", &cookie, &renamed.to_string()).0,
        200
    );
    let Event::Tiles(edited) = next_event(&service) else {
        panic!("expected tiles")
    };
    assert_eq!(edited[0].url, tiles[0].url);
    assert_eq!(edited[0].title, "Hall");
    assert!(body.contains(&format!("\"id\":\"{}\"", tiles[0].id)));
    let bad = r#"{"id":"","title":"Bad","url":"ftp://x","method":"POST","icon":""}"#;
    assert_eq!(post("/api/tiles/save", &cookie, bad).0, 422);
    let remove = format!(r#"{{"id":"{}"}}"#, tiles[0].id);
    assert_eq!(post("/api/tiles/remove", &cookie, &remove).0, 200);
    loop {
        if let Event::Tiles(tiles) = next_event(&service) {
            assert!(tiles.is_empty());
            break;
        }
    }
    assert_eq!(get("/icon/tile-sparkles.svg", "").0, 200);
    assert_eq!(get("/icon/tile-nope.svg", "").0, 404);

    // Photos: only paired devices, only JPEG; stored by the wallpaper worker, then listed.
    let upload = |cookie: &str, kind: &str| {
        http(&format!(
            "POST /api/photo HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nCookie: {cookie}\r\nX-Luma-Request: 1\r\nContent-Type: {kind}\r\nContent-Length: 4\r\n\r\njpeg"
        ))
    };
    assert_eq!(upload("", "image/jpeg").0, 401);
    assert_eq!(upload(&cookie, "image/png").0, 415);
    let photo = {
        let cookie = cookie.clone();
        thread::spawn(move || upload(&cookie, "image/jpeg"))
    };
    let id = "custom-0123456789abcdef0123456789abcdef".to_owned();
    let upload_valid = loop {
        if let Event::Photo {
            bytes,
            valid,
            reply,
        } = next_event(&service)
        {
            assert!(valid());
            assert_eq!(bytes, b"jpeg");
            reply.send(Ok(id.clone())).unwrap();
            break valid;
        }
    };
    let mut with_photo = catalog.clone();
    with_photo
        .backgrounds
        .push(crate::web_settings::Background {
            id: id.clone(),
            name: String::new(),
            thumbnail: thumbnail.clone(),
        });
    service.sync(true, false, &settings, &with_photo);
    let (status, _, body) = photo.join().unwrap();
    assert_eq!(status, 200);
    assert!(body.contains(&format!("\"id\":\"{id}\"")));
    // Packaged backgrounds cannot be deleted from the page.
    assert_eq!(
        post("/api/photo/delete", &cookie, r#"{"id":"dunes"}"#).0,
        422
    );

    // System actions are a fixed set; the page cannot enumerate or revoke other devices.
    assert_eq!(post("/api/action", &cookie, r#"{"action":"quit"}"#).0, 422);
    let (status, _, body) = post("/api/action", &cookie, r#"{"action":"refresh"}"#);
    assert_eq!(status, 200);
    assert!(!body.contains("\"devices\""));
    loop {
        if let Event::Action(action) = next_event(&service) {
            assert_eq!(action, "refresh");
            break;
        }
    }
    assert_eq!(
        post("/api/devices/remove", &cookie, r#"{"id":"nope"}"#).0,
        404
    );

    // JSON escaping can more than double a mapper field on the wire.
    let action = format!("buttons_1_text_{}", "\n".repeat(4096));
    let payload = serde_json::json!({"action":action}).to_string();
    assert_eq!(post("/api/action", &cookie, &payload).0, 200);
    loop {
        if let Event::Action(value) = next_event(&service) {
            assert_eq!(value, action);
            break;
        }
    }
    let too_large = serde_json::json!({"action":format!("{action}x")}).to_string();
    assert_eq!(post("/api/action", &cookie, &too_large).0, 422);
    assert_eq!(
        post(
            "/api/action",
            &cookie,
            r#"{"action":"buttons_1_uninstall"}"#
        )
        .0,
        422
    );

    // Unknown fields cannot reach other preferences.
    let (status, _, _) = post("/api/settings", &cookie, r#"{"hidden":["x"]}"#);
    assert_eq!(status, 422);

    let before: serde_json::Value = serde_json::from_str(&get("/api/settings", &cookie).2).unwrap();
    let (status, _, body) = post(
        "/api/settings?change=web_access",
        &cookie,
        &serde_json::to_string(&changed).unwrap(),
    );
    assert_eq!(status, 200);
    assert!(body.contains("\"web_access\":false"));
    let Event::Settings(revision, disabled) = next_event(&service) else {
        panic!("expected explicit web access shutdown")
    };
    assert!(!disabled.web_access);
    assert_eq!(
        disabled.guest_wifi,
        before["settings"]["guest_wifi"].as_bool().unwrap()
    );
    service.acknowledge(revision);

    // A save whose body is still arriving when web access is turned off is dropped.
    let mut late = TcpStream::connect(("127.0.0.1", PORT)).unwrap();
    let body = r#"{"clock24":false}"#;
    write!(
        late,
        "POST /api/settings HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nCookie: {cookie}\r\nX-Luma-Request: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        &body[..4]
    )
    .unwrap();
    thread::sleep(Duration::from_millis(200));
    service.sync(false, false, &settings, &catalog);
    thread::sleep(Duration::from_millis(200));
    let _ = late.write_all(&body.as_bytes()[4..]);
    let mut reply = Vec::new();
    let _ = late.read_to_end(&mut reply);
    assert!(!String::from_utf8_lossy(&reply).starts_with("HTTP/1.1 200"));
    assert!(service.receiver.try_recv().is_err());
    service.sync(true, false, &settings, &catalog);
    assert!(
        !upload_valid(),
        "re-enabling cannot revive an earlier upload"
    );
    thread::sleep(Duration::from_millis(400));

    // Leave a long poll waiting for its frame during revocation, alongside an upload.
    let mut waiting = TcpStream::connect(("127.0.0.1", PORT)).unwrap();
    waiting
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    write!(waiting, "GET /api/preview.jpg?known=10&wait=1 HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nCookie: {cookie}\r\n\r\n").unwrap();
    let Event::Preview { reply: capture, .. } = next_event(&service) else {
        panic!("expected preview")
    };
    let id = service.devices()[0].id.clone();
    let mut pending = TcpStream::connect(("127.0.0.1", PORT)).unwrap();
    pending
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    write!(pending, "POST /api/photo HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nCookie: {cookie}\r\nX-Luma-Request: 1\r\nContent-Type: image/jpeg\r\nContent-Length: 4\r\n\r\nj").unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !service.shared.lock().unwrap().uploading {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(upload(&cookie, "image/jpeg").0, 503);
    assert_eq!(
        service.devices()[0].last_ip,
        Some("127.0.0.1".parse().unwrap())
    );
    assert_eq!(post("/api/key", &cookie, r#"{"key":"ok"}"#).0, 200);
    let (_, grant) = service.next_event().unwrap();
    let grant = grant.unwrap();
    assert!(grant.valid());
    // A launcher request handed back by the modal must not bypass revocation.
    service.defer(Event::Launch("netflix".into()), Some(grant.clone()));
    assert_eq!(post("/api/key", &cookie, r#"{"key":"power"}"#).0, 200);
    catalog.content = initial_content;
    service.sync(true, false, &settings, &catalog);
    let content_revision = serde_json::from_str::<serde_json::Value>(
        &get("/api/settings", &cookie).2,
    )
    .unwrap()["content"]["revision"]
        .as_u64()
        .unwrap();
    let queued_cookie = cookie.clone();
    let queued_body = format!(
        r#"{{"appId":"org.litefin.app","epoch":"{}","revision":{content_revision}}}"#,
        crate::web_settings::content_epoch()
    );
    let queued = thread::spawn(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", PORT)).unwrap();
        write!(
            stream,
            "POST /api/content/jellyfin/playback HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nOrigin: http://127.0.0.1:{PORT}\r\nCookie: {queued_cookie}\r\nX-Luma-Request: 1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{queued_body}",
            queued_body.len()
        )
        .unwrap();
        let mut bytes = Vec::new();
        let _ = stream.read_to_end(&mut bytes);
        let reply = String::from_utf8_lossy(&bytes).into_owned();
        reply
            .split_once("\r\n\r\n")
            .and_then(|(head, _)| head.get(9..12))
            .and_then(|status| status.parse::<u16>().ok())
    });
    let delivery = loop {
        let delivery = service
            .receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("queued Content mutation event");
        if matches!(&delivery.event, Event::JellyfinPlayback { .. }) {
            break delivery;
        }
        assert!(service.accept(delivery).is_some());
    };
    service.forget(Some(&id)).unwrap();
    assert!(!grant.valid());
    assert_eq!(waiting.read(&mut [0]).unwrap(), 0);
    drop(capture);
    assert!(load_devices(&path).is_empty());
    assert_eq!(pending.read(&mut [0]).unwrap(), 0);
    assert!(service.accept(delivery).is_none());
    assert!(service.next_event().is_none());
    let queued_status = queued.join().unwrap();
    assert_ne!(
        queued_status,
        Some(200),
        "a revoked device's queued Content mutation is not acknowledged as applied"
    );
    let shared = service.shared.lock().unwrap();
    assert_eq!(shared.content_revision, content_revision);
    assert_eq!(shared.catalog.content.playback_app, "");
    drop(shared);
    assert_eq!(get("/api/settings", &cookie).0, 401);

    // A browser can forget itself, but not another device. Revoking all invalidates
    // queued operations as well as future requests, and survives a restart.
    let mut pair_another = || {
        service.sync(true, true, &settings, &catalog);
        let code = pairing(&service).pin;
        let (status, head, _) = post("/api/pair", "", &format!(r#"{{"pin":"{code}"}}"#));
        assert_eq!(status, 200);
        assert!(matches!(next_event(&service), Event::Paired(_)));
        service.sync(true, false, &settings, &catalog);
        head.lines()
            .find_map(|line| line.strip_prefix("Set-Cookie: "))
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned()
    };
    let first = pair_another();
    let second = pair_another();
    let other = service.devices()[1].id.clone();
    assert_eq!(
        post(
            "/api/devices/remove",
            &first,
            &format!(r#"{{"id":"{other}"}}"#)
        )
        .0,
        404
    );
    assert_eq!(post("/api/forget", &first, "{}").0, 200);
    assert_eq!(get("/api/settings", &first).0, 401);
    assert_eq!(get("/api/settings", &second).0, 200);
    assert_eq!(load_devices(&path).len(), 1);
    assert_eq!(
        post("/api/action", &second, r#"{"action":"refresh"}"#).0,
        200
    );
    service.forget(None).unwrap();
    assert!(service.next_event().is_none());
    assert_eq!(get("/api/settings", &second).0, 401);
    assert!(load_devices(&path).is_empty());

    // Turning web access off closes the server.
    service.sync(false, false, &settings, &catalog);
    thread::sleep(Duration::from_millis(400));
    assert!(TcpStream::connect(("127.0.0.1", PORT)).is_err());
    drop(service);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&thumbnail);
}

#[test]
fn every_input_icon_the_tv_offers_reaches_the_page() {
    for (icon, _) in crate::model::INPUT_ICONS {
        assert!(
            input_icon(&format!("/icon/input-{icon}.svg")).is_some(),
            "the page cannot load the {icon} input icon"
        );
    }
}
