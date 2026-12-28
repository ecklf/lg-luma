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
            "X- header",
        ),
        (
            "sdk=2,connection={server='lan',token={header='X-A\\r\\nHost'}},requests={}",
            "X- header",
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
        "{path='/a',method='DELETE'}",
        "{path='/a',body={x=1}}",
        "{path='/a',method='POST',body={x='{password}'}}",
        "{path='/a',query={x='{account}'}}",
        "{path='/a',refresh=2592001}",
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
    assert!(many(8, false) && !many(9, false) && many(6, true) && !many(7, true));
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
        widget
            .plan(&json!({"year":2026}), &Value::Null)
            .map(|plan| plan.requests)
    };
    let fields = "requests=function(ctx) return {a={path='/list',refresh=600,
        query={q=ctx.settings.q,year=ctx.time.year,all=true}}} end";
    let requests = build(json!({"q":"a&b=c/ü"}), fields).unwrap();
    assert_eq!(requests["a"].refresh, Some(600));
    assert_eq!(
        requests["a"].identity(),
        r#"["GET","/list",{"all":true,"q":"a&b=c/ü","year":2026},null,false]"#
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
        let requests = widget.plan(&Value::Null, &Value::Null).unwrap().requests;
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

#[test]
fn logins_name_their_details_and_only_the_login_may_use_them() {
    let login = |login: &str, request: &str| {
        script(&format!(
            "sdk=2,connection={{server='lan',token='bearer',login={{{login}}}}},
            requests={{one={{path='/a',method='POST',body={{x={request}}}}}}}"
        ))
        .inspect()
    };
    let good = "fields={{key='user',label='User'},{key='password',type='password'}},token='token',
        request={path='/login',body={user='{user}',password='{password:sha256}'}},keep={id='user.id'}";
    let manifest = login(good, "'{id}'").unwrap();
    let saved = serde_json::to_value(&manifest).unwrap();
    assert_eq!(serde_json::from_value::<Manifest>(saved).unwrap(), manifest);
    let fields = manifest.connection.unwrap().login.unwrap().fields;
    assert_eq!(fields[0].label.as_deref(), Some("User"));
    assert_eq!(fields[1].label, None);
    // Not even a hash of what the owner typed is available after signing in.
    for request in [
        "'{password}'",
        "'{password:sha256}'",
        "'{user}'",
        "'{account}'",
        "'{id:sha256}'",
    ] {
        assert!(login(good, request).is_err(), "{request}");
    }
    for (from, to) in [
        ("token='token'", "token='a b'"),
        ("label='User'", "type='text'"),
        ("type='password'", "type='secret'"),
        ("{password:sha256}", "{secret}"),
        ("keep={id=", "keep={account="),
        ("key='password'", "key='user'"),
        ("path='/login'", "path='/login',refresh=60"),
    ] {
        assert!(good.contains(from));
        assert!(login(&good.replace(from, to), "1").is_err(), "{to}");
    }
}

#[test]
fn follow_ups_actions_and_the_visible_month_come_from_context() {
    let widget = script(&format!(
        "{LAN},requests=function(ctx)
            local r = {{list={{path='/list'}}}}
            if ctx.feeds.list then r.poster = {{path=ctx.feeds.list.poster, image=true}} end
            if ctx.history then r.month = {{path='/m', query={{m=ctx.history.month}}}} end
            return r
        end,
        actions=function(ctx) return {{toggle={{path='/toggle', body={{on=ctx.history ~= nil}}}}}} end"
    ));
    let names = |context: Value| {
        let plan = widget.plan(&Value::Null, &context).unwrap();
        assert!(
            plan.actions["toggle"]
                .identity()
                .starts_with(r#"["POST","/toggle""#)
        );
        plan.requests.into_keys().collect::<Vec<_>>()
    };
    assert_eq!(names(json!({})), ["list"]);
    let list = json!({"list":{"poster":"/p/1"}});
    assert_eq!(names(json!({"feeds":list})), ["list", "poster"]);
    let month = json!({"year":2026,"month":3,"yearly":false});
    assert_eq!(names(json!({"history":month})), ["list", "month"]);
    // A path taken from a reply is held to the same rules as one in the script.
    let hostile = json!({"feeds":{"list":{"poster":"https://evil.example/"}}});
    assert!(widget.plan(&Value::Null, &hostile).is_err());
    let nested = "requests={a={path='/a',method='POST',body=(function()
        local t = {} for _ = 1, 9 do t = {t=t} end return t end)()}}";
    assert!(script(&format!("{LAN},{nested}")).inspect().is_err());
}

#[test]
fn light_rows_toggle_only_known_entities() {
    let mut widget = source(include_str!(
        "../../skills/luma-widget/examples/home-assistant-lights.lua"
    ));
    let mut context: Value = serde_json::from_str(include_str!(
        "../../skills/luma-widget/examples/home-assistant-lights.json"
    ))
    .unwrap();
    context["feeds"]["second"]["state"] = json!("unavailable");
    let plan = widget.plan(&Value::Null, &context).unwrap();
    assert_eq!(plan.requests.len(), 2);
    assert_eq!(
        plan.actions["first"].identity(),
        r#"["POST","/api/services/homeassistant/toggle",{},{"entity_id":"light.living_room"},false]"#
    );
    let (_, rows) = widget
        .run_with(&Value::Null, &Value::Null, &context)
        .unwrap();
    let actions: Vec<_> = rows
        .iter()
        .map(|row| match row {
            Line::Item(item) => (item.label.as_str(), item.action.as_deref()),
            _ => panic!(),
        })
        .collect();
    assert_eq!(
        actions,
        [("Living room · on", Some("first")), ("Kitchen · ?", None)]
    );
    widget.settings = json!({"first":"","second":""}).to_string();
    assert!(
        widget
            .plan(&Value::Null, &json!({}))
            .unwrap()
            .requests
            .is_empty()
    );
    assert!(
        widget
            .run_with(&Value::Null, &Value::Null, &json!({}))
            .is_ok()
    );
}

#[test]
fn plex_posters_follow_from_the_list_in_either_reply_shape() {
    let widget = source(include_str!("../../skills/luma-widget/examples/plex.lua"));
    let sample: Value =
        serde_json::from_str(include_str!("../../skills/luma-widget/examples/plex.json")).unwrap();
    let names = |context: &Value| {
        let plan = widget.plan(&Value::Null, context).unwrap();
        plan.requests.into_keys().collect::<Vec<_>>()
    };
    assert_eq!(names(&json!({})), ["list"]);
    let hub = json!({"feeds":{"list":{"MediaContainer":{"Hub":[
        sample["feeds"]["list"]["MediaContainer"]
    ]}}}});
    for context in [&sample, &hub] {
        assert_eq!(names(context), ["list", "poster1", "poster2"]);
        assert!(widget.run_with(&Value::Null, &Value::Null, context).is_ok());
    }
    let plan = widget.plan(&Value::Null, &sample).unwrap();
    assert!(plan.requests["poster1"].image);
    assert!(
        plan.requests["poster1"]
            .identity()
            .contains("/library/metadata/10/thumb/1")
    );
    let empty = json!({"feeds":{"list":{"MediaContainer":{}}}});
    assert_eq!(names(&empty), ["list"]);
    assert!(widget.run_with(&Value::Null, &Value::Null, &empty).is_ok());
}
