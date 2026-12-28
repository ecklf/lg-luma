//! Solar is an ordinary connected script. These tests stand in for the SOLARMAN API and
//! Luma's scheduler, which have their own tests.
use luma_widget_runtime::{History, HistoryStyle, Kind, Line, Request, Source};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn solar() -> Source {
    Source {
        code: include_str!("../../skills/luma-widget/examples/solar-history.lua").into(),
        ..Default::default()
    }
}

/// The same script over three years of made-up readings.
fn sampled() -> Source {
    Source {
        code: include_str!("../../tools/solar-sample.lua")
            .replace("--[[solar-history.lua]]", &solar().code),
        ..Default::default()
    }
}

fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../skills/luma-widget/examples/solar-history.json"
    ))
    .unwrap()
}

fn day(year: i32, month: u8, day: u8) -> Value {
    json!({"year":year,"month":month,"day":day})
}

fn chart(source: &Source, time: &Value, context: &Value) -> History {
    let (_, rows) = source.run_with(time, &Value::Null, context).unwrap();
    let [Line::History(history)] = &rows[..] else {
        panic!("{rows:?}")
    };
    (**history).clone()
}

fn plan(time: &Value, view: Value) -> BTreeMap<String, Request> {
    let context = json!({"history":view});
    solar().plan(time, &context).unwrap().requests
}

fn call(request: &Request) -> (String, Value) {
    let parts: Value = serde_json::from_str(&request.identity()).unwrap();
    assert_eq!(parts[0], "POST");
    assert_eq!(parts[2], json!({"language":"en"}));
    assert_eq!(parts[3]["stationId"], "{account}");
    assert_eq!(parts[3]["userId"], "{user}");
    (parts[1].as_str().unwrap().into(), parts[3].clone())
}

/// `(timeType, startTime, endTime, refresh)` of each history request, oldest first.
fn windows(requests: &BTreeMap<String, Request>) -> Vec<(i64, String, String, u32)> {
    let mut windows: Vec<_> = requests
        .values()
        .map(|request| (call(request), request.refresh.unwrap()))
        .filter(|((path, _), _)| path == "/station/v1.0/history")
        .map(|((_, body), refresh)| {
            let text = |key: &str| body[key].as_str().unwrap().to_owned();
            let kind = body["timeType"].as_i64().unwrap();
            (kind, text("startTime"), text("endTime"), refresh)
        })
        .collect();
    windows.sort_by(|a, b| a.1.cmp(&b.1));
    windows
}

fn reply(request: &Request) -> Value {
    let (path, body) = call(request);
    if path == "/station/v1.0/realTime" {
        return json!({"success":true,"generationPower":482,"lastUpdateTime":1000,"batterySoc":90});
    }
    let parts = |key: &str| -> Vec<i32> {
        let text = body[key].as_str().unwrap();
        text.split('-').map(|part| part.parse().unwrap()).collect()
    };
    let (start, end) = (parts("startTime"), parts("endTime"));
    let items: Vec<_> = if body["timeType"] == 2 {
        assert_eq!(start[..2], end[..2]);
        assert!((0..30).contains(&(end[2] - start[2])));
        (start[2]..=end[2])
            .rev()
            .map(|d| json!({"year":start[0],"month":start[1],"day":d,"generationValue":1,"useValue":12}))
            .collect()
    } else {
        assert_eq!(start, [end[0], 1]);
        (1..=end[1])
            .map(|m| json!({"year":end[0],"month":m,"generationValue":10 * m}))
            .collect()
    };
    json!({"success":true,"stationDataItems":items,"requestId":"private"})
}

fn live(requests: &BTreeMap<String, Request>) -> Value {
    let feeds: BTreeMap<_, _> = requests.iter().map(|(n, r)| (n, reply(r))).collect();
    json!({"feeds":feeds,"status":{"feeds":{"power":{"updated":1900,"stale":false}}}})
}

#[test]
fn a_poll_asks_for_today_and_browsing_adds_only_the_visible_period() {
    let today = day(2026, 12, 31);
    let current = [
        (3, "2026-01".into(), "2026-12".into(), 86400),
        (2, "2026-12-01".into(), "2026-12-30".into(), 86400),
        (2, "2026-12-31".into(), "2026-12-31".into(), 300),
    ];
    assert_eq!(windows(&plan(&today, Value::Null)), current);
    assert_eq!(plan(&today, Value::Null)["power"].refresh, Some(300));

    let view = json!({"year":2024,"month":1,"yearly":false});
    let browsed = plan(&today, view);
    assert_eq!(browsed.len(), 7);
    let mut expected = vec![
        (3, "2024-01".into(), "2024-12".into(), 2_592_000),
        (2, "2024-01-01".into(), "2024-01-30".into(), 2_592_000),
        (2, "2024-01-31".into(), "2024-01-31".into(), 2_592_000),
    ];
    expected.extend(current.clone());
    assert_eq!(windows(&browsed), expected);
    let year = plan(&today, json!({"year":2025,"month":7,"yearly":true}));
    assert_eq!(windows(&year)[0].1, "2025-01");
    assert_eq!(year.len(), 5);
    // A leap day belongs to February, and the first of a month is a single day.
    let leap = plan(
        &day(2026, 3, 1),
        json!({"year":2024,"month":2,"yearly":false}),
    );
    let leap = windows(&leap);
    assert!(leap.iter().any(|w| w.2 == "2024-02-29"));
    assert!(
        leap.iter()
            .any(|w| (w.1.as_str(), w.2.as_str()) == ("2026-03-01", "2026-03-01"))
    );
}

#[test]
fn live_replies_fill_the_chart_and_keep_totals_apart_from_days() {
    let today = day(2026, 12, 31);
    let history = chart(&solar(), &today, &live(&plan(&today, Value::Null)));
    assert_eq!(
        (history.title.as_str(), history.current.as_str()),
        ("Solar", "482 W")
    );
    assert_eq!(history.months.len(), 36);
    assert_eq!(history.months[24].total, Some(10.));
    assert!(history.months[24].days.iter().all(Option::is_none));
    assert_eq!(history.months[35].total, Some(120.));
    assert_eq!(history.months[35].days, [Some(1.); 31]);
    let view = json!({"year":2024,"month":1,"yearly":false});
    let browsed = chart(&solar(), &today, &live(&plan(&today, view)));
    assert_eq!(browsed.months[0].days, [Some(1.); 31]);
    assert_eq!(browsed.months[0].total, Some(10.));
    assert_eq!(browsed.months[35], history.months[35]);
}

#[test]
fn complete_days_overtake_an_older_monthly_total_but_gaps_never_do() {
    let time = day(2026, 3, 4);
    let render = |total: Value, values: [Value; 4]| {
        let items: Vec<_> = values
            .into_iter()
            .enumerate()
            .map(|(i, v)| json!({"year":2026,"month":3,"day":i + 1,"generationValue":v}))
            .collect();
        let context = json!({"feeds":{
            "y2026":{"stationDataItems":[{"year":2026,"month":3,"generationValue":total}]},
            "d202603_1":{"stationDataItems":items}
        }});
        chart(&solar(), &time, &context).months.pop().unwrap()
    };
    let four = [json!(1), json!(2), json!(3), json!(4)];
    assert_eq!(render(json!(9), four.clone()).total, None);
    assert_eq!(render(json!(10.4), four.clone()).total, Some(10.4));
    let mut gap = four;
    gap[1] = Value::Null;
    let month = render(json!(5), gap);
    assert_eq!(month.total, Some(5.));
    assert_eq!(month.days, [Some(1.), None, Some(3.), Some(4.)]);
}

#[test]
fn old_missing_or_failed_power_is_never_shown_as_live() {
    let time = day(2026, 12, 6);
    let current = |power: Value, status: Value| {
        let mut context = fixture();
        context["feeds"]["power"] = power;
        context["status"] = json!({"feeds":{"power":status}});
        chart(&solar(), &time, &context).current
    };
    let at = |seen: Value| json!({"generationPower":482,"lastUpdateTime":seen});
    let fresh = json!({"updated":1900,"stale":false});
    assert_eq!(current(at(json!(1000)), fresh.clone()), "482 W");
    assert_eq!(current(at(json!("1000")), fresh.clone()), "482 W");
    for (power, status) in [
        (at(json!(999)), fresh.clone()),
        (at(json!(1901)), fresh.clone()),
        (at(Value::Null), fresh.clone()),
        (
            json!({"generationPower":null,"lastUpdateTime":1900}),
            fresh.clone(),
        ),
        (json!({"generationPower":-1,"lastUpdateTime":1900}), fresh),
        (at(json!(1900)), json!({"updated":1900,"stale":true})),
        (Value::Null, json!({"stale":true})),
    ] {
        assert_eq!(current(power.clone(), status), "–", "{power}");
    }
}

#[test]
fn readings_appear_in_each_size_and_absent_days_stay_empty() {
    let mut source = solar();
    assert_eq!(source.inspect().unwrap().sizes, [[3, 2], [2, 2], [4, 2]]);
    for width in 2..=4 {
        source.size = Some([width, 2]);
        let history = chart(&source, &day(2026, 12, 6), &fixture());
        assert_eq!(
            (history.title.as_str(), history.color.as_str()),
            ("Solar", "#FFFFFF")
        );
        assert_eq!(history.current, "482 W");
        assert_eq!(
            history.months.last().unwrap().days,
            [Some(1.42), Some(0.), None, None, Some(1.09), Some(0.32)]
        );
        let nothing = json!({});
        let (_, rows) = source
            .run_with(&day(2026, 12, 6), &Value::Null, &nothing)
            .unwrap();
        assert_eq!(rows[0], Line::Text("Solar".into()));
        assert_eq!(rows[1], Line::Text("No readings yet".into()));
    }
}

#[test]
fn malformed_replies_are_ignored_instead_of_breaking_the_card() {
    let context = json!({"feeds":{
        "y2026":{"stationDataItems":null},
        "power":{"generationPower":"x"},
        "d202612_1":{"stationDataItems":[
            {"year":2026,"month":12,"day":2,"generationValue":1},
            {"year":2026,"month":13,"day":1,"generationValue":1},
            {"year":1999,"month":12,"day":1,"generationValue":1},
            {"year":2026,"month":12,"day":31,"generationValue":1},
            {"year":2026,"month":12,"day":3,"generationValue":-1},
            {"year":null,"month":12,"day":4,"generationValue":1},
            {"generationValue":1}
        ]}
    }});
    let history = chart(&solar(), &day(2026, 12, 6), &context);
    let days = &history.months.last().unwrap().days;
    assert_eq!(days, &[None, Some(1.), None, None, None, None]);
}

#[test]
fn it_signs_in_only_at_solarman_and_takes_no_other_data() {
    let manifest = solar().inspect().unwrap();
    assert_eq!(manifest.provider, None);
    let connection = manifest.connection.unwrap();
    assert!(connection.accepts("https://globalapi.solarmanpv.com"));
    let keys: Vec<_> = connection
        .login
        .unwrap()
        .fields
        .iter()
        .map(|f| f.key.clone())
        .collect();
    assert_eq!(keys, ["email", "password", "app_id", "app_secret"]);
    for mut binding in [
        json!({"lan":true}),
        json!({"url":"https://example.org/"}),
        json!({"feeds":{"a":{"url":"https://example.org/"}}}),
        json!({"images":{"a":{"url":"https://example.org/"}}}),
    ] {
        binding["code"] = json!(solar().code);
        let script: Source = serde_json::from_value(binding).unwrap();
        assert!(script.inspect().is_err());
    }
}

#[test]
fn solar_chart_style_defaults_to_bars_and_can_switch_to_curve() {
    let mut source = sampled();
    let manifest = source.inspect().unwrap();
    let field = &manifest.settings[3];
    assert_eq!(field.key, "chartStyle");
    assert_eq!(field.kind, Kind::Select);
    assert_eq!(field.options, ["Bars", "Curve"]);
    assert_eq!(field.default, "Bars");
    let now = json!({"year":2026,"month":12,"day":31});
    for (settings, expected) in [
        (json!({}), HistoryStyle::Bars),
        (json!({"chartStyle":"Curve"}), HistoryStyle::Curve),
        (json!({"chartStyle":"Bars"}), HistoryStyle::Bars),
    ] {
        source.settings = settings.to_string();
        let (_, rows) = source.run(&now, &Value::Null).unwrap();
        let [Line::History(history)] = &rows[..] else {
            panic!()
        };
        assert_eq!(history.style, expected);
    }
    for invalid in [json!("curve"), json!("Line"), json!(false)] {
        source.settings = json!({"chartStyle":invalid}).to_string();
        assert!(source.inspect().is_err());
    }
}

#[test]
fn solar_pricing_is_optional_and_validated_per_installation() {
    let mut source = sampled();
    let now = json!({"year":2026,"month":8,"day":23});
    for (settings, price) in [
        (json!({}), json!({"rate":0.28,"currency":"EUR"})),
        (
            json!({"pricePerKwh":0.0028,"currency":"USD"}),
            json!({"rate":0.0028,"currency":"USD"}),
        ),
        (json!({"pricePerKwh":0}), Value::Null),
    ] {
        source.settings = settings.to_string();
        let (_, rows) = source.run(&now, &Value::Null).unwrap();
        let [Line::History(history)] = &rows[..] else {
            panic!()
        };
        assert_eq!(serde_json::to_value(&history.price).unwrap(), price);
    }
    for invalid in [
        json!({"pricePerKwh":-0.01}),
        json!({"pricePerKwh":"28"}),
        json!({"currency":"ZZZ"}),
        json!({"barColor":"#xyz123"}),
        json!({"barColor":"#abc"}),
    ] {
        source.settings = invalid.to_string();
        assert!(source.inspect().is_err());
    }
}

#[test]
fn three_years_include_leap_days_and_a_partial_month() {
    let source = sampled();
    let now = json!({"year":2026, "month":12,"day":31});
    let (_, rows) = source.run(&now, &Value::Null).unwrap();
    let [Line::History(history)] = &rows[..] else {
        panic!()
    };
    assert_eq!(history.months.len(), 36);
    assert_eq!(history.months[1].days.len(), 29);
    assert_eq!(history.months[13].days.len(), 28);
    assert_eq!(history.months[35].days.len(), 31);
    assert!(
        history
            .months
            .iter()
            .flat_map(|m| &m.days)
            .all(Option::is_some)
    );
    let (_, earlier) = source
        .run(&json!({"year":2026,"month":12,"day":1}), &Value::Null)
        .unwrap();
    let [Line::History(partial)] = &earlier[..] else {
        panic!()
    };
    assert_eq!(partial.months[35].days, history.months[35].days[..1]);
    assert_eq!(partial.months[..35], history.months[..35]);
}
