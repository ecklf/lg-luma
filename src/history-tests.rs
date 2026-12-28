use super::*;
use crate::{
    model::WidgetPosition,
    renderer::Draw,
    state::HistoryControl::{self, *},
    widgets::{Card, Installed},
};
use luma_widget_runtime::Source;
use serde_json::Value;

/// Solar over three years of made-up readings, which only development builds have.
fn sampled() -> String {
    include_str!("../tools/solar-sample.lua")
        .replace("--[[solar-history.lua]]", crate::widgets::SOLAR_SCRIPT)
}

/// The installed script over these replies instead.
fn solar_rows(state: &State, context: &Value) -> Vec<luma_widget_runtime::Line> {
    let source = Source {
        code: crate::widgets::SOLAR_SCRIPT.into(),
        ..state.preferences.lua_widgets[&0].source.clone()
    };
    source
        .run_with(&december(), &Value::Null, context)
        .unwrap()
        .1
}

fn demo(width: u8, month: u8, day: u8) -> State {
    let mut state = ready();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    let source = Source {
        code: sampled(),
        size: Some([width, 2]),
        ..Default::default()
    };
    let (manifest, rows) = source
        .run(
            &json!({"year":2026,"month":month,"day":day}),
            &serde_json::Value::Null,
        )
        .unwrap();
    state.preferences.lua_widgets.insert(
        0,
        Installed {
            manifest,
            source,
            enabled: true,
            position: WidgetPosition { column: 0, row: 1 },
            revision: "solardem".into(),
        },
    );
    state.lua_cards.insert(
        0,
        Card {
            rows,
            revision: "solardem".into(),
            ..Default::default()
        },
    );
    state.open(0);
    state
}

fn december() -> Value {
    json!({"year":2026,"month":12,"day":6})
}

fn target(control: HistoryControl) -> Target {
    Target::LuaHistory(0, control)
}

fn shows(state: &State, text: &str) -> bool {
    scene(state)
        .draw
        .iter()
        .any(|d| matches!(d, Draw::Text(label, ..) if label.contains(text)))
}

fn tap(state: &mut State, control: HistoryControl) {
    let scene = scene(state);
    let (x, y) = scene.require_control(&target(control)).rect.center();
    assert!(state.web_tap(&scene.controls, x, y).is_empty());
}

#[test]
fn history_footer_remote_and_plot_navigation_preserve_home_routes() {
    for width in 2..=4 {
        let mut state = demo(width, 8, 23);
        let dock = state.focus.clone();
        assert!(shows(&state, "August 2026"));
        assert!(shows(&state, "50.40 kWh") && shows(&state, "€14.11"));
        assert!(state.has_control(&target(Bar(23))));
        assert!(!state.has_control(&target(Bar(24))));
        state.navigate(Direction::Up);
        assert_eq!(state.focus, target(Previous));
        assert!(state.activate().is_empty());
        assert!(shows(&state, "July 2026"));
        assert!(state.has_control(&target(Bar(31))));
        state.navigate(Direction::Right);
        assert_eq!(state.focus, target(Period));
        state.activate();
        assert!(state.history_page(0).unwrap().yearly);
        assert!(shows(&state, "397.46 kWh") && shows(&state, "€111.29"));
        assert_eq!(state.history_page(0).unwrap().range(), 1..=8);
        state.navigate(Direction::Up);
        assert_eq!(state.focus, target(Bar(7)));
        state.navigate(Direction::Left);
        assert_eq!(state.focus, target(Bar(6)));
        assert!(shows(&state, "·   Jun"));
        state.activate();
        assert!(shows(&state, "June 2026"));
        assert!(shows(&state, "482 W"));
        assert_eq!(state.focus, target(Period));
        state.navigate(Direction::Up);
        assert_eq!(state.focus, target(Bar(30)));
        state.navigate(Direction::Right);
        assert_eq!(state.focus, target(Bar(30)));
        assert!(state.back().is_empty());
        assert_eq!(state.focus, target(Period));
        state.navigate(Direction::Down);
        assert_eq!(state.focus, dock);
        assert!(state.lua_cards[&0].request.is_none());
    }
}

#[test]
fn history_pointer_and_year_bounds_include_leap_february_and_rollover() {
    let mut state = demo(3, 1, 1);
    tap(&mut state, Next);
    assert!(shows(&state, "January 2026"));
    tap(&mut state, Previous);
    assert!(shows(&state, "December 2025"));
    tap(&mut state, Period);
    tap(&mut state, Previous);
    tap(&mut state, Previous);
    assert_eq!(state.history_page(0).unwrap().anchor.year, 2024);
    let feb = target(Bar(2));
    let original = scene(&state).require_control(&feb).rect;
    let (x, y) = original.center();
    state.pointer_focus(state.hit_test(&controls(&state), x, y).unwrap());
    assert!(shows(&state, "·   Feb"));
    assert_eq!(scene(&state).require_control(&feb).rect.center(), (x, y));
    tap(&mut state, Bar(2));
    assert!(shows(&state, "February 2024"));
    assert!(state.has_control(&target(Bar(29))));
    tap(&mut state, Previous);
    tap(&mut state, Previous);
    assert!(shows(&state, "January 2024"));
    tap(&mut state, Period);
    for _ in 0..3 {
        tap(&mut state, Next);
    }
    assert_eq!(state.history_page(0).unwrap().range(), 1..=1);
    tap(&mut state, Period);
    assert!(shows(&state, "January 2026"));
}

fn refresh_demo(state: &mut State) {
    let widget = &state.preferences.lua_widgets[&0];
    let (_, rows) = widget
        .source
        .run(
            &json!({"year":2026,"month":8,"day":23}),
            &serde_json::Value::Null,
        )
        .unwrap();
    let card = state.lua_cards.entry(0).or_default();
    card.revision.clone_from(&widget.revision);
    card.rows = rows;
    state.open(0);
}

#[test]
fn solar_color_uses_the_tv_keyboard_and_tints_only_the_bars() {
    let mut state = demo(3, 8, 23);
    state.open(2);
    state.section = crate::state::WIDGETS_SECTION;
    state.focus = Target::WidgetCell(6);
    state.activate();
    state.activate();
    assert!(shows(&state, "Chart color") && shows(&state, "#FFFFFF"));
    for _ in 0..3 {
        state.navigate(Direction::Down);
    }
    assert_eq!(state.focus, Target::LuaField(0, 2));
    state.activate();
    state.text("60A5FA");
    assert_eq!(state.finish_text_input(), vec![Effect::Save]);
    assert_eq!(
        state.preferences.lua_widgets[&0].values()["barColor"],
        "#60A5FA"
    );
    refresh_demo(&mut state);
    for count in [23, 8] {
        let rendered = scene(&state);
        let blue = view::c(0x60a5fa, 1.);
        let colored = rendered
            .draw
            .iter()
            .filter(|draw| matches!(draw, Draw::RoundedGradient(_, _, color, _) if *color == blue))
            .count();
        assert_eq!(colored, count); // Bars only, no marker beside the title.
        tap(&mut state, Period);
    }
}

#[test]
fn solar_curve_preserves_controls_totals_and_missing_dates() {
    let mut state = demo(3, 8, 23);
    let rect = scene(&state).require_control(&target(Period)).rect;
    state.open(2);
    state.section = crate::state::WIDGETS_SECTION;
    state.focus = Target::WidgetCell(6);
    state.activate();
    state.activate();
    for _ in 0..4 {
        state.navigate(Direction::Down);
    }
    assert_eq!(state.focus, Target::LuaField(0, 3));
    assert!(shows(&state, "Chart style") && shows(&state, "Bars"));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(
        state.preferences.lua_widgets[&0].values()["chartStyle"],
        "Curve"
    );
    refresh_demo(&mut state);
    let rendered = scene(&state);
    assert_eq!(
        rendered.require_control(&target(Period)).rect.center(),
        rect.center()
    );
    assert!(shows(&state, "50.40 kWh") && shows(&state, "€14.11"));
    assert!(
        rendered
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Curve(_, v, _) if v.len() == 23))
    );
    assert!(!state.has_control(&target(Bar(24))));
    tap(&mut state, Period);
    assert!(shows(&state, "397.46 kWh") && shows(&state, "€111.29"));
    assert!(
        scene(&state)
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Curve(_, v, _) if v.len()==8))
    );
    tap(&mut state, Bar(7));
    assert!(shows(&state, "July 2026"));
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../skills/luma-widget/examples/solar-history.json"
    ))
    .unwrap();
    let rows = solar_rows(&state, &data);
    let card = state.lua_cards.get_mut(&0).unwrap();
    card.rows = rows;
    card.history = Default::default();
    let rendered = scene(&state);
    let curves: Vec<_> = rendered
        .draw
        .iter()
        .filter_map(|draw| match draw {
            Draw::Curve(r, v, _) => Some((*r, v.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(curves.len(), 2); // Days 1–2, gap on 3–4, then 5–6.
    assert_eq!(curves[0].1, [0.71, 0.]);
    assert_eq!(curves[1].1, [0.545, 0.16]);
    assert!(curves[0].0.x + curves[0].0.w < curves[1].0.x);
    assert!(!state.has_control(&target(Bar(7))));
    tap(&mut state, Bar(3));
    assert!(shows(&state, "Dec 3   — kWh"));
    tap(&mut state, Bar(2));
    assert!(shows(&state, "Dec 2   0.00 kWh"));
    assert!(shows(&state, "≥ €0.79"));
    state.preferences.language = crate::i18n::Language::He;
    assert!(
        scene(&state)
            .draw
            .iter()
            .any(|draw| matches!(draw,Draw::Curve(_, v,_) if v==&[0.,0.71]))
    );
}

#[test]
fn standalone_curves_share_the_renderer_without_calendar_navigation() {
    let mut state = demo(2, 8, 23);
    let source = Source {
        code: r##"return {name='Power',size={2,2},render=function()
            return ui.card {ui.curveChart({0,0.5,1},{color='#60A5FA'}),ui.curveChart({0.25})}
        end}"##
            .into(),
        ..Default::default()
    };
    let (manifest, rows) = source
        .run(&serde_json::Value::Null, &serde_json::Value::Null)
        .unwrap();
    let installed = state.preferences.lua_widgets.get_mut(&0).unwrap();
    installed.source = source;
    installed.manifest = manifest;
    state.lua_cards.get_mut(&0).unwrap().rows = rows;
    let rendered = scene(&state);
    let mut curves = rendered.draw.iter().filter_map(|d| match d {
        Draw::Curve(r, v, color) => Some((r, v, color)),
        _ => None,
    });
    let (rect, values, color) = curves.next().unwrap();
    assert!(curves.next().is_none());
    assert_eq!(values, &[0., 0.5, 1.]);
    assert_eq!(*color, view::c(0x60a5fa, 1.));
    assert!(rendered.draw.iter().any(|d| matches!(d, Draw::Shape(dot, 3., _, _) if dot.center().0 == rect.center().0 && dot.y > rect.y + rect.h)));
    assert!(!state.has_control(&target(Period)));
}

#[test]
fn history_price_is_aligned_to_the_energy_with_a_compact_gap() {
    for width in 2..=4 {
        let mut state = demo(width, 8, 23);
        for (energy, price) in [("50.40 kWh", "€14.11"), ("397.46 kWh", "€111.29")] {
            let rendered = scene(&state);
            let find = |label: &str| {
                rendered
                    .draw
                    .iter()
                    .find_map(|draw| match draw {
                        Draw::Text(s, rect, ..) if s == label => Some(*rect),
                        _ => None,
                    })
                    .unwrap()
            };
            let (sum, amount) = (find(energy), find(price));
            let gap = amount.x - sum.x - sum.w;
            assert!((20.0..=22.0).contains(&gap), "{gap}");
            tap(&mut state, Period);
        }
    }
}

#[test]
fn solar_sign_in_stays_on_the_tv_and_drops_unsubmitted_drafts() {
    use crate::connections::Field;
    use crate::state::{Subpage, WIDGETS_SECTION};
    let mut state = demo(3, 8, 23);
    let widget = state.preferences.lua_widgets.get_mut(&0).unwrap();
    widget.source.code = crate::widgets::SOLAR_SCRIPT.into();
    widget.manifest = widget.source.inspect().unwrap();
    state.open(2);
    state.section = WIDGETS_SECTION;
    state.focus = Target::WidgetCell(6);
    state.activate();
    state.activate();
    for _ in 0..5 {
        state.navigate(Direction::Down);
    }
    assert_eq!(state.focus, Target::Connection(0));
    assert!(shows(&state, "Connection") && shows(&state, "Not connected"));
    state.web_key("ok", &controls(&state));
    assert_eq!(state.subpage, Some(Subpage::Lua(0)));
    state.activate();
    assert_eq!(state.subpage, Some(Subpage::Connection(0)));
    assert!(state.web_private());
    assert!(shows(&state, "App Secret") && shows(&state, "Sign in"));
    assert!(shows(&state, "globalapi.solarmanpv.com"));
    let prefs = serde_json::to_value(&state.preferences).unwrap();
    for (i, value) in [
        "plant@example.org",
        "Mock password!",
        "app-id",
        "mock-app-secret",
    ]
    .into_iter()
    .enumerate()
    {
        let field = Field::Login(i);
        let secret = matches!(i, 1 | 3);
        assert_eq!(state.focus, Target::ConnectionField(field));
        state.activate();
        assert!(state.web_private());
        if i == 0 {
            assert_eq!(state.keyboard_key(0), "a");
            for expected in ["A", "@", "a"] {
                state.focus = Target::Key(38);
                state.activate();
                assert_eq!(state.keyboard_key(0), expected);
            }
        }
        state.text(value);
        assert_eq!(state.editing_display().starts_with('•'), secret);
        assert_eq!(shows(&state, value), !secret);
        assert!(state.finish_text_input().is_empty());
        assert_eq!(state.connections.field(field), value);
        assert_eq!(shows(&state, value), !secret);
        state.navigate(Direction::Down);
    }
    assert_eq!(state.focus, Target::ConnectionConnect);
    state.web_key("ok", &controls(&state));
    assert!(!state.connections.busy());
    assert_eq!(serde_json::to_value(&state.preferences).unwrap(), prefs);
    state.preferences.tv_remote = true;
    state.preferences.web_access = true;
    state.tv_remote = crate::tv_remote::Status::Ready;
    assert!(!state.web_key_to_tv("ok", true));
    assert!(!state.web_key_to_tv("ok", false));
    state.activate();
    assert!(state.connections.busy() && shows(&state, "Connecting…"));
    state.back();
    assert!(!state.web_private());
    assert_eq!(state.focus, Target::Connection(0));
    let empty = |state: &State| (0..4).all(|i| state.connections.field(Field::Login(i)).is_empty());
    assert!(empty(&state));
    state.activate();
    state.hardware_keyboard_connected = true;
    state.focus = Target::ConnectionField(Field::Login(1));
    state.activate();
    state.text("hardware-test");
    assert!(state.hardware_editing() && !shows(&state, "hardware-test"));
    state.return_home();
    assert!(state.input_name.is_empty() && empty(&state));
}

#[test]
fn solar_tv_catalog_prepares_the_same_template_without_a_paired_device() {
    use crate::state::{Subpage, WIDGETS_SECTION};
    let mut state = ready();
    state.preferences.show_weather = false;
    state.open(2);
    state.section = WIDGETS_SECTION;
    state.focus = Target::WidgetCell(6);
    state.activate();
    assert!(state.has_control(&Target::NewSolar));
    state.focus = Target::NewSolar;
    state.activate();
    let start = Instant::now();
    while state.subpage.is_none() {
        state.poll_solar_template();
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(matches!(
        state.subpage,
        Some(Subpage::WidgetPosition(crate::model::HomeWidget::Lua(0)))
    ));
    assert_eq!(state.focus, Target::Choice(6));
    assert_eq!(state.activate(), vec![Effect::Save]);
    let w = &state.preferences.lua_widgets[&0];
    assert!(w.enabled && w.solar() && w.valid());
    assert_eq!(w.source.code, crate::widgets::SOLAR_SCRIPT);
    assert!(!state.widget_choices(false).contains(&Target::NewSolar));
}

#[test]
fn solar_price_and_currency_can_be_edited_on_the_tv() {
    use crate::state::{KEYS, WIDGETS_SECTION};
    let mut state = demo(3, 8, 23);
    state.open(2);
    state.section = WIDGETS_SECTION;
    state.focus = Target::WidgetCell(6);
    state.activate();
    state.activate();
    assert!(shows(&state, "Price per kWh"));
    assert!(shows(&state, "0.28") && shows(&state, "EUR"));
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::LuaField(0, 0));
    state.activate();
    for key in ["0", ".", "3", "5", "Done"] {
        let index = (0..KEYS.len())
            .find(|&i| state.keyboard_key(i) == key)
            .unwrap();
        state.focus = Target::Key(index);
        state.activate();
    }
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::LuaField(0, 1));
    assert_eq!(state.activate(), vec![Effect::Save]);
    let widget = &state.preferences.lua_widgets[&0];
    assert_eq!(
        widget.values(),
        json!({"pricePerKwh":0.35, "currency":"USD"})
    );
    assert_eq!(widget.manifest, widget.source.inspect().unwrap());
    refresh_demo(&mut state);
    assert!(shows(&state, "50.40 kWh") && shows(&state, "$17.64"));
    assert!(crate::widgets::configure(
        &mut state.preferences,
        0,
        Some(0),
        Some("0,0028")
    ));
    assert_eq!(
        state.preferences.lua_widgets[&0].values()["pricePerKwh"],
        0.0028
    );
    assert!(crate::widgets::configure(
        &mut state.preferences,
        0,
        Some(0),
        Some("0")
    ));
    refresh_demo(&mut state);
    assert!(shows(&state, "50.40 kWh"));
    assert!(!shows(&state, "$"));
}

#[test]
fn monthly_and_annual_totals_exclude_gaps_but_keep_reported_zeroes() {
    let mut state = demo(3, 12, 6);
    let sample = serde_json::from_str(include_str!(
        "../skills/luma-widget/examples/solar-history.json"
    ))
    .unwrap();
    let rows = solar_rows(&state, &sample);
    state.lua_cards.get_mut(&0).unwrap().rows = rows;
    assert!(shows(&state, "≥ 2.83 kWh") && shows(&state, "≥ €0.79"));
    tap(&mut state, Bar(2));
    assert!(shows(&state, "Dec 2   0.00 kWh"));
    tap(&mut state, Bar(3));
    assert!(shows(&state, "Dec 3   — kWh"));
    assert!(!state.has_control(&target(Bar(7))));
    tap(&mut state, Period);
    assert!(shows(&state, "≥ 2.83 kWh"));
    state.navigate(Direction::Up);
    assert!(shows(&state, "Dec   ≥ 2.83 kWh"));
    state.navigate(Direction::Left);
    assert!(shows(&state, "Nov   — kWh"));
    state.navigate(Direction::Down);
    assert_eq!(state.focus, target(Period));
}

#[test]
fn solar_history_uses_each_month_once_and_keeps_daily_gaps() {
    for style in ["Bars", "Curve"] {
        let mut state = demo(3, 12, 6);
        let widget = state.preferences.lua_widgets.get_mut(&0).unwrap();
        widget.source.settings = json!({"chartStyle":style,"pricePerKwh":0.25}).to_string();
        let mut sample = json!({
            "feeds":{
                "y2026":{"stationDataItems":(1..=12)
                    .map(|m| json!({"year":2026,"month":m,"generationValue":m}))
                    .collect::<Vec<_>>()},
                "d202612_1":{"stationDataItems":[
                    {"year":2026,"month":12,"day":2,"generationValue":1}
                ]}
            }
        });
        let render = |state: &mut State, sample: &Value| {
            let rows = solar_rows(state, sample);
            state.lua_cards.get_mut(&0).unwrap().rows = rows;
        };
        render(&mut state, &sample);
        assert!(shows(&state, "12.00 kWh") && shows(&state, "€3.00"));
        tap(&mut state, Period);
        assert!(shows(&state, "78.00 kWh") && shows(&state, "€19.50"));
        assert!(!shows(&state, "≥"));
        tap(&mut state, Bar(1));
        assert!(shows(&state, "January 2026") && shows(&state, "1.00 kWh"));
        tap(&mut state, Bar(1));
        assert!(shows(&state, "Jan 1   — kWh"));
        tap(&mut state, Period);
        sample["feeds"]["y2026"]["stationDataItems"]
            .as_array_mut()
            .unwrap()
            .pop();
        render(&mut state, &sample);
        assert!(shows(&state, "≥ 67.00 kWh") && shows(&state, "≥ €16.75"));
    }
}

#[test]
fn history_rtl_and_refresh_keep_chart_local_and_targets_stable() {
    let mut state = demo(2, 12, 31);
    state.preferences.language = crate::i18n::Language::He;
    state.focus = target(Period);
    state.navigate(Direction::Right);
    assert_eq!(state.focus, target(Previous));
    state.navigate(Direction::Left);
    state.navigate(Direction::Up);
    state.navigate(Direction::Right);
    assert_eq!(state.focus, target(Bar(30)));
    let original = scene(&state).require_control(&target(Period)).rect.center();
    state.lua_cards.get_mut(&0).unwrap().failed = true;
    assert_eq!(
        scene(&state).require_control(&target(Period)).rect.center(),
        original
    );
    assert!(!shows(&state, "482 W"));
    state
        .lua_cards
        .insert(0, demo(2, 1, 5).lua_cards.remove(&0).unwrap());
    state.reconcile_lua_focus();
    assert_eq!(state.focus, target(Period));
    state.drawer_visibility = 0.5;
    assert!(
        state
            .hit_test(&controls(&state), original.0, original.1)
            .is_none()
    );
    assert!(state.activate().is_empty());
    assert!(!state.history_page(0).unwrap().yearly);
    state.lua_cards.clear();
    state.reconcile_lua_focus();
    assert!(matches!(state.focus, Target::App(_)));
}
