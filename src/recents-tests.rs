use super::*;
use crate::recents::{self, Command};

#[test]
fn legacy_back_preference_is_ignored_without_losing_other_settings() {
    let prefs: crate::model::Preferences = serde_json::from_value(json!({
        "recent_apps_behavior":"short_press", "reduced_motion":true
    }))
    .unwrap();
    assert!(prefs.reduced_motion);
    for data in [
        serde_json::to_value(&prefs).unwrap(),
        serde_json::to_value(crate::web_settings::Settings::of(&prefs)).unwrap(),
    ] {
        assert!(data.get("recent_apps_behavior").is_none());
    }
}

#[test]
fn system_history_preserves_order_and_inputs_and_rejects_invalid_entries() {
    let entries = recents::normalize(&json!({"ready": true, "recentsAppList": [
        {"appId":"youtube.leanback.v4", "title":" YouTube\n "},
        {"appId":"com.ecklf.luma"}, {"appId":"com.webos.app.home"},
        {"appId":"com.luma.launcher"}, {"appId":"invalid; command"},
        {"appId":"com.webos.app.hdmi1", "title":"Console"},
        {"appId":"netflix", "title":"Netflix"},
        {"appId":"youtube.leanback.v4", "title":"Duplicate"}
    ]}))
    .unwrap();
    assert_eq!(
        entries
            .iter()
            .map(|e| e.app.id.as_str())
            .collect::<Vec<_>>(),
        ["youtube.leanback.v4", "com.webos.app.hdmi1", "netflix"]
    );
    assert_eq!(entries[0].app.title, "YouTube");
    assert!(recents::normalize(&json!({"ready":false,"recentsAppList":[]})).is_err());
    assert!(recents::normalize(&json!({})).is_err());
    assert!(recents::normalize(&json!({"recentsAppList":{}})).is_err());
}

#[test]
fn actions_match_stock_home_without_synthetic_process_kills() {
    assert_eq!(
        Command::Close("netflix".into()).request().unwrap(),
        (
            "luna://com.webos.service.recent/removeRecent",
            json!({"appId":"netflix"})
        )
    );
    assert_eq!(
        Command::Launch("netflix".into()).request().unwrap(),
        (
            "luna://com.webos.service.applicationmanager/launch",
            json!({
                "id":"netflix", "params":{}, "reason":"recent",
                "checkUpdateOnLaunch":true, "autoInstallation":true
            })
        )
    );
    for id in [
        "com.ecklf.luma",
        "com.webos.app.home",
        "invalid'; command",
        "",
    ] {
        assert!(Command::Close(id.into()).request().is_err());
        assert!(Command::Launch(id.into()).request().is_err());
    }
}

fn native_key(scancode: u32, keycode: i32, down: bool) -> sdl2::event::Event {
    use sdl2::sys;
    // SAFETY: a zeroed SDL event has initialized scalar keyboard fields. Write
    // the native extension scancode through its integer ABI representation,
    // without constructing an invalid host SDL_Scancode enum discriminant.
    let mut raw: sys::SDL_Event = unsafe { std::mem::zeroed() };
    raw.key.type_ = if down {
        sys::SDL_EventType::SDL_KEYDOWN
    } else {
        sys::SDL_EventType::SDL_KEYUP
    } as u32;
    raw.key.keysym.sym = keycode;
    unsafe {
        std::ptr::addr_of_mut!(raw.key.keysym.scancode)
            .cast::<u32>()
            .write(scancode);
    }
    crate::sdl_events::decode(raw, true)
}

#[test]
fn native_home_survives_an_unmapped_or_layout_dependent_keycode() {
    use sdl2::{event::Event, keyboard::Keycode};
    for down in [true, false] {
        for keycode in [
            0,
            crate::sdl_events::WEBOS_HOME_KEYCODE,
            i32::from(Keycode::LGui),
        ] {
            let key = match native_key(384, keycode, down) {
                Event::KeyDown { keycode, .. } | Event::KeyUp { keycode, .. } => keycode.unwrap(),
                _ => panic!("Not a keyboard event"),
            };
            assert_eq!(i32::from(key), crate::sdl_events::WEBOS_HOME_KEYCODE);
        }
    }
}

#[test]
fn native_back_and_exit_survive_an_unmapped_or_layout_dependent_keycode() {
    use sdl2::{event::Event, keyboard::Keycode};
    for down in [true, false] {
        for keycode in [0, crate::WEBOS_BACK_KEYCODE, i32::from(Keycode::A)] {
            let event = native_key(482, keycode, down);
            assert!(matches!(
                event,
                Event::KeyDown {
                    keycode: Some(Keycode::AcBack),
                    ..
                } | Event::KeyUp {
                    keycode: Some(Keycode::AcBack),
                    ..
                }
            ));
        }
        let event = native_key(505, 0, down);
        let key = match event {
            Event::KeyDown { keycode, .. } | Event::KeyUp { keycode, .. } => keycode.unwrap(),
            _ => panic!("Not a keyboard event"),
        };
        assert_eq!(i32::from(key), crate::sdl_events::WEBOS_EXIT_KEYCODE);
    }
    for scancode in [484, 485] {
        assert!(matches!(
            native_key(scancode, (1 << 30) | scancode as i32, true),
            Event::KeyDown { keycode: None, .. }
        ));
    }
    assert!(matches!(
        native_key(41, i32::from(Keycode::Escape), true),
        Event::KeyDown {
            keycode: Some(Keycode::Escape),
            ..
        }
    ));
}

#[test]
fn short_back_from_other_pages_returns_home_without_opening_recents() {
    for page in [1, 2] {
        let mut state = ready();
        state.open(page);
        assert!(state.back().is_empty());
        assert_eq!(state.page, Page::Home);
        let focus = state.focus.clone();
        for _ in 0..2 {
            assert!(state.back().is_empty());
            assert_eq!(state.focus, focus);
        }
    }
}

#[test]
fn home_header_has_only_inputs_and_clock_settings() {
    let state = ready();
    let header: Vec<_> = controls(&state)
        .into_iter()
        .filter(|control| control.rect.y < 120.)
        .collect();
    assert_eq!(
        header.len(),
        state
            .inventory
            .inputs
            .iter()
            .filter(|input| state.preferences.input_visible(input))
            .count()
            + 1
    );
    assert!(
        header
            .iter()
            .all(|control| matches!(control.target, Target::Input(_) | Target::SettingsMenu))
    );
}
