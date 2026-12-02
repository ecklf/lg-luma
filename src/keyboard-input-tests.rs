use super::*;
use crate::{
    state::{Subpage, TextField},
    text_input::{self, Editor, Mode},
};
use sdl2::{
    event::Event,
    keyboard::{Keycode, Mod},
    sys,
};
use std::collections::VecDeque;

fn city_field() -> State {
    let mut state = ready();
    state.open(2);
    state.subpage = Some(Subpage::WeatherLocation);
    state.focus = Target::WeatherQuery;
    state
}

fn key(keycode: Keycode, keymod: Mod) -> Event {
    Event::KeyDown {
        timestamp: 100,
        window_id: 1,
        keycode: Some(keycode),
        scancode: None,
        keymod,
        repeat: false,
    }
}

#[test]
fn focused_city_accepts_direct_unicode_typing_and_enter_requests_a_search() {
    let mut state = city_field();
    assert_eq!(Mode::for_state(&state, true, true), Mode::Physical);
    state.text("München");
    assert!(state.hardware_editing());
    assert_eq!(state.weather.query, "München");
    assert_eq!(state.editing_display(), "München|");
    let rendered = scene(&state);
    assert!(rendered.modal.is_none());
    assert!(
        rendered.draw.iter().any(
            |draw| matches!(draw, crate::renderer::Draw::Text(text, ..) if text == "München|")
        )
    );
    assert!(
        matches!(state.submit_hardware_text().as_slice(), [Effect::Weather(crate::weather::Command::Search { query, .. })] if query == "München")
    );
    assert_eq!(state.focus, Target::WeatherSearch);
    assert!(!state.text_input_active());
    assert!(state.weather.searching);
}

#[test]
fn disappearing_native_panel_hands_off_without_losing_the_first_character_or_draft() {
    let mut state = city_field();
    state.open_keyboard(TextField::Location);
    state.overlay = Some(Overlay::SystemKeyboard);
    state.text("New ");
    assert!(text_input::physical_key(
        &mut state,
        &key(Keycode::Y, Mod::LSHIFTMOD),
        &VecDeque::new()
    ));
    assert!(state.hardware_editing());
    assert_eq!(state.weather.query, "New Y");
    state.text("ork");
    assert_eq!(state.weather.query, "New York");
    assert_eq!(Mode::for_state(&state, true, true), Mode::Physical);
}

#[test]
fn native_handoff_uses_a_queued_unicode_commit_once_and_preserves_remote_arrows() {
    for timestamp in [101, 200] {
        let mut state = city_field();
        state.open_keyboard(TextField::Location);
        state.overlay = Some(Overlay::SystemKeyboard);
        assert!(!text_input::physical_key(
            &mut state,
            &key(Keycode::Left, Mod::NOMOD),
            &VecDeque::new()
        ));
        assert!(matches!(state.overlay, Some(Overlay::SystemKeyboard)));
        let queued = VecDeque::from([(
            Event::TextInput {
                timestamp,
                window_id: 1,
                text: "Ü".into(),
            },
            false,
        )]);
        assert!(text_input::physical_key(
            &mut state,
            &key(Keycode::U, Mod::LSHIFTMOD),
            &queued
        ));
        assert_eq!(state.weather.query, "");
        state.text("Ü");
        assert_eq!(state.weather.query, "Ü");
    }
}

#[test]
fn modifier_first_handoff_keeps_the_field_open_for_the_following_text() {
    let mut state = city_field();
    state.open_keyboard(TextField::Location);
    state.overlay = Some(Overlay::SystemKeyboard);
    assert!(text_input::physical_key(
        &mut state,
        &key(Keycode::LShift, Mod::LSHIFTMOD),
        &VecDeque::new()
    ));
    assert!(state.hardware_editing());
    assert!(state.weather.query.is_empty());
    state.text("Berlin");
    assert_eq!(state.weather.query, "Berlin");
    assert_eq!(
        text_input::handoff_text(Keycode::B, Mod::CAPSMOD),
        Some("B".into())
    );
    assert_eq!(
        text_input::handoff_text(Keycode::B, Mod::CAPSMOD | Mod::LSHIFTMOD),
        Some("b".into())
    );
    assert_eq!(text_input::handoff_text(Keycode::B, Mod::LCTRLMOD), None);
}

#[test]
fn hardware_editor_moves_and_deletes_at_unicode_boundaries_and_replaces_selections() {
    let mut text = "Aü城B".to_owned();
    let mut editor = Editor::at_end(&text);
    editor.key(&mut text, Keycode::Left, Mod::NOMOD);
    assert_eq!(editor.display(&text), "Aü城|B");
    editor.key(&mut text, Keycode::Backspace, Mod::NOMOD);
    assert_eq!(editor.display(&text), "Aü|B");
    editor.key(&mut text, Keycode::Delete, Mod::NOMOD);
    assert_eq!(text, "Aü");
    editor.key(&mut text, Keycode::Home, Mod::NOMOD);
    editor.key(&mut text, Keycode::Right, Mod::LSHIFTMOD);
    editor.insert(&mut text, "Z", 120);
    assert_eq!(editor.display(&text), "Z|ü");
    editor.key(&mut text, Keycode::A, Mod::LCTRLMOD);
    editor.insert(&mut text, "東京都\n", 120);
    assert_eq!(text, "東京都");
    editor.key(&mut text, Keycode::End, Mod::NOMOD);
    editor.insert(&mut text, "x".repeat(200).as_str(), 120);
    assert_eq!(text.chars().count(), 120);
    editor.key(&mut text, Keycode::A, Mod::LCTRLMOD);
    editor.key(&mut text, Keycode::Delete, Mod::NOMOD);
    editor.key(&mut text, Keycode::Backspace, Mod::NOMOD);
    assert_eq!(editor.display(&text), "|");
}

#[test]
fn hardware_name_edits_commit_on_enter_back_navigation_and_home() {
    for route in 0..4 {
        let mut state = ready();
        state.open(2);
        state.subpage = Some(Subpage::Greeting);
        state.focus = Target::GreetingName;
        state.preferences.greeting_name = "Old".into();
        assert!(state.use_hardware_keyboard());
        state.edit_key(Keycode::A, Mod::LCTRLMOD);
        state.text("Renée");
        assert_eq!(state.preferences.greeting_name, "Old");
        let effects = match route {
            0 => state.submit_hardware_text(),
            1 => state.back(),
            2 => state.direction(Direction::Down, &controls(&state)),
            _ => state.return_home(),
        };
        assert!(effects.contains(&Effect::Save));
        assert_eq!(state.preferences.greeting_name, "Renée");
        assert!(!state.text_input_active());
    }
}

#[test]
fn hardware_listening_does_not_open_a_panel_or_edit_unrelated_controls() {
    let mut state = city_field();
    assert_eq!(Mode::for_state(&state, false, true), Mode::Off);
    assert_eq!(Mode::for_state(&state, true, false), Mode::Off);
    state.open_keyboard(TextField::Location);
    state.overlay = Some(Overlay::SystemKeyboard);
    assert_eq!(Mode::for_state(&state, false, true), Mode::Panel);
    assert_eq!(Mode::for_state(&state, true, false), Mode::Off);
    state.back();
    state.focus = Target::WeatherSearch;
    state.text("ignored");
    assert!(state.weather.query.is_empty());
    assert_eq!(Mode::for_state(&state, true, true), Mode::Off);
    state.overlay = Some(Overlay::Settings);
    state.focus = Target::WeatherQuery;
    state.text("ignored");
    assert!(state.weather.query.is_empty());
}

#[test]
fn malformed_native_text_is_rejected_without_panicking_and_valid_utf8_is_preserved() {
    for editing in [false, true] {
        for bytes in ["Grüße".as_bytes(), &[0xff, 0x80], &[0xf0, 0x9f]] {
            let mut raw: sys::SDL_Event = unsafe { std::mem::zeroed() };
            raw.common.type_ = if editing {
                sys::SDL_EventType::SDL_TEXTEDITING
            } else {
                sys::SDL_EventType::SDL_TEXTINPUT
            } as u32;
            for (dest, byte) in unsafe { &mut raw.text.text }.iter_mut().zip(bytes) {
                *dest = *byte as _;
            }
            let event = crate::sdl_events::decode(raw, true);
            if std::str::from_utf8(bytes).is_ok() {
                assert!(
                    matches!(event, Event::TextInput { text, .. } | Event::TextEditing { text, .. } if text == "Grüße")
                );
            } else {
                assert!(matches!(event, Event::Unknown { .. }));
            }
        }
    }
}

#[test]
fn key_down_only_tv_seat_enters_every_letter_without_any_text_commits() {
    let mut state = city_field();
    for keycode in [
        Keycode::B,
        Keycode::E,
        Keycode::R,
        Keycode::L,
        Keycode::I,
        Keycode::N,
    ] {
        assert!(text_input::physical_key(
            &mut state,
            &key(keycode, Mod::NOMOD),
            &VecDeque::new()
        ));
    }
    assert_eq!(state.weather.query, "berlin");
    assert!(state.hardware_editing());
    assert!(
        matches!(state.submit_hardware_text().as_slice(), [Effect::Weather(crate::weather::Command::Search { query, .. })] if query == "berlin")
    );
}

#[test]
fn connected_keyboard_opens_inline_and_panel_dismissal_preserves_the_field() {
    let mut state = city_field();
    state.hardware_keyboard_connected = true;
    state.activate();
    assert!(state.hardware_editing());
    assert_eq!(Mode::for_state(&state, true, true), Mode::Physical);
    assert_eq!(state.focus, Target::WeatherQuery);
    state.text("New ");
    state.overlay = Some(Overlay::SystemKeyboard);
    // The native panel closes before the next key is delivered: do not call
    // finish_text_input, which would move focus to WeatherSearch and drop it.
    state.use_hardware_keyboard();
    text_input::physical_key(
        &mut state,
        &key(Keycode::Y, Mod::LSHIFTMOD),
        &VecDeque::new(),
    );
    assert_eq!(state.weather.query, "New Y");
    assert_eq!(state.focus, Target::WeatherQuery);
}

#[test]
fn clicking_a_text_field_still_opens_the_osk_with_a_keyboard_connected() {
    let mut state = city_field();
    state.hardware_keyboard_connected = true;
    state.pointer_focus(Target::WeatherQuery);
    state.activate();
    assert!(matches!(
        state.overlay,
        Some(Overlay::Keyboard | Overlay::SystemKeyboard)
    ));
    assert!(!state.hardware_editing());
    state.text("Berlin");
    assert_eq!(state.weather.query, "Berlin");
    state.finish_text_input();
    state.focus = Target::WeatherQuery;
    state.pointer = false;
    state.activate();
    assert!(state.hardware_editing());
    assert_eq!(state.weather.query, "Berlin");
}

#[test]
fn keyboard_detection_accepts_bluetooth_and_usb_keyboards_but_excludes_tv_remotes_and_mice() {
    let keys = "10000 7 ff9f207a c14057ff febeffdf ffefffff ffffffff fffffffe";
    let keyboard = |bus, phys| {
        format!(
            "I: Bus={bus} Vendor=0000 Product=0000 Version=0001\nN: Name=Keyboard\nP: Phys={phys}\nB: KEY={keys}\n"
        )
    };
    assert!(crate::keyboard_devices::has_keyboard(&keyboard(
        "0005",
        "bluetooth"
    )));
    assert!(crate::keyboard_devices::has_keyboard(&keyboard(
        "0003",
        "usb-device/input0"
    )));
    assert!(!crate::keyboard_devices::has_keyboard(&keyboard(
        "0003", ""
    )));
    assert!(!crate::keyboard_devices::has_keyboard(
        "I: Bus=0003 Vendor=0000\nP: Phys=usb-mouse\nB: KEY=ffff0000 0 0 0 0 0 0 0 0\n"
    ));
    assert!(!crate::keyboard_devices::has_keyboard(
        "I: Bus=0005 Vendor=0000\nB: KEY=not-a-bitmap\n"
    ));
}
