use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
};
use time::UtcOffset;

fn now() -> OffsetDateTime {
    Date::from_calendar_date(2026, Month::December, 31)
        .unwrap()
        .midnight()
        .assume_offset(UtcOffset::from_hms(2, 0, 0).unwrap())
}

fn credentials() -> Credentials {
    Credentials {
        email: "owner@example.org".into(),
        password: "abc".into(),
        app_id: "app-1".into(),
        app_secret: "example-secret".into(),
    }
}

// Test builds cannot contact the public API. Read the entire request even when
// the headers and body arrive in separate TCP segments.
fn mock<T>(
    mut respond: impl FnMut(&str, &Value) -> (u16, Value) + Send + 'static,
    run: impl FnOnce(&Client) -> T,
) -> (T, Vec<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let mut client = Client::new();
    client.port = Some(addr.port());
    let server = thread::spawn(move || {
        let mut calls = Vec::new();
        for socket in listener.incoming() {
            let mut socket = socket.unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                if reader.read_line(&mut headers).unwrap() == 0 {
                    return calls;
                }
            }
            assert!(headers.starts_with("POST /"));
            let lower = headers.to_ascii_lowercase();
            assert!(lower.contains("content-type: application/json\r\n"));
            let len = lower
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            let body = serde_json::from_slice(&body).unwrap();
            let (status, reply) = respond(&headers, &body);
            calls.push(body);
            let data = reply.to_string();
            let location = if status == 307 {
                "Location: /unexpected\r\n"
            } else {
                ""
            };
            let _ = write!(
                socket,
                "HTTP/1.1 {status} Test\r\n{location}Connection: close\r\nContent-Length: {}\r\n\r\n{data}",
                data.len()
            );
        }
        calls
    });
    let result = run(&client);
    // An empty connection ends the accept loop, independently of the call count.
    drop(TcpStream::connect(addr));
    (result, server.join().unwrap())
}

#[test]
fn smart_login_keeps_only_a_bounded_session_and_selects_by_index() {
    let (result, calls) = mock(
        |headers, body| {
            if headers.starts_with("POST /account/v1.0/token?appId=app-1&language=en ") {
                assert!(!headers.to_lowercase().contains("authorization:"));
                assert_eq!(
                    body,
                    &json!({"email":"owner@example.org", "appSecret":"example-secret",
                "password":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"})
                );
                return (
                    200,
                    json!({"success":true,"access_token":"sample-token", "uid":42,
                "refresh_token":"unused", "expires_in":"5183999"}),
                );
            }
            assert!(headers.starts_with("POST /station/v1.0/list?language=en "));
            assert!(
                headers
                    .to_lowercase()
                    .contains("authorization: bearer sample-token\r\n")
            );
            assert_eq!(body, &json!({"page":1,"size":50,"userId":42}));
            let list: Vec<_> = (1..=51)
                .map(|id| {
                    json!({"id":id, "name":format!(" Home\n{id} "),
            "locationAddress":"private"})
                })
                .collect();
            (200, json!({"success":true,"stationList":list}))
        },
        |client| client.login(credentials(), now()),
    );
    assert_eq!(calls.len(), 2);
    let (mut session, names) = result.unwrap();
    assert_eq!(names.len(), 50);
    assert_eq!(names[0], "Home1");
    assert_eq!(session.station, 1);
    assert!(session.select(49));
    assert!(!session.select(50));
    let saved = serde_json::to_value(session).unwrap();
    assert_eq!(
        saved,
        json!({"token":"sample-token","uid":42,"expires":now().unix_timestamp()+5183999,
        "station":50})
    );
    let mut restored: Session = serde_json::from_value(saved).unwrap();
    assert!(restored.valid(now()));
    assert!(!restored.valid(now() + time::Duration::days(60)));
    restored.token.push('\n');
    assert!(!restored.valid(now()));
}

#[test]
fn invalid_credentials_rejections_and_oversize_replies_are_not_retried() {
    let client = Client::new();
    assert_eq!(
        client.login(Credentials::default(), now()).err(),
        Some(Error::Invalid)
    );
    for (status, data, expected) in [
        (307, json!({}), Error::Network),
        (401, json!({}), Error::Auth),
        (200, json!({"success":false,"code":"2101025"}), Error::Auth),
        (200, json!({"success":false,"code":2101019}), Error::Auth),
        (
            200,
            json!({"success":true,"access_token":"t\r\nX: ex", "expires_in":1200}),
            Error::Data,
        ),
        (
            200,
            json!({"success":true,"access_token":"t", "expires_in":0}),
            Error::Data,
        ),
        (
            200,
            json!({"data":"x".repeat(MAX_REPLY as usize)}),
            Error::Data,
        ),
    ] {
        let (result, calls) = mock(
            move |_, _| (status, data.clone()),
            |client| client.login(credentials(), now()),
        );
        assert_eq!(result.err(), Some(expected));
        assert_eq!(calls.len(), 1);
    }
    let (result, _) = mock(
        |headers, _| {
            if headers.contains("/token?") {
                (
                    200,
                    json!({"success":true, "access_token":"t", "expires_in":3600}),
                )
            } else {
                (200, json!({"success":true, "stationList":[]}))
            }
        },
        |client| client.login(credentials(), now()),
    );
    assert_eq!(result.err(), Some(Error::NoPlants));
}

fn full_page(headers: &str, body: &Value) -> (u16, Value) {
    assert!(
        headers
            .to_lowercase()
            .contains("authorization: bearer sample-token\r\n")
    );
    assert_eq!(body["stationId"], 10);
    assert_eq!(body["userId"], 42);
    if headers.contains("/realTime?") {
        return (
            200,
            json!({"success":true, "lastUpdateTime":now().unix_timestamp() - 900,
            "generationPower":482, "batterySoc":90}),
        );
    }
    assert!(headers.starts_with("POST /station/v1.0/history?language=en "));
    assert_eq!(body["timeType"], 2);
    let format = time::format_description::parse_borrowed::<3>("[year]-[month]-[day]").unwrap();
    let day = |key: &str| {
        Date::parse(body[key].as_str().unwrap(), &format)
            .unwrap()
            .to_julian_day()
    };
    let (start, end) = (day("startTime"), day("endTime"));
    assert!((0..30).contains(&(end - start)));
    let items: Vec<_> = (start..=end)
        .rev()
        .map(|key| {
            let date = Date::from_julian_day(key).unwrap();
            json!({"year":date.year(), "month":date.month() as u8, "day":date.day(),
            "generationValue":date.ordinal(), "useValue":12})
        })
        .collect();
    (
        200,
        json!({"success":true,"stationDataItems":items, "requestId":"private"}),
    )
}

#[test]
fn incremental_backfill_includes_leap_day_and_survives_cache_roundtrips() {
    let (result, calls) = mock(full_page, |client| {
        let session = test_session(now());
        let mut cache = Cache::default();
        for poll in 1..=18 {
            client.read(&session, &mut cache, now()).unwrap();
            assert_eq!(cache.days.len(), (30 + 60 * poll).min(1096));
            cache = serde_json::from_slice(&serde_json::to_vec(&cache).unwrap()).unwrap();
        }
        client.read(&session, &mut cache, now()).unwrap()
    });
    assert_eq!(calls.len(), 18 * 4 + 2);
    assert_eq!(calls[0]["startTime"], "2026-12-02");
    assert_eq!(calls[0]["endTime"], "2026-12-31");
    assert_eq!(calls[71]["startTime"], "2024-01-01");
    assert_eq!(result["asOf"], json!({"year":2026,"month":12,"day":31}));
    assert_eq!(
        result["realTime"],
        json!({"success":true,"generationPower":482.0})
    );
    let pages = result["history"].as_array().unwrap();
    let days: Vec<_> = pages
        .iter()
        .flat_map(|page| {
            assert_eq!(page["success"], true);
            let items = page["stationDataItems"].as_array().unwrap();
            assert!(items.len() <= 30);
            items
        })
        .collect();
    assert_eq!(days.len(), 1096);
    let template = crate::widgets::solar_template().unwrap();
    let (_, rows) = template
        .source
        .run_with(&Value::Null, &result, &json!({"status":{"solarman":true}}))
        .unwrap();
    let [luma_widget_runtime::Line::History(chart)] = &rows[..] else {
        panic!()
    };
    assert_eq!(chart.title, "Solar");
    assert_eq!(chart.months.len(), 36);
    assert_eq!(chart.current, "482 W");
    assert_eq!(
        *days[59],
        json!({"year":2024,"month":2,"day":29,"generationValue":60.0})
    );
}

#[test]
fn stale_future_or_missing_timestamps_never_become_live_power() {
    let unix = now().unix_timestamp();
    for ts in [
        json!(unix - 901),
        json!(unix + 1),
        json!(null),
        json!("invalid"),
    ] {
        assert_eq!(
            power(&json!({"lastUpdateTime":ts,"generationPower":1}), now()),
            None
        );
    }
    assert_eq!(
        power(
            &json!({"lastUpdateTime":unix.to_string(),"generationPower":0}),
            now()
        ),
        Some(0.)
    );
    assert_eq!(
        power(&json!({"lastUpdateTime":unix,"generationPower":-1}), now()),
        None
    );
}

#[test]
fn optional_failures_keep_history_and_retry_without_carrying_another_plant() {
    let (result, calls) = mock(
        |_, body| {
            if body["endTime"] == "2026-12-31" {
                return (
                    200,
                    json!({"success":true,"stationDataItems":[
                        {"year":2026,"month":12,"day":30,"generationValue":null},
                        {"year":2026,"month":12,"day":31,"generationValue":0}
                    ]}),
                );
            }
            (503, json!({}))
        },
        |client| {
            let mut session = test_session(now());
            let mut cache = Cache::default();
            cache.prepare(&session, 0, now().date().to_julian_day());
            cache
                .days
                .insert(now().date().to_julian_day() - 100, Some(999.));
            assert!(session.select(1));
            client.read(&session, &mut cache, now()).unwrap();
            client.read(&session, &mut cache, now()).unwrap()
        },
    );
    assert_eq!(calls.len(), 6);
    assert_eq!(calls[2], calls[5]);
    assert!(calls.iter().all(|body| body["stationId"] == 20));
    assert_eq!(
        result,
        json!({"asOf":{"year":2026,"month":12,"day":31},
        "realTime":{"success":true,"generationPower":null},
        "history":[{"success":true,"stationDataItems":[{"year":2026,"month":12,"day":31,"generationValue":0.0}]}]})
    );
}

#[test]
fn empty_pages_count_as_queried_and_sparse_output_respects_calendar_intervals() {
    let (result, calls) = mock(
        |headers, body| {
            if headers.contains("/realTime?") {
                return (200, json!({"success":true}));
            }
            let items = match body["endTime"].as_str().unwrap() {
                "2026-12-31" => json!([{"year":2026,"month":12,"day":31,"generationValue":1}]),
                "2026-12-01" => json!([{"year":2026,"month":12,"day":1,"generationValue":2}]),
                _ => {
                    return (
                        200,
                        json!({"success":true,"total":0,"stationDataItems":null}),
                    );
                }
            };
            (200, json!({"success":true,"stationDataItems":items}))
        },
        |client| {
            let mut cache = Cache::default();
            let session = test_session(now());
            client.read(&session, &mut cache, now()).unwrap();
            client.read(&session, &mut cache, now()).unwrap()
        },
    );
    assert_eq!(calls.len(), 8);
    assert_ne!(calls[3], calls[6]);
    let pages = result["history"].as_array().unwrap();
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0]["stationDataItems"][0]["day"], 1);
    assert_eq!(pages[1]["stationDataItems"][0]["day"], 31);
}

#[test]
fn invalid_history_pages_never_poison_the_cache() {
    let day = json!({"year":2026,"month":12,"day":31,"generationValue":1.0});
    for rows in [
        json!([[2026, 12, 31, 1]]),
        json!([day, day]),
        json!(vec![day.clone(); 31]),
        json!([{"year":2026,"month":12,"day":1,"generationValue":1}]),
        json!([{"year":2026,"month":12,"day":32,"generationValue":1}]),
        json!([{"year":2026,"month":12,"day":31,"generationValue":-1}]),
        json!([{"year":2026,"month":12,"day":31,"generationValue":1e10}]),
    ] {
        let mut cache = Cache::default();
        let (result, _) = mock(
            move |_, _| (200, json!({"success":true,"stationDataItems":rows})),
            |client| client.read(&test_session(now()), &mut cache, now()),
        );
        assert_eq!(result, Err(Error::Data));
        assert!(cache.days.is_empty());
    }
}
