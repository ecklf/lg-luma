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
        daily: Some(Vec::new()),
    }
}
fn forecast() -> Forecast {
    Forecast::from(reading())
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
    let (changed, persist) = weather.accept_forecast(id, &location.key(), Ok(forecast()), 1012);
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
        weather.accept_forecast(id, &location.key(), Ok(forecast()), 1001),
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
        weather.accept_forecast(id, &location.key(), Ok(forecast()), 1004),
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
        weather.accept_forecast(old, &old_location.key(), Ok(forecast()), 1007),
        (false, None)
    );
    assert!(
        weather
            .accept_forecast(new, &new_location.key(), Ok(forecast()), 1007)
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

#[test]
fn daily_forecast_parsing_handles_valid_partial_and_garbage_without_breaking_current_reading() {
    let full = json!({
        "current": {"temperature_2m": 14.2, "weather_code": 2, "is_day": 1},
        "daily": {
            "time": ["2026-10-21", "2026-10-22", "2026-10-23", "2026-10-24", "2026-10-25"],
            "weather_code": [2, 61, 0, 3, 95],
            "temperature_2m_max": [16.4, 13.1, 18.0, 15.2, 12.0],
            "temperature_2m_min": [8.2, 6.5, 7.1, 9.0, 5.0],
            "precipitation_sum": [0.0, 3.7, 0.0, 0.4, 12.0]
        }
    });
    let parsed = parse_forecast(&full).unwrap();
    assert_eq!(parsed.reading, reading());
    assert_eq!(parsed.daily.len(), 4);
    assert_eq!(parsed.daily[0].date, "2026-10-21");
    assert_eq!(parsed.daily[1].code, 61);
    assert_eq!(parsed.daily[1].max, 13.1);
    assert_eq!(parsed.daily[1].min, 6.5);
    assert_eq!(parsed.daily[1].precipitation, 3.7);
    assert_eq!(parsed.daily[3].date, "2026-10-24");

    // Partial: missing precipitation_sum still produces valid days with 0.0 mm.
    let no_precip = json!({
        "current": {"temperature_2m": 14.2, "weather_code": 2, "is_day": 1},
        "daily": {
            "time": ["2026-10-21", "2026-10-22"],
            "weather_code": [2, 61],
            "temperature_2m_max": [16.4, 13.1],
            "temperature_2m_min": [8.2, 6.5]
        }
    });
    let parsed = parse_forecast(&no_precip).unwrap();
    assert_eq!(parsed.daily.len(), 2);
    assert_eq!(parsed.daily[0].precipitation, 0.0);

    // Partial with bad/out-of-range days skipped while valid days survive.
    let mixed = json!({
        "current": {"temperature_2m": 14.2, "weather_code": 2, "is_day": 1},
        "daily": {
            "time": ["2026-10-21", "not-a-date", "2026-02-30", "2026-10-22", "2026-10-23", "2026-10-24", "2026-10-25"],
            "weather_code": [2, 1, 1, 120, 3, 61, 0],
            "temperature_2m_max": [16.4, 15.0, 15.0, 15.0, 10.0, 99.0, 18.0],
            "temperature_2m_min": [8.2, 5.0, 5.0, 5.0, 12.0, 5.0, 7.1],
            "precipitation_sum": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0]
        }
    });
    let parsed = parse_forecast(&mixed).unwrap();
    assert_eq!(parsed.reading, reading());
    assert_eq!(parsed.daily.len(), 1);
    assert_eq!(parsed.daily[0].date, "2026-10-21");

    // Missing or garbage daily keeps current reading valid.
    for value in [
        json!({"current": {"temperature_2m": 14.2, "weather_code": 2, "is_day": 1}}),
        json!({"current": {"temperature_2m": 14.2, "weather_code": 2, "is_day": 1}, "daily": "garbage"}),
        json!({"current": {"temperature_2m": 14.2, "weather_code": 2, "is_day": 1}, "daily": {"time": "bad"}}),
        json!({
            "current": {"temperature_2m": 14.2, "weather_code": 2, "is_day": 1},
            "daily": {
                "time": ["2026-10-21"],
                "weather_code": [2],
                "temperature_2m_max": [16.4],
                "temperature_2m_min": [8.2],
                "precipitation_sum": "bad"
            }
        }),
    ] {
        let parsed = parse_forecast(&value).unwrap();
        assert_eq!(parsed.reading, reading());
        assert!(parsed.daily.is_empty());
    }
}

#[test]
fn cache_deserialization_stays_backward_compatible_and_filters_invalid_daily_entries() {
    let legacy: Cache = serde_json::from_str(
        r#"{"key":"48.2085,16.3721","updated_at":1000,"reading":{"temperature":14.2,"code":2,"is_day":true}}"#,
    )
    .unwrap();
    assert_eq!(legacy.reading, reading());
    assert_eq!(legacy.daily, None);

    // Non-array daily values must consume their token cleanly whether middle or last field.
    for bad in ["null", "\"garbage\"", "{}"] {
        let middle = format!(
            r#"{{"key":"48.2085,16.3721","daily":{bad},"updated_at":1000,"reading":{{"temperature":14.2,"code":2,"is_day":true}}}}"#
        );
        let parsed: Cache = serde_json::from_str(&middle).unwrap();
        assert_eq!(parsed.reading, reading(), "middle daily={bad}");
        assert_eq!(parsed.updated_at, 1000, "middle daily={bad}");
        assert_eq!(parsed.daily, None, "middle daily={bad}");

        let last = format!(
            r#"{{"key":"48.2085,16.3721","updated_at":1000,"reading":{{"temperature":14.2,"code":2,"is_day":true}},"daily":{bad}}}"#
        );
        let parsed: Cache = serde_json::from_str(&last).unwrap();
        assert_eq!(parsed.reading, reading(), "last daily={bad}");
        assert_eq!(parsed.daily, None, "last daily={bad}");
    }

    let empty_fetched: Cache = serde_json::from_str(
        r#"{"key":"48.2085,16.3721","updated_at":1000,"reading":{"temperature":14.2,"code":2,"is_day":true},"daily":[]}"#,
    )
    .unwrap();
    assert_eq!(empty_fetched.daily, Some(Vec::new()));

    let corrupt_daily: Cache = serde_json::from_value(json!({
        "key": "48.2085,16.3721",
        "updated_at": 1000,
        "reading": {"temperature": 14.2, "code": 2, "is_day": true},
        "daily": [
            {"date": "2026-10-21", "code": 2, "max": 16.4, "min": 8.2, "precipitation": 0.0},
            {"date": "2026-10-22", "code": 2, "max": 500.0, "min": 8.2, "precipitation": 0.0},
            {"date": "2026-10-23", "code": 0, "max": 18.0, "min": 7.1, "precipitation": 1.2}
        ]
    }))
    .unwrap();
    let days = corrupt_daily.daily.unwrap();
    assert_eq!(days.len(), 2);
    assert_eq!(days[0].date, "2026-10-21");
    assert_eq!(days[1].date, "2026-10-23");
}

#[test]
fn switching_to_forecast_refreshes_legacy_cache_once_without_looping() {
    use crate::model::WeatherStyle;
    let legacy = Cache {
        key: place().key(),
        updated_at: 1000,
        reading: reading(),
        daily: None,
    };
    let mut weather = Weather {
        cache: Some(legacy.clone()),
        ..Weather::default()
    };
    let mut prefs = preferences();
    prefs.weather_style = WeatherStyle::OneLine;
    // Non-Forecast style reuses the fresh legacy cache without fetching.
    assert!(weather.sync(&prefs, true, 1100).0.is_none());

    // Switching to Forecast triggers one background refresh (loading stays false).
    prefs.weather_style = WeatherStyle::Forecast;
    let Some(Command::Forecast { id, location }) = weather.sync(&prefs, true, 1110).0 else {
        panic!("Expected upgrade refresh when switching to Forecast with legacy cache");
    };
    assert!(!weather.loading);
    assert!(weather.sync(&prefs, true, 1111).0.is_none());

    // Even if the API returns no daily data, daily becomes Some([]) and must not loop.
    let (changed, persist) = weather.accept_forecast(id, &location.key(), Ok(forecast()), 1112);
    assert!(changed);
    assert!(matches!(persist, Some(Command::Persist(_))));
    assert_eq!(weather.cache.as_ref().unwrap().daily, Some(Vec::new()));
    assert!(weather.sync(&prefs, true, 1113).0.is_none());

    // If the upgrade refresh fails, respect retry backoff rather than looping.
    let mut failing = Weather {
        cache: Some(legacy),
        ..Weather::default()
    };
    let Some(Command::Forecast { id, location }) = failing.sync(&prefs, true, 1110).0 else {
        panic!("Expected upgrade refresh");
    };
    failing.accept_forecast(id, &location.key(), Err("offline".into()), 1110);
    assert!(failing.sync(&prefs, true, 1111).0.is_none());
    assert!(
        failing
            .sync(&prefs, true, 1110 + RETRY_SECONDS - 1)
            .0
            .is_none()
    );
    assert!(failing.sync(&prefs, true, 1110 + RETRY_SECONDS).0.is_some());
}
