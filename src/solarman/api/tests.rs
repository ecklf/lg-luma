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
    let parts = |key: &str| {
        body[key]
            .as_str()
            .unwrap()
            .split('-')
            .map(|part| part.parse::<i32>().unwrap())
            .collect::<Vec<_>>()
    };
    let start = parts("startTime");
    let end = parts("endTime");
    let items: Vec<_> = match body["timeType"].as_u64().unwrap() {
        2 => {
            assert_eq!(&start[..2], &end[..2]);
            assert!((0..30).contains(&(end[2] - start[2])));
            (start[2]..=end[2]).rev().map(|d| json!({"year":start[0],"month":start[1],"day":d,"generationValue":1,"useValue":12})).collect()
        }
        3 => {
            assert_eq!(start, [end[0], 1]);
            assert_eq!(end.len(), 2);
            assert!((1..=12).contains(&end[1]));
            (1..=end[1])
                .rev()
                .map(|m| json!({"year":end[0],"month":m,"generationValue":10*m}))
                .collect()
        }
        _ => panic!(),
    };
    (
        200,
        json!({"success":true,"stationDataItems":items, "requestId":"private"}),
    )
}

fn windows(calls: &[Value]) -> Vec<(u64, &str, &str)> {
    calls
        .iter()
        .filter_map(|body| {
            Some((
                body["timeType"].as_u64()?,
                body["startTime"].as_str()?,
                body["endTime"].as_str()?,
            ))
        })
        .collect()
}

fn days(plant: &Plant) -> Vec<&Value> {
    plant.readings["history"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|page| {
            assert_eq!(page["success"], true);
            let items = page["stationDataItems"].as_array().unwrap();
            assert!(items.len() <= 30);
            items
        })
        .collect()
}

#[test]
fn cold_poll_loads_only_current_periods_then_refreshes_today_and_power() {
    let (plant, calls) = mock(full_page, |client| {
        let session = test_session(now());
        let mut cache = Cache::default();
        let plant = client.read(&session, &mut cache, now()).unwrap();
        assert_eq!(plant.loaded, [Period::Year(2026), Period::Month(2026, 12)]);
        assert_eq!(plant.monthly[&2026][0], Some(10.));
        assert_eq!(plant.monthly[&2026][11], Some(120.));
        let mut restored = serde_json::from_slice(&serde_json::to_vec(&cache).unwrap()).unwrap();
        let next = client.read(&session, &mut restored, now()).unwrap();
        assert_eq!(next.monthly[&2026][11], Some(120.));
        assert_eq!(next.monthly[&2026][0], Some(10.));
        plant
    });
    assert_eq!(calls.len(), 6);
    assert_eq!(
        windows(&calls),
        [
            (2, "2026-12-01", "2026-12-30"),
            (2, "2026-12-31", "2026-12-31"),
            (3, "2026-01", "2026-12"),
            (2, "2026-12-31", "2026-12-31")
        ]
    );
    assert_eq!(plant.readings.as_object().unwrap().len(), 3);
    assert_eq!(
        plant.readings["asOf"],
        json!({"year":2026,"month":12,"day":31})
    );
    assert_eq!(
        plant.readings["realTime"],
        json!({"success":true,"generationPower":482.0})
    );
    assert_eq!(days(&plant).len(), 31);
    assert_eq!(
        *days(&plant)[0],
        json!({"year":2026,"month":12,"day":1,"generationValue":1.0})
    );
    let template = crate::widgets::solar_template().unwrap();
    let (_, rows) = template
        .source
        .run_with(
            &Value::Null,
            &plant.widget_data(),
            &json!({"status":{"solarman":true}}),
        )
        .unwrap();
    let [luma_widget_runtime::Line::History(chart)] = &rows[..] else {
        panic!()
    };
    assert_eq!(chart.title, "Solar");
    assert_eq!(chart.months.len(), 36);
    assert_eq!(chart.months[24].total, Some(10.));
    assert!(chart.months[24].days.iter().all(Option::is_none));
    assert_eq!(chart.months[35].total, Some(120.));
    assert_eq!(chart.current, "482 W");
}

#[test]
fn a_full_three_year_cache_with_monthly_totals_still_fits_the_widget() {
    let today = now().date();
    let mut cache = Cache::default();
    cache.prepare(&test_session(now()), now()).unwrap();
    for year in 2024..=2026 {
        cache.years.insert(
            year,
            Summary {
                queried: today.to_julian_day(),
                months: [Some(80.); 12],
                day_at_query: Some(1.),
            },
        );
        for month in 1..=12 {
            for day in month_days(year, month, today).unwrap() {
                cache.days.insert(day, Some(1.));
            }
        }
    }
    let plant = cache.snapshot(today, None).unwrap();
    assert_eq!(days(&plant).len(), 1096);
    let (_, rows) = crate::widgets::solar_template()
        .unwrap()
        .source
        .run_with(
            &Value::Null,
            &plant.widget_data(),
            &json!({"status":{"solarman":true}}),
        )
        .unwrap();
    let [luma_widget_runtime::Line::History(chart)] = &rows[..] else {
        panic!()
    };
    assert_eq!(chart.months[1].days.len(), 29);
    assert!(chart.months.iter().all(|m| m.total == Some(80.)));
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
fn details_are_on_demand_and_preserve_power_and_other_periods() {
    let (plant, calls) = mock(full_page, |client| {
        let session = test_session(now());
        let mut cache = Cache::default();
        let mut get = |period| {
            client
                .detail(&session, &mut cache, now(), period, Some(75.))
                .unwrap()
        };
        let annual = get(Period::Year(2024));
        assert!(days(&annual).is_empty());
        assert_eq!(annual.monthly[&2024][11], Some(120.));
        let month = get(Period::Month(2024, 2));
        assert_eq!(get(Period::Month(2024, 2)), month);
        assert_eq!(get(Period::Year(2024)), month);
        get(Period::Month(2025, 3))
    });
    assert_eq!(calls.len(), 4);
    assert_eq!(
        windows(&calls),
        [
            (3, "2024-01", "2024-12"),
            (2, "2024-02-01", "2024-02-29"),
            (2, "2025-03-01", "2025-03-30"),
            (2, "2025-03-31", "2025-03-31")
        ]
    );
    assert_eq!(plant.monthly.len(), 1);
    assert_eq!(plant.loaded.len(), 3);
    assert_eq!(plant.readings["realTime"]["generationPower"], 75.);
    assert_eq!(days(&plant).len(), 60);
    assert_eq!(days(&plant)[28]["day"], 29);
}

#[test]
fn old_daily_cache_is_accepted_but_never_shared_between_accounts_or_stations() {
    let first = Date::from_calendar_date(2024, Month::February, 1)
        .unwrap()
        .to_julian_day();
    let old: BTreeMap<_, _> = (first..first + 29)
        .map(|d| (d, (d == first).then_some(0.)))
        .collect();
    let old: Cache = serde_json::from_value(json!({"uid":42,"station":10,"days":old})).unwrap();
    let ((), calls) = mock(
        |_, _| (200, json!({"success":true,"stationDataItems":[]})),
        |client| {
            let mut session = test_session(now());
            let mut cache = old;
            let period = Period::Month(2024, 2);
            let plant = client
                .detail(&session, &mut cache, now(), period, None)
                .unwrap();
            assert_eq!(days(&plant).len(), 1);
            assert_eq!(plant.loaded, [period]);
            client
                .detail(&session, &mut cache, now(), Period::Year(2024), None)
                .unwrap();
            assert!(session.select(1));
            let other = client
                .detail(&session, &mut cache, now(), period, None)
                .unwrap();
            assert_eq!(other.loaded, [period]);
            assert!(days(&other).is_empty() && other.monthly.is_empty());
            session.uid = Some(99);
            client
                .detail(&session, &mut cache, now(), period, None)
                .unwrap();
        },
    );
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0]["timeType"], 3);
    assert_eq!(calls[1]["stationId"], 20);
    assert_eq!(calls[2]["userId"], 99);
}

#[test]
fn missing_and_zero_are_distinct_and_successfully_queried() {
    let (plant, calls) = mock(
        |_, body| {
            let rows = match body["endTime"].as_str() {
                Some("2026-12") => json!([{"year":2026,"month":12,"generationValue":12},
                {"year":2026,"month":2,"generationValue":0}]),
                Some("2026-12-31") => {
                    json!([{"year":2026,"month":12,"day":31,"generationValue":0}])
                }
                Some(_) => {
                    return (
                        200,
                        json!({"success":true,"total":0,"stationDataItems":null}),
                    );
                }
                None => return (503, json!({})),
            };
            (200, json!({"success":true,"stationDataItems":rows}))
        },
        |client| {
            let session = test_session(now());
            let mut cache = Cache::default();
            client.read(&session, &mut cache, now()).unwrap();
            for _ in 0..2 {
                for period in [Period::Month(2025, 2), Period::Year(2025)] {
                    client
                        .detail(&session, &mut cache, now(), period, None)
                        .unwrap();
                }
            }
            client.read(&session, &mut cache, now()).unwrap()
        },
    );
    assert_eq!(calls.len(), 8);
    assert_eq!(days(&plant).len(), 1);
    assert_eq!(days(&plant)[0]["generationValue"], 0.);
    assert_eq!(plant.monthly[&2026][1], Some(0.));
    assert_eq!(plant.monthly[&2026][11], Some(12.));
    assert_eq!(plant.monthly[&2025], [None; 12]);
    assert_eq!(plant.loaded.len(), 4);
    assert!(plant.readings["realTime"]["generationPower"].is_null());
}

#[test]
fn new_year_expires_open_periods_and_trims_the_calendar_window() {
    let (plant, calls) = mock(full_page, |client| {
        let mut cache = Cache::default();
        let session = test_session(now());
        client.read(&session, &mut cache, now()).unwrap();
        for period in [Period::Year(2024), Period::Month(2024, 2)] {
            client
                .detail(&session, &mut cache, now(), period, None)
                .unwrap();
        }
        let next = now() + time::Duration::days(1);
        let session = test_session(next);
        let plant = client.read(&session, &mut cache, next).unwrap();
        assert_eq!(plant.loaded, [Period::Year(2027), Period::Month(2027, 1)]);
        assert!(!plant.monthly.contains_key(&2024));
        assert_eq!(plant.monthly[&2026][11], None);
        assert_eq!(plant.monthly[&2026][10], Some(110.));
        assert_eq!(days(&plant).len(), 31);
        client
            .detail(&session, &mut cache, next, Period::Year(2026), None)
            .unwrap();
        client
            .detail(&session, &mut cache, next, Period::Month(2026, 12), None)
            .unwrap()
    });
    assert_eq!(
        windows(&calls[6..]),
        [
            (2, "2027-01-01", "2027-01-01"),
            (3, "2027-01", "2027-01"),
            (3, "2026-01", "2026-12"),
            (2, "2026-12-31", "2026-12-31")
        ]
    );
    assert_eq!(plant.monthly[&2026][11], Some(120.));
    assert_eq!(days(&plant).len(), 32);
}

#[test]
fn only_a_changed_complete_bounded_daily_sum_overrides_the_current_month() {
    let mut updates = [json!(1), json!(2), json!(1e9), Value::Null].into_iter();
    let (_, calls) = mock(
        move |headers, body| {
            let (status, mut data) = full_page(headers, body);
            if body["endTime"] == "2026-12-31" {
                data["stationDataItems"][0]["generationValue"] = updates.next().unwrap();
            }
            (status, data)
        },
        |client| {
            let mut cache = Cache::default();
            for expected in [120., 32., 120., 120.] {
                let plant = client
                    .read(&test_session(now()), &mut cache, now())
                    .unwrap();
                assert_eq!(plant.monthly[&2026][11], Some(expected));
            }
        },
    );
    assert_eq!(calls.len(), 10);
}

#[test]
fn partial_history_retries_each_failed_period_but_auth_always_fails_closed() {
    for failed_kind in [2, 3] {
        let mut failed = false;
        mock(
            move |headers, body| {
                if headers.contains("/realTime?") {
                    return (503, json!({}));
                }
                if !failed && body["timeType"] == failed_kind {
                    failed = true;
                    return (503, json!({}));
                }
                full_page(headers, body)
            },
            |client| {
                let mut cache = Cache::default();
                let mut poll = || {
                    client
                        .read(&test_session(now()), &mut cache, now())
                        .unwrap()
                };
                let partial = poll();
                assert_eq!(partial.loaded.len(), 1);
                assert_eq!(
                    partial.loaded.contains(&Period::Year(2026)),
                    failed_kind == 2
                );
                assert_eq!(poll().loaded.len(), 2);
            },
        );
    }
    for target in [json!(2), json!(3), Value::Null] {
        let (result, _) = mock(
            move |headers, body| {
                if body["timeType"] == target {
                    (401, json!({}))
                } else {
                    full_page(headers, body)
                }
            },
            |client| client.read(&test_session(now()), &mut Cache::default(), now()),
        );
        assert_eq!(result, Err(Error::Auth));
    }
}

#[test]
fn failed_details_resume_at_the_missing_page_and_do_not_poll_power() {
    let mut failed_year = false;
    let mut failed_day = false;
    let (_, calls) = mock(
        move |headers, body| {
            if body["endTime"] == "2025-12" && !failed_year {
                failed_year = true;
                return (503, json!({}));
            }
            if body["endTime"] == "2025-01-31" && !failed_day {
                failed_day = true;
                return (503, json!({}));
            }
            full_page(headers, body)
        },
        |client| {
            let mut cache = Cache::default();
            let session = test_session(now());
            let mut get = |period| client.detail(&session, &mut cache, now(), period, Some(19.));
            for period in [Period::Year(2025), Period::Month(2025, 1)] {
                assert_eq!(get(period), Err(Error::Network));
                let plant = get(period).unwrap();
                assert!(plant.loaded.contains(&period));
                assert_eq!(plant.monthly[&2025][0], Some(10.));
                assert_eq!(plant.readings["realTime"]["generationPower"], 19.);
            }
        },
    );
    assert_eq!(calls.len(), 5);
    assert_eq!(calls[3], calls[4]);
}

#[test]
fn invalid_history_pages_never_poison_the_cache() {
    let date = now().replace_date(Date::from_calendar_date(2026, Month::April, 10).unwrap());
    let day = json!({"year":2026,"month":4,"day":1,"generationValue":1.0});
    let month = json!({"year":2026,"month":4,"generationValue":1.0});
    let daily = Period::Month(2026, 4);
    let year = Period::Year(2026);
    for (period, rows) in [
        (daily, json!([[2026, 4, 1, 1]])),
        (daily, json!([day, day])),
        (daily, json!(vec![day.clone(); 31])),
        (daily, json!([month])),
        (
            daily,
            json!([{"year":2026,"month":4,"day":11,"generationValue":1}]),
        ),
        (
            daily,
            json!([{"year":2026,"month":4,"day":1,"generationValue":-1}]),
        ),
        (year, json!([month, month])),
        (year, json!(vec![month.clone(); 13])),
        (year, json!([{"year":2026,"month":0,"generationValue":0}])),
        (year, json!([{"year":2026,"month":5,"generationValue":1}])),
        (year, json!([{"year":2025,"month":4,"generationValue":1}])),
        (year, json!([{"year":"2026","month":4,"generationValue":1}])),
        (year, json!([{"year":2026,"month":4,"generationValue":"4"}])),
        (
            year,
            json!([{"year":2026,"month":4,"generationValue":1e10}]),
        ),
    ] {
        let mut cache = Cache::default();
        let (result, _) = mock(
            move |_, _| (200, json!({"success":true,"stationDataItems":rows})),
            |client| client.detail(&test_session(date), &mut cache, date, period, None),
        );
        assert_eq!(result, Err(Error::Data));
        assert!(cache.days.is_empty() && cache.years.is_empty());
    }
    for period in [
        Period::Month(2026, 0),
        Period::Month(2026, 5),
        Period::Month(2024, 13),
        Period::Month(2023, 1),
        Period::Year(2023),
        Period::Year(2027),
    ] {
        assert_eq!(
            Client::new().detail(
                &test_session(date),
                &mut Cache::default(),
                date,
                period,
                None
            ),
            Err(Error::Invalid)
        );
    }
}
