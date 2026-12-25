use super::*;
use crate::{
    model::WidgetPosition,
    renderer::Draw,
    state::HistoryControl::{self, *},
    widgets::{Card, Installed},
};
use luma_widget_runtime::Source;

fn demo(width: u8, month: u8, day: u8) -> State {
    let mut state = ready();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    let source = Source {
        code: include_str!("../skills/luma-widget/examples/solar-history.lua").into(),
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
        assert!(shows(&state, "50.40 kWh · €14.11"));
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
        assert!(shows(&state, "397.46 kWh · €111.29"));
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
    assert!(shows(&state, "Bar color") && shows(&state, "#FFFFFF"));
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
            .filter(|draw| matches!(draw, Draw::Shape(_, _, _, color) if *color == blue))
            .count();
        assert_eq!(colored, count); // Bars only, no marker beside the title.
        tap(&mut state, Period);
    }
}

#[test]
fn solar_sign_in_stays_on_the_tv_and_drops_unsubmitted_drafts() {
    use crate::solarman::Field;
    use crate::state::{Subpage, WIDGETS_SECTION};
    let mut state = demo(3, 8, 23);
    state.open(2);
    state.section = WIDGETS_SECTION;
    state.focus = Target::WidgetCell(6);
    state.activate();
    state.activate();
    for _ in 0..4 {
        state.navigate(Direction::Down);
    }
    assert_eq!(state.focus, Target::SolarAccount(0));
    assert!(shows(&state, "Connect SOLARMAN"));
    state.web_key("ok", &controls(&state));
    assert_eq!(state.subpage, Some(Subpage::Lua(0)));
    state.activate();
    assert_eq!(state.subpage, Some(Subpage::Solarman(0)));
    assert!(state.web_private());
    assert!(shows(&state, "App Secret") && shows(&state, "Sign in"));
    let prefs = serde_json::to_value(&state.preferences).unwrap();
    for (field, value) in Field::ALL.into_iter().zip([
        "plant@example.org",
        "Mock password!",
        "app-id",
        "mock-app-secret",
    ]) {
        assert_eq!(state.focus, Target::SolarField(field));
        state.activate();
        assert!(state.web_private());
        if field == Field::Email {
            assert_eq!(state.keyboard_key(0), "a");
            for expected in ["A", "@", "a"] {
                state.focus = Target::Key(38);
                state.activate();
                assert_eq!(state.keyboard_key(0), expected);
            }
        }
        state.text(value);
        if field.secret() {
            assert!(!shows(&state, value));
            assert!(state.editing_display().starts_with('•'));
        }
        assert!(state.finish_text_input().is_empty());
        assert_eq!(state.solar.field(field), value);
        if field.secret() {
            assert!(!shows(&state, value));
        }
        state.navigate(Direction::Down);
    }
    assert_eq!(state.focus, Target::SolarSignIn);
    state.web_key("ok", &controls(&state));
    assert!(!state.solar.busy());
    assert_eq!(serde_json::to_value(&state.preferences).unwrap(), prefs);
    state.preferences.tv_remote = true;
    state.preferences.web_access = true;
    state.tv_remote = crate::tv_remote::Status::Ready;
    assert!(!state.web_key_to_tv("ok", true));
    assert!(!state.web_key_to_tv("ok", false));
    state.back();
    assert!(!state.web_private());
    assert_eq!(state.focus, Target::SolarAccount(0));
    assert!(Field::ALL.iter().all(|&f| state.solar.field(f).is_empty()));
    state.activate();
    state.hardware_keyboard_connected = true;
    state.focus = Target::SolarField(Field::Password);
    state.activate();
    state.text("hardware-test");
    assert!(state.hardware_editing() && !shows(&state, "hardware-test"));
    state.return_home();
    assert!(state.input_name.is_empty() && state.solar.field(Field::Password).is_empty());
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
    while state.solar.busy() {
        state.tick_solar(
            std::path::Path::new("unused"),
            time::OffsetDateTime::now_utc(),
            true,
            false,
        );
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
    assert!(shows(&state, "50.40 kWh · $17.64"));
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
    let (_, rows) = state.preferences.lua_widgets[&0]
        .source
        .run(&serde_json::Value::Null, &sample)
        .unwrap();
    state.lua_cards.get_mut(&0).unwrap().rows = rows;
    assert!(shows(&state, "≥ 2.83 kWh · ≥ €0.79"));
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
