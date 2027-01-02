use luma_widget_runtime::{ButtonState, Line, Series, Source, buttons, validate_url};
use serde_json::{Value, json};

fn widget(code: &str) -> Source {
    Source {
        code: code.into(),
        ..Default::default()
    }
}

#[test]
fn adaptive_weather_uses_the_selected_footprint_and_validated_settings() {
    let mut source = widget(include_str!(
        "../../skills/luma-widget/examples/adaptive-weather.lua"
    ));
    let data = json!({"formatted":"8°C","forecast":{"daily":[{"time":"2026-12-19","temperature_2m_min":3,"temperature_2m_max":9,"precipitation_sum":2.5}]}});
    let (manifest, compact) = source.run(&json!({}), &data).unwrap();
    assert_eq!(manifest.sizes, [[1, 1], [2, 1], [2, 2]]);
    assert!(matches!(compact[1], Line::Headline(_)));
    source.size = Some([2, 1]);
    let (_, wide) = source.run(&json!({}), &data).unwrap();
    assert!(serde_json::to_string(&wide).unwrap().contains("2.5 mm"));
    source.size = Some([2, 2]);
    source.settings = r#"{"rain":false,"label":"Prague"}"#.into();
    let (_, large) = source.run(&json!({}), &data).unwrap();
    let rendered = serde_json::to_string(&large).unwrap();
    assert_eq!(large.len(), 2);
    assert!(rendered.contains("Prague") && !rendered.contains("2.5 mm"));
    source.size = Some([3, 1]);
    assert!(source.inspect().is_err());
    source.size = None;
    for bad in [r#"{"rain":1}"#, r#"{"accent":"red"}"#] {
        source.settings = bad.into();
        assert!(source.inspect().is_err());
    }
}

#[test]
fn weather_timeline_uses_local_weekdays_in_both_sizes() {
    let mut source = widget(include_str!(
        "../../skills/luma-widget/examples/weather-timeline.lua"
    ));
    for (lang, names) in [
        ("tr", ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"]),
        ("el", ["Δευ", "Τρί", "Τετ", "Πέμ", "Παρ", "Σάβ", "Κυρ"]),
        ("ko", ["월", "화", "수", "목", "금", "토", "일"]),
        ("hr", ["Pon", "Uto", "Sri", "Čet", "Pet", "Sub", "Ned"]),
    ] {
        let ctx = json!({"language": lang});
        for (width, count) in [(2, 3), (4, 6)] {
            source.size = Some([width, 2]);
            for start in [0, 3, 6] {
                let days: Vec<_> = (start..start + 7)
                    .map(|day| json!({"weekday": day % 7 + 1}))
                    .collect();
                let data = json!({"forecast": {"daily": days}});
                let (_, lines) = source.run_with(&Value::Null, &data, &ctx).unwrap();
                let grid = serde_json::to_value(lines.last().unwrap()).unwrap();
                let rows = grid["layout"]["items"].as_array().unwrap();
                assert_eq!(rows.len(), count);
                for (index, row) in rows.iter().enumerate() {
                    assert_eq!(row["row"]["items"][0]["value"], names[(start + index) % 7]);
                }
            }
        }
    }
}

#[test]
fn weather_timeline_aligns_local_hours_and_handles_partial_forecasts() {
    let mut source = widget(include_str!(
        "../../skills/luma-widget/examples/weather-timeline.lua"
    ));
    let sample: Value = serde_json::from_str(include_str!(
        "../../skills/luma-widget/examples/weather-timeline.json"
    ))
    .unwrap();
    let ctx = json!({"language":"de", "fahrenheit":true});
    for (width, count) in [(4, 12), (2, 6)] {
        source.size = Some([width, 2]);
        let (manifest, lines) = source.run_with(&Value::Null, &sample, &ctx).unwrap();
        assert!(manifest.forecast);
        assert_eq!(lines.len(), 5);
        for line in &lines[..4] {
            assert!(matches!(line, Line::Row(row) if row.equal && row.items.len() == count));
        }
        let rows = serde_json::to_value(&lines).unwrap();
        assert!(!rows.to_string().contains("Vienna"));
        assert_eq!(rows[0]["row"]["top"], 0.);
        let bands = &rows[0]["row"]["items"];
        assert_eq!(bands[0]["band"]["highlight"], true);
        assert_eq!(bands[1]["band"]["highlight"], false);
        assert_eq!(bands[2]["band"]["upper"], 1.);
        assert!(bands[5]["band"]["lower"].as_f64().unwrap() > 0.);
        assert_eq!(rows[1]["row"]["items"][0]["value"], "57°F");
        assert_eq!(rows[1]["row"]["items"][2]["value"], "66°");
        assert_eq!(rows[3]["row"]["items"][0]["value"], "10:00");
        let days = rows[4]["layout"]["items"].as_array().unwrap();
        assert_eq!(days.len(), count / 2);
        assert_eq!(rows[4]["layout"]["columns"], days.len());
        assert_eq!(rows[4]["layout"]["gap"], rows[0]["row"]["gap"]);
        for day in days {
            let row = &day["row"];
            assert_eq!(row["equal"], true);
            assert_eq!(row["left"], row["right"]);
            assert_eq!(row["gap"], 0.);
        }
        assert_eq!(days[0]["row"]["items"][0]["value"], "Do");
        assert_eq!(days[0]["row"]["items"][2]["value"], "46°");
        assert_eq!(days[0]["row"]["items"][3]["value"], "66°");
    }
    for (data, status) in [
        (json!({}), "setWeatherLocation"),
        (json!({"location":"A","loading":true}), "loadingWeather"),
        (json!({"location":"A","failed":true}), "weatherUnavailable"),
    ] {
        let (_, lines) = source.run(&json!({}), &data).unwrap();
        assert!(matches!(&lines[0], Line::Row(r) if r.items[0].value == "weatherForecast"));
        assert!(matches!(&lines[1], Line::Row(r) if r.items[0].value == status));
    }
    let cached = json!({"temperature":5,"failed":true});
    let (_, lines) = source.run(&json!({}), &cached).unwrap();
    assert!(matches!(&lines[0], Line::Row(r) if r.items[1].value == "wifi-off"));
    let partial = json!({"temperature":0, "icons":"none", "location":"Private", "show_location":false,
        "forecast":{"hourly":[{"time":"2026-04-03T23:00","temperature_2m":0}, {}, {"temperature_2m":null}]}});
    let (_, lines) = source.run(&Value::Null, &partial).unwrap();
    let text = serde_json::to_string(&lines).unwrap();
    assert!(!text.contains("Private") && !text.contains("\"kind\":\"weather\""));
    assert!(
        matches!(&lines[0], Line::Row(r) if r.items[0].band.as_ref().unwrap().point == Some(0.5) && r.items[1].band.as_ref().unwrap().point.is_none())
    );
    let mut stale = sample;
    stale["failed"] = json!(true);
    let (_, lines) = source.run(&Value::Null, &stale).unwrap();
    assert!(matches!(&lines[0], Line::Row(r) if !r.items[0].band.as_ref().unwrap().highlight));
    assert!(matches!(&lines[3], Line::Row(r) if r.items[0].value == "wifi-off"));
}

#[test]
fn only_grids_allow_a_seventh_cell() {
    for (container, count, valid) in [
        ("grid", 7, true),
        ("grid", 8, false),
        ("card", 7, false),
        ("column", 7, false),
        ("stack", 7, false),
    ] {
        let code = format!(
            r#"return {{name='Week',size={{4,2}},render=function()
            local items = {{}}
            for i=1,{count} do items[i] = ui.text(i) end
            return ui.card{{ui.{container}(items)}}
        end}}"#
        );
        assert_eq!(
            widget(&code).run(&Value::Null, &Value::Null).is_ok(),
            valid,
            "{container} {count}"
        );
    }
}

#[test]
fn equal_columns_bound_band_values_and_item_counts() {
    for bad in [
        "upper=-0.01",
        "lower=1.01",
        "point=0/0",
        "point=1/0",
        "footer=281",
    ] {
        let code = format!(
            "return {{name='x',size={{1,1}},render=function() return ui.card{{ui.row{{equal=true,ui.band{{{bad}}}}}}} end}}"
        );
        assert!(
            widget(&code).run(&Value::Null, &Value::Null).is_err(),
            "{bad}"
        );
    }
    for (equal, n) in [(false, 7), (true, 13)] {
        let code = format!(
            "return {{name='x',size={{1,1}},render=function() local row={{equal={equal}}} for i=1,{n} do row[i]=ui.text(i) end return ui.card{{ui.row(row)}} end}}"
        );
        assert!(widget(&code).run(&Value::Null, &Value::Null).is_err());
    }
}

#[test]
fn malformed_size_lists_cannot_select_an_invalid_footprint() {
    for sizes in ["{}", "{{1,1},{1,1}}", "{{1.5,1}}", "{{5,1}}", "{{1,3}}"] {
        let code = format!(
            "return {{name='Size', sizes={sizes},render=function()return ui.card{{ui.text('x')}}end}}"
        );
        assert!(widget(&code).inspect().is_err(), "{sizes}");
    }
}

#[test]
fn configuration_ranges_and_options_are_enforced() {
    let mut source = widget(
        r#"return {name="Test",size={1,1},settings={
        {type="date",label="Date",key="date",default="2024-02-29"},
        {type="url",label="URL",key="url",default="https://example.org"},
        {type="number",label="Days",key="days",min=1,max=7,default=3},
        {type="select",label="Mode",key="mode",options={"A","B"},default="A"}
    },render=function(ctx)return ui.card{ui.text(ctx.settings.mode)} end}"#,
    );
    assert_eq!(
        source.run(&json!({}), &Value::Null).unwrap().1[0],
        Line::Text("A".into())
    );
    for bad in [
        r#"{"date":"2025-02-29"}"#,
        r#"{"url":"file:///tmp/x"}"#,
        r#"{"days":8}"#,
        r#"{"mode":"C"}"#,
    ] {
        source.settings = bad.into();
        assert!(source.inspect().is_err());
    }
}

#[test]
fn nested_layouts_are_bounded_and_icon_names_come_from_assets() {
    let mut source = widget(
        r#"return {name="Layout",size={2,1},render=function()
        return ui.card{ui.stack{ui.image("poster"),ui.badge("LIVE")},ui.divider(),ui.lineChart({0,1})}
    end}"#,
    );
    assert!(source.run(&Value::Null, &Value::Null).is_ok());
    assert!(luma_widget_runtime::ICONS.contains(&"wifi"));
    source.code =
        "return {name='x',size={1,1},render=function() local t={} t[1]={'stack',t} return t end}"
            .into();
    assert!(source.run(&Value::Null, &Value::Null).is_err());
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
fn rich_rows_validate_untrusted_layout_and_asset_names() {
    let time = json!({});
    for expr in [
        "ui.icon('../secret')",
        "ui.weatherIcon('unknown')",
        "ui.text('x',{size=0/0})",
        "ui.spacer(-1)",
        "ui.text('x',{color='red'})",
        "ui.text('x',{color='#1234'})",
        "ui.icon('heart',{color='#00gg00'})",
        "ui.row{ui.text('nested')}",
    ] {
        let code = format!(
            "return {{name='row',size={{1,1}},render=function() return ui.column{{ui.row{{{expr}}}}} end}}"
        );
        assert!(widget(&code).run(&time, &time).is_err(), "{expr}");
    }
    let (_,rows)=widget("return {name='row',size={1,1},render=function(ctx) return ui.column{ui.row{ui.icon('heart'),ui.spacer(8),ui.text(ctx.format.temperature(-1.5),{color=ctx.theme.success})},ui.sparkline({0,0.5,1})} end}")
        .run(&time,&time).unwrap();
    assert!(matches!(&rows[0],Line::Row(row) if row.items[2].value=="-1°C"));
    assert_eq!(
        serde_json::to_value(&rows[1]).unwrap(),
        json!({"sparkline":[0.0,0.5,1.0],"color":"white"})
    );
}

#[test]
fn curve_charts_are_distinct_from_straight_sparklines() {
    let script = widget(
        r##"return {name="Curves", size={2,2}, render=function()
            local full = {}
            for i=1,32 do full[i] = i / 32 end
            return ui.card {
                ui.curveChart({0,0.25,1}, {color="#Fb4"}),
                ui.curveChart({0.5}),
                ui.curveChart(full, {color="success"}),
                ui.lineChart({0,1}), ui.sparkline({0,1})
            }
        end}"##,
    );
    let (_, rows) = script.run(&Value::Null, &Value::Null).unwrap();
    let Line::Chart {
        series: Series::Curve(values),
        color,
    } = &rows[2]
    else {
        panic!()
    };
    assert_eq!(values.len(), 32);
    assert_eq!(values[31], 1.);
    assert_eq!(color, "success");
    let rows = serde_json::to_value(rows).unwrap();
    assert_eq!(rows[0], json!({"curve":[0.0,0.25,1.0],"color":"#FFbb44"}));
    assert_eq!(rows[1], json!({"curve":[0.5],"color":"white"}));
    assert_eq!(rows[3], json!({"sparkline":[0.0,1.0],"color":"white"}));
    assert_eq!(rows[4], rows[3]);
}

#[test]
fn curve_charts_require_dense_bounded_numeric_samples_and_valid_colors() {
    for args in [
        "{}",
        "too_many",
        "{0,nil,1}",
        "{0,[4294967297]=1}",
        "{0,[0]=1}",
        "{0,[1.5]=1}",
        "{0,extra=1}",
        "{true}",
        "{false}",
        "{'0.5'}",
        "{{}}",
        "{-1e-99}",
        "{1.000000001}",
        "{0/0}",
        "{1/0}",
        "{-1/0}",
        "{0}, {color='red'}",
        "{1}, {color='#GGG'}",
        "{1}, false",
    ] {
        let code = format!(
            "return {{name='Curve',size={{1,1}},render=function()
                local too_many = {{}}
                for i=1,33 do too_many[i] = 0 end
                return ui.card{{ui.curveChart({args})}}
            end}}"
        );
        assert!(
            widget(&code).run(&Value::Null, &Value::Null).is_err(),
            "{args}"
        );
    }
}

#[test]
fn colors_are_validated_and_shared_by_text_icons_and_charts() {
    let script = widget(
        r##"return {name="Colors", size={2,2}, render=function()
        return ui.card{
            ui.row{ui.text("label",{color="#ABC"}),ui.icon("heart",{color="#654321"})},
            ui.number(12,{color="#01020380",opacity=0.5}),
            ui.progress(0.5,{color="#a00"}), ui.bars({0,1},{color="success"}),
            ui.sparkline({1,0},{color="#aabbccdd"})
        }
    end}"##,
    );
    let (_, rows) = script.run(&json!({}), &Value::Null).unwrap();
    let rows = serde_json::to_value(rows).unwrap();
    assert_eq!(rows[0]["row"]["items"][0]["color"], "#AABBCC");
    assert_eq!(rows[0]["row"]["items"][1]["color"], "#654321");
    assert_eq!(rows[1]["row"]["items"][0]["color"], "#01020380");
    assert_eq!(rows[2]["color"], "#aa0000");
    assert_eq!(rows[3]["color"], "success");
    assert_eq!(rows[4]["color"], "#aabbccdd");
    let invalid = widget(&script.code.replace("#a00", "#a00;"));
    assert!(invalid.run(&json!({}), &Value::Null).is_err());
}

#[test]
fn named_feeds_validate_each_target_independently() {
    let mut source = widget(include_str!("../../skills/luma-widget/examples/clock.lua"));
    let lan = luma_widget_runtime::Feed {
        url: "http://192.168.1.10/state".into(),
        lan: true,
        ..Default::default()
    };
    source.feeds.insert("lights".into(), lan.clone());
    assert!(source.inspect().is_ok());
    source.feeds.get_mut("lights").unwrap().lan = false;
    assert!(source.inspect().is_err());
    source.feeds.clear();
    source.feeds.insert("bad name".into(), lan.clone());
    assert!(source.inspect().is_err());
    source.feeds.clear();
    for key in ["one", "two", "three", "four"] {
        source.feeds.insert(key.into(), lan.clone());
    }
    assert!(source.inspect().is_err());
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

/// A card of this size with these lines.
fn card(size: &str, fields: &str, body: &str) -> Result<luma_widget_runtime::Frame, String> {
    Source {
        code: format!(
            "return {{name='House',size={size},{fields}render=function() return ui.card{{{body}}} end}}"
        ),
        ..Default::default()
    }
    .render_frame(&Value::Null, &Value::Null, &Value::Null)
}

#[test]
fn buttons_can_stand_anywhere_except_on_top_of_each_other() {
    let rows = card(
        "{2,2}",
        "",
        "ui.text('Living room'),
        ui.grid{widths={3,1},ui.image('plan'),ui.column{gap=4,
            ui.button{label='Ceiling',icon='lightbulb',state='on',value='80%',action='ceiling'},
            ui.button{label='Fan',state='off',color='#abc',detail='In the bedroom'}}},
        ui.button{label='Window',state='unknown',action='window'}",
    )
    .unwrap()
    .rows;
    let all = buttons(&rows);
    let labels: Vec<_> = all.iter().map(|b| (b.label.as_str(), b.state)).collect();
    assert_eq!(
        labels,
        [
            ("Ceiling", Some(ButtonState::On)),
            ("Fan", Some(ButtonState::Off)),
            ("Window", Some(ButtonState::Unknown)),
        ]
    );
    // The label identifies a button, so a script rarely needs an id.
    assert_eq!(all[0].id, "Ceiling");
    assert_eq!(all[0].action.as_deref(), Some("ceiling"));
    assert_eq!(all[1].color.as_deref(), Some("#aabbcc"));
    // Nobody can know what pressing it would do.
    assert_eq!(all[2].action, None);
    let Line::Layout {
        columns,
        widths,
        gap,
        items,
        ..
    } = &rows[1]
    else {
        panic!("{rows:?}");
    };
    assert_eq!((*columns, widths.as_slice()), (2, [3., 1.].as_slice()));
    assert_eq!(*gap, luma_widget_runtime::BUTTON_GAP);
    assert_eq!(items[0], Line::Image("plan".into()));
    assert!(matches!(&items[1], Line::Layout { gap: 4., .. }));
    let many = |count: usize| {
        let cell = |n| format!("ui.button{{label='{n}'}}");
        let rows = (0..count).map(cell).collect::<Vec<_>>();
        let grids: Vec<_> = rows
            .chunks(7)
            .map(|cells| format!("ui.grid{{{}}}", cells.join(",")))
            .collect();
        card("{2,2}", "", &grids.join(",")).is_ok()
    };
    assert!(many(12) && !many(13));
    for wrong in [
        "ui.button{}",
        "ui.button('A')",
        "ui.button{label=''}",
        "ui.button{label='a\\nb'}",
        "ui.button{label='A',icon='missing'}",
        "ui.button{label='A',image=''}",
        "ui.button{label='A',image='a\\nb'}",
        "ui.button{label='A',state='dim'}",
        "ui.button{label='A',color='amber'}",
        "ui.button{label='A',size=20}",
        "ui.button{label='A',action='bad name'}",
        "ui.button{label='A',action=1}",
        // Only a connection can send something.
        "ui.button{label='A',action={path='/on'}}",
        "ui.button{label='A'},ui.button{label='A'}",
        "ui.button{label='A',id='x'},ui.grid{ui.button{label='B',id='x'}}",
        "ui.stack{ui.button{label='A'},ui.text('x')}",
        "ui.stack{ui.column{ui.button{label='A'}}}",
        "ui.button{label='A'},ui.row{top=5,ui.text('x')}",
        "ui.button{label='A'},ui.row{center=true,ui.text('x')}",
        "ui.grid{widths={1,2},columns=3,ui.text('a'),ui.text('b'),ui.text('c')}",
        "ui.grid{widths={},ui.text('a')}",
        "ui.grid{widths={0,1},ui.text('a'),ui.text('b')}",
        "ui.grid{widths={1,x=2},ui.text('a')}",
    ] {
        assert!(card("{2,2}", "", wrong).is_err(), "{wrong}");
    }
    assert!(
        card(
            "{2,2}",
            "",
            "ui.button{label='A'},ui.button{label='A',id='b'}"
        )
        .is_ok()
    );
}

#[test]
fn a_button_can_name_its_image_and_scripts_can_ask_whether_it_may() {
    let rows = card(
        "{1,1}",
        "",
        "ui.button{label='Film',image=ui.supports.button_image and 'poster',action='open'}",
    )
    .unwrap()
    .rows;
    let button = buttons(&rows)[0];
    assert_eq!(button.image.as_deref(), Some("poster"));
    assert_eq!(button.action.as_deref(), Some("open"));
}

#[test]
fn widgets_from_before_buttons_keep_working() {
    let rows = |body: &str| card("{2,1}", "", body).unwrap().rows;
    assert_eq!(
        rows(
            "ui.text('Lights'), ui.item('Lamp · on', {id='lamp', action='lamp_off'}),
            ui.item(42, {id='info', detail='About it', unknown=true})"
        ),
        rows(
            "ui.text('Lights'), ui.button {label='Lamp · on', id='lamp', action='lamp_off'},
            ui.button {label='42', id='info', detail='About it'}"
        )
    );
}

#[test]
fn a_button_carries_what_it_sends() {
    const LAN: &str = "connection={server='lan',token='bearer'},requests={},";
    const MQTT: &str = "connection={server='lan',protocol='mqtt'},live={topics={a='a'}},";
    let send = |connection: &str, action: &str| {
        let button = format!("ui.button{{label='A',action={action}}}");
        card("{1,1}", connection, &button).map(|frame| {
            let key = buttons(&frame.rows)[0].action.clone().unwrap();
            assert_eq!(frame.actions.keys().collect::<Vec<_>>(), [&key]);
            key
        })
    };
    let press = |action: &str| send(LAN, action);
    let on = press("{path='/lamp',body={on=true}}").unwrap();
    assert_eq!(on, press("{path='/lamp',body={on=true}}").unwrap());
    // A press belongs to what the button did when it was drawn, so the request is part of it.
    assert_ne!(on, press("{path='/lamp',body={on=false}}").unwrap());
    // The name of a binding in the paired editor can never look like this.
    assert!(on.starts_with(':'));
    assert!(press("{message={type='toggle'}}").is_ok());
    let method = |name: &str, body: &str| press(&format!("{{method='{name}',path='/lamp'{body}}}"));
    let mut keys = std::collections::BTreeSet::new();
    for name in ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"] {
        assert!(keys.insert(method(name, "").unwrap()), "{name}");
    }
    for name in ["POST", "PUT", "PATCH", "DELETE", "QUERY"] {
        assert!(
            keys.insert(method(name, ",body={on=true}").unwrap()),
            "{name}"
        );
    }
    for (name, body) in [
        ("GET", ",body={on=true}"),
        ("HEAD", ",body={on=true}"),
        ("QUERY", ""),
        ("put", ""),
        ("OPTIONS", ""),
    ] {
        assert!(method(name, body).is_err(), "{name}");
    }
    for wrong in [
        "{}",
        "{path='https://evil.example/'}",
        "{path='/a',refresh=60}",
        "{path='/a',body={secret='{password}'}}",
        "{topic='a/set',message='ON'}",
        // Only what follows the connection may carry the token.
        "{message={t='{token}'}}",
    ] {
        assert!(press(wrong).is_err(), "{wrong}");
    }
    assert!(send(MQTT, "{topic='a/set',message='ON'}").is_ok());
    for wrong in ["{path='/a'}", "{topic='a/#',message='ON'}"] {
        assert!(send(MQTT, wrong).is_err(), "{wrong}");
    }
    // A name stays what it is: the owner decides what it does.
    let named = card("{1,1}", LAN, "ui.button{label='A',action='open'}").unwrap();
    assert!(named.actions.is_empty());
    assert_eq!(buttons(&named.rows)[0].action.as_deref(), Some("open"));
}
