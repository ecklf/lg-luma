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
                assert(#f.daily == 4 and #f.hourly == 24 and #f.minutely_15 == 12)
                assert(f.current.uv_index == 2 and not f.current.relative_humidity_2m)
                assert(not d.daily and not d.extra and not f.daily[1].temperature_2m_max)
                assert(f.daily[1].temperature_2m_min == 7)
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
    assert!(url.ends_with("&forecast_days=4&forecast_hours=24&forecast_minutely_15=12"));
    let feed = json!({
        "current":{"temperature_2m":12,"weather_code":2,"is_day":0,"relative_humidity_2m":110,"uv_index":2},
        "daily":{"time":vec!["2026-12-19";10],"temperature_2m_min":[7],"temperature_2m_max":[90]},
        "hourly":{"time":vec!["2026-12-19T15:00";30]},
        "minutely_15":{"time":vec!["2026-12-19T15:00";30]},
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
}

#[test]
fn language_change_renames_weather_instances_bound_by_lua_widgets_and_mirrors() {
    let mirror_source = mirror(
        r#"return {name="Mirror", instance=1, provider="weather", size={1,1},
        render=function(ctx)
            return ui.card {ui.text(ctx.data.location .. ", " .. ctx.data.country)}
        end}"#,
    );
    let mirror_manifest = mirror_source.inspect().unwrap();
    let native_source = Source {
        code: r#"return {name="Native", provider="weather", size={1,1},
        render=function(ctx)
            return ui.card {ui.text(ctx.data.location .. ", " .. ctx.data.country)}
        end}"#
            .into(),
        ..Default::default()
    };
    let native_manifest = native_source.inspect().unwrap();
    let cologne = weather::Location {
        name: "Cologne".into(),
        region: "North Rhine-Westphalia".into(),
        country: "Germany".into(),
        latitude: 50.93333,
        longitude: 6.95,
        id: Some(2886242),
    };
    let cologne_de = weather::Location {
        name: "Köln".into(),
        region: "Nordrhein-Westfalen".into(),
        country: "Deutschland".into(),
        ..cologne.clone()
    };
    let vienna_en = weather::Location {
        name: "Vienna".into(),
        region: "Vienna".into(),
        country: "Austria".into(),
        latitude: 48.2085,
        longitude: 16.3721,
        id: Some(2761369),
    };
    let vienna_de = weather::Location {
        name: "Wien".into(),
        region: "Wien".into(),
        country: "Österreich".into(),
        ..vienna_en.clone()
    };

    let mut state = State::new(Preferences {
        language: Language::En,
        show_weather: false,
        weather_location: Some(cologne.clone()),
        extra_weather: vec![WeatherWidgetSettings {
            enabled: false,
            location: Some(vienna_en.clone()),
            ..Default::default()
        }],
        ..Default::default()
    });
    state.preferences.lua_widgets.insert(
        0,
        Installed {
            source: native_source.clone(),
            manifest: native_manifest.clone(),
            enabled: true,
            revision: "11111111".into(),
            position: Default::default(),
        },
    );
    state.preferences.lua_widgets.insert(
        1,
        Installed {
            source: mirror_source.clone(),
            manifest: mirror_manifest.clone(),
            enabled: true,
            revision: "22222222".into(),
            position: Default::default(),
        },
    );
    assert!(bound(&state.preferences, HomeWidget::Weather));
    assert!(bound(&state.preferences, HomeWidget::ExtraWeather(0)));
    assert!(!subscribed(&state.preferences, HomeWidget::ExtraWeather(0)));

    let before_mirror = Snapshot::for_script(&state, &mirror_manifest).unwrap();
    let before_url = before_mirror
        .mirror_url(&mirror_source, &mirror_manifest)
        .unwrap();

    // Language change via paired web UI renames both Lua-bound instances, including the mirror.
    let mut web = crate::web_settings::Settings::of(&state.preferences);
    web.language = Language::De;
    let effects = state.apply_web_settings(web);
    let renames: Vec<_> = effects
        .iter()
        .filter_map(|effect| match effect {
            crate::state::Effect::Weather(weather::Command::Rename {
                widget,
                id,
                from,
                to,
                ..
            }) => Some((*widget, *id, *from, *to)),
            _ => None,
        })
        .collect();
    assert_eq!(renames.len(), 2);
    let primary_id = renames
        .iter()
        .find_map(|(w, id, from, to)| {
            (*w == HomeWidget::Weather && *from == Language::En && *to == Language::De)
                .then_some(*id)
        })
        .expect("primary weather rename");
    let extra_id = renames
        .iter()
        .find_map(|(w, id, from, to)| {
            (*w == HomeWidget::ExtraWeather(0) && *from == Language::En && *to == Language::De)
                .then_some(*id)
        })
        .expect("mirrored extra weather rename");

    let found_primary = state
        .weather
        .accept_rename(primary_id, Ok(Some(cologne_de)))
        .expect("primary rename accepted");
    assert!(state.rename_location(HomeWidget::Weather, found_primary));
    let found_extra = state.extra_weather[0]
        .accept_rename(extra_id, Ok(Some(vienna_de)))
        .expect("mirror rename accepted");
    assert!(state.rename_location(HomeWidget::ExtraWeather(0), found_extra));

    // Mirror URL is unchanged (coordinates unchanged), so forecast cache stays valid,
    // while the snapshot updates and renders the localized place names.
    let after_mirror = Snapshot::for_script(&state, &mirror_manifest).unwrap();
    assert!(before_mirror != after_mirror);
    assert_eq!(
        after_mirror
            .mirror_url(&mirror_source, &mirror_manifest)
            .unwrap(),
        before_url
    );
    let feed = json!({"current":{"temperature_2m":12,"weather_code":2,"is_day":1}});
    assert_eq!(
        after_mirror
            .render(&mirror_source, OffsetDateTime::UNIX_EPOCH, Some(&feed))
            .unwrap()
            .1,
        [Line::Text("Wien, Österreich".into())]
    );
    let after_native = Snapshot::for_script(&state, &native_manifest).unwrap();
    assert_eq!(
        after_native
            .render(&native_source, OffsetDateTime::UNIX_EPOCH, None)
            .unwrap()
            .1,
        [Line::Text("Köln, Deutschland".into())]
    );

    // Disabling the Lua widgets makes both weather instances inactive: no rename is sent.
    state.preferences.lua_widgets.get_mut(&0).unwrap().enabled = false;
    state.preferences.lua_widgets.get_mut(&1).unwrap().enabled = false;
    let mut web = crate::web_settings::Settings::of(&state.preferences);
    web.language = Language::En;
    let effects = state.apply_web_settings(web);
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, crate::state::Effect::Weather(_)))
    );
}
