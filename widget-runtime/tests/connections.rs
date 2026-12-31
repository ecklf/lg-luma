use luma_widget_runtime::{
    Button, ButtonState, Command, Frame, Line, Manifest, Request, SDK, Server, Source, buttons,
};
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

fn request(command: &Command) -> &Request {
    match command {
        Command::Request(request) => request,
        Command::Message(message) => panic!("{message:?}"),
    }
}

/// The card after these messages.
fn frame(widget: &Source, sample: &Value) -> Frame {
    let plan = widget.plan(&Value::Null, sample).unwrap();
    assert_eq!(plan.refused, None);
    let context = json!({"live":plan.state});
    widget
        .render_frame(&Value::Null, &Value::Null, &context)
        .unwrap()
}

fn shown(frame: &Frame) -> Vec<(&str, ButtonState)> {
    buttons(&frame.rows)
        .into_iter()
        .map(|button| (button.label.as_str(), button.state.unwrap()))
        .collect()
}

/// What pressing this button sends.
fn sent<'a>(frame: &'a Frame, button: &Button) -> &'a Command {
    &frame.actions[button.action.as_ref().unwrap()]
}

const LAN: &str = "connection={server='lan',token='bearer'}";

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
        "connection={server='https://api.example.org',token={header='X-Api-Key'}},requests={}",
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
    // Version 1 needs no mention. Anything newer than this Luma does.
    let current = format!("sdk={SDK},{LAN},requests={{}}");
    assert_eq!(
        script(&current).inspect(),
        script(&format!("{LAN},requests={{}}")).inspect()
    );
    let newer = format!("sdk={}", SDK + 1);
    for (fields, expected) in [
        (newer.as_str(), "supports up to"),
        ("sdk=0", "supports up to"),
        ("requests={}", "need a connection"),
        (LAN, "needs requests"),
        (
            "connection={server='http://example.org',token='bearer'},requests={}",
            "server",
        ),
        (
            "connection={server='https://example.org/v1',token='bearer'},requests={}",
            "server",
        ),
        (
            "connection={server='https://10.0.0.1',token='bearer'},requests={}",
            "server",
        ),
        (
            "connection={server='lan',token='abc123'},requests={}",
            "token must be",
        ),
        ("connection={server='lan'},requests={}", "token must be"),
        (
            "connection={server='lan',token={header='Cookie'}},requests={}",
            "X- header",
        ),
        (
            "connection={server='lan',token={header='X-A\\r\\nHost'}},requests={}",
            "X- header",
        ),
        (
            "connection={server='lan',token='bearer',lan=true},requests={}",
            "Expected only",
        ),
        (
            "provider='weather',connection={server='lan',token='bearer'},requests={}",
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
fn what_runs_by_itself_only_reads() {
    let load = |method: &str| {
        script(&format!(
            "{LAN},requests={{a={{method='{method}',path='/a',body={{q='x'}}}}}}"
        ))
        .inspect()
    };
    assert!(load("POST").is_ok() && load("QUERY").is_ok());
    for method in ["PUT", "PATCH", "DELETE", "HEAD"] {
        assert!(load(method).unwrap_err().contains("need a button"));
    }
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
            "connection={{server='lan',token='bearer',login={{{login}}}}},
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
fn follow_ups_and_the_visible_month_come_from_context() {
    let widget = script(&format!(
        "{LAN},requests=function(ctx)
            local r = {{list={{path='/list'}}}}
            if ctx.feeds.list then r.poster = {{path=ctx.feeds.list.poster, image=true}} end
            if ctx.history then r.month = {{path='/m', query={{m=ctx.history.month}}}} end
            return r
        end"
    ));
    let names = |context: Value| {
        let plan = widget.plan(&Value::Null, &context).unwrap();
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
fn home_assistant_lights_follow_what_changes() {
    let mut widget = source(include_str!(
        "../../skills/luma-widget/examples/home-assistant-lights.lua"
    ));
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../skills/luma-widget/examples/home-assistant-lights.json"
    ))
    .unwrap();
    let plan = widget.plan(&Value::Null, &sample).unwrap();
    assert!(plan.requests.is_empty() && plan.live.is_some());
    let card = frame(&widget, &sample);
    assert_eq!(
        shown(&card),
        [
            ("Living room", ButtonState::On),
            ("Kitchen", ButtonState::Off)
        ]
    );
    assert_eq!(
        request(sent(&card, buttons(&card.rows)[0])).identity(),
        r#"["POST","/api/services/homeassistant/toggle",{},{"entity_id":"light.living_room"},false]"#
    );
    // Messages that arrive one by one lead to the same card.
    let mut live = Value::Null;
    for message in sample["messages"].as_array().unwrap() {
        let context = json!({"live":live,"messages":[message]});
        live = widget.plan(&Value::Null, &context).unwrap().state;
    }
    assert_eq!(live, plan.state);
    let messages = sample["messages"].as_array_mut().unwrap();
    messages.push(json!({"type":"event","event":{
        "c":{"light.living_room":{"+":{"s":"unavailable"}},"light.unknown":{"+":{"s":"on"}}},
        "r":["light.kitchen"]}}));
    let card = frame(&widget, &sample);
    assert_eq!(
        shown(&card),
        [
            ("Living room", ButtonState::Unknown),
            ("light.kitchen", ButtonState::Unknown)
        ]
    );
    assert!(buttons(&card.rows).iter().all(|b| b.action.is_none()));
    let refusal = json!({"messages":[{"type":"result","success":false,
        "error":{"code":"unauthorized","message":"Not\n allowed"}}]});
    let refused = widget.plan(&Value::Null, &refusal).unwrap().refused;
    assert_eq!(refused.as_deref(), Some("Not allowed"));
    widget.settings = json!({"first":"","second":""}).to_string();
    let empty = widget.plan(&Value::Null, &json!({})).unwrap();
    assert!(empty.live.is_none());
    let card = frame(&widget, &json!({}));
    assert_eq!(card.rows[1], Line::Text("No entities".into()));
    assert!(card.actions.is_empty());
}

#[test]
fn a_picture_follows_the_lights_it_shows() {
    let widget = source(include_str!(
        "../../skills/luma-widget/examples/home-assistant-plan.lua"
    ));
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../skills/luma-widget/examples/home-assistant-plan.json"
    ))
    .unwrap();
    let picture = |sample: &Value| {
        let plan = widget.plan(&Value::Null, sample).unwrap();
        let card = frame(&widget, sample);
        assert_eq!(buttons(&card.rows).len(), 2);
        let [Line::Layout { items, .. }] = card.rows.as_slice() else {
            panic!("{:?}", card.rows);
        };
        assert_eq!(items[0], Line::Image("plan".into()));
        plan.requests.get("plan").map(|request| {
            assert!(request.image);
            request.identity()
        })
    };
    assert!(
        picture(&sample)
            .unwrap()
            .contains("/local/luma/plan-10.png")
    );
    let change =
        |state: &str| json!({"type":"event","event":{"c":{"light.kitchen":{"+":{"s":state}}}}});
    let messages = sample["messages"].as_array_mut().unwrap();
    messages.push(change("on"));
    assert!(
        picture(&sample)
            .unwrap()
            .contains("/local/luma/plan-11.png")
    );
    // No picture is better than a wrong one.
    let messages = sample["messages"].as_array_mut().unwrap();
    messages.push(change("unavailable"));
    assert_eq!(picture(&sample), None);
    assert_eq!(picture(&json!({})), None);
}

#[test]
fn zigbee_lights_ask_for_their_state_and_toggle_over_mqtt() {
    let mut widget = source(include_str!(
        "../../skills/luma-widget/examples/zigbee2mqtt-lights.lua"
    ));
    let connection = widget.inspect().unwrap().connection.unwrap();
    assert!(connection.mqtt() && connection.lan());
    let sample: Value = serde_json::from_str(include_str!(
        "../../skills/luma-widget/examples/zigbee2mqtt-lights.json"
    ))
    .unwrap();
    let plan = widget.plan(&Value::Null, &sample).unwrap();
    let live = format!("{:?}", plan.live.unwrap());
    assert!(live.contains("zigbee2mqtt/living_room/get") && !live.contains("third"));
    let card = frame(&widget, &sample);
    assert_eq!(
        shown(&card),
        [
            ("living_room", ButtonState::On),
            ("kitchen", ButtonState::Off)
        ]
    );
    let kitchen = sent(&card, buttons(&card.rows)[1]);
    assert!(format!("{kitchen:?}").contains("zigbee2mqtt/kitchen/set"));
    let silent = frame(&widget, &json!({}));
    assert_eq!(shown(&silent)[0], ("living_room", ButtonState::Unknown));
    // A device name cannot widen what the widget follows.
    widget.settings = json!({"first":"#"}).to_string();
    assert!(widget.plan(&Value::Null, &json!({})).is_err());
    widget.settings = json!({"first":"","second":""}).to_string();
    let card = frame(&widget, &json!({}));
    assert_eq!(card.rows[1], Line::Text("No devices".into()));
}

#[test]
fn live_state_is_bounded_and_keeps_json_values() {
    const LIVE: &str = "connection={server='lan',token='bearer'},live={path='/ws'}";
    let state = |fields: &str, messages: Value| {
        script(&format!("{LIVE},{fields}"))
            .plan(&Value::Null, &json!({"messages":messages}))
            .map(|plan| plan.state)
    };
    // Without `update`, the latest message counts. Text alone has no fields to read.
    let latest = state("", json!([{"a":1}, {"b":null,"c":[1,"x",true]}, "text"])).unwrap();
    assert_eq!(latest, json!({"b":null,"c":[1,"x",true]}));
    let count = "update=function(ctx) ctx.live.n = (ctx.live.n or 0) + 1 return ctx.live end";
    assert_eq!(state(count, json!([1, 2, 3])).unwrap(), json!({"n":3}));
    assert_eq!(
        state("update=function() return nil end", json!([1])).unwrap(),
        json!({})
    );
    for wrong in [
        "update=function(ctx) while true do end end",
        "update=function(ctx) ctx.live.me = ctx.live return ctx.live end",
        "update=function(ctx) return {f=function() end} end",
        "update=function(ctx) return {'x', t='y'} end",
    ] {
        assert!(state(wrong, json!([1])).is_err(), "{wrong}");
    }
    let long = "x".repeat(40_000);
    let both = "update=function(ctx, m) table.insert(ctx.live, m) return ctx.live end";
    assert!(state(both, json!([long])).is_ok());
    assert!(state(both, json!([long, long])).is_err());
}

#[test]
fn live_connections_say_what_is_wrong_with_them() {
    const MQTT: &str = "connection={server='lan',protocol='mqtt'}";
    const SOCKET: &str = "connection={server='lan',token='bearer'}";
    for (connection, good) in [
        (
            MQTT,
            "live={topics={a='x/+/y'},send={{topic='x/get',message='1'}}}",
        ),
        (MQTT, "live=function() return {topics={a='x'}} end"),
        (
            SOCKET,
            "live={path='/ws',query={v=1}},requests={a={path='/a'}}",
        ),
        (SOCKET, "live=function() end"),
    ] {
        script(&format!("{connection},{good}")).inspect().unwrap();
    }
    for (connection, wrong, expected) in [
        ("sdk=1", "live={path='/ws'}", "need a connection"),
        ("sdk=1", "update=function() end", "need a connection"),
        (
            "connection={server='https://example.org',protocol='mqtt'}",
            "live={}",
            "MQTT broker",
        ),
        (
            "connection={server='lan',protocol='amqp'}",
            "live={}",
            "MQTT broker",
        ),
        (
            "connection={server='lan',protocol='mqtt',token='bearer'}",
            "live={}",
            "Expected only",
        ),
        (MQTT, "refresh=60", "needs live topics"),
        (SOCKET, "refresh=60", "needs requests or live"),
        (MQTT, "live={topics={}}", "at least one topic"),
        (MQTT, "live={topics={a='x/#/y'}}", "Invalid MQTT topic"),
        (MQTT, "live={topics={a='x'}},requests={}", "not requests"),
        (
            MQTT,
            "live={topics={a='x'},send={{topic='x/#',message=1}}}",
            "without wildcards",
        ),
        (
            MQTT,
            "live={topics={a='x'},send={{topic='x',message='{token}'}}}",
            "Unknown placeholder",
        ),
        (SOCKET, "live={path='ws'}", "path must start"),
        (SOCKET, "live={path='/ws',topics={a='x'}}", "Expected only"),
        (
            SOCKET,
            "live={path='/ws',send={{topic='x',message=1}}}",
            "Only an MQTT",
        ),
        // Only what follows the connection may carry the token.
        (
            SOCKET,
            "live={path='/ws',query={t='{token}'}}",
            "Unknown placeholder",
        ),
    ] {
        let error = script(&format!("{connection},{wrong}"))
            .inspect()
            .unwrap_err();
        assert!(error.contains(expected), "{wrong}\n{error}");
    }
}

#[test]
fn brokers_are_private_addresses_with_a_default_port() {
    let widget = script("connection={server='lan',protocol='mqtt'},live={topics={a='x'}}");
    let broker = widget.inspect().unwrap().connection.unwrap();
    for (typed, saved) in [
        ("192.168.1.10", Some("mqtt://192.168.1.10:1883")),
        (" mqtt://10.0.0.2:1884 ", Some("mqtt://10.0.0.2:1884")),
        ("8.8.8.8", None),
        ("127.0.0.1", None),
        ("192.168.1.10:0", None),
        ("192.168.1.10/x", None),
        ("http://192.168.1.10", None),
        ("broker.local", None),
        ("", None),
    ] {
        assert_eq!(broker.address(typed).as_deref(), saved, "{typed}");
    }
    assert!(broker.accepts("mqtt://192.168.1.10:1883"));
    assert!(!broker.accepts("http://192.168.1.10:1883") && !broker.accepts("192.168.1.10"));
    assert_eq!(
        serde_json::to_value(&broker).unwrap(),
        json!({"server":"lan","protocol":"mqtt"})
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

#[test]
fn every_scene_asks_for_the_picture_of_its_button() {
    let widget = source(include_str!(
        "../../skills/luma-widget/examples/home-assistant-scenes.lua"
    ));
    let sample: Value = serde_json::from_str(include_str!(
        "../../skills/luma-widget/examples/home-assistant-scenes.json"
    ))
    .unwrap();
    let plan = widget.plan(&Value::Null, &sample).unwrap();
    assert_eq!(plan.requests.len(), 3);
    assert!(plan.requests.values().all(|request| request.image));
    let (_, card) = widget
        .run_with(&Value::Null, &Value::Null, &sample)
        .unwrap();
    let card = serde_json::to_string(&card).unwrap();
    for name in plan.requests.keys() {
        assert!(card.contains(&format!("\"image\":\"{name}\"")), "{card}");
    }
}
