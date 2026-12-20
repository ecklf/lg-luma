use super::*;
use crate::{
    BackButton,
    recents::{self, Command},
};
use std::time::{Duration, Instant};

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

#[test]
fn back_distinguishes_taps_holds_delayed_releases_and_cancelled_presses() {
    use sdl2::keyboard::Keycode;
    let start = Instant::now();
    let mut button = BackButton::default();
    button.down(Keycode::Escape, start);
    assert!(!button.held(start + Duration::from_millis(599)));
    assert_eq!(
        button.release(Keycode::Escape, start + Duration::from_millis(100)),
        Some(false)
    );
    button.down(Keycode::Escape, start);
    // A repeated down cannot reset the timer.
    button.down(Keycode::Escape, start + Duration::from_millis(500));
    assert!(button.held(start + Duration::from_millis(600)));
    assert!(!button.held(start + Duration::from_millis(900)));
    assert_eq!(
        button.release(Keycode::Escape, start + Duration::from_secs(1)),
        None
    );
    let webos = Keycode::from_i32(crate::WEBOS_BACK_KEYCODE).unwrap();
    assert!(crate::is_back(webos, true));
    button.down(webos, start);
    assert_eq!(
        button.release(Keycode::Escape, start + Duration::from_secs(1)),
        None
    );
    assert_eq!(
        button.release(webos, start + Duration::from_secs(1)),
        Some(true)
    );
    button.down(webos, start);
    button.cancel();
    assert!(!button.held(start + Duration::from_secs(1)));
    assert_eq!(button.release(webos, start + Duration::from_secs(1)), None);
}

#[test]
fn recent_apps_behavior_persists_and_routes_back_without_breaking_navigation() {
    use crate::model::{Preferences, RecentAppsBehavior};
    assert_eq!(
        Preferences::default().recent_apps_behavior,
        RecentAppsBehavior::LongPress
    );
    for behavior in [
        RecentAppsBehavior::ShortPress,
        RecentAppsBehavior::LongPress,
        RecentAppsBehavior::Off,
    ] {
        let mut state = ready();
        state.preferences.recent_apps_behavior = behavior;
        let saved = serde_json::to_string(&state.preferences).unwrap();
        assert_eq!(
            serde_json::from_str::<Preferences>(&saved)
                .unwrap()
                .recent_apps_behavior,
            behavior
        );
        state.back_press(false);
        assert_eq!(
            std::mem::take(&mut state.switcher_requested),
            behavior == RecentAppsBehavior::ShortPress
        );
        state.back_press(true);
        assert_eq!(
            std::mem::take(&mut state.switcher_requested),
            behavior == RecentAppsBehavior::LongPress
        );
        state.open(2);
        state.back_press(false);
        assert!(!state.switcher_requested);
    }
}

#[test]
fn recent_apps_setting_opens_a_nested_picker_and_saves_only_selection() {
    use crate::model::RecentAppsBehavior;
    let mut state = ready();
    state.open(2);
    for (index, expected) in RecentAppsBehavior::ALL.into_iter().enumerate() {
        state.focus = Target::Setting(12);
        let saved = state.preferences.recent_apps_behavior;
        assert!(state.activate().is_empty());
        assert_eq!(state.subpage, Some(crate::state::Subpage::RecentApps));
        state.focus = Target::Choice(0);
        state.navigate(Direction::Down);
        state.navigate(Direction::Down);
        assert_eq!(state.focus, Target::Choice(2));
        assert_eq!(state.preferences.recent_apps_behavior, saved);
        state.back();
        assert_eq!(state.focus, Target::Setting(12));
        state.activate();
        state.pointer_focus(Target::Choice(index));
        assert_eq!(state.activate(), [Effect::Save]);
        assert_eq!(state.preferences.recent_apps_behavior, expected);
        assert_eq!(state.focus, Target::Setting(12));
        assert_eq!(state.subpage, None);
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
fn back_dismissal_consumes_repeats_native_exit_and_release_without_quitting() {
    use sdl2::keyboard::Keycode;
    let mut state = ready();
    state.overlay = Some(Overlay::Inputs);
    let start = Instant::now();
    let mut button = BackButton::default();
    assert!(
        button
            .key_down(&mut state, Keycode::AcBack, start)
            .is_empty()
    );
    assert!(!state.switcher_requested);
    // Even a repeat incorrectly marked as a fresh keydown cannot arm Home's
    // quit path after this same physical press dismissed the switcher.
    assert!(
        button
            .key_down(
                &mut state,
                Keycode::AcBack,
                start + Duration::from_millis(50)
            )
            .is_empty()
    );
    assert!(!button.native_hold(start + Duration::from_millis(700)));
    assert!(!button.held(start + Duration::from_millis(800)));
    assert_eq!(
        button.release(Keycode::AcBack, start + Duration::from_secs(1)),
        None
    );
    assert_eq!(state.page, Page::Home);
    assert!(state.overlay.is_none());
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
            assert!(!state.switcher_requested);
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
