use luma_widget_runtime::{History, HistoryMonth, HistoryStyle, Line, Size, Source};
use serde_json::{Value, json};

const WIDGET: &str = r##"
return {
    name="History", sizes={{2,2},{3,2},{4,2},{1,1},{1,2},{2,1},{3,1},{4,1}},
    render=function(ctx)
        local function days(n)
            local values = {}
            for i=1,n do values[i] = i / 10 end
            return values
        end
        local month = {year=2026, month=12, days={1.2, false, 0, 3.1}}
        local options = {title="Solar · Demo", current="482 W", unit="kWh", color="#FFBD49", months={month}}
        SCRIPT
    end
}
"##;

fn run(size: Size, script: &str) -> Result<Vec<Line>, String> {
    Source {
        code: WIDGET.replace("SCRIPT", script),
        size: Some(size),
        ..Default::default()
    }
    .run(&Value::Null, &Value::Null)
    .map(|(_, lines)| lines)
}

fn render(change: &str) -> Result<Vec<Line>, String> {
    run(
        [2, 2],
        &format!("{change}\nreturn ui.card{{ui.history(options)}}"),
    )
}

#[test]
fn history_is_a_single_typed_line_with_explicit_missing_days() {
    let expected = Line::History(Box::new(History {
        title: "Solar · Demo".into(),
        current: "482 W".into(),
        unit: "kWh".into(),
        color: "#FFBD49".into(),
        style: HistoryStyle::Bars,
        price: None,
        months: vec![HistoryMonth {
            year: 2026,
            month: 12,
            total: None,
            days: vec![Some(1.2), None, Some(0.), Some(3.1)],
        }],
    }));
    for width in 2..=4 {
        let lines = run([width, 2], "return ui.card{ui.history(options)}").unwrap();
        assert_eq!(lines, std::slice::from_ref(&expected));
        assert_eq!(
            serde_json::to_value(&lines[0]).unwrap(),
            json!({"history":{
                "title":"Solar · Demo", "current":"482 W", "unit":"kWh", "color":"#FFBD49",
                "months":[{"year":2026,"month":12,"days":[1.2,null,0.0,3.1]}]
            }})
        );
    }
}

#[test]
fn an_optional_month_total_is_bounded_and_independent_of_day_gaps() {
    for value in [0., 3.25, 1e9] {
        let lines = render(&format!("month.total={value}")).unwrap();
        let Line::History(history) = &lines[0] else {
            panic!()
        };
        let month = &history.months[0];
        assert_eq!(month.total, Some(value));
        assert_eq!(month.days[1], None);
        assert_eq!(serde_json::to_value(month).unwrap()["total"], value);
    }
    for bad in ["false", "'0'", "{}", "0/0", "1/0", "-1", "1e9+1"] {
        assert!(render(&format!("month.total={bad}")).is_err(), "{bad}");
    }
}

#[test]
fn history_style_accepts_only_lowercase_names_and_omits_bars_from_json() {
    for (style, expected) in [("bars", HistoryStyle::Bars), ("curve", HistoryStyle::Curve)] {
        let lines = render(&format!("options.style='{style}'")).unwrap();
        let [Line::History(history)] = &lines[..] else {
            panic!()
        };
        assert_eq!(history.style, expected);
        let encoded = serde_json::to_value(history).unwrap();
        if expected == HistoryStyle::Bars {
            assert!(encoded.get("style").is_none());
        } else {
            assert_eq!(encoded["style"], "curve");
        }
    }
    for bad in [
        "'Bars'",
        "'Curve'",
        "'line'",
        "''",
        "'curve '",
        "false",
        "1",
        "{}",
        "string.char(255)",
    ] {
        assert!(render(&format!("options.style={bad}")).is_err(), "{bad}");
    }
}

#[test]
fn a_history_price_requires_a_bounded_rate_and_currency_code() {
    let lines = render("options.price={rate=0.0028,currency='EUR'}").unwrap();
    assert_eq!(
        serde_json::to_value(&lines[0]).unwrap()["history"]["price"],
        json!({"rate":0.0028,"currency":"EUR"})
    );
    for bad in [
        "false",
        "{}",
        "{rate=1}",
        "{currency='EUR'}",
        "{rate=0,currency='EUR'}",
        "{rate=-1,currency='EUR'}",
        "{rate=1/0,currency='USD'}",
        "{rate=0/0,currency='USD'}",
        "{rate=1e7,currency='EUR'}",
        "{rate='0.28',currency='EUR'}",
        "{rate=1,currency='E1R'}",
        "{rate=1,currency='EU'}",
        "{rate=1,currency='euro'}",
        "{rate=1,currency='eur'}",
        "{rate=1,currency='EUR',extra=true}",
    ] {
        assert!(render(&format!("options.price={bad}")).is_err(), "{bad}");
    }
}

#[test]
fn fits_three_calendar_years_in_the_sandbox_but_not_a_37th_month() {
    let script = r#"
        local lengths = {31,28,31,30,31,30,31,31,30,31,30,31}
        options.months = {}
        for i=0,COUNT-1 do
            local y, m = 2023 + i // 12, i % 12 + 1
            local n = y == 2024 and m == 2 and 29 or lengths[m]
            options.months[i+1] = {year=y, month=m, days=days(n)}
        end
    "#;
    let lines = render(&script.replace("COUNT", "36")).unwrap();
    let Line::History(history) = &lines[0] else {
        panic!()
    };
    assert_eq!(history.months.len(), 36);
    assert_eq!(history.months[13].days.len(), 29);
    assert_eq!(history.months[35].days[30], Some(3.1));
    assert!(render(&script.replace("COUNT", "37")).is_err());
}

#[test]
fn only_the_latest_month_may_stop_early() {
    for valid in [
        "month.year=1970 month.month=1 month.days={false}",
        "month.year=9999 month.days={1000000000}",
        "options.months={{year=2000,month=2,days=days(29)},{year=2000,month=3,days={1e9}}}",
    ] {
        render(valid).unwrap();
    }
    for bad in [
        "month.year=1969",
        "month.year=10000",
        "month.year='2026'",
        "month.year=2026.5",
        "month.month=0",
        "month.month=13",
        "month.month=1.1",
        "month.month='12'",
        "month.month=math.maxinteger",
        "month.year=0/0",
        "month.days={}",
        "month.days=days(32)",
        "month.month=4 month.days=days(31)",
        "month.year=2100 month.month=2 month.days=days(29)",
        "options.months={{year=2024,month=2,days=days(28)},{year=2024,month=3,days={1}}}",
        "options.months={{year=2026,month=11,days=days(29)},month}",
        "options.months={{year=2026,month=10,days=days(31)},month}",
        "options.months={{year=2026,month=12,days=days(31)},month}",
        "options.months={{year=2027,month=1,days=days(31)},month}",
    ] {
        assert!(render(bad).is_err(), "{bad}");
    }
}

#[test]
fn days_are_false_or_finite_nonnegative_numbers_and_arrays_are_dense() {
    for value in [
        "true",
        "'0'",
        "-0.1",
        "1e9+0.1",
        "0/0",
        "1/0",
        "-1/0",
        "{}",
        "month.days",
    ] {
        assert!(
            render(&format!("month.days[1]={value}")).is_err(),
            "{value}"
        );
    }
    for bad in [
        "options.months={}",
        "options.months=nil",
        "options.months[1]=false",
        "options.months[3]=month",
        "options.months[4294967297]=month",
        "options.months.note=true",
        "month.days=nil",
        "month.days[2]=nil",
        "month.days[0]=0",
        "month.days['1']=1",
        "month.days[1.5]=1",
        "month.days[4294967297]=1",
        "month.days[true]=false",
        "month.extra=month",
        "options[1]=ui.text('extra')",
    ] {
        assert!(render(bad).is_err(), "{bad}");
    }
}

#[test]
fn labels_are_short_strings_and_colors_use_the_standard_palette() {
    for (key, limit) in [("title", 48), ("current", 28), ("unit", 12)] {
        let text = "日".repeat(limit);
        render(&format!("options.{key}='{text}'")).unwrap();
        assert!(render(&format!("options.{key}='{text}x'")).is_err());
        for bad in [
            "nil",
            "99",
            "'  '",
            "'a\\nb'",
            "'a\u{2028}b'",
            "string.char(255)",
        ] {
            assert!(
                render(&format!("options.{key}={bad}")).is_err(),
                "{key}={bad}"
            );
        }
    }
    for (input, expected) in [
        ("'#fB4'", "#ffBB44"),
        ("'success'", "success"),
        ("nil", "white"),
    ] {
        let lines = render(&format!("options.color={input}")).unwrap();
        let Line::History(history) = &lines[0] else {
            panic!()
        };
        assert_eq!(history.color, expected);
    }
    for bad in ["'red'", "'#AAA0'", "'#zzzzzz'", "false"] {
        assert!(render(&format!("options.color={bad}")).is_err(), "{bad}");
    }
}

#[test]
fn history_requires_the_entire_selected_card() {
    for size in [[1, 1], [1, 2], [2, 1], [3, 1], [4, 1]] {
        assert!(
            run(
                size,
                "ctx.size={width=4,height=2} return ui.card{ui.history(options)}"
            )
            .is_err()
        );
    }
    for bad in [
        "return ui.card{h,ui.text('extra')}",
        "return ui.card{ui.text('extra'),h}",
        "return ui.card{h,h}",
        "return ui.card{h,[99]=h}",
        "return {h,[4294967297]=h}",
        "return ui.card{ui.grid{h}}",
        "return ui.card{ui.stack{h}}",
        "return ui.card{ui.column{h}}",
        "return ui.card{ui.row{h}}",
        "h[3]=false return ui.card{h}",
        "return ui.card{ui.history()}",
    ] {
        assert!(
            run([2, 2], &format!("local h=ui.history(options) {bad}")).is_err(),
            "{bad}"
        );
    }
}
