use super::*;
use serde_json::json;

fn place() -> Location {
    Location {
        name: "Vienna".into(),
        region: "Vienna".into(),
        country: "Austria".into(),
        latitude: 48.2085,
        longitude: 16.3721,
    }
}
fn reading() -> Reading {
    Reading {
        temperature: 14.2,
        code: 2,
        is_day: true,
    }
}
fn preferences() -> Preferences {
    Preferences {
        weather_location: Some(place()),
        ..Preferences::default()
    }
}
fn cache(updated_at: i64) -> Cache {
    Cache {
        key: place().key(),
        updated_at,
        reading: reading(),
    }
}

#[test]
fn search_results_are_validated_normalized_and_deduplicated() {
    let result = parse_locations(&json!({"results":[
        {"name":"  Vienna\n", "admin1":"Vienna", "country":"Austria", "latitude":48.2085,"longitude":16.3721},
        {"name":"Duplicate", "latitude":48.2085,"longitude":16.3721},
        {"name":"Bad", "latitude":91,"longitude":16}, {"name":"", "latitude":0,"longitude":0}
    ]})).unwrap();
    assert_eq!(result, vec![place()]);
    assert_eq!(result[0].detail(), "Austria");
    assert!(parse_locations(&json!({})).unwrap().is_empty());
    assert!(parse_locations(&json!({"results":"wrong"})).is_err());
    assert!(parse_locations(&json!({"error":true})).is_err());
}

#[test]
fn temperatures_convert_the_unrounded_reading_and_use_web_rounding() {
    assert_eq!(format_temperature(14.2, Unit::Fahrenheit), "58°F");
    assert_eq!(format_temperature(14.2, Unit::Celsius), "14°C");
    assert_eq!(format_temperature(-0.5, Unit::Celsius), "0°C");
    assert_eq!(format_temperature(-5.5, Unit::Celsius), "-5°C");
}

#[test]
fn api_readings_and_conditions_cover_invalid_data_and_night() {
    let good = json!({"current":{"temperature_2m":14.2,"weather_code":2.0,"is_day":1.0}});
    assert_eq!(parse_reading(&good).unwrap(), reading());
    for value in [
        json!({}),
        json!({"current":{"temperature_2m":90,"weather_code":2,"is_day":1}}),
        json!({"current":{"temperature_2m":14,"weather_code":2.5,"is_day":1}}),
        json!({"current":{"temperature_2m":14,"weather_code":2,"is_day":true}}),
    ] {
        assert!(parse_reading(&value).is_err());
    }
    for (code, day, icon) in [
        (0, false, "moon"),
        (0, true, "sun"),
        (1, false, "partly-cloudy-night"),
        (2, false, "partly-cloudy-night"),
        (2, true, "partly-cloudy"),
        (45, true, "fog"),
        (56, true, "drizzle"),
        (81, true, "rain"),
        (85, true, "snow"),
        (99, true, "storm"),
    ] {
        assert_eq!(
            condition(Reading {
                code,
                is_day: day,
                ..reading()
            })
            .icon,
            icon
        );
    }
}

#[test]
fn extended_forecast_upgrades_a_fresh_cache_only_for_active_subscribers() {
    let mut prefs = preferences();
    let mut weather = Weather {
        cache: Some(cache(1000)),
        ..Default::default()
    };
    let source = luma_widget_runtime::Source {
        code: include_str!("../skills/luma-widget/examples/adaptive-weather.lua").into(),
        ..Default::default()
    };
    prefs.lua_widgets.insert(
        0,
        crate::widgets::Installed {
            origin: None,
            manifest: source.inspect().unwrap(),
            source,
            enabled: false,
            position: Default::default(),
            revision: "12345678".into(),
        },
    );
    assert!(weather.sync(&prefs, true, 1001).0.is_none());
    prefs.lua_widgets.get_mut(&0).unwrap().enabled = true;
    assert!(weather.sync(&prefs, false, 1002).0.is_none());
    let Some(Command::Extended { id, location }) = weather.sync(&prefs, true, 1003).0 else {
        panic!()
    };
    assert!(
        !weather
            .accept_response(id + 1, &location.key(), Ok((reading(), json!({}))), 1004)
            .0
    );
    assert!(weather.details.is_none());
    assert!(
        weather
            .accept_response(
                id,
                &location.key(),
                Ok((reading(), json!({"daily":[]}))),
                1004
            )
            .0
    );
    assert!(weather.details.is_some());
    assert!(weather.sync(&prefs, true, 1005).0.is_none());
    prefs.lua_widgets.clear();
    assert!(weather.sync(&prefs, true, 1006).0.is_none());
    assert!(weather.details.is_none());
}

#[test]
fn cache_reuse_and_units_do_not_trigger_another_request() {
    let mut weather = Weather {
        cache: Some(cache(1000)),
        ..Weather::default()
    };
    let mut preferences = preferences();
    assert!(weather.sync(&preferences, true, 1100).0.is_none());
    preferences.temperature_unit = Unit::Fahrenheit;
    assert!(weather.sync(&preferences, true, 1200).0.is_none());
    assert_eq!(weather.reading(&place()).unwrap().temperature, 14.2);
    assert!(matches!(
        weather.sync(&preferences, true, 1900).0,
        Some(Command::Forecast { .. })
    ));
}

#[test]
fn no_requests_without_a_location_enabled_widget_and_visible_home() {
    let mut weather = Weather::default();
    let mut preferences = preferences();
    preferences.show_weather = false;
    assert!(weather.sync(&preferences, true, 1000).0.is_none());
    assert!(preferences.weather_location.is_some());
    preferences.show_weather = true;
    assert!(weather.sync(&preferences, false, 1000).0.is_none());
    preferences.weather_location = None;
    assert!(weather.sync(&preferences, true, 1000).0.is_none());
}

#[test]
fn hidden_weather_widgets_do_not_request_forecasts() {
    let mut weather = Weather::default();
    let mut preferences = preferences();
    preferences.show_weather = false;
    assert!(weather.sync(&preferences, true, 1000).0.is_none());
    preferences.show_weather = true;
    assert!(matches!(
        weather.sync(&preferences, true, 1000).0,
        Some(Command::Forecast { .. })
    ));
    preferences.show_weather = false;
    assert!(weather.sync(&preferences, true, 1001).0.is_none());
}

#[test]
fn cold_boot_retries_without_leaving_home_and_recovers_when_network_is_ready() {
    let preferences = preferences();
    let mut weather = Weather::default();
    let Some(Command::Forecast { id, location }) = weather.sync(&preferences, true, 1000).0 else {
        panic!()
    };
    weather.accept_forecast(id, &location.key(), Err("network not ready".into()), 1000);
    assert!(weather.sync(&preferences, true, 1009).0.is_none());
    let Some(Command::Forecast { id, location }) = weather.sync(&preferences, true, 1010).0 else {
        panic!()
    };
    assert!(
        weather.sync(&preferences, true, 1011).0.is_none(),
        "Only one request may be in flight"
    );
    let (changed, persist) = weather.accept_forecast(id, &location.key(), Ok(reading()), 1012);
    assert!(changed);
    assert!(matches!(persist, Some(Command::Persist(_))));
    assert_eq!(weather.reading(&place()), Some(reading()));
    assert!(!weather.failed);
    assert_eq!(weather.initial_failures, 0);
    assert!(
        weather
            .sync(&preferences, true, 1012 + REFRESH_SECONDS - 1)
            .0
            .is_none()
    );
    assert!(
        weather
            .sync(&preferences, true, 1012 + REFRESH_SECONDS)
            .0
            .is_some()
    );
}

#[test]
fn a_saved_temperature_without_forecast_details_uses_the_startup_retries() {
    let mut preferences = preferences();
    preferences.show_weather_forecast = true;
    let mut weather = Weather {
        cache: Some(cache(1000)),
        ..Weather::default()
    };
    let mut now = 1100;
    for delay in [10, 20] {
        let Some(Command::Extended { id, location }) = weather.sync(&preferences, true, now).0
        else {
            panic!("Expected a forecast request at {now}");
        };
        weather.accept_response(id, &location.key(), Err("network not ready".into()), now);
        assert!(weather.reading(&place()).is_some());
        assert!(weather.details.is_none());
        assert!(
            weather
                .sync(&preferences, true, now + delay - 1)
                .0
                .is_none()
        );
        now += delay;
    }
    let Some(Command::Extended { id, location }) = weather.sync(&preferences, true, now).0 else {
        panic!("Expected a forecast request at {now}");
    };
    let forecast = || Ok((reading(), json!({"daily":[]})));
    weather.accept_response(id, &location.key(), forecast(), now);
    assert!(weather.details.is_some());

    // Once the details are on screen, a failed refresh keeps the slower retry.
    now += REFRESH_SECONDS;
    let Some(Command::Extended { id, location }) = weather.sync(&preferences, true, now).0 else {
        panic!("Expected a refresh at {now}");
    };
    weather.accept_response(id, &location.key(), Err("offline".into()), now);
    assert!(weather.details.is_some());
    assert_eq!(weather.next_fetch, now + RETRY_SECONDS);
}

#[test]
fn initial_retry_backoff_is_bounded_and_resets_for_a_new_location() {
    let mut preferences = preferences();
    let mut weather = Weather::default();
    let mut now = 1000;
    for delay in [10, 20, 30, 60, 120, RETRY_SECONDS, RETRY_SECONDS] {
        let Some(Command::Forecast { id, location }) = weather.sync(&preferences, true, now).0
        else {
            panic!()
        };
        weather.accept_forecast(id, &location.key(), Err("offline".into()), now);
        assert!(
            weather
                .sync(&preferences, true, now + delay - 1)
                .0
                .is_none()
        );
        now += delay;
    }
    assert!(weather.sync(&preferences, false, now).0.is_none());
    preferences.weather_location.as_mut().unwrap().latitude += 1.;
    let Some(Command::Forecast { id, location }) = weather.sync(&preferences, true, now).0 else {
        panic!()
    };
    weather.accept_forecast(id, &location.key(), Err("offline".into()), now);
    assert_eq!(weather.next_fetch, now + 10);
}

#[test]
fn weather_failure_keeps_valid_cache_labels_it_saved_and_retries_later() {
    let mut weather = Weather {
        cache: Some(cache(1000)),
        ..Weather::default()
    };
    let preferences = preferences();
    let Some(Command::Forecast { id, location }) = weather.sync(&preferences, true, 2000).0 else {
        panic!("Expected stale-cache refresh");
    };
    weather.accept_forecast(id, &location.key(), Err("offline".into()), 2000);
    assert!(weather.failed);
    assert!(weather.reading(&place()).is_some());
    assert!(weather.sync(&preferences, true, 2299).0.is_none());
    assert!(weather.sync(&preferences, true, 2300).0.is_some());
    assert!(cache(1000).age(999).is_none());
    assert!(cache(1000).age(1001 + MAX_CACHE_AGE).is_none());
    weather.sync(&preferences, true, 1001 + MAX_CACHE_AGE);
    assert!(weather.cache.is_none());
}

#[test]
fn removed_disabled_or_changed_locations_reject_in_flight_results() {
    let mut weather = Weather::default();
    let mut preferences = preferences();
    let Some(Command::Forecast { id, location }) = weather.sync(&preferences, true, 1000).0 else {
        panic!();
    };
    weather.remove_location();
    preferences.weather_location = None;
    assert_eq!(
        weather.accept_forecast(id, &location.key(), Ok(reading()), 1001),
        (false, None)
    );
    assert!(weather.cache.is_none());
    preferences.weather_location = Some(place());
    let Some(Command::Forecast { id, location }) = weather.sync(&preferences, true, 1002).0 else {
        panic!();
    };
    preferences.show_weather = false;
    weather.sync(&preferences, true, 1003);
    assert_eq!(
        weather.accept_forecast(id, &location.key(), Ok(reading()), 1004),
        (false, None)
    );
    preferences.show_weather = true;
    let Some(Command::Forecast {
        id: old,
        location: old_location,
    }) = weather.sync(&preferences, true, 1005).0
    else {
        panic!();
    };
    preferences.weather_location.as_mut().unwrap().latitude += 1.;
    let Some(Command::Forecast {
        id: new,
        location: new_location,
    }) = weather.sync(&preferences, true, 1006).0
    else {
        panic!();
    };
    assert_eq!(
        weather.accept_forecast(old, &old_location.key(), Ok(reading()), 1007),
        (false, None)
    );
    assert!(
        weather
            .accept_forecast(new, &new_location.key(), Ok(reading()), 1007)
            .0
    );
    assert_eq!(weather.cache.as_ref().unwrap().key, new_location.key());
}

#[test]
fn returning_home_retries_stale_weather_without_waiting_for_the_old_retry_timer() {
    let mut weather = Weather {
        cache: Some(cache(1000)),
        ..Weather::default()
    };
    let preferences = preferences();
    let Some(Command::Forecast { id, location }) = weather.sync(&preferences, true, 2000).0 else {
        panic!();
    };
    weather.accept_forecast(id, &location.key(), Err("offline".into()), 2000);
    assert!(weather.sync(&preferences, false, 2010).0.is_none());
    assert!(weather.sync(&preferences, true, 2020).0.is_some());
}

#[test]
fn editing_query_invalidates_old_results_and_short_queries_do_not_search() {
    let mut weather = Weather::default();
    weather.edit("V".into());
    assert!(weather.search(Language::En).is_none());
    assert!(weather.message.is_some());
    weather.edit("Vienna".into());
    let Some(Command::Search { id, .. }) = weather.search(Language::En) else {
        panic!();
    };
    assert!(weather.search(Language::En).is_none());
    weather.edit("Paris".into());
    assert!(!weather.accept_search(id, Ok(vec![place()])));
    assert!(weather.results.is_empty());
}

#[test]
fn malformed_weather_preferences_do_not_lose_existing_favorites() {
    let preferences: Preferences = serde_json::from_value(json!({
        "favorites":["netflix"], "weather_location":{"name":"Invalid","latitude":"oops","longitude":0},
        "temperature_unit":"kelvin", "show_weather":"off"
    })).unwrap();
    assert_eq!(preferences.favorites, Some(vec!["netflix".into()]));
    assert!(preferences.weather_location.is_none());
    assert_eq!(preferences.temperature_unit, Unit::Celsius);
    assert!(preferences.show_weather);
    let old: Preferences = serde_json::from_value(json!({"background":"forest"})).unwrap();
    assert!(old.show_weather);
    assert!(old.weather_location.is_none());
}
