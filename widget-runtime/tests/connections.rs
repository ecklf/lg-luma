use luma_widget_runtime::{Line, Manifest, SDK, Server, Source};
use serde_json::{Value, json};

const HOME_ASSISTANT: &str = include_str!("../../skills/luma-widget/examples/home-assistant.lua");
const SONARR: &str = include_str!("../../skills/luma-widget/examples/sonarr.lua");

fn source(code: &str) -> Source {
    Source {
        code: code.into(),
        ..Default::default()
    }
}

fn script(fields: &str) -> Source {
    source(&format!(
        "return {{name='Test',size={{1,1}},render=function() return ui.card{{ui.text('x')}} end,{fields}}}"
    ))
}

const LAN: &str = "sdk=2,connection={server='lan',token='bearer'}";

#[test]
fn scripts_name_one_server_and_a_token_header() {
    let connection = |fields: &str| script(fields).inspect().unwrap().connection.unwrap();
    let lan = connection(&format!("{LAN},requests={{}}"));
    assert_eq!(
        (lan.server.clone(), lan.header.clone()),
        (Server::Lan, None)
    );
    assert!(lan.accepts("http://192.168.1.10:8123"));
    assert!(!lan.accepts("https://example.org") && !lan.accepts("192.168.1.10"));
    let fixed = connection(
        "sdk=2,connection={server='https://api.example.org',token={header='X-Api-Key'}},requests={}",
    );
    assert_eq!(fixed.header.as_deref(), Some("X-Api-Key"));
    assert!(fixed.accepts("https://api.example.org"));
    assert!(!fixed.accepts("https://api.example.org.evil.example"));

    let manifest = script(&format!("{LAN},requests={{}}")).inspect().unwrap();
    let saved = serde_json::to_value(&manifest).unwrap();
    assert_eq!(saved["connection"], json!({"server":"lan"}));
    assert_eq!(serde_json::from_value::<Manifest>(saved).unwrap(), manifest);
    let plain = serde_json::to_value(script("").inspect().unwrap()).unwrap();
    assert!(plain.get("connection").is_none());
}

#[test]
fn unsafe_or_unclear_connections_are_rejected() {
    let newer = format!("sdk={}", SDK + 1);
    for (fields, expected) in [
        (newer.as_str(), "supports up to"),
        ("sdk=0", "supports up to"),
        (
            "connection={server='lan',token='bearer'},requests={}",
            "sdk = 2",
        ),
        ("sdk=2,requests={}", "need a connection"),
        (LAN, "needs requests"),
        (
            "sdk=2,connection={server='http://example.org',token='bearer'},requests={}",
            "server",
        ),
        (
            "sdk=2,connection={server='https://example.org/v1',token='bearer'},requests={}",
            "server",
        ),
        (
            "sdk=2,connection={server='https://10.0.0.1',token='bearer'},requests={}",
            "server",
        ),
        (
            "sdk=2,connection={server='lan',token='abc123'},requests={}",
            "token must be",
        ),
        (
            "sdk=2,connection={server='lan'},requests={}",
            "token must be",
        ),
        (
            "sdk=2,connection={server='lan',token={header='Cookie'}},requests={}",
            "X- name",
        ),
        (
            "sdk=2,connection={server='lan',token={header='X-A\\r\\nHost'}},requests={}",
            "X- name",
        ),
        (
            "sdk=2,connection={server='lan',token='bearer',lan=true},requests={}",
            "Expected only",
        ),
        (
            "sdk=2,provider='weather',connection={server='lan',token='bearer'},requests={}",
            "supplies all",
        ),
    ] {
        let error = script(fields).inspect().unwrap_err();
        assert!(error.contains(expected), "{fields}: {error}");
    }
    for request in [
        "{path='api'}",
        "{path='/api?x=1'}",
        "{path='/a b'}",
        "{path='/a#b'}",
        "{path='/a',refresh=59}",
        "{path='/a',query={x={}}}",
        "{path='/a',method='POST'}",
        "{url='https://example.org'}",
    ] {
        let source = script(&format!("{LAN},requests={{one={request}}}"));
        assert!(source.inspect().is_err(), "{request}");
    }
    let many = |count: usize, image: bool| {
        let list: String = (0..count)
            .map(|i| format!("r{i}={{path='/{i}',image={image}}},"))
            .collect();
        script(&format!("{LAN},requests={{{list}}}"))
            .inspect()
            .is_ok()
    };
    assert!(many(3, false) && !many(4, false) && many(2, true) && !many(3, true));
}

#[test]
fn a_connection_is_the_only_source_of_data() {
    let mut widget = script(&format!("{LAN},requests={{}}"));
    widget.url = "https://example.org/data".into();
    assert!(widget.inspect().is_err());
    widget.url.clear();
    widget.feeds = serde_json::from_value(json!({"a":{"url":"https://example.org/a"}})).unwrap();
    assert!(widget.inspect().is_err());
    widget.feeds.clear();
    widget.lan = true;
    assert!(widget.inspect().is_err());
    widget.lan = false;
    widget.actions = serde_json::from_value(json!({"open":{"app":"com.example.app"}})).unwrap();
    assert!(widget.inspect().is_ok());
}

#[test]
fn a_function_builds_requests_from_settings_and_values_are_encoded() {
    let build = |settings: Value, fields: &str| {
        let mut widget = script(&format!("{LAN},{fields}"));
        widget.settings = settings.to_string();
        widget.requests(&json!({"year":2026}), &Value::Null)
    };
    let fields = "requests=function(ctx) return {a={path='/list',refresh=600,
        query={q=ctx.settings.q,year=ctx.time.year,all=true}}} end";
    let requests = build(json!({"q":"a&b=c/ü"}), fields).unwrap();
    assert_eq!(requests["a"].refresh, Some(600));
    let text = format!("{:?}", requests["a"]);
    assert!(
        text.contains("/list?all=true&q=a%26b%3Dc%2F%C3%BC&year=2026"),
        "{text}"
    );
    let path = "requests=function(ctx) return {a={path='/states/'..ctx.settings.q}} end";
    assert!(build(json!({"q":"sensor.power"}), path).is_ok());
    assert!(build(json!({"q":"a?admin=1"}), path).is_err());
    assert!(
        build(
            json!({"q":"x"}),
            "requests=function() while true do end end"
        )
        .is_err()
    );
}

#[test]
fn examples_render_samples_and_survive_missing_readings() {
    for (code, sample, expected) in [
        (
            HOME_ASSISTANT,
            include_str!("../../skills/luma-widget/examples/home-assistant.json"),
            "14.2 °C",
        ),
        (
            SONARR,
            include_str!("../../skills/luma-widget/examples/sonarr.json"),
            "Sonarr · 3",
        ),
    ] {
        let widget = source(code);
        let requests = widget.requests(&Value::Null, &Value::Null).unwrap();
        let context: Value = serde_json::from_str(sample).unwrap();
        for name in requests.keys() {
            assert!(context["feeds"].get(name).is_some(), "sample lacks {name}");
        }
        let (_, rows) = widget
            .run_with(&Value::Null, &Value::Null, &context)
            .unwrap();
        assert!(serde_json::to_string(&rows).unwrap().contains(expected));
        for feeds in [
            json!({}),
            json!({"sensor":null,"queue":null}),
            json!({"sensor":{},"queue":{"records":[]}}),
        ] {
            let (_, rows) = widget
                .run_with(&Value::Null, &Value::Null, &json!({"feeds":feeds}))
                .unwrap();
            assert!(matches!(rows[0], Line::Text(_)));
        }
    }
}
