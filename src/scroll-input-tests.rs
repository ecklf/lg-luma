use super::*;
use crate::{model::AppDrawerStyle, sdl_events, state::Subpage};
use sdl2::{event::Event, keyboard::Keycode, mouse::MouseWheelDirection, sys};

#[test]
fn wheel_input_preserves_fractional_motion_without_counting_integer_ticks_twice() {
    let normal = MouseWheelDirection::Normal;
    assert_eq!(
        sdl_events::wheel_delta(0, 0, 0.1, -0.25, normal),
        (0.1, -0.25)
    );
    assert_eq!(
        sdl_events::wheel_delta(1, -1, 0.1, -0.25, normal),
        (0.1, -0.25)
    );
    assert_eq!(sdl_events::wheel_delta(2, -3, 0., 0., normal), (2., -3.));
    assert_eq!(
        sdl_events::wheel_delta(2, -3, f32::NAN, f32::INFINITY, normal),
        (2., -3.)
    );
    assert_eq!(
        sdl_events::wheel_delta(1, -1, 0.1, -0.25, MouseWheelDirection::Flipped),
        (-0.1, 0.25)
    );
}

#[test]
fn fractional_wheel_input_scrolls_settings_without_changing_values_or_snapping_back() {
    let mut state = ready();
    state.open(2);
    state.subpage = Some(Subpage::Language);
    state.focus = Target::Choice(0);
    let preferences = serde_json::to_value(&state.preferences).unwrap();
    state.wheel_scroll(&controls(&state), Some((1000., 600.)), 0., -0.1);
    assert!((state.scroll - 9.).abs() < 0.001);
    let assets = view::Assets {
        root: PathBuf::new(),
        version: "test".into(),
        metrics: BTreeMap::new(),
        artwork: crate::app_artwork::Service::new(false),
    };
    crate::compose(&mut state, &assets, time::OffsetDateTime::UNIX_EPOCH);
    assert!((state.scroll - 9.).abs() < 0.001);
    assert_eq!(
        serde_json::to_value(&state.preferences).unwrap(),
        preferences
    );
    state.wheel_scroll(&controls(&state), None, 0., 0.1);
    assert_eq!(state.scroll, 0.);
    state.pointer = false;
    state.dirty = false;
    for (x, y) in [(0., 0.), (f32::NAN, 1.), (0., f32::INFINITY)] {
        assert!(!state.wheel_scroll(&controls(&state), None, x, y));
        assert_eq!(state.scroll, 0.);
        assert!(!state.pointer && !state.dirty);
    }
}

#[test]
fn wheel_input_opens_scrolls_and_closes_the_drawer_in_both_styles() {
    for style in AppDrawerStyle::ALL {
        // A wheel with no cursor location and a mouse positioned over the dock.
        for pointer in [false, true] {
            let mut state = ready();
            state.preferences.app_drawer_style = style;
            state.preferences.reduced_motion = true;
            let template = state.inventory.apps[0].clone();
            for index in 0..40 {
                let mut app = template.clone();
                app.id = format!("wheel-{index}");
                state.inventory.apps.push(app);
            }
            state.open(0);
            let position = pointer.then(|| {
                controls(&state)
                    .iter()
                    .find(|c| matches!(c.target, Target::App(_)))
                    .unwrap()
                    .rect
                    .center()
            });
            assert!(state.wheel_scroll(&controls(&state), position, 0., -0.1));
            assert_eq!(state.page, Page::Apps);
            assert_eq!(state.scroll, 0.);
            state.wheel_scroll(&controls(&state), Some((900., 650.)), 0., -0.1);
            assert!((state.scroll - 9.).abs() < 0.001);
            state.wheel_scroll(&controls(&state), None, 0., 1000.);
            assert_eq!(state.page, Page::Apps);
            assert_eq!(state.scroll, 0.);
            assert!(state.wheel_scroll(&controls(&state), None, 0., 0.1));
            assert_eq!(state.page, Page::Home);
            assert_eq!(state.focus, state.first_content());
            assert_eq!(state.home_scroll, 0.);
        }
    }
}

#[test]
fn wheel_input_keeps_overflowing_favorites_horizontal_and_leaves_modals_alone() {
    let mut state = ready();
    state.preferences.favorites = Some(
        state
            .inventory
            .apps
            .iter()
            .take(9)
            .map(|a| a.id.clone())
            .collect(),
    );
    state.open(0);
    let position = controls(&state)
        .iter()
        .find(|c| matches!(c.target, Target::App(_)))
        .unwrap()
        .rect
        .center();
    assert!(state.wheel_scroll(&controls(&state), Some(position), 0., -0.1));
    assert_eq!(state.page, Page::Home);
    assert!((state.home_scroll - crate::state::HOME_TILE_PITCH * 0.1).abs() < 0.001);
    state.overlay = Some(Overlay::Settings);
    let before = state.home_scroll;
    assert!(!state.wheel_scroll(&controls(&state), Some(position), 0., -1.));
    assert_eq!(state.home_scroll, before);

    state.overlay = None;
    state.inventory.apps.truncate(1);
    state.preferences.favorites = None;
    state.preferences.jellyfin_signed_out = true;
    state.open(0);
    assert!(!state.wheel_scroll(&controls(&state), None, 0., -1.));
    assert_eq!(state.page, Page::Home);
    assert_eq!(state.scroll, 0.);
}

fn key_event(scancode: u32, keycode: i32, down: bool, webos: bool) -> Event {
    // Write the scancode's ABI integer without constructing a native extension enum.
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
    sdl_events::decode(raw, webos)
}

#[test]
fn remote_navigation_recovers_missing_symbols_and_preserves_existing_keymaps() {
    for (scancode, expected) in [
        (40, Keycode::Return),
        (79, Keycode::Right),
        (80, Keycode::Left),
        (81, Keycode::Down),
        (82, Keycode::Up),
        (88, Keycode::KpEnter),
    ] {
        for down in [false, true] {
            let event_key = |event| match event {
                Event::KeyDown { keycode, .. } | Event::KeyUp { keycode, .. } => keycode,
                _ => panic!("Not a keyboard event"),
            };
            assert_eq!(
                event_key(key_event(scancode, 0, down, true)),
                Some(expected)
            );
            assert_eq!(
                event_key(key_event(scancode, i32::from(Keycode::A), down, true)),
                Some(Keycode::A)
            );
            assert_eq!(event_key(key_event(scancode, 0, down, false)), None);
        }
    }
    let mut state = ready();
    state.open(2);
    state.subpage = Some(Subpage::Language);
    state.focus = Target::Choice(0);
    for _ in 1..crate::i18n::Language::ALL.len() {
        assert!(matches!(
            key_event(81, 0, true, true),
            Event::KeyDown {
                keycode: Some(Keycode::Down),
                ..
            }
        ));
        state.navigate(Direction::Down);
    }
    assert_eq!(
        state.focus,
        Target::Choice(crate::i18n::Language::ALL.len() - 1)
    );
    assert!(state.scroll > 0.);
    let focused = controls(&state)
        .into_iter()
        .find(|c| c.target == state.focus)
        .unwrap();
    assert!(focused.rect.y + focused.rect.h <= 1080.);
}
