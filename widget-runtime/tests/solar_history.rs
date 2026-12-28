use luma_widget_runtime::{HistoryStyle, Kind, Line, Source};
use serde_json::{Value, json};

fn demo() -> Source {
    Source {
        code: include_str!("../../skills/luma-widget/examples/solar-history.lua").into(),
        ..Default::default()
    }
}

#[test]
fn solar_history_uses_plant_readings_in_each_size_and_handles_absent_days() {
    let mut source = demo();
    let fixture = serde_json::from_str(include_str!(
        "../../skills/luma-widget/examples/solar-history.json"
    ))
    .unwrap();
    assert_eq!(source.inspect().unwrap().sizes, [[3, 2], [2, 2], [4, 2]]);
    for width in 2..=4 {
        source.size = Some([width, 2]);
        let (_, lines) = source.run(&Value::Null, &fixture).unwrap();
        let [Line::History(history)] = &lines[..] else {
            panic!()
        };
        assert_eq!(history.current, "482 W");
        assert_eq!(history.title, "Solar · Demo");
        assert_eq!(history.color, "#FFFFFF");
        assert_eq!(
            history.months.last().unwrap().days,
            [Some(1.42), Some(0.), None, None, Some(1.09), Some(0.32)]
        );
        let (_, empty) = source.run(&Value::Null, &json!({})).unwrap();
        assert_eq!(empty[1], Line::Text("No readings yet".into()));
    }
}

#[test]
fn solar_accepts_only_native_bindings_and_distinguishes_live_data_from_samples() {
    let source = demo();
    let fixture: Value = serde_json::from_str(include_str!(
        "../../skills/luma-widget/examples/solar-history.json"
    ))
    .unwrap();
    let live = json!({"status":{"solarman":true}});
    let (manifest, rows) = source.run_with(&Value::Null, &fixture, &live).unwrap();
    assert_eq!(
        manifest.provider,
        Some(luma_widget_runtime::Provider::Solarman)
    );
    let [Line::History(history)] = &rows[..] else {
        panic!()
    };
    assert_eq!(history.title, "Solar");
    let mut power_only = fixture.clone();
    power_only["history"] = json!([]);
    let (_, rows) = source.run_with(&Value::Null, &power_only, &live).unwrap();
    let [Line::History(chart)] = &rows[..] else {
        panic!()
    };
    assert_eq!(chart.current, "482 W");
    assert!(
        chart
            .months
            .last()
            .unwrap()
            .days
            .iter()
            .all(Option::is_none)
    );
    let (_, rows) = source
        .run_with(&Value::Null, &json!({"message":"Unavailable"}), &live)
        .unwrap();
    assert_eq!(
        rows,
        [Line::Text("Solar".into()), Line::Text("Unavailable".into())]
    );
    for mut binding in [
        json!({"lan":true}),
        json!({"url":"https://example.org/"}),
        json!({"feeds":{"a":{"url":"https://example.org/"}}}),
        json!({"images":{"a":{"url":"https://example.org/"}}}),
        json!({"actions":{"run":{"url":"https://example.org/", "method":"POST"}}}),
    ] {
        binding["code"] = json!(source.code);
        let script: Source = serde_json::from_value(binding).unwrap();
        assert!(script.inspect().is_err());
    }
}

#[test]
fn solar_monthly_generation_can_arrive_before_power_or_daily_detail() {
    let mut source = demo();
    let mut data = json!({
        "asOf":{"year":2026,"month":3,"day":4}, "history":[],
        "monthly":[{"year":2026,"month":3,"generationValue":0},
                   {"year":2025,"month":3,"generationValue":10.25}]
    });
    let live = json!({"status":{"solarman":true}});
    for width in 2..=4 {
        source.size = Some([width, 2]);
        let (_, lines) = source.run_with(&Value::Null, &data, &live).unwrap();
        let [Line::History(history)] = &lines[..] else {
            panic!()
        };
        assert_eq!(history.current, "–");
        assert_eq!(history.months[14].total, Some(10.25));
        assert_eq!(history.months[25].total, None);
        assert_eq!(history.months[26].total, Some(0.));
        assert_eq!(history.months[26].days, [None; 4]);
    }
    data["monthly"][0]["month"] = json!(4);
    assert!(source.run_with(&Value::Null, &data, &live).is_err());
}

#[test]
fn solar_chart_style_defaults_to_bars_and_can_switch_to_curve() {
    let mut source = demo();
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
    let mut source = demo();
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
fn offline_demo_preserves_leap_days_and_merges_split_months() {
    let source = demo();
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
    assert!(
        source
            .run_with(
                &now,
                &Value::Null,
                &json!({"status":{"data":{"stale":true}}})
            )
            .is_err()
    );
}
