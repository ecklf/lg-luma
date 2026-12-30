use super::*;
use crate::{model::Preferences, widgets::Installed};

fn mirror(code: &str) -> Source {
    Source {
        code: code.into(),
        mirror: true,
        url: "https://weather.example.org/proxy/v1/forecast".into(),
        ..Default::default()
    }
}

fn vienna() -> weather::Location {
    weather::parse_locations(&json!({"results":[{
        "name":"Wien", "admin1":"Bundesland Wien", "country":"Österreich",
        "latitude":48.2085, "longitude":16.3721
    }]}))
    .unwrap()
    .remove(0)
}

#[test]
fn builtin_forecast_shares_only_the_primary_weather_request_and_stops_when_hidden() {
    use crate::web_settings::WidgetChange;
    let mut state = State::new(Preferences {
        weather_location: Some(vienna()),
        show_weather_forecast: true,
        ..Default::default()
    });
    assert!(!extended(&state.preferences, HomeWidget::ExtraWeather(0)));
    assert!(state.weather.sync(&state.preferences, false, 1).0.is_none());
    assert!(matches!(
        state.weather.sync(&state.preferences, true, 2).0,
        Some(weather::Command::Extended { .. })
    ));
    state.apply_web_widget(WidgetChange::Remove {
        widget: HomeWidget::Weather,
    });
    assert!(state.weather.sync(&state.preferences, true, 3).0.is_none());
    assert!(state.weather.fetching());
    state.apply_web_widget(WidgetChange::Remove {
        widget: HomeWidget::WeatherForecast,
    });
    assert!(state.weather.sync(&state.preferences, true, 4).0.is_none());
    assert!(!state.weather.fetching());
    state.preferences.show_weather = true;
    assert!(matches!(
        state.weather.sync(&state.preferences, true, 5).0,
        Some(weather::Command::Forecast { .. })
    ));
}

#[test]
fn mirror_follows_only_the_selected_instance_and_ignores_script_settings() {
    let mut source = mirror(
        r#"return {name="Local", instance=1, provider="weather", size={1,1},
        render=function(ctx)
            local d = ctx.data
            assert(d.latitude == 48.2085 and d.longitude == 16.3721)
            assert(not d.forecast and not d.current and not d.loading and not d.failed)
            return ui.card {ui.text(d.location .. ", " .. d.region .. ", " .. d.country),
                            ui.text(d.formatted), ui.text(d.condition)}
        end}"#,
    );
    source.settings = r#"{"latitude":1,"longitude":2,"forecast_days":99}"#.into();
    let manifest = source.inspect().unwrap();
    let mut state = State::new(Preferences {
        language: Language::De,
        weather_location: Some(weather::Location {
            name: "London".into(),
            latitude: 51.51,
            longitude: -0.12,
            ..vienna()
        }),
        extra_weather: vec![WeatherWidgetSettings {
            unit: weather::Unit::Fahrenheit,
            ..Default::default()
        }],
        ..Default::default()
    });
    let snapshot = |state: &State| Snapshot::for_script(state, &manifest).unwrap();
    assert!(snapshot(&state).mirror_url(&source, &manifest).is_none());
    state.preferences.extra_weather[0].location = Some(vienna());
    state.extra_weather[0].failed = true;
    let input = snapshot(&state);
    assert_eq!(
        input.mirror_url(&source, &manifest).unwrap(),
        format!(
            "{}?latitude=48.2085&longitude=16.3721&current=temperature_2m,is_day,weather_code&temperature_unit=celsius&timezone=auto",
            source.url
        )
    );
    let feed = json!({
        "current":{"temperature_2m":10,"weather_code":0,"is_day":1},
        "latitude":0,"longitude":1,"location":"Other","country":"Other","forecast":{"daily":[]}
    });
    let (_, rows) = input
        .render(&source, OffsetDateTime::UNIX_EPOCH, Some(&feed))
        .unwrap();
    assert_eq!(
        rows,
        [
            Line::Text("Wien, Bundesland Wien, Österreich".into()),
            Line::Text("50°F".into()),
            Line::Text(Language::De.t("clearSkies").into())
        ]
    );
    state.preferences.extra_weather[0].location = state.preferences.weather_location.clone();
    let url = snapshot(&state).mirror_url(&source, &manifest).unwrap();
    assert!(url.contains("?latitude=51.51&longitude=-0.12&"));
    state.preferences.extra_weather[0].location = None;
    assert!(snapshot(&state).mirror_url(&source, &manifest).is_none());
}

#[test]
fn mirror_obeys_forecast_bounds_and_reset_restores_native_data() {
    let mut source = mirror(
        r#"return {name="Outlook", provider="weather", forecast=true, size={1,1},
        render=function(ctx)
            local d = ctx.data
            if d.temperature == 12 then
                local f = assert(d.forecast)
                assert(#f.daily == 7 and #f.hourly == 24 and #f.minutely_15 == 12)
                assert(f.current.uv_index == 2 and not f.current.relative_humidity_2m)
                assert(f.current.time == "2026-12-19T23:45")
                assert(f.daily[1].time == f.current.time:sub(1, 10))
                assert(f.hourly[1].time:sub(1, 13) == f.current.time:sub(1, 13))
                assert(f.hourly[1].icon == "moon" and f.hourly[1].is_day == 0)
                assert(f.hourly[1].sunshine_duration == 0)
                assert(not d.daily and not d.extra and not f.daily[1].temperature_2m_max)
                assert(f.daily[1].temperature_2m_min == 7)
                assert(f.daily[1].icon == "sun" and f.daily[1].weekday == 6)
                assert(f.daily[2].weekday == 7 and f.daily[3].weekday == 1)
            end
            return ui.card {ui.text(d.formatted or "No reading")}
        end}"#,
    );
    let manifest = source.inspect().unwrap();
    let mut state = State::new(Preferences {
        show_weather: false,
        weather_location: Some(vienna()),
        ..Default::default()
    });
    state.weather.cache = Some(weather::Cache {
        key: vienna().key(),
        updated_at: 1,
        reading: weather::Reading {
            temperature: 20.,
            code: 3,
            is_day: true,
        },
    });
    let input = Snapshot::for_script(&state, &manifest).unwrap();
    let url = input.mirror_url(&source, &manifest).unwrap();
    assert!(url.contains(
        "temperature_2m,is_day,weather_code,relative_humidity_2m,wind_speed_10m,uv_index"
    ));
    assert!(url.contains("&timezone=auto&"));
    assert!(url.contains("&hourly=temperature_2m,weather_code,precipitation,precipitation_probability,relative_humidity_2m,wind_speed_10m,uv_index,is_day,sunshine_duration&"));
    assert!(url.ends_with("&forecast_days=7&forecast_hours=24&forecast_minutely_15=12"));
    let dates: Vec<_> = (19..29).map(|d| format!("2026-12-{d}")).collect();
    let feed = json!({
        "current":{"time":"2026-12-19T23:45","temperature_2m":12,"weather_code":2,"is_day":0,"relative_humidity_2m":110,"uv_index":2},
        "daily":{"time":dates,"temperature_2m_min":[7],"temperature_2m_max":[90],"weather_code":[0]},
        "hourly":{"time":vec!["2026-12-19T23:00";30],"weather_code":[0],"is_day":[0],"sunshine_duration":[0]},
        "minutely_15":{"time":vec!["2026-12-19T23:45";30]},
        "extra":"ignored"
    });
    let render = |source: &Source, sample: Option<&Value>| {
        input.render(source, OffsetDateTime::UNIX_EPOCH, sample)
    };
    assert_eq!(
        render(&source, Some(&feed)).unwrap().1,
        [Line::Text("12°C".into())]
    );
    assert!(render(&source, Some(&json!({"daily":{}}))).is_err());
    assert_eq!(
        render(&source, None).unwrap().1,
        [Line::Text("No reading".into())]
    );
    let prefs = &mut state.preferences;
    prefs.lua_widgets.insert(
        0,
        Installed {
            origin: None,
            source: source.clone(),
            manifest: manifest.clone(),
            enabled: true,
            revision: "12345678".into(),
            position: Default::default(),
        },
    );
    assert!(!subscribed(prefs, HomeWidget::Weather));
    assert!(!extended(prefs, HomeWidget::Weather));
    source.mirror = false;
    source.url.clear();
    prefs.lua_widgets.get_mut(&0).unwrap().source = source.clone();
    assert!(subscribed(prefs, HomeWidget::Weather));
    assert!(extended(prefs, HomeWidget::Weather));
    assert!(input.mirror_url(&source, &manifest).is_none());
    assert_eq!(
        render(&source, None).unwrap().1,
        [Line::Text("20°C".into())]
    );

    // A native subscription upgrades the cached reading and exposes the same rows as the mirror.
    let Some(weather::Command::Extended { id, location }) = state.weather.sync(prefs, true, 2).0
    else {
        panic!("Expected a native extended request");
    };
    let result = weather_service::parse_forecast(&feed, true);
    assert!(
        state
            .weather
            .accept_response(id, &location.key(), result, 3)
            .0
    );
    assert!(state.weather.sync(prefs, true, 4).0.is_none());
    let native = Snapshot::for_script(&state, &manifest).unwrap();
    assert_eq!(
        native
            .render(&source, OffsetDateTime::UNIX_EPOCH, None)
            .unwrap()
            .1,
        [Line::Text("12°C".into())]
    );
}
