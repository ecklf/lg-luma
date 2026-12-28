use luma_widget_runtime::{Action, Line, Source};
use serde_json::{Value, json};

fn widget(code: &str) -> Source {
    Source {
        code: code.into(),
        ..Default::default()
    }
}

#[test]
fn solar_distinguishes_production_from_old_or_missing_readings() {
    let mut source = widget(include_str!("../../skills/luma-widget/examples/solar.lua"));
    let sample: Value =
        serde_json::from_str(include_str!("../../skills/luma-widget/examples/solar.json")).unwrap();
    let now = json!({"unix":1797681780,"hour":12,"minute":3});
    for size in [[1, 1], [2, 1]] {
        source.size = Some(size);
        let (_, preview) = source.run(&Value::Null, &sample).unwrap();
        let text = serde_json::to_string(&preview).unwrap();
        assert!(text.contains("482 W") && text.contains("2.36 kWh") && text.contains("Preview"));
        assert_eq!(text.contains("1248.71 kWh"), size[0] == 2);
        let (_, empty) = source.run(&Value::Null, &json!({})).unwrap();
        assert_eq!(empty[1], Line::Text("No readings yet".into()));

        let live = |time: &Value, data: &Value, stale| {
            let status = json!({"status":{"data":{"stale":stale}}});
            let (_, rows) = source.run_with(time, data, &status).unwrap();
            serde_json::to_string(&rows).unwrap()
        };
        let text = live(&now, &sample, false);
        assert!(text.contains("3 min ago") && text.contains("482 W"));
        let zero = json!({"status":"online","watts":0,"updatedAt":1797681600});
        assert!(live(&now, &zero, false).contains("0 W"));
        for (time, stale) in [
            (now.clone(), true),
            (json!({"unix":1797682501,"hour":12,"minute":15}), false),
            (json!({"unix":1797681500,"hour":11,"minute":58}), false),
        ] {
            let text = live(&time, &sample, stale);
            assert!(text.contains("Delayed") && !text.contains("482 W"));
        }
        for (status, label) in [("offline", "Offline"), ("alarm", "Alarm")] {
            let mut stopped = sample.clone();
            stopped["status"] = json!(status);
            let text = live(&now, &stopped, false);
            assert!(text.contains(label) && !text.contains("482 W") && text.contains("2.36 kWh"));
        }
        let midnight = json!({"unix":1797681780,"hour":0,"minute":1});
        assert!(!live(&midnight, &sample, false).contains("2.36 kWh"));
        for invalid in [json!(null), json!(-1), json!("482")] {
            let mut data = sample.clone();
            data["watts"] = invalid;
            assert!(source.run(&now, &data).is_err());
        }
    }
}

#[test]
fn lights_only_emit_names_for_known_states_and_survive_missing_bindings() {
    let source = widget(include_str!("../../skills/luma-widget/examples/lights.lua"));
    let mut data: Value = serde_json::from_str(include_str!(
        "../../skills/luma-widget/examples/lights.json"
    ))
    .unwrap();
    let (_, rows) = source.run(&Value::Null, &data).unwrap();
    assert!(
        matches!(&rows[1],Line::Item(i) if i.id=="living_room" && i.action.as_deref()==Some("living_room_off"))
    );
    assert!(
        matches!(&rows[2],Line::Item(i) if i.id=="kitchen" && i.action.as_deref()==Some("kitchen_on"))
    );
    for (unix, stale, enabled) in [
        (1797696000, true, false),
        (1797697000, false, false),
        (1797696005, false, true),
    ] {
        let (_, live) = source
            .run_with(
                &json!({"unix":unix}),
                &data,
                &json!({"status":{"data":{"stale":stale}}}),
            )
            .unwrap();
        assert!(matches!(&live[1], Line::Item(i) if i.action.is_some() == enabled));
    }
    data["lights"][0]["state"] = json!("unknown");
    let (_, rows) = source.run(&Value::Null, &data).unwrap();
    assert!(matches!(&rows[1], Line::Item(i) if i.action.is_none()));
    let (_, empty) = source.run(&Value::Null, &json!({"lights":[]})).unwrap();
    assert_eq!(empty[1], Line::Text("No lights".into()));
}

#[test]
fn media_uses_fixed_player_binding_and_bounded_detail_pages() {
    let mut source = widget(include_str!("../../skills/luma-widget/examples/media.lua"));
    let mut data: Value =
        serde_json::from_str(include_str!("../../skills/luma-widget/examples/media.json")).unwrap();
    data["queue"][0]["action"] = json!("not_owner_selected");
    for (size, expected) in [([2, 1], 3), ([2, 2], 4)] {
        source.size = Some(size);
        let (_, rows) = source.run(&Value::Null, &data).unwrap();
        assert_eq!(rows.len(), expected);
        assert!(rows[1..].iter().all(|row| matches!(row, Line::Item(item) if item.detail.is_some() && item.action.as_deref()==Some("player"))));
        let (_, empty) = source.run(&Value::Null, &json!({"queue":[]})).unwrap();
        assert_eq!(empty[1], Line::Text("Queue empty".into()));
    }
}

#[test]
fn visitors_preserve_daily_history_and_replace_partial_days() {
    let source = widget(include_str!(
        "../../skills/luma-widget/examples/visitors.lua"
    ));
    let data = serde_json::from_str(include_str!(
        "../../skills/luma-widget/examples/visitors.json"
    ))
    .unwrap();
    let render = |day, data: &Value, state| {
        source
            .render_frame(
                &json!({"year":2026,"month":12,"day":day}),
                data,
                &json!({"state":state}),
            )
            .unwrap()
    };
    let initial = render(1, &data, json!({}));
    assert!(matches!(&initial.rows[0],Line::Item(i) if i.detail.is_some() && i.action.is_none()));
    let next = render(1, &json!({"visitors":100}), initial.state.unwrap());
    let mut saved = next.state.unwrap();
    assert_eq!(saved["values"], json!([9, 16, 15, 18, 21, 100]));
    for day in 2..=31 {
        saved = render(day, &json!({"visitors":day}), saved).state.unwrap();
    }
    assert_eq!(saved["values"].as_array().unwrap().len(), 30);
    assert_eq!(saved["values"][0], 2);
    assert_eq!(saved["values"][29], 31);
}

#[test]
fn item_identity_and_position_are_checked_outside_lua() {
    for expr in [
        "ui.item('a',{})",
        "ui.item('a',{id='1'})",
        "ui.item('a',{id='a',action='bad name'})",
        "ui.item('a',{id='a',detail='a\\nb'})",
        "ui.item('a',{id='a'}),ui.item('b',{id='a'})",
        "ui.grid{ui.item('x',{id='x'})}",
        "ui.item('a',{id='a'}),ui.row{top=5,ui.text('x')}",
        "ui.item('a',{id='a'}),ui.row{center=true,ui.text('x')}",
    ] {
        let source = widget(&format!(
            "return {{name='Test',size={{1,1}},render=function() return ui.card{{{expr}}} end}}"
        ));
        assert!(source.run(&Value::Null, &Value::Null).is_err(), "{expr}");
    }
}

#[test]
fn feeds_permissions_and_action_payloads_are_explicit_and_bounded() {
    let mut source = widget(include_str!("../../skills/luma-widget/examples/clock.lua"));
    for entry in [
        json!({"url":"https://example.org","refresh":59}),
        json!({"url":"https://example.org","refresh":86401}),
        json!({"url":"http://plex.local","lan":true,"auth":"site"}),
        json!({"url":"https://example.org","auth":"../key"}),
    ] {
        source
            .feeds
            .insert("feed".into(), serde_json::from_value(entry).unwrap());
        assert!(!source.bounded());
    }
    // A LAN feed may name a grant alias; the owner's grant must also allow LAN.
    let feed = json!({"url":"http://192.168.1.1","lan":true,"auth":"site"});
    source
        .feeds
        .insert("feed".into(), serde_json::from_value(feed).unwrap());
    assert!(source.bounded());
    source.feeds.clear();
    for entry in [
        json!({"app":""}),
        json!({"app":"example.app","url":"https://example.org","method":"GET"}),
        json!({"url":"https://example.org","method":"DELETE"}),
        json!({"url":"http://192.168.1.1","method":"GET"}),
        json!({"url":"https://example.org","method":"POST","body":"deny"}),
        json!({"url":"","method":"GET"}),
    ] {
        if let Ok(action) = serde_json::from_value::<Action>(entry) {
            source.actions.insert("go".into(), action);
            assert!(!source.bounded());
        }
    }
    let action: Action =
        serde_json::from_value(json!({"url":"http://192.168.1.1","lan":true,"method":"POST"}))
            .unwrap();
    source.actions.clear();
    for n in 0..=12 {
        source.actions.insert(format!("button{n}"), action.clone());
        assert_eq!(source.bounded(), n < 12);
    }
    source.actions.clear();
    source.inventory = true;
    assert!(source.inspect().is_err());
}
