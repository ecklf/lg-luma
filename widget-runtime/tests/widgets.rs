use luma_widget_runtime::{Line, Source, validate_url};
use serde_json::json;

fn widget(code: &str) -> Source {
    Source {
        code: code.into(),
        ..Default::default()
    }
}

#[test]
fn example_widgets_accept_mock_data() {
    let time = json!({"hour":9,"minute":4,"unix":60});
    let (_, clock) = widget(include_str!("../../skills/luma-widget/examples/clock.lua"))
        .run(&time, &json!(null))
        .unwrap();
    assert_eq!(clock[1], Line::Headline("09:04".into()));
    let forecast = json!({"daily":{"temperature_2m_min":[5,6,7],"temperature_2m_max":[11,12,13],"time":["Mon","Tue","Wed"]}});
    let (_, rows) = widget(include_str!(
        "../../skills/luma-widget/examples/forecast.lua"
    ))
    .run(&time, &forecast)
    .unwrap();
    assert_eq!(rows[1], Line::Headline("5° – 11°".into()));
    let quotes = json!({"quotes":[{},{"symbol":"ACME","price":23,"history":[0,0.5,1]}]});
    let (_, rows) = widget(include_str!(
        "../../skills/luma-widget/examples/watchlist.lua"
    ))
    .run(&time, &quotes)
    .unwrap();
    assert_eq!(rows[0], Line::Text("ACME".into()));
}

#[test]
fn rejects_escape_attempts_runaways_and_invalid_output() {
    for code in [
        "while true do end",
        "local a={} while true do a={a,a,a,a,a,a,a,a} end",
        "return require('io')",
        "return load('return 1')()",
        "return ('x'):rep(999999)",
        "return pcall(function() while true do end end)",
        "return {name='x',size={1,1},render=function() return {ui.progress(0/0)} end}",
        "return {name='x',size={1,1},render=function() while true do end end}",
        "local s='xxxxx' for i=1,30 do s=s..s end return s",
    ] {
        assert!(widget(code).run(&json!({}), &json!({})).is_err(), "{code}");
    }
}

#[test]
fn network_is_explicit_and_local_is_separate() {
    assert!(validate_url(
        "https://mirror.example.org/v1/forecast?latitude=50",
        false
    ));
    assert!(validate_url("http://192.168.1.9:8080/status", true));
    for url in [
        "http://example.org",
        "https://127.0.0.1:3001",
        "https://[::1]",
        "https://169.254.169.254",
        "https://user:pass@feed.example.org",
        "file:///tmp/x",
    ] {
        assert!(!validate_url(url, false) && !validate_url(url, true));
    }
    assert!(!validate_url("https://192.168.1.9", false));
    assert!(!validate_url("https://mirror.example.org", true));
}
