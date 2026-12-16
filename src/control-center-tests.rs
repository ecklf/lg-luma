use super::*;
use crate::state::{CONTROL_CENTER_SECTION, Subpage, TextField, WEB_ACCESS_SETTING};

#[test]
fn control_center_groups_pairing_and_wifi_and_restores_the_parent() {
    for language in crate::i18n::Language::ALL {
        assert!(
            language
                .t("webPairIntro")
                .contains(language.t("controlCenter"))
        );
        assert!(language.t("webPairIntro").contains(language.t("webAccess")));
    }
    let mut state = ready();
    state.open(2);
    state.pointer_focus(Target::Sidebar(CONTROL_CENTER_SECTION));
    state.activate();
    assert_eq!(state.focus, Target::Setting(WEB_ACCESS_SETTING));
    state.activate();
    assert_eq!(state.subpage, Some(Subpage::WebAccess));
    assert_eq!(state.focus, Target::WebAccessPair);
    state.back();
    assert_eq!(state.focus, Target::Setting(WEB_ACCESS_SETTING));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::GuestWifiSettings);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.subpage, Some(Subpage::GuestWifi));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::GuestWifiSsid);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.subpage, None);
    assert_eq!(state.focus, Target::GuestWifiSettings);
    state.section = crate::state::SYSTEM_SECTION;
    assert!(
        !controls(&state)
            .iter()
            .any(|c| c.target == Target::Setting(WEB_ACCESS_SETTING))
    );
}

#[test]
fn enabled_control_center_tiles_support_remote_pointer_and_stable_geometry() {
    for (pairing, wifi) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut state = ready();
        state.preferences.web_access = pairing;
        state.preferences.guest_wifi = wifi;
        state.preferences.guest_wifi_ssid = "Guest network".into();
        state.preferences.guest_wifi_password = "sample-password".into();
        state.focus = Target::SettingsMenu;
        state.activate();
        let targets = state.control_center_targets();
        let original = controls(&state);
        assert!(!scene(&state).draw.iter().any(|draw| matches!(draw,
            crate::renderer::Draw::Text(label, ..)
                if label == state.preferences.language.t("webAccess")
                    || label == state.preferences.language.t("guestWifi")
                    || label == state.preferences.language.t("launcherSettings")
                    || label == state.preferences.language.t("deviceSettings"))));
        assert_eq!(original.len(), 2 + usize::from(pairing) + usize::from(wifi));
        for target in targets {
            let rect = original.iter().find(|c| c.target == target).unwrap().rect;
            let (x, y) = rect.center();
            assert_eq!(state.hit_test(&original, x, y), Some(target.clone()));
            state.pointer_focus(target.clone());
            let hovered = controls(&state);
            let after = hovered.iter().find(|c| c.target == target).unwrap().rect;
            assert_eq!(
                (rect.x, rect.y, rect.w, rect.h),
                (after.x, after.y, after.w, after.h)
            );
        }
        state.focus = Target::LumaSettings;
        for (index, expected) in state
            .control_center_targets()
            .into_iter()
            .enumerate()
            .skip(1)
        {
            let direction = if index == 2 {
                state.focus = Target::LumaSettings;
                Direction::Down
            } else {
                Direction::Right
            };
            state.direction(direction, &controls(&state));
            assert_eq!(state.focus, expected);
        }
        if pairing {
            state.focus = Target::PairingShortcut;
            state.activate();
            assert_eq!(state.section, CONTROL_CENTER_SECTION);
            assert_eq!(state.subpage, Some(Subpage::WebAccess));
            assert_eq!(state.focus, Target::WebAccessPair);
            assert!(state.activate().is_empty());
            assert!(matches!(state.overlay, Some(Overlay::WebAccessPair)));
            assert!(state.web_private());
            state.back();
            assert_eq!(state.focus, Target::WebAccessPair);
            state.back();
            assert_eq!(state.focus, Target::Setting(WEB_ACCESS_SETTING));
        }
        if wifi {
            state.focus = Target::GuestWifiShortcut;
            state.activate();
            assert!(matches!(state.overlay, Some(Overlay::GuestWifi { .. })));
            assert!(state.web_private());
            assert_eq!(state.focus, Target::CloseDialog);
            assert_eq!(controls(&state).len(), 1);
            assert!(!scene(&state).draw.iter().any(|draw| matches!(draw,
                crate::renderer::Draw::Text(label, ..) if label.contains("sample-password") || label.contains("WIFI:T:"))));
            state.back();
            assert!(matches!(state.overlay, Some(Overlay::Settings)));
            assert_eq!(state.focus, Target::GuestWifiShortcut);
        }
    }
}

#[test]
fn control_center_has_a_right_aligned_two_column_block_of_circular_controls() {
    use crate::state::{CONTROL_CENTER_CELL, CONTROL_CENTER_COLUMNS, CONTROL_CENTER_GAP};
    for (pairing, wifi) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut state = ready();
        state.preferences.web_access = pairing;
        state.preferences.guest_wifi = wifi;
        state.focus = Target::SettingsMenu;
        state.activate();
        let rendered = scene(&state);
        let rect = |target: Target| {
            rendered
                .controls
                .iter()
                .find(|c| c.target == target)
                .unwrap()
                .rect
        };
        let launcher = rect(Target::LumaSettings);
        let device = rect(Target::TvSettings);
        let cell = CONTROL_CENTER_CELL;
        let gap = CONTROL_CENTER_GAP;
        assert_eq!(CONTROL_CENTER_COLUMNS, 4);
        assert_eq!(launcher.w, cell);
        assert_eq!(launcher.h, cell);
        assert_eq!(device.w, launcher.w);
        assert_eq!(device.h, cell);
        assert_eq!(device.y, launcher.y);
        assert_eq!(device.x, launcher.x + launcher.w + gap);
        for pill in [launcher, device] {
            assert!(rendered.draw.iter().any(|draw| matches!(draw,
                crate::renderer::Draw::Glass(bounds, radius, _)
                    if (bounds.x, bounds.y, bounds.w, bounds.h) == (pill.x, pill.y, pill.w, pill.h)
                        && *radius == cell / 2.)));
        }
        let count = state.control_center_targets().len();
        let panel = rendered.modal.unwrap();
        for (index, target) in state.control_center_targets().into_iter().enumerate() {
            let tile = rect(target.clone());
            assert_eq!((tile.w, tile.h), (cell, cell));
            assert!(rendered.draw.iter().any(|draw| matches!(draw,
                crate::renderer::Draw::Glass(bounds, radius, _)
                    if (bounds.x, bounds.y, bounds.w, bounds.h) == (tile.x, tile.y, tile.w, tile.h)
                        && *radius == cell / 2.)));
            let row_items = (count - index / 2 * 2).min(2);
            let column = CONTROL_CENTER_COLUMNS - row_items + index % 2;
            assert_eq!(tile.x, panel.x + column as f32 * (cell + gap));
            assert_eq!(tile.y, launcher.y + (index / 2) as f32 * (cell + gap));
            state.focus = target.clone();
            state.direction(Direction::Down, &rendered.controls);
            assert_eq!(
                state.focus,
                rendered.controls[if index < 2 && count > 2 {
                    (index + 2).min(count - 1)
                } else {
                    index
                }]
                .target
            );
            state.focus = target;
            state.direction(Direction::Up, &rendered.controls);
            assert_eq!(
                state.focus,
                rendered.controls[if index >= 2 { column - 2 } else { index }].target
            );
        }
        let last = rendered.controls.last().unwrap().rect;
        assert_eq!(last.x + last.w, panel.x + panel.w);
        state.focus = Target::LumaSettings;
        state.direction(Direction::Right, &rendered.controls);
        assert_eq!(state.focus, Target::TvSettings);
        state.direction(Direction::Left, &rendered.controls);
        assert_eq!(state.focus, Target::LumaSettings);
        if pairing && wifi {
            assert_eq!(
                state.control_center_targets(),
                vec![
                    Target::LumaSettings,
                    Target::TvSettings,
                    Target::GuestWifiShortcut,
                    Target::PairingShortcut
                ]
            );
            state.focus = Target::GuestWifiShortcut;
            state.direction(Direction::Right, &rendered.controls);
            assert_eq!(state.focus, Target::PairingShortcut);
            state.direction(Direction::Left, &rendered.controls);
            assert_eq!(state.focus, Target::GuestWifiShortcut);
        }
    }
}

#[test]
fn guest_wifi_settings_never_draw_a_qr_and_incomplete_shortcut_opens_configuration() {
    let mut state = ready();
    state.preferences.guest_wifi = true;
    state.focus = Target::GuestWifiShortcut;
    state.activate();
    assert_eq!(state.subpage, Some(Subpage::GuestWifi));
    assert!(state.overlay.is_none());
    state.notice = None;
    let before = scene(&state).draw.len();
    state.preferences.guest_wifi_ssid = "Guest network".into();
    state.preferences.guest_wifi_password = "sample-password".into();
    assert_eq!(scene(&state).draw.len(), before);
}

#[test]
fn guest_wifi_payload_is_opt_in_bounded_and_escapes_all_delimiters() {
    let mut prefs = Preferences::default();
    assert!(prefs.guest_wifi_payload().is_none());
    prefs.guest_wifi = true;
    assert!(prefs.guest_wifi_payload().is_none());
    prefs.guest_wifi_ssid = "Guest;,:\"\\ ".into();
    prefs.guest_wifi_password = "secret;:\\".into();
    let payload = prefs.guest_wifi_payload().unwrap();
    assert_eq!(
        payload,
        "WIFI:T:WPA;S:Guest\\;\\,\\:\\\"\\\\ ;P:secret\\;\\:\\\\;;"
    );
    assert!(qrcodegen::QrCode::encode_text(&payload, qrcodegen::QrCodeEcc::Medium).is_ok());
    prefs.guest_wifi_password.clear();
    assert!(
        prefs
            .guest_wifi_payload()
            .unwrap()
            .starts_with("WIFI:T:nopass;")
    );
    prefs.guest_wifi_ssid = "é".repeat(17);
    assert!(prefs.guest_wifi_payload().is_none());
    prefs.guest_wifi_ssid = "Guest".into();
    prefs.guest_wifi_password = "short".into();
    assert!(prefs.guest_wifi_payload().is_none());
    prefs.guest_wifi_password = "x".repeat(64);
    assert!(prefs.guest_wifi_payload().is_none());
}

#[test]
fn guest_wifi_credentials_save_locally_validate_and_never_appear_in_browser_settings() {
    let mut state = ready();
    state.focus = Target::GuestWifiSettings;
    state.activate();
    assert!(state.web_private());
    for (field, input) in [
        (TextField::GuestWifiSsid, "Guest network"),
        (TextField::GuestWifiPassword, "a secret password"),
    ] {
        state.open_keyboard(field);
        state.text(input);
        if field == TextField::GuestWifiPassword {
            assert!(!state.editing_display().contains(input));
            assert!(!scene(&state).draw.iter().any(|draw| matches!(draw,
                crate::renderer::Draw::Text(label, ..) if label.contains(input))));
        }
        assert_eq!(state.finish_text_input(), vec![Effect::Save]);
        assert!(state.web_private());
    }
    state.focus = Target::GuestWifiToggle;
    assert_eq!(state.activate(), vec![Effect::Save]);
    let saved = serde_json::to_string(&state.preferences).unwrap();
    let prefs: Preferences = serde_json::from_str(&saved).unwrap();
    assert_eq!(prefs.guest_wifi_ssid, "Guest network");
    assert_eq!(prefs.guest_wifi_password, "a secret password");
    assert!(prefs.guest_wifi_payload().is_some());
    let browser = serde_json::to_string(&crate::web_settings::Settings::of(&prefs)).unwrap();
    assert!(browser.contains("\"guest_wifi\":true"));
    assert!(!browser.contains("guest_wifi_ssid"));
    assert!(!browser.contains("guest_wifi_password"));
    assert!(!browser.contains("a secret password"));
    assert!(!browser.contains("Guest network"));
    let before = state.preferences.clone();
    state.web_key("ok", &controls(&state));
    assert_eq!(state.preferences.guest_wifi, before.guest_wifi);
    state.open_keyboard(TextField::GuestWifiPassword);
    state.text("short");
    assert!(state.finish_text_input().is_empty());
    assert_eq!(state.preferences.guest_wifi_password, "a secret password");
    state.focus = Target::GuestWifiClearPassword;
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(
        state
            .preferences
            .guest_wifi_payload()
            .unwrap()
            .contains("T:nopass")
    );
    state.focus = Target::GuestWifiToggle;
    state.activate();
    assert!(state.preferences.guest_wifi_payload().is_none());
    assert_eq!(state.preferences.guest_wifi_ssid, "Guest network");
}

#[test]
fn guest_wifi_supports_hardware_and_native_keyboard_completion() {
    let mut state = ready();
    state.focus = Target::GuestWifiSettings;
    state.activate();
    state.preferences.guest_wifi_ssid = "Old network".into();
    state.focus = Target::GuestWifiSsid;
    assert!(state.use_hardware_keyboard());
    assert_eq!(state.editing_text(), "Old network");
    state.input_name = "New network".into();
    assert_eq!(state.submit_hardware_text(), vec![Effect::Save]);
    assert_eq!(state.focus, Target::GuestWifiSsid);
    state.keyboard_field = TextField::GuestWifiPassword;
    state.overlay = Some(Overlay::SystemKeyboard);
    state.text("x".repeat(63).as_str());
    assert_eq!(state.finish_text_input(), vec![Effect::Save]);
    assert_eq!(state.preferences.guest_wifi_password.len(), 63);
    state.overlay = Some(Overlay::SystemKeyboard);
    state.input_name.clear();
    assert!(state.finish_text_input().is_empty());
    assert_eq!(state.preferences.guest_wifi_password.len(), 63);
    assert!(state.web_private());
}
