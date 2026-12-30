use crate::{
    model::{App, Input, InputMode, Preferences, demo_inventory},
    platform::{normalize_apps, normalize_inputs},
    state::{
        Direction, Effect, Overlay, Page, SETTINGS_MARGIN, SETTINGS_RIGHT, SETTINGS_WIDTH,
        SETTINGS_X, State, Target,
    },
    storage, view,
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, Instant},
};

#[path = "recents-tests.rs"]
mod recent_tests;

#[path = "whats-new-tests.rs"]
mod whats_new_tests;

#[path = "wallpapers-ui-tests.rs"]
mod wallpaper_tests;

#[path = "input-refresh-tests.rs"]
mod input_refresh_tests;

#[path = "input-icon-tests.rs"]
mod input_icon_tests;

#[path = "glass-home-tests.rs"]
mod glass_home_tests;

#[path = "lua-item-tests.rs"]
mod lua_item_tests;

#[path = "history-tests.rs"]
mod history_tests;

#[path = "control-center-tests.rs"]
mod control_center_tests;

#[path = "app-sorting-tests.rs"]
mod app_sorting_tests;

#[path = "app-drawer-tests.rs"]
mod app_drawer_tests;

#[path = "scroll-input-tests.rs"]
mod scroll_input_tests;

#[path = "keyboard-input-tests.rs"]
mod keyboard_input_tests;

#[path = "markets-ui-tests.rs"]
mod markets_ui_tests;
#[path = "weather-style-tests.rs"]
mod weather_style_tests;

#[path = "settings-contrast-tests.rs"]
mod settings_contrast_tests;

#[path = "attributions-tests.rs"]
mod attributions_tests;

fn ready() -> State {
    let preferences = Preferences {
        jellyfin_server_url: "http://jellyfin.local".into(),
        jellyfin_server_name: "Home Jellyfin".into(),
        jellyfin_account_name: "Alex".into(),
        jellyfin_account_id: "test-account".into(),
        ..Preferences::default()
    };
    let mut state = State::new(preferences);
    state.set_inventory(demo_inventory(), None);
    state
}

fn seed_drawer_row(state: &mut State) {
    state.content_row_items[0] = vec![crate::discovery::model::ContentItem {
        id: "jellyfin-episode".into(),
        provider: crate::discovery::model::Provider::Jellyfin,
        kind: crate::discovery::model::ContentKind::Episode,
        title: "The Bear".into(),
        subtitle: "S2 E7 · 26m".into(),
        metadata: "Comedy".into(),
        description: String::new(),
        progress: Some(0.5),
        missing_artwork: false,
        has_thumb: false,
        has_backdrop: false,
        has_primary: false,
        backdrop_id: None,
        thumb_id: None,
        card_backdrop_id: None,
        reference: crate::discovery::model::ContentRef::Jellyfin("episode-1".into()),
    }];
}

#[test]
fn magic_remote_hold_threshold_does_not_change_remote_ok_threshold() {
    use std::time::{Duration, Instant};
    let mut press = crate::Press {
        target: Target::App("netflix".into()),
        start: Instant::now(),
        held: false,
        pointer: false,
        pointer_gap: None,
    };
    assert_eq!(press.hold_after(), Duration::from_millis(600));
    press.pointer = true;
    assert_eq!(press.hold_after(), Duration::from_millis(1100));
}

#[test]
fn pointer_gap_blocks_holds_and_expires_without_more_motion() {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let mut press = crate::Press {
        target: Target::App("netflix".into()),
        start: now - Duration::from_millis(1200),
        held: false,
        pointer: true,
        pointer_gap: None,
    };
    assert!(press.hold_ready(now));
    assert!(press.pointer_motion(None, now));
    // Even at the hold threshold, an off-target cursor cannot open move/options.
    assert!(!press.hold_ready(now));
    // More empty-space motion must not restart the grace period.
    assert!(press.pointer_motion(None, now + Duration::from_millis(100)));
    let expired = now + crate::Press::POINTER_GAP_GRACE;
    assert!(press.gap_expired(expired));
    assert!(!press.hold_ready(expired));
    assert!(!press.pointer_motion(Some(&press.target.clone()), expired));
}

#[test]
fn pointer_gap_reentry_preserves_only_brief_same_target_presses() {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let mut press = crate::Press {
        target: Target::App("netflix".into()),
        start: now - Duration::from_millis(1100),
        held: false,
        pointer: true,
        pointer_gap: None,
    };
    assert!(press.pointer_motion(None, now));
    assert!(press.pointer_motion(Some(&press.target.clone()), now + Duration::from_millis(50)));
    assert!(press.pointer_gap.is_none());
    assert!(press.hold_ready(now + Duration::from_millis(50)));
    assert!(!press.pointer_motion(Some(&Target::SettingsMenu), now));
}

#[test]
fn mixed_pointer_and_ok_releases_do_not_consume_each_other() {
    use std::time::Instant;
    for pointer in [false, true] {
        let mut press = Some(crate::Press {
            target: Target::App("netflix".into()),
            start: Instant::now(),
            held: false,
            pointer,
            pointer_gap: None,
        });
        assert!(crate::Press::release(&mut press, !pointer).is_none());
        assert!(press.is_some());
        assert!(crate::Press::release(&mut press, pointer).is_some());
        assert!(press.is_none());
        assert!(crate::Press::release(&mut press, pointer).is_none());
    }
}

#[test]
fn animations_are_paced_when_vsync_is_unavailable() {
    use std::time::Duration;

    assert_eq!(crate::animation_wait(false, Duration::ZERO), 16);
    assert_eq!(crate::animation_wait(false, Duration::from_millis(5)), 11);
    assert_eq!(crate::animation_wait(false, Duration::from_millis(16)), 0);
    assert_eq!(crate::animation_wait(false, Duration::from_millis(30)), 0);
    assert_eq!(crate::animation_wait(true, Duration::ZERO), 0);
}

#[test]
fn tv_content_launches_forward_validated_params_and_keep_launch_guard() {
    let mut state = ready();
    let params = serde_json::json!({"itemId": "movie-1", "play": true});
    let mut requests = Vec::new();
    crate::launch_content_app(
        &mut state,
        true,
        "org.litefin.app".into(),
        params.clone(),
        |request| requests.push(request),
    );
    assert!(state.launching);
    assert!(state.notice.is_none());
    assert!(matches!(
        &requests[..],
        [crate::Request::LaunchContent { app_id, params: sent }]
            if app_id == "org.litefin.app" && sent == &params
    ));
    crate::launch_content_app(&mut state, true, "org.litefin.app".into(), params, |_| {
        panic!("a pending content launch must not be sent twice")
    });
    assert!(state.notice.is_none());
    let mut desktop = ready();
    crate::launch_content_app(
        &mut desktop,
        false,
        "org.litefin.app".into(),
        serde_json::json!({}),
        |_| panic!("desktop preview must not send a platform request"),
    );
    assert!(!desktop.launching);
    assert!(desktop.notice.is_some());
}

#[test]
fn tv_app_and_device_settings_launches_are_quiet_and_guarded() {
    for id in ["netflix", "com.palm.app.settings"] {
        let mut state = ready();
        let mut requests = Vec::new();
        crate::launch_app(&mut state, true, id.into(), |request| {
            requests.push(request)
        });
        assert!(state.launching);
        assert!(state.notice.is_none());
        assert!(matches!(&requests[..], [crate::Request::Launch(app)] if app == id));
        crate::launch_app(&mut state, true, id.into(), |_| {
            panic!("a pending launch must not be sent twice")
        });
        assert!(state.notice.is_none());
    }
}

#[test]
fn desktop_app_and_device_settings_launches_keep_preview_notices() {
    for id in ["netflix", "com.palm.app.settings"] {
        let mut state = ready();
        crate::launch_app(&mut state, false, id.into(), |_| {
            panic!("desktop previews must not call TV services")
        });
        assert!(!state.launching);
        let title = state
            .inventory
            .apps
            .iter()
            .find(|app| app.id == id)
            .map_or(id, |app| app.title.as_str());
        assert_eq!(
            state.notice.as_ref().unwrap().0,
            state
                .preferences
                .language
                .format("desktopPreview", &[("app", title)])
        );
    }
}

#[test]
fn scroll_preview_launches_still_show_a_notice_without_sending_requests() {
    for webos in [false, true] {
        let mut state = ready();
        crate::launch_app(
            &mut state,
            webos,
            "com.luma.scroll-preview.000".into(),
            |_| panic!("scroll-preview placeholders must never launch"),
        );
        assert!(!state.launching);
        assert_eq!(
            state.notice.unwrap().0,
            state.preferences.language.t("scrollTestOnly")
        );
    }
}

#[test]
fn ui_sounds_default_off_and_toggle_without_moving_controls() {
    assert!(!Preferences::default().ui_sounds);
    let mut legacy: Preferences = serde_json::from_value(json!({"hour_24": true})).unwrap();
    legacy.sanitize();
    assert!(!legacy.ui_sounds);
    assert_eq!(legacy.clock_hour_24, Some(true));
    for pointer in [false, true] {
        let mut state = ready();
        state.open(2);
        state.navigate(Direction::Right);
        for _ in 0..2 {
            state.navigate(Direction::Down);
        }
        assert_eq!(state.focus, Target::Setting(11));
        state.pointer = pointer;
        let before = controls(&state)
            .into_iter()
            .find(|c| c.target == state.focus)
            .unwrap()
            .rect;
        assert_eq!(state.activate(), [Effect::Save]);
        assert!(state.preferences.ui_sounds);
        assert_eq!(state.focus, Target::Setting(11));
        let loaded: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&state.preferences).unwrap()).unwrap();
        assert!(loaded.ui_sounds);
        assert_eq!(loaded.clock_hour_24, state.preferences.clock_hour_24);
        let after = controls(&state)
            .into_iter()
            .find(|c| c.target == state.focus)
            .unwrap()
            .rect;
        assert_eq!(
            (before.x, before.y, before.w, before.h),
            (after.x, after.y, after.w, after.h)
        );
        assert_eq!(state.activate(), [Effect::Save]);
        assert!(!state.preferences.ui_sounds);
        state.back();
        assert!(!state.preferences.ui_sounds);
    }
}

fn manage_apps(state: &mut State) {
    state.open(2);
    state.section = crate::state::APPS_SECTION;
}

#[test]
fn home_focus_recovery_selects_the_first_favorite_and_ignores_stationary_pointer_events() {
    let mut state = ready();
    state.preferences.favorites = Some(vec!["youtube.leanback.v4".into(), "netflix".into()]);
    state.open(2);
    assert!(!crate::home_on_focus(&state, true, false));
    state.open(1);
    assert!(crate::home_on_focus(&state, true, false));
    assert!(!crate::home_on_focus(&state, false, false));
    assert!(!crate::home_on_focus(&state, true, true));
    state.loading = true;
    assert!(!crate::home_on_focus(&state, true, false));
    state.loading = false;
    state.overlay = Some(Overlay::SystemKeyboard);
    assert!(!crate::home_on_focus(&state, true, false));
    state.overlay = None;
    state.hover = Some(Target::InputsMenu);
    state.return_home();
    assert_eq!(state.focus, Target::App("youtube.leanback.v4".into()));
    assert!(state.hover.is_none());
    assert!(!crate::pointer_motion_active(&state, 0, 0));
    assert!(crate::pointer_motion_active(&state, 1, 0));
    assert!(crate::pointer_motion_active(&state, 0, -1));
    state.pointer = true;
    assert!(crate::pointer_motion_active(&state, 0, 0));
    state.set_inventory(demo_inventory(), None);
    assert_eq!(state.focus, Target::App("youtube.leanback.v4".into()));
}

#[test]
fn restored_pointer_position_does_not_steal_home_focus_even_with_a_relative_delta() {
    let mut state = ready();
    let mut motion = crate::PointerMotion::default();
    let favorite = Target::App("netflix".into());
    for (x, y) in [(1800, 100), (1600, 120), (1700, 90)] {
        state.pointer_focus(Target::InputsMenu);
        let now = Instant::now();
        motion.reset_at(now);
        let resumed = now + Duration::from_millis(750);
        state.return_home();
        assert_eq!(state.focus, favorite);
        assert!(!motion.accept_at(&state, (x, y), (x, y), resumed));
        assert!(!motion.accept_at(&state, (x, y), (5, -3), resumed));
        assert!(!motion.accept_at(&state, (x, y), (0, 0), resumed));
        assert_eq!(state.focus, favorite);
        // Real movement after the position baseline still enables pointer use.
        assert!(motion.accept_at(&state, (x + 1, y), (1, 0), resumed));
        state.pointer_focus(Target::InputsMenu);
        assert!(state.pointer);
        assert!(motion.accept_at(&state, (x + 2, y), (1, 0), resumed));
    }
}

#[test]
fn home_return_suppresses_continuing_pointer_motion_until_the_grace_period_ends() {
    let mut state = ready();
    let mut motion = crate::PointerMotion::default();
    let now = Instant::now();
    motion.reset_at(now);
    state.return_home();
    for millis in [0, 100, 400, 749] {
        let x = 1600 + millis as i32;
        assert!(!motion.accept_at(
            &state,
            (x, 100),
            (10, 2),
            now + Duration::from_millis(millis)
        ));
        assert_eq!(state.focus, Target::App("netflix".into()));
    }
    let resumed = now + Duration::from_millis(750);
    // No stale hover is applied on expiry. A fresh position change is required.
    assert!(!motion.accept_at(&state, (2349, 100), (10, 2), resumed));
    assert!(motion.accept_at(&state, (2350, 100), (1, 0), resumed));
    // Explicit clicks bypass hover suppression and can still focus immediately.
    motion.reset_at(resumed);
    state.pointer_focus(Target::InputsMenu);
    assert_eq!(state.focus, Target::InputsMenu);
    assert!(state.pointer);
    assert!(!motion.accept_at(&state, (1600, 100), (10, 2), resumed));
}

#[test]
fn general_settings_follow_the_visible_order_for_remote_navigation() {
    let mut state = ready();
    state.open(2);
    state.navigate(Direction::Right);
    for index in [1, 4, 11, 13, crate::state::APP_SWITCHER_SETTING, 2] {
        assert_eq!(state.focus, Target::Setting(index));
        state.navigate(Direction::Down);
    }
}

#[test]
fn settings_center_the_switcher_breadcrumb_and_picker_with_matching_hit_bounds() {
    use crate::{
        i18n::Language,
        renderer::Draw,
        state::{APP_SWITCHER_SETTING, Subpage},
    };
    for language in [Language::En, Language::He] {
        let mut state = ready();
        state.preferences.language = language;
        state.open(2);
        state.focus = Target::Setting(APP_SWITCHER_SETTING);
        state.activate();
        state.activate();
        assert_eq!(state.subpage, Some(Subpage::SwitcherStyle));
        let rendered = scene(&state);
        let pill = rendered.require_control(&Target::Sidebar(0)).rect;
        let choice = rendered.require_control(&Target::Choice(0)).rect;
        let (left, right) = if language.is_rtl() {
            (choice, pill)
        } else {
            (pill, choice)
        };
        assert_eq!((pill.w, choice.w), (560., SETTINGS_WIDTH));
        assert_eq!(left.x, SETTINGS_MARGIN);
        assert_eq!(1920. - right.x - right.w, left.x);
        assert_eq!(right.x - left.x - left.w, 72.);
        for (rect, target) in [(pill, Target::Sidebar(0)), (choice, Target::Choice(0))] {
            let y = rect.center().1;
            for x in [rect.x + 1., rect.x + rect.w - 1.] {
                assert_eq!(
                    state.hit_test(&rendered.controls, x, y),
                    Some(target.clone())
                );
            }
            for x in [rect.x - 1., rect.x + rect.w + 1.] {
                assert_eq!(state.hit_test(&rendered.controls, x, y), None);
            }
        }
        let path: Vec<_> = rendered
            .draw
            .iter()
            .filter_map(|draw| match draw {
                Draw::Text(label, rect, ..) if pill.contains(rect.x, rect.y) => {
                    assert!(rect.x + rect.w <= pill.x + pill.w);
                    Some(label.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            path,
            ["interface", "appSwitcher", "switcherAnimation"].map(|key| language.t(key))
        );
    }
}

#[test]
fn app_switcher_animation_picker_restores_the_parent_and_saves_only_on_selection() {
    use crate::{
        model::SwitcherStyle,
        renderer::Draw,
        state::{APP_SWITCHER_SETTING, Subpage},
    };
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.focus = Target::Setting(APP_SWITCHER_SETTING);
    state.activate();
    assert_eq!(state.focus, Target::SwitcherStyle);
    assert!(state.navigate(Direction::Right).is_empty());
    assert_eq!(state.subpage, Some(Subpage::SwitcherStyle));
    assert_eq!(state.focus, Target::Choice(0));
    let picker = scene(&state);
    for expected in ["App Switcher", "Animation", "tvOS", "Wings", "Cover Flow"] {
        assert!(
            picker
                .draw
                .iter()
                .any(|draw| matches!(draw, Draw::Text(label, ..) if label == expected))
        );
    }
    state.navigate(Direction::Down);
    assert!(state.back().is_empty());
    assert_eq!(state.preferences.switcher_style, SwitcherStyle::TvOs);
    assert_eq!(state.subpage, Some(Subpage::AppSwitcher));
    assert_eq!(state.focus, Target::SwitcherStyle);
    for (index, expected) in [
        (1, SwitcherStyle::Wings),
        (2, SwitcherStyle::CoverFlow),
        (0, SwitcherStyle::TvOs),
    ] {
        assert!(state.activate().is_empty());
        state.navigate(Direction::Down);
        assert_eq!(state.focus, Target::Choice(index));
        assert_eq!(state.activate(), [Effect::Save]);
        assert_eq!(state.preferences.switcher_style, expected);
        assert_eq!(state.subpage, Some(Subpage::AppSwitcher));
        assert_eq!(state.focus, Target::SwitcherStyle);
    }
}

#[test]
fn app_switcher_clock_is_opt_in_and_saves_without_leaving_the_submenu() {
    use crate::state::{APP_SWITCHER_SETTING, Subpage};
    let legacy: Preferences = serde_json::from_str("{}").unwrap();
    assert!(!legacy.switcher_clock);
    let mut state = ready();
    assert!(!state.preferences.switcher_clock);
    state.preferences.show_date = false;
    state.preferences.clock_hour_24 = Some(true);
    state.preferences.show_seconds = true;
    state.open(2);
    state.focus = Target::Setting(APP_SWITCHER_SETTING);
    assert!(state.navigate(Direction::Right).is_empty());
    assert_eq!(state.subpage, Some(Subpage::AppSwitcher));
    assert_eq!(state.focus, Target::SwitcherStyle);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::SwitcherClock);
    assert_eq!(state.activate(), [Effect::Save]);
    let restored: Preferences = serde_json::from_value(json!(state.preferences)).unwrap();
    assert!(restored.switcher_clock);
    assert_eq!(state.subpage, Some(Subpage::AppSwitcher));
    assert_eq!(state.focus, Target::SwitcherClock);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::SwitcherClock);
    state.navigate(Direction::Up);
    assert_eq!(state.focus, Target::SwitcherStyle);
    assert!(!state.preferences.show_date);
    assert!(state.preferences.show_seconds);
    assert_eq!(state.preferences.clock_hour_24, Some(true));
    let rendered = scene(&state);
    let animation = rendered.require_control(&Target::SwitcherStyle).rect;
    assert!(rendered.draw.iter().any(|draw| matches!(draw,
        crate::renderer::Draw::TintedImage(path, rect, ..)
            if path.ends_with("ui-icons/slide-card.lvec") && animation.contains(rect.x, rect.y))));
    let clock = rendered.require_control(&Target::SwitcherClock).rect;
    assert!(rendered.draw.iter().any(|draw| matches!(draw,
        crate::renderer::Draw::Text(label, rect, ..)
            if label == "Show time and date" && clock.contains(rect.x, rect.y))));
    assert!(rendered.draw.iter().any(|draw| matches!(draw,
        crate::renderer::Draw::TintedImage(path, rect, ..)
            if path.ends_with("ui-icons/clock.lvec") && clock.contains(rect.x, rect.y))));
    assert_eq!(
        rendered
            .controls
            .iter()
            .filter(|row| row.scrollable)
            .count(),
        2
    );
    state.pointer_focus(Target::SwitcherClock);
    assert_eq!(state.activate(), [Effect::Save]);
    assert!(!state.preferences.switcher_clock);
    state.back();
    assert_eq!(state.subpage, None);
    assert_eq!(state.focus, Target::Setting(APP_SWITCHER_SETTING));
    assert!(state.activate().is_empty());
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::Setting(APP_SWITCHER_SETTING));
}

#[test]
fn home_relaunch_returns_from_apps_and_settings() {
    for page in [1, 2] {
        let mut state = ready();
        state.open(page);
        state.scroll = 400.;
        state.subpage = Some(crate::state::Subpage::Clock);
        state.pointer = true;
        state.pressed = Some(Target::Nav(page));
        state.dirty = false;

        assert!(state.return_home().is_empty());
        assert_eq!(state.page, Page::Home);
        assert_eq!(state.focus, Target::App("netflix".into()));
        assert_eq!(state.scroll, 0.);
        assert!(state.subpage.is_none());
        assert!(!state.pointer);
        assert!(state.pressed.is_none());
        assert!(state.dirty);
        assert!(state.return_home().is_empty());
        assert!(state.overlay.is_none(), "Home again must not open Recents");
    }
}

#[test]
fn foreground_home_key_is_native_only_without_a_takeover_or_chooser_requirement() {
    let key = sdl2::keyboard::Keycode::from_i32(crate::sdl_events::WEBOS_HOME_KEYCODE).unwrap();
    assert!(crate::is_home(key, true));
    assert!(!crate::is_home(key, false));
    for key in [
        sdl2::keyboard::Keycode::AcBack,
        sdl2::keyboard::Keycode::Escape,
        sdl2::keyboard::Keycode::Return,
    ] {
        assert!(!crate::is_home(key, true));
    }
}

#[test]
fn foreground_home_navigation_stays_at_root_and_a_second_delivery_is_harmless() {
    for page in [0, 1, 2] {
        let mut state = ready();
        state.open(page);
        state.pressed = Some(Target::Nav(page));
        for _ in 0..2 {
            assert!(state.return_home().is_empty());
            assert_eq!(state.page, Page::Home);
            assert_eq!(state.drawer_visibility, 0.);
            assert!(state.pressed.is_none());
            assert!(state.overlay.is_none());
        }
    }
}

#[test]
fn home_relaunch_skips_drawer_animation_and_restores_home_scene() {
    for (style, reduced_motion) in [
        (crate::model::AppDrawerStyle::Minimal, false),
        (crate::model::AppDrawerStyle::Minimal, true),
        (crate::model::AppDrawerStyle::Tvos, false),
        (crate::model::AppDrawerStyle::Tvos, true),
    ] {
        for visibility in [0., 0.4, 1.] {
            let mut state = ready();
            state.preferences.app_drawer_style = style;
            state.preferences.reduced_motion = reduced_motion;
            state.preferences.favorites = Some(vec!["netflix".into()]);
            state.open(0);
            let home_draws = scene(&state).draw.len();
            let home_dock_y = state.dock_y();
            let dock_cards = state.dock_apps().len();
            state.open(1);
            state.drawer_visibility = visibility;
            state.focus = Target::App("youtube.leanback.v4".into());

            assert!(state.return_home().is_empty());
            assert_eq!(state.drawer_visibility, 0.);
            assert_eq!(state.dock_y(), home_dock_y);
            assert!(!state.animating());
            let rendered = scene(&state);
            assert_eq!(
                rendered
                    .controls
                    .iter()
                    .filter(|control| matches!(control.target, Target::App(_)))
                    .count(),
                dock_cards
            );
            assert_eq!(rendered.draw.len(), home_draws);
            state.tick();
            assert_eq!(state.drawer_visibility, 0.);
        }
    }
}

#[test]
fn home_relaunch_dismisses_overlays_without_cancelling_mutations() {
    for overlay in [
        Overlay::Options {
            id: "test.app".into(),
            restore: Target::Nav(1),
        },
        Overlay::Delete {
            id: "test.app".into(),
            restore: Target::Nav(1),
        },
        Overlay::WallpaperUpload,
        Overlay::MapperReset { index: 6 },
        Overlay::UpdateConfirmation {
            version: "4.0.0".into(),
        },
        Overlay::BackgroundOptions {
            id: "dunes".into(),
            restore: Target::Sidebar(1),
        },
        Overlay::BackgroundDelete {
            id: "dunes".into(),
            restore: Target::Sidebar(1),
        },
    ] {
        let mut state = ready();
        state.open(2);
        state.overlay = Some(overlay);
        state.panel_started = Some(std::time::Instant::now());
        state.wallpaper_upload = Some(Err("test".into()));
        state.uninstalling = Some("test.app".into());
        state.deleting_wallpaper = Some("dunes".into());
        state.moving = Some("test.app".into());

        assert!(state.return_home().is_empty());
        assert_eq!(state.page, Page::Home);
        assert!(state.overlay.is_none());
        assert!(state.panel_started.is_none());
        assert!(state.wallpaper_upload.is_none());
        assert!(state.moving.is_none());
        assert_eq!(state.uninstalling.as_deref(), Some("test.app"));
        assert_eq!(state.deleting_wallpaper.as_deref(), Some("dunes"));
    }
}

#[test]
fn home_relaunch_commits_keyboard_edits_before_clearing_the_subpage() {
    for system in [false, true] {
        let mut state = ready();
        state.open(2);
        state.subpage = Some(crate::state::Subpage::Input("HDMI_1".into()));
        state.open_keyboard(crate::state::TextField::InputName);
        if system {
            state.overlay = Some(Overlay::SystemKeyboard);
        }
        state.text("Console");

        assert_eq!(state.return_home(), vec![Effect::Save]);
        assert_eq!(
            state
                .preferences
                .input_names
                .get("HDMI_1")
                .map(String::as_str),
            Some("Console")
        );
        assert_eq!(state.page, Page::Home);
        assert_eq!(state.focus, Target::App("netflix".into()));
        assert!(!state.text_input_active());
        assert!(state.subpage.is_none());
    }
}

fn scene(state: &State) -> view::Scene {
    let assets = view::Assets {
        root: PathBuf::new(),
        version: "test".into(),
        metrics: BTreeMap::new(),
        artwork: crate::app_artwork::Service::new(false),
    };
    view::scene(state, &assets, time::OffsetDateTime::UNIX_EPOCH)
}

fn controls(state: &State) -> Vec<crate::state::Control> {
    scene(state).controls
}

fn text(draw: &[crate::renderer::Draw]) -> Vec<String> {
    draw.iter()
        .filter_map(|draw| match draw {
            crate::renderer::Draw::Text(value, ..) => Some(value.clone()),
            _ => None,
        })
        .collect()
}

impl State {
    fn navigate(&mut self, direction: Direction) -> Vec<Effect> {
        self.direction(direction, &controls(self))
    }

    fn has_control(&self, target: &Target) -> bool {
        controls(self)
            .iter()
            .any(|control| &control.target == target)
    }
}

impl view::Scene {
    #[track_caller]
    fn require_control(&self, target: &Target) -> &crate::state::Control {
        self.controls
            .iter()
            .find(|control| &control.target == target)
            .unwrap_or_else(|| panic!("missing control: {target:?}"))
    }
}

/// The scene in left-to-right coordinates: for a mirrored (Hebrew) layout the
/// mirror is undone, so per-language geometry checks apply to every language.
fn ltr_scene(state: &State) -> view::Scene {
    let mut scene = scene(state);
    if state.layout_rtl() {
        scene.mirror();
    }
    scene
}

fn ltr_controls(state: &State) -> Vec<crate::state::Control> {
    ltr_scene(state).controls
}

/// The remote direction that advances in reading order, e.g. from sidebar to content.
fn inward(state: &State) -> Direction {
    if state.layout_rtl() {
        Direction::Left
    } else {
        Direction::Right
    }
}

#[test]
fn hebrew_left_reveals_the_next_offscreen_favorite() {
    let mut state = ready();
    state.preferences.language = crate::i18n::Language::He;
    let favorites: Vec<_> = state
        .inventory
        .apps
        .iter()
        .take(7)
        .map(|app| app.id.clone())
        .collect();
    state.preferences.favorites = Some(favorites.clone());
    state.focus = Target::App(favorites[5].clone());
    state.navigate(Direction::Left);
    state.reveal_focus(&controls(&state));
    assert_eq!(state.focus, Target::App(favorites[6].clone()));
    let rect = scene(&state).require_control(&state.focus).rect;
    assert!((rect.x - crate::state::HOME_STRIP_LEFT).abs() < 0.1);
}

#[test]
fn favorites_stay_inside_their_card_for_drawing_hits_and_wheel() {
    let mut state = ready();
    let favorites: Vec<_> = state
        .inventory
        .apps
        .iter()
        .take(9)
        .map(|app| app.id.clone())
        .collect();
    state.preferences.favorites = Some(favorites.clone());
    let card = state.favorites_viewport();
    assert_eq!((card.x, card.x + card.w), (60., 1860.));
    // The seventh tile lies beyond the card, so it is neither drawn there nor a target.
    assert!(state.hit_test(&controls(&state), 1880., 880.).is_none());
    assert!(!state.wheel_scroll(&controls(&state), Some((1880., 880.)), 0., -1.));
    assert_eq!(state.home_scroll, 0.);
    assert_eq!(
        state.hit_test(&controls(&state), 1800., 880.),
        Some(Target::App(favorites[5].clone()))
    );
    assert!(state.wheel_scroll(&controls(&state), Some((1800., 880.)), 0., -1.));
    assert!((state.home_scroll - crate::state::HOME_TILE_PITCH).abs() < 0.01);
    assert_eq!(state.scroll, 0.);
    // After scrolling, the first tile has left the card at the left.
    assert!(state.hit_test(&controls(&state), 40., 880.).is_none());
    let scene = scene(&state);
    assert!(scene.draw.iter().any(|draw| matches!(draw, crate::renderer::Draw::Clip(Some(rect)) if rect.x == card.x && rect.w == card.w)));
    assert!(state.wheel_scroll(&scene.controls, Some((200., 880.)), 0., 1.));
    assert_eq!(state.home_scroll, 0.);
    assert_eq!(state.scroll, 0.);
}

#[test]
fn widening_favorites_does_not_widen_apps_or_unclip_offscreen_rows() {
    let mut state = ready();
    state.open(1);
    state.drawer_visibility = 1.;
    let control = crate::state::Control {
        target: Target::App("sample".into()),
        rect: crate::state::Rect::new(0., 500., 1920., 600.),
        scrollable: true,
    };
    let controls = [control];
    assert!(state.hit_test(&controls, 40., 600.).is_none());
    assert!(state.hit_test(&controls, 1860., 600.).is_none());
    assert_eq!(
        state.hit_test(&controls, 100., 1000.),
        Some(Target::App("sample".into()))
    );
    assert!(state.hit_test(&controls, 100., 1080.).is_none());
    assert_eq!(
        state.hit_test(&controls, 100., 600.),
        Some(Target::App("sample".into()))
    );
    assert!(!state.wheel_scroll(&controls, Some((1860., 600.)), 0., -1.));
    assert_eq!(state.home_scroll, 0.);
    let viewport = state.content_viewport();
    let scroll_limit = controls[0].rect.y + controls[0].rect.h - (viewport.y + viewport.h - 24.);
    assert_eq!(state.scroll, 90_f32.min(scroll_limit));
}

#[test]
fn remote_routes_from_header_and_back_through_settings() {
    let mut state = ready();
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::App("netflix".into()));
    state.navigate(Direction::Up);
    assert_eq!(state.focus, state.first_input_target());
    state.open(2);
    assert_eq!(state.focus, Target::Sidebar(0));
    state.activate();
    assert_eq!(state.focus, Target::Setting(1));
    assert!(state.back().is_empty());
    assert_eq!(state.focus, Target::Sidebar(0));
    state.back();
    assert_eq!(state.page, Page::Home);
    let focus = state.focus.clone();
    assert!(state.back().is_empty());
    assert_eq!(state.focus, focus);
}

#[test]
fn hiding_keeps_the_management_card_available_for_restoring() {
    let mut state = ready();
    manage_apps(&mut state);
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(1);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.hidden.contains(&"netflix".into()));
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert!(state.apps().iter().any(|app| app.id == "netflix"));
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(1);
    state.activate();
    assert!(state.preferences.hidden.is_empty());
    assert_eq!(state.focus, Target::App("netflix".into()));
}

#[test]
fn reorder_persists_order_and_keeps_selected_identity() {
    let mut state = ready();
    state.focus = Target::App("netflix".into());
    state.hold();
    assert!(matches!(state.overlay, Some(Overlay::Options { .. })));
    state.focus = Target::MoveApp;
    state.activate();
    assert_eq!(state.navigate(Direction::Right), vec![Effect::Save]);
    assert_eq!(
        &state.preferences.favorites(&state.inventory.apps)[..2],
        &["youtube.leanback.v4", "netflix"]
    );
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert!(state.back().is_empty());
    assert!(state.moving.is_none());
}

#[test]
fn holding_home_favorite_opens_options_to_remove_or_move_it() {
    let mut state = ready();
    state.focus = Target::App("netflix".into());
    state.hold();
    assert!(matches!(
        &state.overlay,
        Some(Overlay::Options { id, restore: Target::App(restore) })
            if id == "netflix" && restore == "netflix"
    ));
    let actions = controls(&state);
    assert!(actions.iter().any(|c| c.target == Target::Option(0)));
    assert!(actions.iter().any(|c| c.target == Target::MoveApp));
    state.focus = Target::Option(0);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.overlay.is_none());
    assert!(
        !state
            .preferences
            .favorites(&state.inventory.apps)
            .contains(&"netflix".to_owned())
    );
    assert!(
        state
            .notice
            .as_ref()
            .is_some_and(|(text, _)| text.contains("Netflix"))
    );

    // The Apps drawer favorite bar also opens Options with Remove and Move.
    state.open(1);
    let fav = state.favorite_apps()[0].id.clone();
    state.focus = Target::DockApp(fav.clone());
    state.hold();
    assert!(matches!(
        &state.overlay,
        Some(Overlay::Options { id, restore: Target::DockApp(restore) })
            if id == &fav && restore == &fav
    ));
    let drawer_actions = controls(&state);
    assert!(drawer_actions.iter().any(|c| c.target == Target::Option(0)));
    assert!(drawer_actions.iter().any(|c| c.target == Target::MoveApp));
    state.focus = Target::Option(0);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(
        !state
            .preferences
            .favorites(&state.inventory.apps)
            .contains(&fav)
    );
}

#[test]
fn keyboard_is_modal_and_back_restores_its_setting_after_editing() {
    let mut state = ready();
    state.open(2);
    state.subpage = Some(crate::state::Subpage::Input("com.webos.app.hdmi1".into()));
    state.focus = Target::InputRename;
    state.activate();
    assert!(
        controls(&state)
            .iter()
            .all(|c| matches!(c.target, Target::Key(_) | Target::CloseDialog))
    );
    state.text("netflix");
    state.delete();
    state.text("x");
    state.back();
    assert_eq!(
        state.preferences.input_names["com.webos.app.hdmi1"],
        "netflix"
    );
    assert_eq!(state.focus, Target::InputRename);
    state.back();
    assert_eq!(state.focus, Target::InputMode("com.webos.app.hdmi1".into()));
    assert_eq!(state.page, Page::Settings);
}

#[test]
fn partial_refresh_preserves_valid_inputs_and_never_invents_tv_apps() {
    let mut state = ready();
    state.set_inventory(
        crate::model::Inventory::default(),
        Some("Inputs unavailable".into()),
    );
    assert!(state.inventory.apps.is_empty());
    assert_eq!(state.inventory.inputs.len(), 3);
    assert_eq!(state.first_content(), Target::WeatherConfigure);
}

#[test]
fn inventory_filters_system_apps_duplicates_and_unsafe_identifiers() {
    let apps = normalize_apps(&json!([
        {"id":"netflix","title":" Netflix\n"}, {"id":"netflix","title":"Duplicate"},
        {"id":"bad;command","title":"Bad"}, {"id":"com.webos.app.hidden","title":"Internal"},
        {"id":"com.webos.app.livetv","visible":false,"title":"Live TV"},
        {"id":"com.luma.launcher.native","visible":true},
        {"id":"com.webos.app.hdmi1","visible":true},
        {"id":"hidden","visible":"false"}
    ]))
    .unwrap();
    assert_eq!(apps.len(), 2);
    assert_eq!(
        apps.iter().find(|a| a.id == "netflix").unwrap().title,
        "Netflix"
    );
    assert!(normalize_apps(&json!({"apps":[]})).is_err());
    let inputs = normalize_inputs(&json!([
        {"appId":"com.webos.app.hdmi1","id":"HDMI_1","port":1,"connected":true},
        {"appId":"com.webos.app.hdmi2","id":"HDMI_4"},
        {"appId":"com.webos.app.hdmi3"}, {"appId":"com.webos.app.hdmi3"},
        {"appId":"com.webos.app.hdmi4","label":"Console"}
    ]))
    .unwrap();
    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs[1].connected, None);
}

#[test]
fn inventory_visibility_cases_match_the_launcher_filters() {
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../tests/fixtures/app-visibility.json")).unwrap();
    let inventory: Vec<_> = cases.iter().map(|case| case["app"].clone()).collect();
    let actual: std::collections::BTreeSet<_> = normalize_apps(&json!(inventory))
        .unwrap()
        .into_iter()
        .map(|app| app.id)
        .collect();
    let expected: std::collections::BTreeSet<_> = cases
        .iter()
        .filter(|case| case["include"] == true)
        .map(|case| case["app"]["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn asset_loading_and_unknown_app_cards_do_not_require_collected_artwork() {
    let root = std::env::temp_dir().join(format!("luma-assets-no-dumps-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("version.txt"), "test").unwrap();
    std::fs::write(root.join("font-metrics.json"), "{}").unwrap();
    for webos in [false, true] {
        let assets = view::Assets::load(root.clone(), webos).unwrap();
        let mut state = State::new(Preferences::default());
        state.set_inventory(
            crate::model::Inventory {
                apps: vec![App::new("com.example.regional", "Regional App")],
                inputs: vec![],
            },
            None,
        );
        state.open(1);
        let scene = view::scene(&state, &assets, time::OffsetDateTime::UNIX_EPOCH);
        assert!(scene.draw.iter().any(|draw| matches!(draw,
            crate::renderer::Draw::TintedImage(path, ..) if path.ends_with("ui-icons/generic.lvec"))));
        assert!(scene.draw.iter().any(|draw| matches!(draw,
            crate::renderer::Draw::Text(value, ..) if value == "Regional App")));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn auto_input_visibility_requires_a_positive_connection_report() {
    let mut preferences = Preferences::default();
    let mut input = Input {
        id: "com.webos.app.hdmi1".into(),
        title: "Console".into(),
        port: "HDMI 1".into(),
        connected: None,
        signal: None,
    };
    assert!(!preferences.input_visible(&input));
    input.connected = Some(true);
    assert!(preferences.input_visible(&input));
    preferences
        .input_modes
        .insert(input.id.clone(), InputMode::Off);
    assert!(!preferences.input_visible(&input));
    preferences
        .input_modes
        .insert(input.id.clone(), InputMode::On);
    input.connected = Some(false);
    assert!(preferences.input_visible(&input));
}

#[test]
fn preferences_round_trip_and_corrupt_data_is_not_silently_overwritten() {
    let directory = std::env::temp_dir().join(format!("luma-native-test-{}", std::process::id()));
    let path = directory.join("preferences.json");
    let mut preferences = Preferences {
        favorites: Some(vec![]),
        background: "custom-00000000000000000000000000000001".into(),
        ..Preferences::default()
    };
    preferences
        .input_modes
        .insert("com.webos.app.hdmi1".into(), InputMode::Off);
    storage::save(&path, &preferences).unwrap();
    let loaded = storage::load(&path).unwrap();
    assert_eq!(loaded.favorites, Some(vec![]));
    assert_eq!(loaded.background, "custom-00000000000000000000000000000001");
    assert_eq!(loaded.input_modes["com.webos.app.hdmi1"], InputMode::Off);
    std::fs::write(&path, "broken").unwrap();
    assert!(storage::load(&path).is_err());
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn hebrew_app_settings_accept_clicks_and_scrolling_in_the_leftmost_column() {
    let mut state = ready();
    state.preferences.language = crate::i18n::Language::He;
    state.open(2);
    state.pointer_focus(Target::Sidebar(crate::state::APPS_SECTION));
    let rows = controls(&state);
    let target = Target::App(state.apps()[2].id.clone());
    let x = SETTINGS_MARGIN + 32.;
    assert_eq!(state.hit_test(&rows, x, 266.), Some(target));
    state.wheel_scroll(&rows, Some((1920. - x, 266.)), 0., -1.);
    assert_eq!(state.scroll, 0.);
    state.wheel_scroll(&rows, Some((x, 266.)), 0., -1.);
    assert!(state.scroll > 0.);
}

#[test]
fn gallery_and_grid_navigation_scroll_to_keep_focus_visible() {
    let mut state = ready();
    state.set_wallpapers(
        (1..=9)
            .map(|index| crate::wallpapers::Wallpaper {
                id: format!("custom-{index:032x}"),
                directory: PathBuf::from(format!("/preview/wallpapers/custom-{index:032x}")),
                has_original: true,
                has_subtle: false,
            })
            .collect(),
    );
    state.open(2);
    state.section = 1;
    state.focus = Target::Background(0);
    state.preferences.language = crate::i18n::Language::He;
    let gallery = controls(&state);
    let x = SETTINGS_MARGIN + 32.;
    assert_eq!(
        state.hit_test(&gallery, x, 350.),
        Some(Target::Background(2))
    );
    state.wheel_scroll(&gallery, Some((x, 350.)), 0., -1.);
    assert!(state.scroll > 0.);
    state.scroll = 0.;
    state.preferences.language = crate::i18n::Language::En;
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Background(3));
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Background(6));
    assert_eq!(state.scroll, 0., "the first three gallery rows fit");
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Background(9));
    assert!(state.scroll > 0., "the fourth gallery row must scroll");
    let control = controls(&state)
        .into_iter()
        .find(|c| c.target == state.focus)
        .unwrap();
    let viewport = state.backgrounds_viewport();
    assert!(control.rect.y >= viewport.y);
    assert!(control.rect.y + control.rect.h <= viewport.y + viewport.h);
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::Sidebar(1));
    state.open(1);
    let last = state.apps().last().unwrap().id.clone();
    state.focus(Target::App(last), &controls(&state));
    assert!(
        state.scroll > 0.,
        "library focus includes its wrapped caption"
    );
}

#[test]
fn cancelling_options_preserves_identity_and_does_not_save() {
    let mut state = ready();
    state.focus = Target::App("netflix".into());
    state.options();
    assert!(matches!(state.overlay, Some(Overlay::Options { .. })));
    state.focus = Target::CloseDialog;
    assert!(state.activate().is_empty());
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert!(state.overlay.is_none());
}

#[test]
fn pointer_focus_does_not_scroll_the_clicked_control() {
    let mut state = ready();
    state.open(1);
    state.scroll = 150.;
    state.pointer_focus(Target::App("netflix".into()));
    assert_eq!(state.scroll, 150.);
    state.focus(Target::SettingsMenu, &controls(&state));
    assert_eq!(state.scroll, 0.);
}

#[test]
fn gallery_right_crosses_rows_in_gallery_order() {
    let mut state = ready();
    state.set_wallpapers(
        (1..=3)
            .map(|index| crate::wallpapers::Wallpaper {
                id: format!("custom-{index:032x}"),
                directory: PathBuf::from(format!("/preview/wallpapers/custom-{index:032x}")),
                has_original: true,
                has_subtle: false,
            })
            .collect(),
    );
    state.open(2);
    state.section = 1;
    state.focus = Target::Background(2);
    state.navigate(Direction::Right);
    assert_eq!(state.focus, Target::Background(3));
}

#[test]
fn reordering_skips_hidden_and_unavailable_favorite_slots() {
    let mut state = ready();
    state.preferences.favorites = Some(vec![
        "netflix".into(),
        "missing".into(),
        "youtube.leanback.v4".into(),
        "amazon".into(),
    ]);
    state.preferences.hidden.push("youtube.leanback.v4".into());
    state.focus = Target::App("netflix".into());
    state.hold();
    assert!(matches!(state.overlay, Some(Overlay::Options { .. })));
    state.focus = Target::MoveApp;
    state.activate();
    state.navigate(Direction::Right);
    assert_eq!(
        state.preferences.favorites.unwrap(),
        vec!["amazon", "missing", "youtube.leanback.v4", "netflix"]
    );
    assert_eq!(state.focus, Target::App("netflix".into()));
}

#[test]
fn settings_header_moves_between_controls_without_switching_pages() {
    let mut state = ready();
    state.open(2);
    let last = state
        .inventory
        .inputs
        .iter()
        .rfind(|input| state.preferences.input_visible(input))
        .unwrap()
        .id
        .clone();
    state.focus = Target::Input(last.clone());
    state.navigate(Direction::Right);
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.focus, Target::SettingsMenu);
    state.navigate(Direction::Left);
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.focus, Target::Input(last));
}

#[test]
fn greeting_configuration_offers_date_and_name_options() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::ConfigureWidget(crate::model::HomeWidget::Greeting);
    assert!(state.activate().is_empty());
    assert_eq!(state.subpage, Some(crate::state::Subpage::Greeting));
    assert_eq!(state.focus, Target::DateToggle);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::DateFormat);
    assert!(!state.text_input_active());
    assert_eq!(
        controls(&state)
            .iter()
            .filter(|control| control.scrollable)
            .count(),
        4
    );
    assert!(state.back().is_empty());
    assert!(state.subpage.is_none());
    assert_eq!(state.focus, Target::WidgetCell(0));
}

#[test]
fn input_name_replacement_commits_on_every_keyboard_completion_route() {
    for route in 0..3 {
        let mut state = ready();
        state
            .preferences
            .input_names
            .insert("com.webos.app.hdmi1".into(), "HDMI".into());
        state.open(2);
        state.subpage = Some(crate::state::Subpage::Input("com.webos.app.hdmi1".into()));
        state.focus = Target::InputRename;
        state.activate();
        assert!(state.editing_text().is_empty());
        state.text("  BobX ");
        state.delete_surrounding_text(-3, 3);
        assert_eq!(state.editing_text(), "  Bo");
        state.text("b  ");
        assert_eq!(state.preferences.input_names["com.webos.app.hdmi1"], "HDMI");
        let effects = match route {
            0 => {
                state.overlay = Some(Overlay::SystemKeyboard);
                state.finish_text_input()
            }
            1 => state.back(),
            _ => {
                state.focus = Target::Key(crate::state::KEYS.len() - 1);
                state.activate()
            }
        };
        assert_eq!(effects, vec![Effect::Save]);
        assert_eq!(state.preferences.input_names["com.webos.app.hdmi1"], "Bob");
        assert_eq!(state.focus, Target::InputRename);
        assert!(state.finish_text_input().is_empty());
        state.activate();
        state.text("   ");
        assert!(state.back().is_empty());
        assert_eq!(state.preferences.input_names["com.webos.app.hdmi1"], "Bob");
    }
}

#[test]
fn legacy_greeting_names_are_restored_and_saved() {
    let mut state = ready();
    state.preferences = serde_json::from_value(json!({"greeting_name":"Ana"})).unwrap();
    assert_eq!(
        serde_json::to_value(&state.preferences).unwrap()["greeting_name"],
        "Ana"
    );
    state.open(2);
    state.focus = Target::ConfigureWidget(crate::model::HomeWidget::Greeting);
    state.activate();
    let page = scene(&state);
    for expected in ["Ana", "Name", "Clear name"] {
        assert!(page.draw.iter().any(
            |draw| matches!(draw, crate::renderer::Draw::Text(label, ..) if label == expected)
        ));
    }
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::DateFormat);
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::WidgetCell(0));
    assert!(state.subpage.is_none());
}

#[test]
fn greeting_name_editing_commits_every_keyboard_route_and_clears_explicitly() {
    use crate::state::Subpage;
    for route in 0..4 {
        let mut state = ready();
        state.preferences.greeting_name = "Ana".into();
        state.open(2);
        state.subpage = Some(Subpage::Greeting);
        state.focus = Target::DateFormat;
        state.navigate(Direction::Down);
        assert_eq!(state.focus, Target::GreetingName);
        state.navigate(Direction::Right);
        assert!(state.text_input_active());
        assert!(state.editing_text().is_empty());
        state.text("  小明X");
        state.delete_surrounding_text(-1, 1);
        state.text("  ");
        assert_eq!(state.preferences.greeting_name, "Ana");
        let effects = match route {
            0 => {
                state.overlay = Some(Overlay::SystemKeyboard);
                state.finish_text_input()
            }
            1 => state.back(),
            2 => {
                state.focus = Target::Key(crate::state::KEYS.len() - 1);
                state.activate()
            }
            _ => state.return_home(),
        };
        assert_eq!(effects, [Effect::Save]);
        assert_eq!(state.preferences.greeting_name, "小明");
        let loaded: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&state.preferences).unwrap()).unwrap();
        assert_eq!(loaded.greeting_name, "小明");
        state.open(2);
        state.subpage = Some(Subpage::Greeting);
        state.focus = Target::GreetingName;
        state.activate();
        state.text("   ");
        assert!(state.back().is_empty());
        assert_eq!(state.preferences.greeting_name, "小明");
        state.navigate(Direction::Down);
        assert_eq!(state.focus, Target::GreetingNameReset);
        assert_eq!(state.activate(), [Effect::Save]);
        assert!(state.preferences.greeting_name.is_empty());
        assert_eq!(state.focus, Target::GreetingName);
        state.focus = Target::GreetingNameReset;
        assert!(state.activate().is_empty());
    }
}

#[test]
fn native_greeting_name_row_shows_the_live_draft_and_pointer_opens_it() {
    let mut state = ready();
    state.preferences.greeting_name = "Ana".into();
    state.open(2);
    state.subpage = Some(crate::state::Subpage::Greeting);
    let rendered = scene(&state);
    let control = rendered.require_control(&Target::GreetingName);
    let (x, y) = control.rect.center();
    assert_eq!(
        state.hit_test(&rendered.controls, x, y),
        Some(Target::GreetingName)
    );
    state.focus = Target::GreetingName;
    state.activate();
    state.overlay = Some(Overlay::SystemKeyboard);
    state.text("Zoë");
    let rendered = scene(&state);
    assert!(
        rendered
            .draw
            .iter()
            .any(|draw| matches!(draw, crate::renderer::Draw::Text(label, ..) if label == "Zoë|"))
    );
    assert_eq!(state.preferences.greeting_name, "Ana");
    assert_eq!(state.finish_text_input(), [Effect::Save]);
    assert_eq!(state.preferences.greeting_name, "Zoë");
    assert_eq!(state.focus, Target::GreetingName);
}

#[test]
fn greeting_names_are_sanitized_and_limited_without_changing_unrelated_preferences() {
    let mut preferences: Preferences =
        serde_json::from_value(json!({"greeting_name":"  A\nna\t  ", "hour_24":true})).unwrap();
    preferences.sanitize();
    assert_eq!(preferences.greeting_name, "Ana");
    assert_eq!(preferences.clock_hour_24, Some(true));
    preferences.greeting_name = "明".repeat(100);
    preferences.sanitize();
    assert_eq!(
        preferences.greeting_name.chars().count(),
        crate::model::INPUT_NAME_LIMIT
    );

    let mut state = ready();
    state.open(2);
    state.subpage = Some(crate::state::Subpage::Greeting);
    state.focus = Target::GreetingName;
    state.activate();
    state.text(&"明".repeat(100));
    assert_eq!(
        state.editing_text().chars().count(),
        crate::model::INPUT_NAME_LIMIT
    );
    state.delete();
    assert_eq!(
        state.editing_text().chars().count(),
        crate::model::INPUT_NAME_LIMIT - 1
    );
}

#[test]
fn retired_caption_preferences_do_not_enable_drawer_names() {
    let old: Preferences = serde_json::from_value(
        json!({"show_names": true, "show_home_names": true, "show_app_names": true}),
    )
    .unwrap();
    assert!(!old.show_drawer_app_names);
    let saved = serde_json::to_value(old).unwrap();
    for key in ["show_names", "show_home_names", "show_app_names"] {
        assert!(saved.get(key).is_none());
    }
}

#[test]
fn default_galleries_use_artwork_only_cards() {
    let mut state = ready();
    for page in [0, 1, 2] {
        state.open(page);
        if page == 2 {
            state.section = crate::state::APPS_SECTION;
        }
        let scene = scene(&state);
        let caption = scene.draw.iter().any(
            |draw| matches!(draw, crate::renderer::Draw::Text(value, ..) if value == "Netflix"),
        );
        assert!(!caption, "page={page}");
        let target = if page == 1 {
            Target::DockApp("netflix".into())
        } else {
            Target::App("netflix".into())
        };
        let card = scene.require_control(&target);
        assert_eq!(
            card.rect.h,
            if page == 2 { 202.5 } else { 154.4 },
            "Hidden captions must not reserve space"
        );
    }
}

#[test]
fn input_name_actions_only_highlight_the_focused_row_and_keep_the_saved_mode() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state
        .preferences
        .set_input_name("com.webos.app.hdmi1", "Console");
    state.open(2);
    state.focus = Target::Sidebar(crate::state::INPUTS_SECTION);
    state.activate();
    state.focus = Target::InputMode("com.webos.app.hdmi1".into());
    state.activate();
    for target in [Target::InputRename, Target::InputNameReset] {
        state.pointer_focus(target.clone());
        let scene = scene(&state);
        let highlighted: Vec<_> = scene
            .draw
            .iter()
            .filter_map(|draw| match draw {
                crate::renderer::Draw::Glass(rect, _, tint)
                    if rect.x == SETTINGS_X && rect.w == SETTINGS_WIDTH && tint[0] > 0.5 =>
                {
                    Some(rect.y)
                }
                _ => None,
            })
            .collect();
        let focused = scene.require_control(&target);
        assert_eq!(highlighted, vec![focused.rect.y]);
        assert!(scene.draw.iter().any(|draw| matches!(draw, crate::renderer::Draw::TintedImage(path, ..) if path.ends_with("check.lvec"))));
        assert_eq!(
            state
                .preferences
                .input_modes
                .get("com.webos.app.hdmi1")
                .copied()
                .unwrap_or_default(),
            InputMode::Auto
        );
        assert!(scene.draw.iter().any(
            |draw| matches!(draw, crate::renderer::Draw::Text(value, ..) if value == "Clear name")
        ));
    }
}

#[test]
fn clock_choices_only_highlight_focus_while_preserving_saved_checkmarks() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.preferences.show_seconds = true;
    state.open(2);
    state.focus = Target::Setting(1);
    state.activate();
    state.activate();
    for index in 0..crate::model::CLOCK_FORMATS.len() {
        state.pointer_focus(Target::Choice(index));
        let scene = scene(&state);
        let highlighted: Vec<_> = scene
            .draw
            .iter()
            .filter_map(|draw| match draw {
                crate::renderer::Draw::Glass(rect, _, tint)
                    if rect.x == SETTINGS_X && rect.w == SETTINGS_WIDTH && tint[0] > 0.5 =>
                {
                    Some(rect.y)
                }
                _ => None,
            })
            .collect();
        let focused = scene.require_control(&Target::Choice(index));
        assert_eq!(highlighted, vec![focused.rect.y]);
        let checks = scene.draw.iter().filter(|draw| matches!(draw, crate::renderer::Draw::TintedImage(path, ..) if path.ends_with("check.lvec"))).count();
        assert_eq!(checks, 1);
        assert!(!state.hour_24_clock());
        assert!(state.preferences.show_seconds);
    }
}

#[test]
fn clock_format_subpage_saves_and_restores_its_parent_row() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Setting(1);
    assert!(state.navigate(Direction::Right).is_empty());
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockFormat);
    assert!(state.navigate(Direction::Right).is_empty());
    assert_eq!(state.subpage, Some(crate::state::Subpage::ClockFormat));
    assert_eq!(state.focus, Target::Choice(0));
    state.navigate(Direction::Down);
    state.navigate(Direction::Down);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.clock_hour_24, Some(true));
    assert!(state.hour_24_clock());
    assert!(!state.preferences.show_seconds);
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockFormat);
    state.navigate(Direction::Left);
    assert!(state.subpage.is_none());
    assert_eq!(state.focus, Target::Setting(1));
    state.activate();
    state.activate();
    state.navigate(Direction::Left);
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockFormat);
    state.back();
    assert_eq!(state.focus, Target::Setting(1));
    assert!(state.subpage.is_none());
}

#[test]
fn time_format_selects_seconds_without_changing_the_hour_format() {
    let mut state = ready();
    state.preferences.clock_hour_24 = Some(true);
    state.open(2);
    state.focus = Target::Setting(1);
    state.navigate(Direction::Right);
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert!(!state.preferences.show_seconds);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::ClockTimeFormat);
    state.navigate(Direction::Right);
    assert_eq!(state.subpage, Some(crate::state::Subpage::TimeFormat));
    assert_eq!(state.focus, Target::Choice(0));
    assert!(!state.has_control(&Target::Choice(2)));
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Choice(1));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.show_seconds);
    assert!(state.hour_24_clock());
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockTimeFormat);
    state.activate();
    assert_eq!(state.focus, Target::Choice(1));
    state.back();
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockTimeFormat);
    state.activate();
    state.navigate(Direction::Up);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.show_seconds);
    assert!(state.hour_24_clock());
    state.back();
    assert!(state.subpage.is_none());
    assert_eq!(state.focus, Target::Setting(1));
}

#[test]
fn system_version_is_inside_the_update_status_card_without_a_separate_row() {
    let mut state = ready();
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    state.panel_started = None;
    let system = scene(&state);
    assert!(system.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Glass(rect, _, color)
            if rect.x == SETTINGS_X && rect.y == 164.8 && rect.w == SETTINGS_WIDTH && rect.h == 220. && color[3] == 0.96
    )));
    assert!(system.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Text(label, _, style, color, _)
            if label == "Current version: test" && style.size == 20.8 && style.weight == 450 && color[3] == 0.73
    )));
    assert_eq!(
        state.hit_test(&system.controls, SETTINGS_X + 24., 200.),
        None
    );
    state.focus = Target::Sidebar(crate::state::SYSTEM_SECTION);
    state.direction(Direction::Right, &system.controls);
    assert_eq!(state.focus, Target::CheckUpdates);
    state.navigate(Direction::Up);
    assert_eq!(state.focus, Target::SettingsMenu);
}

#[test]
fn system_category_owns_refresh_and_quit_and_restores_sidebar_focus() {
    let mut state = ready();
    state.open(2);
    assert!(
        !controls(&state)
            .iter()
            .any(|c| matches!(c.target, Target::Setting(3 | 5 | 9)))
    );
    assert!(state.has_control(&Target::Sidebar(crate::state::SYSTEM_SECTION)));
    state.focus = Target::Sidebar(crate::state::WIDGETS_SECTION);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Sidebar(crate::state::REMOTE_SECTION));
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Sidebar(crate::state::SYSTEM_SECTION));
    assert_eq!(state.section, crate::state::SYSTEM_SECTION);
    state.navigate(Direction::Right);
    assert_eq!(state.focus, Target::CheckUpdates);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::WhatsNew);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::WhatsNewAutomatic);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Setting(7));
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Setting(3));
    assert_eq!(state.activate(), vec![Effect::Reload]);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Setting(9));
    let preferences = serde_json::to_value(&state.preferences).unwrap();
    assert!(state.activate().is_empty());
    assert!(state.reset_icon_cache);
    assert_eq!(
        serde_json::to_value(&state.preferences).unwrap(),
        preferences
    );
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Setting(crate::state::TV_INPUT_ROW));
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Setting(5));
    assert_eq!(state.activate(), vec![Effect::Quit]);
    state.back();
    assert_eq!(state.focus, Target::Sidebar(crate::state::SYSTEM_SECTION));
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Sidebar(0));
    assert_eq!(state.section, 0);
}

#[test]
fn system_maintenance_actions_share_an_icon_and_group_below_text_rendering() {
    let mut state = ready();
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    state.panel_started = None;
    let system = scene(&state);
    let rect = |index| system.require_control(&Target::Setting(index)).rect;
    let text = rect(7);
    let refresh = rect(3);
    let reset = rect(9);
    let quit = rect(5);
    let gap = |above: crate::state::Rect, below: crate::state::Rect| below.y - above.y - above.h;
    assert!(gap(text, refresh) > gap(refresh, reset));
    assert!(gap(reset, quit) > gap(refresh, reset));
    assert!((gap(refresh, reset) - 12.).abs() < 0.01);
    for action in [refresh, reset] {
        assert!(system.draw.iter().any(|draw| matches!(draw,
            crate::renderer::Draw::TintedImage(path, icon, ..)
                if path.ends_with("ui-icons/refresh.lvec")
                    && icon.y >= action.y && icon.y + icon.h <= action.y + action.h
        )));
    }
    state.focus = Target::Setting(9);
    state.direction(Direction::Up, &system.controls);
    assert_eq!(state.focus, Target::Setting(3));
    state.direction(Direction::Up, &system.controls);
    assert_eq!(state.focus, Target::Setting(7));
}

#[test]
fn text_rendering_preferences_default_to_msaa_and_recover_invalid_values() {
    use crate::text_rendering::TextRendering;
    for value in [
        json!({}),
        json!({"text_rendering": "unknown"}),
        json!({"text_rendering": null}),
        json!({"text_rendering": 4}),
    ] {
        let mut value = value;
        value["show_greeting"] = json!(false);
        let preferences: Preferences = serde_json::from_value(value).unwrap();
        assert_eq!(preferences.text_rendering, TextRendering::Msaa);
        assert!(!preferences.show_greeting);
    }
}

#[test]
fn partial_redraw_preferences_default_to_auto_and_preserve_explicit_choices() {
    let legacy: Preferences = serde_json::from_value(json!({"greeting_name": "Ana"})).unwrap();
    assert_eq!(legacy.partial_redraw, None);
    for choice in [None, Some(false), Some(true)] {
        let preferences: Preferences = serde_json::from_value(json!({
            "partial_redraw": choice,
            "greeting_name": "Ana",
        }))
        .unwrap();
        let mut state = State::new(preferences);
        state.preferences.sanitize();
        let saved = serde_json::to_value(&state.preferences).unwrap();
        assert_eq!(saved["partial_redraw"], json!(choice));
        let restored: Preferences = serde_json::from_value(saved).unwrap();
        assert_eq!(restored.partial_redraw, choice);
        assert_eq!(restored.greeting_name, "Ana");
    }
}

#[test]
fn text_rendering_choices_persist_and_back_restores_the_system_row() {
    use crate::{state::Subpage, text_rendering::TextRendering};
    let mut state = ready();
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    state.focus = Target::Setting(7);
    state.navigate(Direction::Right);
    assert_eq!(state.subpage, Some(Subpage::TextRendering));
    assert_eq!(state.focus, Target::Choice(0));
    assert!(scene(&state).draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Text(label, ..) if label == "Restart Luma to apply changes."
    )));
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Choice(1));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.text_rendering, TextRendering::Analytic);
    assert_eq!(state.focus, Target::Setting(7));
    assert!(state.subpage.is_none());
    let saved = serde_json::to_value(&state.preferences).unwrap();
    assert_eq!(saved["text_rendering"], "analytic");
    let mut restored = State::new(serde_json::from_value(saved).unwrap());
    restored.open(2);
    restored.section = crate::state::SYSTEM_SECTION;
    restored.focus = Target::Setting(7);
    restored.activate();
    assert_eq!(restored.focus, Target::Choice(1));
    restored.direction(Direction::Down, &controls(&restored));
    assert_eq!(restored.focus, Target::Choice(0));
    restored.back();
    assert_eq!(restored.focus, Target::Setting(7));
    assert_eq!(restored.preferences.text_rendering, TextRendering::Analytic);
    restored.activate();
    restored.direction(Direction::Up, &controls(&restored));
    assert_eq!(restored.activate(), vec![Effect::Save]);
    assert_eq!(restored.preferences.text_rendering, TextRendering::Msaa);
}

#[test]
fn input_visibility_has_explicit_choices_and_returns_to_the_same_input() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(crate::state::INPUTS_SECTION);
    state.activate();
    let id = "com.webos.app.hdmi1".to_string();
    state.focus = Target::InputMode(id.clone());
    state.activate();
    assert_eq!(state.focus, Target::Choice(2));
    state.navigate(Direction::Up);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.input_modes[&id], InputMode::Off);
    assert_eq!(state.focus, Target::InputMode(id.clone()));
    assert!(!state.preferences.input_visible(&state.inventory.inputs[0]));
    state.activate();
    state.back();
    assert_eq!(state.focus, Target::InputMode(id));
    assert_eq!(state.subpage, None);
    state.back();
    assert_eq!(state.focus, Target::Sidebar(crate::state::INPUTS_SECTION));
}

#[test]
fn background_sidebar_right_focuses_upload_and_ok_restores_the_applied_background() {
    let mut state = ready();
    state.open(2);
    state.preferences.background = "midnight".into();
    state.focus = Target::Sidebar(1);
    state.section = 1;
    state.navigate(Direction::Right);
    assert_eq!(state.focus, Target::UploadWallpaper);
    assert_eq!(state.preferences.background, "midnight");
    assert!(!state.preferences.wallpaper_cycle);
    assert!(state.overlay.is_none());
    state.navigate(Direction::Right);
    assert_eq!(state.focus, Target::WallpaperGradient);
    state.navigate(Direction::Right);
    assert_eq!(state.focus, Target::WallpaperCycle);
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::WallpaperGradient);
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::UploadWallpaper);
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::Sidebar(1));
    state.navigate(Direction::Right);
    assert_eq!(state.focus, Target::UploadWallpaper);
    state.back();
    state.activate();
    assert_eq!(state.focus, Target::Background(0));
}

#[test]
fn hidden_apps_stay_out_of_the_drawer_but_remain_manageable() {
    let mut state = ready();
    state.open(1);
    let id = state.apps()[0].id.clone();
    state.preferences.hidden.push(id.clone());
    assert!(!state.apps().iter().any(|app| app.id == id));
    manage_apps(&mut state);
    assert!(state.apps().iter().any(|app| app.id == id));
}

#[test]
fn a_notice_does_not_escape_modal_focus_and_closing_restores_the_app() {
    let mut state = ready();
    manage_apps(&mut state);
    state.notify("Saved");
    state.focus = Target::App("netflix".into());
    state.options();
    assert!(controls(&state).iter().all(|c| matches!(
        c.target,
        Target::OpenApp | Target::MoveApp | Target::Option(_)
    )));
    state.focus = Target::Option(1);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Option(2));
    state.back();
    assert_eq!(state.focus, Target::App("netflix".into()));
}

#[test]
fn delete_confirmation_defaults_to_cancel_and_back_restores_side_popup() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    manage_apps(&mut state);
    state.focus = Target::App("netflix".into());
    let card = controls(&state)
        .into_iter()
        .find(|c| c.target == state.focus)
        .unwrap()
        .rect;
    let parent_draw_count = scene(&state).draw.len();
    state.options();
    let popup_scene = scene(&state);
    let popup = popup_scene.modal.unwrap();
    assert!(popup_scene.controls.iter().all(|control| matches!(
        control.target,
        Target::OpenApp | Target::MoveApp | Target::Option(_)
    )));
    assert!(!popup_scene.draw[parent_draw_count..].iter().any(|draw| matches!(draw,
        crate::renderer::Draw::Text(value, rect, ..) if popup.contains(rect.x, rect.y)
            && ["Netflix", "Streaming", "Select", "Close", "OK", "Back"].contains(&value.as_str()))));
    let action_icons: Vec<_> = popup_scene.draw[parent_draw_count..]
        .iter()
        .filter_map(|draw| match draw {
            crate::renderer::Draw::Image(_, rect, ..)
            | crate::renderer::Draw::TintedImage(_, rect, ..)
                if popup.contains(rect.x, rect.y) =>
            {
                Some(rect)
            }
            _ => None,
        })
        .collect();
    assert_eq!(action_icons.len(), 5);
    assert!(
        action_icons
            .iter()
            .all(|rect| rect.x > popup.x + popup.w - 80.)
    );
    assert!(
        popup.w <= 600. && card.w == 360.,
        "management keeps the gallery artwork and a compact action popup"
    );
    state.focus = Target::Option(2);
    let focused_scene = scene(&state);
    let delete_rect = focused_scene.require_control(&Target::Option(2)).rect;
    assert!(focused_scene.draw.iter().any(|draw| matches!(draw,
        crate::renderer::Draw::Shape(rect, _, _, color) if rect.x == delete_rect.x && rect.y == delete_rect.y
            && *color == [214. / 255., 59. / 255., 53. / 255., 1.])));
    assert!(focused_scene.draw.iter().any(|draw| matches!(draw,
        crate::renderer::Draw::Text(label, rect, _, color, _) if label == "Delete app" && delete_rect.contains(rect.x, rect.y)
            && *color == crate::renderer::WHITE)));
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::Delete { .. })));
    assert_eq!(state.focus, Target::CancelDelete);
    let confirmation = scene(&state).modal.unwrap();
    assert_eq!(confirmation.w, 640.);
    assert!(confirmation.h < confirmation.w);
    assert!(
        controls(&state)
            .iter()
            .all(|c| matches!(c.target, Target::ConfirmDelete | Target::CancelDelete))
    );
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::Options { .. })));
    assert_eq!(state.focus, Target::Option(2));
    state.activate();
    state.back();
    assert_eq!(state.focus, Target::Option(2));
    state.back();
    assert_eq!(state.focus, Target::App("netflix".into()));
}

#[test]
fn opening_side_popup_preserves_card_artwork_geometry_with_or_without_captions() {
    for page in [0] {
        for names in [false, true] {
            let mut state = ready();
            state.preferences = serde_json::from_value(json!({
                "show_app_names": names,
                "show_home_names": names,
                "jellyfin_server_url": "http://jellyfin.local",
                "jellyfin_server_name": "Home Jellyfin",
                "jellyfin_account_name": "Alex",
                "jellyfin_account_id": "test-account",
            }))
            .unwrap();
            state.open(page);
            state.focus = Target::App("netflix".into());
            let before = scene(&state);
            let logo_rect = |draws: &[crate::renderer::Draw]| {
                draws
                    .iter()
                    .filter_map(|draw| match draw {
                        crate::renderer::Draw::Image(path, rect, ..)
                        | crate::renderer::Draw::TintedImage(path, rect, ..)
                            if path.contains("netflix") =>
                        {
                            Some([rect.x, rect.y, rect.w, rect.h])
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let original = logo_rect(&before.draw);
            assert!(!original.is_empty());
            state.options();
            let lifted = logo_rect(&scene(&state).draw);
            assert_eq!(lifted.len(), original.len() * 2);
            for (actual, expected) in lifted.iter().zip(original.iter().cycle()) {
                for (a, b) in actual.iter().zip(expected) {
                    assert!(
                        (a - b).abs() < 0.001,
                        "Artwork bounds changed: {actual:?} vs {expected:?}"
                    );
                }
            }
            let hearts = |draws: &[crate::renderer::Draw]| {
                draws
                    .iter()
                    .filter_map(|draw| match draw {
                        crate::renderer::Draw::Image(path, rect, ..)
                        | crate::renderer::Draw::TintedImage(path, rect, ..)
                            if path.contains("heart-filled") && rect.x < 350. =>
                        {
                            Some([rect.x, rect.y, rect.w, rect.h])
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let original_hearts = hearts(&before.draw);
            assert_eq!(original_hearts.len(), usize::from(page == 1));
            let popup_hearts = hearts(&scene(&state).draw);
            assert_eq!(popup_hearts.len(), original_hearts.len() + 1);
            if page == 1 {
                assert_eq!(popup_hearts, vec![original_hearts[0], original_hearts[0]]);
            }
        }
    }
}

#[test]
fn protected_apps_cannot_be_deleted_through_ui_or_worker() {
    for id in [
        crate::platform::APP_ID,
        crate::platform::HOME_ID,
        "com.webos.app.livetv",
        "com.webos.app.browser",
        "com.webos.app.settings",
        "com.webos.service.applicationmanager",
        "com.palm.app.settings",
        "com.palm.app.input",
        "com.lge.app.store",
        "com.lge.service.example",
        "com.luma.launcher",
        "com.luma.native",
        "com.luma.launcher.native",
        "org.webosbrew.hbchannel",
        "org.webosbrew.hbchannel.service",
        "org.webosbrew.homechooser",
        "custom.lamp",
        "invalid';command",
    ] {
        assert!(crate::platform::uninstall_request(id).is_err());
        let mut state = ready();
        state.inventory.apps.push(App::new(id, "Renamed app"));
        state.open(1);
        state.focus = Target::App(id.into());
        state.options();
        assert!(!state.has_control(&Target::Option(2)));
        state.focus = Target::Option(2);
        assert!(state.activate().is_empty());
        assert!(matches!(state.overlay, Some(Overlay::Options { .. })));
        state.overlay = Some(Overlay::Delete {
            id: id.into(),
            restore: Target::App(id.into()),
        });
        state.focus = Target::ConfirmDelete;
        assert!(state.activate().is_empty());
    }
    assert_eq!(
        crate::platform::uninstall_request("netflix").unwrap(),
        (
            "luna://com.webos.appInstallService/remove",
            json!({"id": "netflix", "subscribe": true})
        )
    );
    for id in [
        "com.example.app",
        "com.webosbrew.app",
        "com.palmtree.app",
        "com.lgeneric.app",
    ] {
        assert!(
            crate::platform::can_uninstall(id),
            "Unexpectedly protected: {id}"
        );
    }
}

#[test]
fn deletion_is_single_flight_and_only_success_cleans_up_preferences() {
    let mut state = ready();
    manage_apps(&mut state);
    state.preferences.favorites = Some(vec!["netflix".into(), "youtube.leanback.v4".into()]);
    state.preferences.hidden.push("netflix".into());
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(2);
    state.activate();
    state.focus = Target::ConfirmDelete;
    let cancel_before = controls(&state)
        .into_iter()
        .find(|c| c.target == Target::CancelDelete)
        .unwrap()
        .rect;
    assert_eq!(state.activate(), vec![Effect::Uninstall("netflix".into())]);
    assert_eq!(state.focus, Target::CancelDelete);
    let cancel_after = controls(&state)
        .into_iter()
        .find(|c| c.target == Target::CancelDelete)
        .unwrap()
        .rect;
    assert_eq!(
        [
            cancel_before.x,
            cancel_before.y,
            cancel_before.w,
            cancel_before.h
        ],
        [
            cancel_after.x,
            cancel_after.y,
            cancel_after.w,
            cancel_after.h
        ]
    );
    assert!(!state.has_control(&Target::ConfirmDelete));
    state.focus = Target::ConfirmDelete;
    assert!(state.activate().is_empty());
    assert!(state.uninstall_response("other".into(), Ok(())).is_empty());
    assert_eq!(state.uninstalling.as_deref(), Some("netflix"));
    assert_eq!(
        state.uninstall_response("netflix".into(), Err("denied".into())),
        vec![Effect::Refresh]
    );
    assert!(state.inventory.apps.iter().any(|a| a.id == "netflix"));
    assert!(state.preferences.hidden.contains(&"netflix".into()));
    assert_eq!(state.preferences.favorites.as_ref().unwrap().len(), 2);
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert!(state.overlay.is_none());
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(2);
    state.activate();
    state.focus = Target::ConfirmDelete;
    state.activate();
    assert_eq!(
        state.uninstall_response("netflix".into(), Ok(())),
        vec![Effect::Save, Effect::Refresh]
    );
    assert!(!state.inventory.apps.iter().any(|a| a.id == "netflix"));
    assert!(state.preferences.hidden.is_empty());
    assert_eq!(
        state.preferences.favorites,
        Some(vec!["youtube.leanback.v4".into()])
    );
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::App("youtube.leanback.v4".into()));
}

#[test]
fn deletion_completion_does_not_steal_focus_after_dismissal() {
    let mut state = ready();
    state.uninstalling = Some("netflix".into());
    state.open(2);
    state.uninstall_response("netflix".into(), Ok(()));
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.focus, Target::Sidebar(0));
    assert!(state.overlay.is_none());
}

#[test]
fn main_ui_launches_directly_and_settings_opens_management() {
    for page in [0, 1] {
        let mut state = ready();
        state.open(page);
        state.focus = Target::App("netflix".into());
        assert_eq!(state.activate(), vec![Effect::Launch("netflix".into())]);
        assert!(state.overlay.is_none());
        assert_eq!(state.focus, Target::App("netflix".into()));
    }
    let mut state = ready();
    manage_apps(&mut state);
    state.focus = Target::App("netflix".into());
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::Options { .. })));
    assert_eq!(state.focus, Target::OpenApp);
}

#[test]
fn uncertain_deletion_uses_complete_inventory_instead_of_visible_app_filtering() {
    use crate::platform::inventory_confirms_removal;
    assert_eq!(inventory_confirms_removal(&json!([]), "netflix"), Ok(true));
    assert_eq!(
        inventory_confirms_removal(&json!([{"id": "youtube.leanback.v4"}]), "netflix"),
        Ok(true)
    );
    assert_eq!(
        inventory_confirms_removal(&json!([{"id": "netflix", "visible": false}]), "netflix"),
        Ok(false)
    );
    assert!(inventory_confirms_removal(&json!({}), "netflix").is_err());
    assert!(inventory_confirms_removal(&json!([{}]), "netflix").is_err());
}

#[test]
fn failed_deletion_refreshes_inventory_and_closes_stale_confirmation() {
    let mut state = ready();
    manage_apps(&mut state);
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(2);
    state.activate();
    state.focus = Target::ConfirmDelete;
    state.activate();
    assert_eq!(
        state.uninstall_response("netflix".into(), Err("timeout".into())),
        vec![Effect::Refresh]
    );
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::App("netflix".into()));
    let mut inventory = demo_inventory();
    inventory.apps.retain(|app| app.id != "netflix");
    state.set_inventory(inventory, None);
    assert!(!state.apps().iter().any(|app| app.id == "netflix"));
    assert_ne!(state.focus, Target::App("netflix".into()));
}

#[test]
fn remote_header_focus_normalizes_scroll_but_hover_does_not() {
    let mut state = ready();
    state.open(1);
    state.scroll = 100.;
    state.pointer_focus(Target::InputsMenu);
    assert_eq!(state.scroll, 100.);
    state.focus(Target::SettingsMenu, &controls(&state));
    assert_eq!(state.scroll, 0.);
}

#[test]
fn long_app_titles_do_not_reserve_caption_space() {
    let mut state = ready();
    state.open(1);
    let id = state.drawer_apps()[0].id.clone();
    state.inventory.apps.iter_mut().find(|app| app.id == id).unwrap().title = "A very long installed application title that needs more than two lines to remain fully readable".into();
    let targets = controls(&state);
    let title = targets
        .iter()
        .find(|c| c.target == Target::App(id.clone()))
        .unwrap();
    let next_id = state.apps()[6].id.clone();
    let next = targets
        .iter()
        .find(|c| c.target == Target::App(next_id.clone()))
        .unwrap();
    assert_eq!(title.rect.h, 154.4);
    assert!(next.rect.y > title.rect.y + title.rect.h);
}

#[test]
fn reduced_motion_disables_panel_wallpaper_and_notification_animation() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.focus = Target::Setting(1);
    state.activate();
    assert!(!state.animating());
    state.back();
    state.focus = Target::Background(6);
    state.activate();
    state.notify("Saved");
    assert!(!state.animating());
}

#[test]
fn pinning_a_hidden_app_restores_it() {
    let mut state = ready();
    manage_apps(&mut state);
    state.preferences.hidden.push("org.jellyfin.webos".into());
    state.focus = Target::App("org.jellyfin.webos".into());
    state.options();
    assert_eq!(state.focus, Target::OpenApp);
    state.focus = Target::Option(0);
    state.activate();
    assert!(state.preferences.hidden.is_empty());
    assert!(
        state
            .preferences
            .favorites(&state.inventory.apps)
            .contains(&"org.jellyfin.webos".into())
    );
    assert_eq!(state.focus, Target::App("org.jellyfin.webos".into()));
}

#[test]
fn weather_location_keyboard_back_and_sidebar_routes_restore_focus() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(crate::state::WIDGETS_SECTION);
    state.section = crate::state::WIDGETS_SECTION;
    state.activate();
    assert_eq!(state.focus, Target::WidgetAdd);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::WidgetCell(0));
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::WidgetCell(6));
    state.activate();
    assert_eq!(
        state.focus,
        Target::ConfigureWidget(crate::model::HomeWidget::Weather)
    );
    state.activate();
    assert_eq!(state.focus, Target::WeatherLocation);
    state.activate();
    assert_eq!(state.focus, Target::WeatherQuery);
    state.activate();
    state.text("Vienna");
    state.back();
    assert_eq!(state.focus, Target::WeatherSearch);
    assert_eq!(state.weather.query, "Vienna");
    assert_eq!(state.subpage, Some(crate::state::Subpage::WeatherLocation));
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::WeatherLocation);
    assert_eq!(state.subpage, Some(crate::state::Subpage::Weather));
    state.back();
    assert_eq!(state.focus, Target::WidgetCell(6));
    assert!(state.subpage.is_none());
    state.back();
    assert_eq!(state.focus, Target::Sidebar(crate::state::WIDGETS_SECTION));
}

#[test]
fn weather_units_save_without_replacing_celsius_cache_and_removal_keeps_city() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::ConfigureWidget(crate::model::HomeWidget::Weather);
    state.activate();
    let place = crate::weather::Location {
        name: "Vienna".into(),
        region: "Vienna".into(),
        country: "Austria".into(),
        latitude: 48.2085,
        longitude: 16.3721,
    };
    state.preferences.weather_location = Some(place.clone());
    state.weather.cache = Some(crate::weather::Cache {
        key: place.key(),
        updated_at: 1000,
        reading: crate::weather::Reading {
            temperature: 14.2,
            code: 2,
            is_day: true,
        },
    });
    state.focus = Target::WeatherTemperature;
    state.activate();
    assert_eq!(state.focus, Target::Choice(0));
    state.navigate(Direction::Down);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(
        state.preferences.temperature_unit,
        crate::weather::Unit::Fahrenheit
    );
    assert_eq!(
        state.weather.cache.as_ref().unwrap().reading.temperature,
        14.2
    );
    assert_eq!(state.focus, Target::WeatherTemperature);
    state.back();
    state.activate();
    state.focus = Target::RemoveWidget(crate::model::HomeWidget::Weather);
    state.activate();
    assert!(!state.preferences.show_weather);
    assert_eq!(state.preferences.weather_location, Some(place));
}

#[test]
fn home_weather_setup_returns_through_the_widgets_weather_parent() {
    use crate::state::{Subpage, WIDGETS_SECTION};
    let mut state = ready();
    state.focus = Target::WeatherConfigure;
    state.activate();
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.section, WIDGETS_SECTION);
    assert_eq!(state.subpage, Some(Subpage::WeatherLocation));
    assert!(state.text_input_active());
    state.back();
    state.back();
    assert_eq!(state.subpage, Some(Subpage::Weather));
    assert_eq!(state.focus, Target::WeatherLocation);
    state.back();
    assert!(state.subpage.is_none());
    assert_eq!(state.focus, Target::WidgetCell(6));
}

#[test]
fn removing_weather_location_clears_cache_and_cancels_pending_results() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::ConfigureWidget(crate::model::HomeWidget::Weather);
    state.activate();
    state.focus = Target::WeatherLocation;
    state.activate();
    state.focus = Target::WeatherClear;
    let effects = state.activate();
    assert_eq!(
        effects,
        vec![
            Effect::Save,
            Effect::Weather(crate::weather::Command::ClearCache)
        ]
    );
    assert!(state.weather.cache.is_none());
    assert!(state.preferences.weather_location.is_none());
    assert_eq!(state.focus, Target::WeatherSearch);
}

#[test]
fn language_selection_restores_its_parent_and_is_saved_with_preferences() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Setting(4);
    state.navigate(Direction::Right);
    assert_eq!(state.subpage, Some(crate::state::Subpage::Language));
    assert_eq!(
        state.focus,
        Target::Choice(crate::i18n::Language::En.index())
    );
    state.navigate(Direction::Up);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.language, crate::i18n::Language::De);
    assert_eq!(state.focus, Target::Setting(4));
    state.activate();
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::Setting(4));
}

#[test]
fn language_picker_round_trip_and_scroll_boundary_after_hungarian() {
    use crate::i18n::Language;
    let mut state = ready();
    state.preferences.language = Language::Zh;
    state.preferences.reduced_motion = true;
    state.open(2);
    state.focus = Target::Setting(4);
    state.activate();
    assert_eq!(state.focus, Target::Choice(Language::Zh.index()));
    for _ in Language::De.index()..Language::Zh.index() {
        state.navigate(Direction::Up);
    }
    assert_eq!(state.focus, Target::Choice(Language::De.index()));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.language, Language::De);

    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.focus = Target::Setting(4);
    state.activate();
    for _ in 0..7 {
        state.navigate(Direction::Down);
    }
    assert_eq!(state.focus, Target::Choice(Language::Pt.index()));
    assert_eq!(state.scroll, 0.);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Choice(Language::Sv.index()));
    assert!(state.scroll > 0.);
    let selected = controls(&state)
        .into_iter()
        .find(|control| control.target == state.focus)
        .unwrap();
    assert!(selected.rect.y + selected.rect.h <= 1032.1);
}

#[test]
fn remote_can_select_and_restore_every_language() {
    for (index, language) in crate::i18n::Language::ALL.into_iter().enumerate() {
        let mut state = ready();
        state.open(2);
        state.focus = Target::Setting(4);
        state.activate();
        for _ in 0..crate::i18n::Language::En.index() {
            state.navigate(Direction::Up);
        }
        for _ in 0..index {
            state.navigate(Direction::Down);
        }
        assert_eq!(state.focus, Target::Choice(index));
        let focused = controls(&state)
            .into_iter()
            .find(|control| control.target == state.focus)
            .unwrap();
        let viewport = state.content_viewport();
        assert!(focused.rect.y >= viewport.y);
        assert!(focused.rect.y + focused.rect.h <= viewport.y + viewport.h);
        assert_eq!(state.activate(), vec![Effect::Save]);
        assert_eq!(state.preferences.language, language);
        assert_eq!(state.focus, Target::Setting(4));

        let saved = serde_json::to_value(&state.preferences).unwrap();
        let mut restored = State::new(serde_json::from_value(saved).unwrap());
        restored.open(2);
        restored.focus = Target::Setting(4);
        restored.activate();
        assert_eq!(restored.preferences.language, language);
        assert_eq!(restored.focus, Target::Choice(index));
        restored.direction(Direction::Down, &controls(&restored));
        assert_eq!(
            restored.focus,
            Target::Choice((index + 1) % crate::i18n::Language::ALL.len())
        );
    }
}

#[test]
fn settings_order_and_language_sort() {
    use crate::i18n::Language;
    assert!(
        Language::ALL
            .windows(2)
            .all(|pair| pair[0].name().to_lowercase() < pair[1].name().to_lowercase())
    );
    for (index, language) in Language::ALL.into_iter().enumerate() {
        assert_eq!(language.index(), index);
    }
    let mut state = ready();
    state.open(2);
    let general = controls(&state);
    let language = general
        .iter()
        .find(|control| control.target == Target::Setting(4))
        .unwrap();
    let motion = general
        .iter()
        .find(|control| control.target == Target::Setting(2))
        .unwrap();
    assert!(language.rect.y < motion.rect.y);
}

#[test]
fn unsupported_language_preferences_recover_without_losing_other_choices() {
    let preferences: Preferences = serde_json::from_value(
        json!({"language":"unknown","favorites":["netflix"],"show_home_names":true}),
    )
    .unwrap();
    assert_eq!(preferences.language, crate::i18n::Language::En);
    assert!(
        serde_json::to_value(&preferences)
            .unwrap()
            .get("show_home_names")
            .is_none()
    );
    assert_eq!(preferences.favorites, Some(vec!["netflix".into()]));
}

#[test]
fn unrelated_app_ids_and_titles_keep_their_installed_artwork() {
    for (id, title) in [
        ("com.tvweb.dashboard", "Glasshouse"),
        ("com.example.ardent", "Notes"),
        ("com.example.3ard", "Notes"),
        ("com.example.ard3", "Notes"),
        ("com.example.plexus", "Notes"),
        ("com.example.media", "Standard dashboard"),
        ("com.example.media", "netflixer"),
        ("com.example.media", "preNetflix"),
        ("amazon.alexa.view", "Amazon Alexa"),
        ("com.example.spotify", "Spotify tools"),
        ("com.example.media", "Plex"),
        ("com.example.browser", "Web Browser"),
        ("com.example.livetv", "Live TV"),
    ] {
        let app = App::new(id, title);
        assert_eq!(
            app.brand, "generic",
            "An unrelated application must not be rebranded: {id} / {title}"
        );
    }
}

#[test]
fn curated_branding_does_not_use_title_words_or_partial_id_matches() {
    for (id, title) in [
        ("com.example.ard_more", "Notes"),
        ("com.example.more-ard", "Notes"),
        ("com.example.ARD", "Notes"),
        ("com.example.media", "ARD"),
        ("com.example.media", "(ARD)"),
        ("com.example.media", "ARD미디어테크"),
        ("com.example.media", "아에르데ARD"),
        ("com.example.media", "아에르데ARD미디어테크"),
        ("com.example.dashboard", "ARD"),
        ("com.example.media", "standard ardent ARD"),
    ] {
        let app = App::new(id, title);
        assert_eq!(
            app.brand, "generic",
            "Only an exact app ID may select curated artwork: {id} / {title}"
        );
    }
}

#[test]
fn known_app_ids_keep_their_artwork() {
    let apps = demo_inventory().apps;
    let expected = [
        ("com.webos.app.livetv", "live-tv"),
        ("netflix", "netflix"),
        ("youtube.leanback.v4", "youtube"),
        ("com.apple.appletv", "apple-tv"),
        ("com.disney.disneyplus-prod", "disney-plus"),
        ("amazon", "prime-video"),
        ("plex", "plex"),
        ("spotify-beehive", "spotify"),
        ("org.jellyfin.webos", "jellyfin"),
        ("org.xbmc.kodi", "kodi"),
        ("com.limelight.webos", "moonlight"),
        ("org.webosbrew.hbchannel", "homebrew"),
        ("com.webos.app.browser", "browser"),
        ("com.arte.tv", "arte"),
        ("de.zdf.app.zdfm3", "zdf"),
        ("ard.mediathek", "das-erste"),
    ];
    for (id, brand) in expected {
        let app = apps.iter().find(|app| app.id == id).unwrap();
        assert_eq!(app.brand, brand, "Known app {id} must retain its brand");
    }
}

#[test]
fn hdmi_plug_in_reports_the_cable_state_when_connected_only_means_present() {
    let inputs = normalize_inputs(&json!([
        {"id":"HDMI_1","label":"HDMI 1","port":1,"connected":true,"appId":"com.webos.app.hdmi1","hdmiPlugIn":false},
        {"id":"HDMI_2","label":"AVR-X1800H","port":2,"connected":true,"appId":"com.webos.app.hdmi2","hdmiPlugIn":true},
        {"id":"HDMI_3","label":"HDMI 3","port":3,"connected":true,"appId":"com.webos.app.hdmi3","hdmiPlugIn":false},
        {"id":"HDMI_4","label":"HDMI 4","port":4,"connected":true,"appId":"com.webos.app.hdmi4","hdmiPlugIn":false}
    ]))
    .unwrap();
    let connected: Vec<_> = inputs
        .iter()
        .map(|input| (input.id.as_str(), input.connected))
        .collect();
    assert_eq!(
        connected,
        [
            ("com.webos.app.hdmi1", Some(false)),
            ("com.webos.app.hdmi2", Some(true)),
            ("com.webos.app.hdmi3", Some(false)),
            ("com.webos.app.hdmi4", Some(false)),
        ]
    );
    assert_eq!(inputs[1].title, "AVR-X1800H");
    let preferences = Preferences::default();
    let visible: Vec<_> = inputs
        .iter()
        .filter(|input| preferences.input_visible(input))
        .map(|input| input.id.as_str())
        .collect();
    assert_eq!(visible, ["com.webos.app.hdmi2"]);
}

#[test]
fn inputs_without_hdmi_plug_in_keep_the_connected_report() {
    let inputs = normalize_inputs(&json!([
        {"appId":"com.webos.app.hdmi1","id":"HDMI_1","port":1,"connected":true},
        {"appId":"com.webos.app.hdmi2","id":"HDMI_2","port":2,"connected":false},
        {"appId":"com.webos.app.hdmi3","connected":true,"hdmiPlugIn":"yes"},
        {"appId":"com.webos.app.hdmi4"}
    ]))
    .unwrap();
    let connected: Vec<_> = inputs.iter().map(|input| input.connected).collect();
    assert_eq!(connected, [Some(true), Some(false), Some(true), None]);
}

#[test]
fn input_names_are_sanitized_and_old_preferences_load_without_them() {
    let old: Preferences = serde_json::from_value(json!({"background": "forest"})).unwrap();
    assert!(old.input_names.is_empty());
    let mut preferences: Preferences = serde_json::from_value(json!({
        "input_names": {
            "com.webos.app.hdmi1": "  Play\nStation\t5  ",
            "com.webos.app.hdmi2": "   ",
            "bad;id": "Ignored",
            "com.webos.app.hdmi3": "A".repeat(60),
        }
    }))
    .unwrap();
    preferences.sanitize();
    assert_eq!(
        preferences.input_names,
        BTreeMap::from([
            (
                "com.webos.app.hdmi1".to_string(),
                "PlayStation5".to_string()
            ),
            (
                "com.webos.app.hdmi3".to_string(),
                "A".repeat(crate::model::INPUT_NAME_LIMIT)
            ),
        ])
    );
    assert!(preferences.set_input_name("com.webos.app.hdmi2", " DENON "));
    assert!(!preferences.set_input_name("com.webos.app.hdmi2", "DENON"));
    assert_eq!(preferences.input_names["com.webos.app.hdmi2"], "DENON");
    assert!(preferences.set_input_name("com.webos.app.hdmi2", ""));
    assert!(!preferences.input_names.contains_key("com.webos.app.hdmi2"));
    assert!(!preferences.set_input_name("bad;id", "Name"));
}

#[test]
fn custom_input_names_keep_the_label_port_and_status_as_detail() {
    let mut preferences = Preferences::default();
    let input = Input {
        id: "com.webos.app.hdmi2".into(),
        title: "AVR-X1800H".into(),
        port: "HDMI 2".into(),
        connected: Some(true),
        signal: None,
    };
    let language = preferences.language;
    let status = |preferences: &Preferences| {
        view::input_status(&input, preferences.input_name(&input).is_some(), language)
    };
    assert_eq!(preferences.input_title(&input), "HDMI 2");
    assert_eq!(status(&preferences), "AVR-X1800H · Connected");
    preferences.set_input_name(&input.id, "DENON");
    assert_eq!(preferences.input_title(&input), "DENON");
    assert_eq!(status(&preferences), "AVR-X1800H · HDMI 2 · Connected");
    let plain = Input {
        title: "HDMI 2".into(),
        ..input.clone()
    };
    assert_eq!(
        view::input_status(&plain, true, language),
        "HDMI 2 · Connected"
    );
    assert_eq!(view::input_status(&plain, false, language), "Connected");
}

#[test]
fn remote_renames_and_resets_an_input_from_its_settings_page() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(crate::state::INPUTS_SECTION);
    state.activate();
    let id = "com.webos.app.hdmi2".to_string();
    state.focus = Target::InputMode(id.clone());
    state.activate();
    assert_eq!(state.focus, Target::Choice(2));
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::InputRename);
    assert!(!state.has_control(&Target::InputNameReset));
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::Keyboard)));
    state.text("DENONX");
    state.delete();
    assert_eq!(state.back(), vec![Effect::Save]);
    assert_eq!(state.focus, Target::InputRename);
    assert_eq!(state.preferences.input_names[&id], "DENON");
    assert_eq!(
        state.preferences.input_title(&state.inventory.inputs[1]),
        "DENON"
    );
    // Dismissing an empty keyboard keeps the saved name.
    state.activate();
    assert!(state.finish_text_input().is_empty());
    assert_eq!(state.preferences.input_names[&id], "DENON");
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::InputNameReset);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.input_names.is_empty());
    assert_eq!(state.focus, Target::InputRename);
    state.navigate(Direction::Up);
    assert_eq!(state.focus, Target::Choice(2));
    state.focus = Target::InputRename;
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::InputMode(id));
    assert_eq!(state.subpage, None);
}

#[test]
fn keyboard_done_saves_a_typed_input_name() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(crate::state::INPUTS_SECTION);
    state.activate();
    state.focus = Target::InputMode("com.webos.app.hdmi1".into());
    state.activate();
    state.focus = Target::InputRename;
    state.activate();
    state.text("PS5");
    state.focus = Target::Key(
        crate::state::KEYS
            .iter()
            .position(|k| *k == "Done")
            .unwrap(),
    );
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.input_names["com.webos.app.hdmi1"], "PS5");
    assert!(state.overlay.is_none());
}

#[test]
fn home_preload_launches_start_hidden() {
    for key in ["nid", "appId"] {
        for id in [crate::platform::HOME_ID, crate::platform::FULL_HOME_ID] {
            for mode in [
                "full",
                "semi-full",
                "partial",
                "minimal",
                "criu",
                "future-mode",
            ] {
                let mut options = crate::Options::default();
                options.apply_launch_metadata(&json!({
                    "@system_native_app": true,
                    (key): id,
                    "preload": mode,
                }));
                assert!(options.webos_home);
                assert_eq!(options.preload.as_deref(), Some(mode));
                assert!(options.start_hidden(), "{key}={id}, preload={mode}");
            }
        }
    }
}

#[test]
fn ordinary_home_launches_do_not_start_hidden() {
    for metadata in [
        json!({"nid": crate::platform::HOME_ID}),
        json!({"nid": crate::platform::HOME_ID, "preload": ""}),
        json!({"nid": crate::platform::HOME_ID, "preload": true}),
        json!({"nid": crate::platform::HOME_ID, "preload": null}),
        json!({"nid": crate::platform::HOME_ID, "preload": 1}),
    ] {
        let mut options = crate::Options::default();
        options.apply_launch_metadata(&metadata);
        assert!(options.webos_home);
        assert_eq!(options.preload, None);
        assert!(!options.start_hidden(), "{metadata}");
    }
}

#[test]
fn normal_app_preload_does_not_change_startup_visibility() {
    for metadata in [
        json!({"nid": crate::platform::APP_ID, "preload": "full"}),
        json!({"appId": crate::platform::APP_ID, "preload": "full"}),
        json!({"preload": "full"}),
        json!({}),
    ] {
        let mut options = crate::Options::default();
        options.apply_launch_metadata(&metadata);
        assert!(!options.webos_home);
        assert_eq!(options.preload, None);
        assert!(!options.start_hidden(), "{metadata}");
    }
}

#[test]
fn direct_lifecycle_registration_preserves_app_and_legacy_home_identities() {
    use crate::platform::{APP_ID, direct_lifecycle_id, home_id};
    // Home Chooser and tile launches are the installed app, regardless of root status.
    assert_eq!(direct_lifecycle_id(false, false), Some(APP_ID));
    assert_eq!(direct_lifecycle_id(false, true), Some(APP_ID));
    // Executable replacement keeps LG's identity; staged Home retains its existing fallback.
    assert_eq!(direct_lifecycle_id(true, true), Some(home_id()));
    assert_eq!(direct_lifecycle_id(true, false), None);
}

#[test]
fn home_lifecycle_replies_map_for_both_registration_versions() {
    use crate::platform::Lifecycle;
    // Lifecycle v2 (registerApp, in place of LG's Home executable) names it in "event".
    assert_eq!(
        Lifecycle::from_reply(&json!({"event": "relaunch", "reason": "hotKey"})),
        Some(Lifecycle::Relaunch)
    );
    assert_eq!(
        Lifecycle::from_reply(&json!({"event": "close"})),
        Some(Lifecycle::Close)
    );
    // Lifecycle v1 (registerNativeApp for a staged Home manifest on webOS 10/11) in "message".
    assert_eq!(
        Lifecycle::from_reply(&json!({
            "parameters": {"launchType": "homeKey", "activateType": "home"},
            "returnValue": true,
            "message": "relaunch"
        })),
        Some(Lifecycle::Relaunch)
    );
    assert_eq!(
        Lifecycle::from_reply(&json!({"returnValue": true, "message": "close"})),
        Some(Lifecycle::Close)
    );
    // Acknowledgements and keep-alive need no action.
    for reply in [
        json!({"returnValue": true, "message": "registered"}),
        json!({"event": "registered"}),
        json!({"event": "pause", "reason": "keepAlive"}),
        json!({"returnValue": false, "errorText": "refused"}),
    ] {
        assert_eq!(Lifecycle::from_reply(&reply), None, "{reply}");
    }
}

#[test]
fn home_lifecycle_fallback_retries_legacy_and_other_versions_but_not_current_failures() {
    use crate::platform::{disable_home_lifecycle, home_lifecycle_disabled};
    let directory = std::env::temp_dir().join(format!(
        "luma-lifecycle-fallback-test-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let marker = directory.join("no-lifecycle");
    assert!(!home_lifecycle_disabled(&marker, "3.6.2"));

    // A legacy empty marker no longer disables registration indefinitely.
    std::fs::write(&marker, b"").unwrap();
    assert!(!home_lifecycle_disabled(&marker, "3.6.2"));

    // A failed retry records this release. Repeated launches retain the safety fallback.
    disable_home_lifecycle(&marker, "3.6.2").unwrap();
    assert!(home_lifecycle_disabled(&marker, "3.6.2"));
    assert!(home_lifecycle_disabled(&marker, "3.6.2"));

    // Upgrades (and switching releases) retry; merely reading does not erase the marker.
    assert!(!home_lifecycle_disabled(&marker, "3.6.3"));
    assert!(!home_lifecycle_disabled(&marker, "3.6.1"));
    assert!(home_lifecycle_disabled(&marker, "3.6.2"));
    disable_home_lifecycle(&marker, "3.6.3").unwrap();
    assert!(home_lifecycle_disabled(&marker, "3.6.3"));

    // Malformed, unknown and unreadable markers fail safe instead of retrying endlessly.
    for contents in ["broken", "{}", r#"{"version":null}"#, r#"{"version":""}"#] {
        std::fs::write(&marker, contents).unwrap();
        assert!(home_lifecycle_disabled(&marker, "3.6.3"), "{contents}");
    }
    assert!(home_lifecycle_disabled(&directory, "3.6.3"));
    assert!(disable_home_lifecycle(&directory, "3.6.3").is_err());
    std::fs::remove_file(marker).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
fn foreground_check_needs_focus_after_a_relaunch_from_the_background() {
    use crate::platform::ForegroundCheck;
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let late = start + ForegroundCheck::TIMEOUT;

    // Relaunch while hidden, then only Shown (SDL emits it for SDL_ShowWindow itself): fails.
    let mut check = ForegroundCheck::default();
    check.relaunched(start, false);
    assert!(!check.failed(start + Duration::from_secs(1)));
    assert!(check.failed(late));
    // Reported once.
    assert!(!check.failed(late + Duration::from_secs(1)));

    // FocusGained or a remote key in time: no failure.
    let mut check = ForegroundCheck::default();
    check.relaunched(start, false);
    check.confirmed();
    assert!(!check.failed(late));

    // Already focused and visible (Home pressed on Home): nothing to check.
    let mut check = ForegroundCheck::default();
    check.relaunched(start, true);
    assert!(!check.failed(late));

    // A later relaunch from the background is checked again.
    check.relaunched(late, false);
    assert!(check.failed(late + ForegroundCheck::TIMEOUT));
}

#[test]
fn prewarm_waits_until_idle() {
    let mut state = ready();
    let mut jobs = vec![Page::Settings, Page::Apps];
    state.dirty = false;
    assert_eq!(crate::next_prewarm(&mut jobs, &state, false), None);
    assert_eq!(
        crate::next_prewarm(&mut jobs, &state, true),
        Some(Page::Apps)
    );
    assert_eq!(
        crate::next_prewarm(&mut jobs, &state, true),
        Some(Page::Settings)
    );
    assert_eq!(crate::next_prewarm(&mut jobs, &state, true), None);
}

#[test]
fn failed_first_inventory_keeps_loading_until_retries_are_used_up() {
    let mut state = State::new(Preferences::default());
    state.loading = true;
    for attempt in 1..=crate::state::INVENTORY_RETRIES {
        assert_eq!(
            state.inventory_failed("The TV service timed out".into()),
            Some(crate::state::INVENTORY_RETRY_DELAY)
        );
        assert_eq!(state.inventory_failures, attempt);
        assert!(state.loading && state.error.is_none());
    }
    assert_eq!(
        state.inventory_failed("The TV service timed out".into()),
        None
    );
    assert!(!state.loading);
    assert_eq!(state.error.as_deref(), Some("The TV service timed out"));
    assert_eq!(state.first_content(), Target::Retry);
    // Retry by hand starts a fresh round of automatic retries.
    assert_eq!(state.inventory_failures, 0);
}

#[test]
fn inventory_success_resets_failures_and_later_failures_show_at_once() {
    let mut state = State::new(Preferences::default());
    state.loading = true;
    assert!(state.inventory_failed("timeout".into()).is_some());
    state.set_inventory(demo_inventory(), None);
    assert_eq!(state.inventory_failures, 0);
    state.loading = true;
    // Apps are on screen already: a failed refresh is reported, not retried behind them.
    assert_eq!(state.inventory_failed("timeout".into()), None);
    assert!(!state.loading && state.error.is_some());
    assert!(!state.inventory.apps.is_empty());
}

#[test]
fn tile_urls_need_a_host_the_request_client_accepts() {
    use crate::model::valid_tile_url;
    for url in [
        "http://homeassistant.local:8123/api/webhook/lamp",
        "http://ha/api/webhook/lamp",
        "http://my_nas.lan/hook",
        "https://example.com",
        "HTTPS://example.com/",
        "http://192.168.188.10:8123/api/webhook/lamp?on=1",
        "http://[::1]:8123/api/webhook/lamp",
        "http://[fd00::10]/hook",
        "http://user:secret@ha.local/hook",
        "http://ha.local:65535/",
    ] {
        assert!(valid_tile_url(url), "{url} should be valid");
    }
    for url in [
        "http://",
        "http:///",
        "http:////api",
        "http://:8123/foo",
        "http://user@/foo",
        "http://ha.local:/foo",
        "http://ha.local:0/foo",
        "http://ha.local:65536/foo",
        "http://ha.local:80a/foo",
        "http://ha.local:+80/foo",
        "http://ha.local:80:81/foo",
        "http://ha..local/foo",
        "http://-ha.local/foo",
        "http://ha%2elocal/foo",
        "http://999.1.1.1/foo",
        "http://192.168.1/foo",
        "http://[::1/foo",
        "http://[not-ip]/foo",
        "http://::1/foo",
        "http://ha.local/a b",
        "ftp://ha.local/foo",
    ] {
        assert!(!valid_tile_url(url), "{url} should be invalid");
    }
}

#[test]
fn custom_tiles_are_sanitized_and_get_stable_unique_ids() {
    use crate::model::{TileMethod, new_tile_id, valid_app_id};
    let mut preferences: Preferences = serde_json::from_value(json!({
        "endpoints": [
            {"id": "custom.lamp", "title": "  Lamp ", "url": " http://ha.local/api/webhook/a "},
            {"id": "custom.lamp", "title": "Duplicate", "url": "http://ha.local/b"},
            {"id": "custom.get", "title": "Get", "url": "HTTPS://ha.local/c", "method": "GET", "icon": "netflix"},
            {"id": "netflix", "title": "Not custom", "url": "http://ha.local/d"},
            {"id": "custom.ftp", "title": "FTP", "url": "ftp://ha.local/e"},
            {"id": "custom.space", "title": "Space", "url": "http://ha local/f"},
            {"id": "custom.bare", "title": "Bare", "url": "http://"},
            {"id": "custom.blank", "title": "  ", "url": "http://ha.local/g"}
        ]
    }))
    .unwrap();
    preferences.sanitize();
    let tiles: Vec<_> = preferences
        .custom_tiles
        .iter()
        .map(|tile| {
            (
                tile.id.as_str(),
                tile.title.as_str(),
                tile.url.as_str(),
                tile.method,
            )
        })
        .collect();
    assert_eq!(
        tiles,
        [
            (
                "custom.lamp",
                "Lamp",
                "http://ha.local/api/webhook/a",
                TileMethod::Post
            ),
            ("custom.get", "Get", "HTTPS://ha.local/c", TileMethod::Get),
        ]
    );
    // Only interface icons from the list are kept.
    assert!(preferences.custom_tiles[1].icon.is_empty());
    assert_eq!(preferences.custom_tiles[1].icon(), "weather-moon");
    assert_eq!(
        new_tile_id(&preferences.custom_tiles, "Lamp"),
        "custom.lamp-2"
    );
    assert_eq!(
        new_tile_id(&preferences.custom_tiles, "Licht Küche!"),
        "custom.licht-k-che"
    );
    assert_eq!(new_tile_id(&preferences.custom_tiles, "灯"), "custom.tile");
    assert!(valid_app_id(&new_tile_id(
        &preferences.custom_tiles,
        &"x".repeat(200)
    )));
}

#[test]
fn endpoint_settings_offer_qr_editing_and_a_test_remove_popup() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.section = crate::state::WIDGETS_SECTION;
    let tile = crate::model::CustomTile {
        id: "custom.lamp".into(),
        title: "Lamp".into(),
        url: "http://127.0.0.1:9/hook".into(),
        ..Default::default()
    };
    assert_eq!(state.replace_tiles(vec![tile.clone()]), vec![Effect::Save]);
    let cell = state
        .preferences
        .widget_position(crate::model::HomeWidget::Shortcut(0))
        .cell();
    state.focus = Target::WidgetCell(cell);
    state.activate();
    state.activate();
    assert!(state.has_control(&Target::TileEditor));
    state.focus = Target::TileEditor;
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Tile(tile.id.clone()));
    state.activate();
    assert_eq!(state.focus, Target::TileTest(tile.id.clone()));
    let popup = scene(&state);
    assert!(popup.modal.is_some());
    assert_eq!(
        popup
            .controls
            .iter()
            .map(|control| control.target.clone())
            .collect::<Vec<_>>(),
        vec![
            Target::TileTest(tile.id.clone()),
            Target::TileRemove(tile.id.clone())
        ]
    );
    assert!(
        matches!(state.activate().as_slice(), [Effect::FireWebhook(sent)] if sent.id == tile.id)
    );
    state.back();
    assert_eq!(state.focus, Target::Tile(tile.id.clone()));
    state.activate();
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::TileRemove(tile.id.clone()));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.custom_tiles.is_empty());
    assert!(
        !state
            .preferences
            .favorites(&state.inventory.apps)
            .contains(&tile.id)
    );
    assert!(!state.inventory.apps.iter().any(|app| app.id == tile.id));
    assert_eq!(state.subpage, None);
    assert_eq!(state.focus, Target::WidgetCell(cell));
}

#[test]
fn widgets_group_existing_settings_and_restore_each_parent_without_changing_preferences() {
    use crate::state::{SECTION_COUNT, WIDGETS_SECTION};
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.preferences.show_weather = false;
    state.preferences.weather_location = Some(crate::weather::Location {
        name: "Vienna".into(),
        region: "Vienna".into(),
        country: "Austria".into(),
        latitude: 48.2085,
        longitude: 16.3721,
    });
    state.replace_tiles(vec![crate::model::CustomTile {
        id: "custom.lamp".into(),
        title: "Lamp".into(),
        url: "http://127.0.0.1:9/hook".into(),
        icon: "power".into(),
        ..Default::default()
    }]);
    let saved = serde_json::to_value(&state.preferences).unwrap();
    state.open(2);
    assert_eq!(SECTION_COUNT, 9);
    assert!(
        !controls(&state)
            .iter()
            .any(|control| control.target == Target::Setting(6))
    );
    for _ in 0..6 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::Sidebar(WIDGETS_SECTION));
    state.navigate(Direction::Right);
    assert_eq!(state.focus, Target::WidgetAdd);
    assert!(!state.has_control(&Target::TileEditor));
    state.navigate(Direction::Left);
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::Sidebar(WIDGETS_SECTION));
    assert_eq!(serde_json::to_value(&state.preferences).unwrap(), saved);
    state.inventory.inputs.clear();
    state.focus = Target::Sidebar(crate::state::INPUTS_SECTION);
    state.activate();
    assert_eq!(state.subpage, None);
    assert_eq!(state.focus, Target::Setting(3));
    assert_eq!(state.activate(), vec![Effect::Reload]);
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::Sidebar(crate::state::INPUTS_SECTION));
}

#[test]
fn companion_removal_closes_the_deleted_endpoint_editor() {
    let mut state = ready();
    let tile = crate::model::CustomTile {
        id: "custom.lamp".into(),
        title: "Lamp".into(),
        url: "http://127.0.0.1:9/hook".into(),
        ..Default::default()
    };
    state.replace_tiles(vec![tile.clone()]);
    state.open(2);
    state.section = crate::state::WIDGETS_SECTION;
    let cell = state
        .preferences
        .widget_position(crate::model::HomeWidget::Shortcut(0))
        .cell();
    state.focus = Target::WidgetCell(cell);
    state.activate();
    state.activate();
    assert!(state.has_control(&Target::TileEditor));
    state.focus = Target::TileEditor;
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::TileEditor)));
    state.replace_tiles(vec![]);
    assert!(state.overlay.is_none());
    assert_eq!(state.subpage, None);
    assert_eq!(state.focus, Target::WidgetCell(cell));
}

#[test]
fn widgets_are_localized_without_legacy_sidebar_entries() {
    use crate::state::WIDGETS_SECTION;
    for language in crate::i18n::Language::ALL {
        let mut state = ready();
        state.preferences.language = language;
        state.open(2);
        state.pointer_focus(Target::Sidebar(WIDGETS_SECTION));
        let page = scene(&state);
        assert_eq!(
            page.controls
                .iter()
                .filter(|c| matches!(c.target, Target::Sidebar(_)))
                .count(),
            crate::state::SECTION_COUNT
        );
        assert!(!page.draw.iter().any(|draw| matches!(draw, crate::renderer::Draw::Text(label,..) if label == language.t("shortcuts"))));
        for key in ["widgets", "weather", "addWidget", "inputs", "greeting"] {
            assert!(page.draw.iter().any(|draw| matches!(draw, crate::renderer::Draw::Text(label, ..) if label == language.t(key))), "{key}/{language:?}");
        }
        state.pointer_focus(Target::Sidebar(0));
        assert!(!scene(&state).draw.iter().any(|draw| matches!(draw, crate::renderer::Draw::Text(label, ..) if label == language.t("greeting"))));
    }
}

#[test]
fn endpoint_editor_pointer_focus_preserves_control_positions() {
    let mut state = ready();
    state.replace_tiles(
        (0..20)
            .map(|index| crate::model::CustomTile {
                id: format!("custom.tile-{index}"),
                title: format!("Tile {index}"),
                url: "http://127.0.0.1:9/hook".into(),
                ..Default::default()
            })
            .collect(),
    );
    state.open(2);
    state.section = crate::state::WIDGETS_SECTION;
    let cell = state
        .preferences
        .widget_position(crate::model::HomeWidget::Shortcut(0))
        .cell();
    state.focus = Target::WidgetCell(cell);
    state.activate();
    state.activate();
    assert!(state.has_control(&Target::TileEditor));
    state.focus = Target::TileEditor;
    let before: Vec<_> = controls(&state)
        .iter()
        .map(|c| (c.target.clone(), c.rect.y))
        .collect();
    let scroll = state.scroll;
    let target = controls(&state)
        .into_iter()
        .find(|c| matches!(c.target, Target::Tile(_)) && c.rect.y > state.content_viewport().y)
        .unwrap();
    state.pointer_focus(target.target);
    assert_eq!(state.scroll, scroll);
    assert_eq!(
        before,
        controls(&state)
            .iter()
            .map(|c| (c.target.clone(), c.rect.y))
            .collect::<Vec<_>>()
    );
}

#[test]
fn settings_lists_keep_bottom_padding_for_remote_and_wheel_scrolling() {
    use crate::state::{SETTINGS_LIST_BOTTOM_PADDING, Subpage};
    for backgrounds in [false, true] {
        let mut state = ready();
        state.preferences.reduced_motion = true;
        state.open(2);
        if backgrounds {
            state.set_wallpapers(
                (1..=16)
                    .map(|index| crate::wallpapers::Wallpaper {
                        id: format!("custom-{index:032x}"),
                        directory: std::path::PathBuf::from(".build/padding-fixture"),
                        has_original: true,
                        has_subtle: false,
                    })
                    .collect(),
            );
        }
        state.section = if backgrounds { 1 } else { 0 };
        state.subpage = if backgrounds {
            None
        } else {
            Some(Subpage::Language)
        };
        let last = if backgrounds {
            Target::Background(state.background_count() - 1)
        } else {
            Target::Choice(crate::i18n::Language::ALL.len() - 1)
        };
        state.focus = last.clone();
        state.reveal_focus(&controls(&state));
        let bottom =
            state.content_viewport().y + state.content_viewport().h - SETTINGS_LIST_BOTTOM_PADDING;
        let rect = controls(&state)
            .into_iter()
            .find(|c| c.target == last)
            .unwrap()
            .rect;
        assert!(rect.y + rect.h <= bottom + 0.01);
        state.wheel_scroll(&controls(&state), Some((1000., 600.)), 0., -1000.);
        let rect = controls(&state)
            .into_iter()
            .find(|c| c.target == last)
            .unwrap()
            .rect;
        assert!((rect.y + rect.h - bottom).abs() < 0.01);
    }
}

#[test]
fn language_list_scrolls_under_fixed_ui_without_clipping_or_fades() {
    use crate::{renderer::Draw, state::Subpage};
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.subpage = Some(Subpage::Language);
    state.scroll = 180.;
    let rendered = scene(&state);
    assert!(
        !rendered
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Clip(Some(_)) | Draw::EdgeFade(Some(_))))
    );
    let first = rendered.require_control(&Target::Choice(0));
    assert!(first.rect.y < state.content_viewport().y);
    let last_language = rendered
        .draw
        .iter()
        .rposition(|draw| {
            matches!(draw,
                Draw::Text(label, ..) if label == crate::i18n::Language::ALL.last().unwrap().name()
            )
        })
        .unwrap();
    for key in ["interface", "apps"] {
        let label = state.preferences.language.t(key);
        let fixed = rendered
            .draw
            .iter()
            .position(|draw| {
                matches!(draw,
                    Draw::Text(text, ..) if text == label
                )
            })
            .unwrap();
        assert!(fixed > last_language);
    }
    let nav = rendered.require_control(&Target::SettingsMenu);
    let (x, y) = nav.rect.center();
    assert_eq!(
        state.hit_test(&rendered.controls, x, y),
        Some(Target::SettingsMenu)
    );
}

#[test]
fn drawer_grid_is_clipped_below_the_fixed_dock() {
    use crate::renderer::Draw;
    let mut state = ready();
    state.open(1);
    state.drawer_visibility = 1.;
    state.scroll = 400.;
    let rendered = scene(&state);
    assert!(
        rendered.draw.iter().any(
            |draw| matches!(draw, Draw::Clip(Some(rect)) if rect.y == state.apps_viewport().y)
        )
    );
    let nav = rendered.require_control(&Target::SettingsMenu);
    let (x, y) = nav.rect.center();
    assert_eq!(
        state.hit_test(&rendered.controls, x, y),
        Some(Target::SettingsMenu)
    );
}

#[test]
fn pinned_dock_stays_fixed_above_scrolling_cards_and_keeps_pointer_priority() {
    let mut state = ready();
    state.open(1);
    state.drawer_visibility = 1.;
    let before = controls(&state);
    state.scroll = 200.;
    let rendered = scene(&state);
    for control in before
        .iter()
        .filter(|control| matches!(control.target, Target::InputsMenu | Target::SettingsMenu))
    {
        let fixed = rendered.require_control(&control.target);
        assert_eq!(fixed.rect.y, control.rect.y);
        assert!(!fixed.scrollable);
        let (x, y) = fixed.rect.center();
        assert_eq!(
            state.hit_test(&rendered.controls, x, y),
            Some(fixed.target.clone())
        );
    }
    let pinned = rendered
        .controls
        .iter()
        .find(|control| matches!(control.target, Target::DockApp(_)))
        .unwrap();
    let (x, y) = pinned.rect.center();
    assert_eq!(
        state.hit_test(&rendered.controls, x, y),
        Some(pinned.target.clone())
    );
    let first = before
        .iter()
        .find(|control| matches!(control.target, Target::App(_)))
        .unwrap();
    let scrolled = rendered.require_control(&first.target);
    assert_eq!(first.rect.y - scrolled.rect.y, state.scroll);
    state.focus = first.target.clone();
    state.reveal_focus(&rendered.controls);
    let revealed = controls(&state)
        .into_iter()
        .find(|control| control.target == first.target)
        .unwrap();
    assert!(revealed.rect.y >= state.apps_viewport().y);
}

#[test]
fn clock_stays_readable_with_combined_greeting_and_no_input_descriptions() {
    use crate::renderer::Draw;
    for language in crate::i18n::Language::ALL {
        let mut state = ready();
        state.preferences.language = language;
        let rendered = scene(&state);
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let label = language.clock(now, state.hour_24_clock(), state.preferences.show_seconds);
        assert!(rendered.draw.iter().any(|draw| matches!(draw,
            Draw::Text(text, rect, style, ..) if text == &label && style.size == 24. && rect.h >= 24.
        )));
        let input = &state.inventory.inputs[0];
        let description = view::input_status(
            input,
            state.preferences.input_name(input).is_some(),
            language,
        );
        assert!(!rendered.draw.iter().any(|draw| matches!(draw,
            Draw::Text(text, ..) if text == &description
        )));
        assert!(
            rendered
                .draw
                .iter()
                .any(|draw| matches!(draw,Draw::Text(text,..) if text==&language.date(now)))
        );
    }
}

#[test]
fn clock_menu_is_aligned_top_right() {
    let rendered = scene(&ready());
    let button = rendered.require_control(&Target::SettingsMenu);
    assert_eq!(button.rect.y, 48.);
    assert_eq!(button.rect.h, 64.);
    assert!(button.rect.w > 48. && button.rect.w < 220.);
    assert_eq!(button.rect.x + button.rect.w, 1836.);
    let (x, y) = button.rect.center();
    assert_eq!(
        ready().hit_test(&rendered.controls, x, y),
        Some(Target::SettingsMenu)
    );
}

#[test]
fn greeting_removal_persists_and_hides_the_combined_widget() {
    use crate::{model::HomeWidget, renderer::Draw};
    let legacy: Preferences = serde_json::from_str(r#"{"greeting_name":"Ana"}"#).unwrap();
    assert!(legacy.show_greeting);
    let mut state = ready();
    state.preferences = legacy;
    state.open(2);
    state.section = crate::state::WIDGETS_SECTION;
    state.focus = Target::WidgetCell(0);
    state.activate();
    state.focus = Target::RemoveWidget(HomeWidget::Greeting);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.show_greeting);
    let saved = serde_json::to_string(&state.preferences).unwrap();
    let restored: Preferences = serde_json::from_str(&saved).unwrap();
    assert!(!restored.show_greeting);
    assert_eq!(state.focus, Target::WidgetCell(0));
    state.open(0);
    let hidden = scene(&state);
    let language = state.preferences.language;
    let now = time::OffsetDateTime::UNIX_EPOCH;
    let greeting = language.greeting(now.hour(), &state.preferences.greeting_name);
    assert!(
        !hidden
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Text(label, ..) if label == &greeting))
    );
    assert!(
        !hidden
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Text(label, ..) if label == &language.date(now)))
    );
    state.open(2);
    state.section = crate::state::WIDGETS_SECTION;
    state.focus = Target::WidgetCell(0);
    state.activate();
    assert_eq!(state.focus, Target::AddWidget(HomeWidget::Greeting));
    state.activate();
    state.focus = Target::Choice(0);
    state.activate();
    assert!(state.preferences.show_greeting);
    state.open(0);
    assert!(
        scene(&state)
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Text(label, ..) if label == &greeting))
    );
}

#[test]
fn greeting_date_settings_persist_and_restore_parent_focus() {
    use crate::{model::DateFormat, state::Subpage};
    let legacy: Preferences = serde_json::from_str("{}").unwrap();
    assert!(legacy.show_date);
    assert_eq!(legacy.date_format, DateFormat::Localized);
    let mut state = ready();
    state.open(2);
    state.focus = Target::ConfigureWidget(crate::model::HomeWidget::Greeting);
    state.activate();
    assert_eq!(state.subpage, Some(Subpage::Greeting));
    assert_eq!(state.focus, Target::DateToggle);
    let before = controls(&state);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.show_date);
    let after = controls(&state);
    for (a, b) in before.iter().zip(&after) {
        assert_eq!(a.target, b.target);
        assert_eq!((a.rect.x, a.rect.y), (b.rect.x, b.rect.y));
    }
    state.direction(Direction::Down, &after);
    assert_eq!(state.focus, Target::DateFormat);
    state.navigate(Direction::Right);
    assert_eq!(state.subpage, Some(Subpage::DateFormat));
    assert_eq!(state.focus, Target::Choice(0));
    for index in 1..4 {
        state.navigate(Direction::Down);
        assert_eq!(state.focus, Target::Choice(index));
    }
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::Choice(0));
    for _ in 0..3 {
        state.navigate(Direction::Down);
    }
    assert_eq!(state.focus, Target::Choice(3));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.date_format, DateFormat::YearMonthDay);
    assert_eq!(state.subpage, Some(Subpage::Greeting));
    assert_eq!(state.focus, Target::DateFormat);
    state.activate();
    assert_eq!(state.focus, Target::Choice(3));
    state.back();
    assert_eq!(state.focus, Target::DateFormat);
    state.back();
    assert_eq!(state.focus, Target::WidgetCell(0));
    let saved: Preferences =
        serde_json::from_str(&serde_json::to_string(&state.preferences).unwrap()).unwrap();
    assert!(!saved.show_date);
    assert_eq!(saved.date_format, DateFormat::YearMonthDay);
    state.open(0);
    let date = saved
        .date_format
        .format(saved.language, time::OffsetDateTime::UNIX_EPOCH);
    assert!(
        !scene(&state)
            .draw
            .iter()
            .any(|draw| matches!(draw, crate::renderer::Draw::Text(label, ..) if label == &date))
    );
}

#[test]
fn date_formats_preserve_localized_default_and_pad_numeric_dates() {
    use crate::{i18n::Language, model::DateFormat};
    let now = time::Date::from_calendar_date(2026, time::Month::February, 3)
        .unwrap()
        .midnight()
        .assume_utc();
    for language in Language::ALL {
        assert_eq!(
            DateFormat::Localized.format(language, now),
            language.date(now)
        );
        assert_eq!(DateFormat::DayMonthYear.format(language, now), "03.02.2026");
        assert_eq!(DateFormat::MonthDayYear.format(language, now), "02/03/2026");
        assert_eq!(DateFormat::YearMonthDay.format(language, now), "2026-02-03");
        for key in ["date", "dateFormat", "dateLocalized"] {
            assert_ne!(language.t(key), key);
        }
    }
}

#[test]
fn update_card_shows_both_versions_and_explicitly_starts_installation() {
    use crate::{i18n::Language, renderer::Draw};
    for language in Language::ALL {
        let mut state = ready();
        state.preferences.language = language;
        state.open(2);
        state.section = crate::state::SYSTEM_SECTION;
        assert!(!state.has_control(&Target::InstallUpdate));
        state.available_update = Some("3.99.0".into());
        let rendered = ltr_scene(&state);
        for label in [
            language.t("updateAvailable").to_owned(),
            language.format("installUpdate", &[("version", "3.99.0")]),
            language.format(
                "updateVersions",
                &[("current", "test"), ("latest", "3.99.0")],
            ),
        ] {
            assert!(
                rendered
                    .draw
                    .iter()
                    .any(|draw| matches!(draw, Draw::Text(text, ..) if text == &label))
            );
        }
        state.focus = Target::Sidebar(crate::state::SYSTEM_SECTION);
        state.direction(inward(&state), &rendered.controls);
        assert_eq!(state.focus, Target::InstallUpdate);
        assert_eq!(
            state.activate(),
            vec![Effect::UpdateDownload("3.99.0".into())]
        );
        let button = rendered.require_control(&Target::InstallUpdate);
        let (x, y) = button.rect.center();
        assert_eq!(
            state.hit_test(&rendered.controls, x, y),
            Some(Target::InstallUpdate)
        );
        state.direction(Direction::Down, &rendered.controls);
        assert_eq!(state.focus, Target::WhatsNew);
        state.direction(Direction::Down, &rendered.controls);
        assert_eq!(state.focus, Target::WhatsNewAutomatic);
        state.direction(Direction::Down, &rendered.controls);
        assert_eq!(state.focus, Target::Setting(7)); // Text rendering precedes maintenance actions.
        state.direction(Direction::Down, &rendered.controls);
        assert_eq!(state.focus, Target::Setting(3)); // Refresh apps & inputs.
        state.focus = Target::InstallUpdate;
        let outward = if state.layout_rtl() {
            Direction::Right
        } else {
            Direction::Left
        };
        state.direction(outward, &rendered.controls);
        assert_eq!(state.focus, Target::Sidebar(crate::state::SYSTEM_SECTION));
    }
}

#[test]
fn update_notifications_default_on_and_persist_paired_edits() {
    let mut state = ready();
    state.preferences = serde_json::from_value(json!({})).unwrap();
    let mut settings = crate::web_settings::Settings::of(&state.preferences);
    assert_eq!(settings.update_notifications, Some(true));
    settings.update_notifications = Some(false);
    assert_eq!(state.apply_web_settings(settings), [Effect::Save]);
    let saved = serde_json::to_value(&state.preferences).unwrap();
    let loaded: Preferences = serde_json::from_value(saved).unwrap();
    assert!(!loaded.update_notifications);
    assert!(loaded.show_whats_new);
}

#[test]
fn update_notifications_can_be_muted_without_hiding_updates() {
    for language in crate::i18n::Language::ALL {
        let mut state = ready();
        state.preferences.language = language;
        state.open(2);
        state.section = crate::state::SYSTEM_SECTION;
        state.focus = Target::CheckUpdates;
        let rendered = scene(&state);
        state.direction(inward(&state), &rendered.controls);
        assert_eq!(state.focus, Target::UpdateNotifications);
        let (x, y) = rendered.require_control(&state.focus).rect.center();
        assert_eq!(
            state.hit_test(&rendered.controls, x, y),
            Some(Target::UpdateNotifications)
        );
        assert_eq!(state.activate(), vec![Effect::Save]);
        assert!(!state.preferences.update_notifications);
        state.notice = None;
        state.update_response(Ok(Some("9.0.0".into())));
        assert!(state.notice.is_none());
        assert_eq!(state.update_target(), Target::InstallUpdate);
        assert_eq!(state.focus, Target::UpdateNotifications);
        state.activate();
        state.update_response(Ok(Some("9.0.1".into())));
        assert_eq!(
            state.notice.as_ref().unwrap().0,
            language.t("updateAvailable")
        );
        let rendered = scene(&state);
        state.direction(Direction::Down, &rendered.controls);
        assert_eq!(state.focus, Target::WhatsNew);
    }
}

#[test]
fn update_card_keeps_status_surface_and_separate_actions() {
    use crate::renderer::Draw;
    for available in [false, true] {
        for focused in [false, true] {
            let mut state = ready();
            state.open(2);
            state.section = crate::state::SYSTEM_SECTION;
            state.available_update = available.then(|| "9.0.0".into());
            let target = if available {
                Target::InstallUpdate
            } else {
                Target::CheckUpdates
            };
            state.focus = if focused {
                target.clone()
            } else {
                Target::Sidebar(crate::state::SYSTEM_SECTION)
            };
            let rendered = scene(&state);
            let control = rendered.require_control(&target);
            let bell = rendered.require_control(&Target::UpdateNotifications).rect;
            let card = crate::state::Rect::settings_row(164.8, 220.);
            assert_eq!(
                (control.rect.x, control.rect.y, control.rect.h),
                (card.x + 24., card.y + 132., 64.)
            );
            assert_eq!(control.rect.x + control.rect.w + 16., bell.x);
            assert_eq!(bell.x + bell.w, card.x + card.w - 24.);
            assert!(bell.w < 320.);
            let replay = rendered.require_control(&Target::WhatsNew).rect;
            let automatic = rendered.require_control(&Target::WhatsNewAutomatic).rect;
            assert!(replay.y > card.y + card.h);
            assert!(automatic.y > replay.y + replay.h);
            let surfaces: Vec<_> = rendered
                .draw
                .iter()
                .filter_map(|draw| match draw {
                    Draw::Glass(rect, _, color) | Draw::Shape(rect, _, 0., color)
                        if card.contains(rect.x, rect.y) =>
                    {
                        Some((rect, color))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                surfaces.len(),
                3,
                "the status card and both actions retain separate surfaces"
            );
            assert_eq!(surfaces[0].0.h, 220.);
            assert_eq!(surfaces[0].1[3], 0.96);
            assert_eq!(surfaces[1].0.h, control.rect.h);
            assert_eq!(surfaces[1].1[3], if focused { 1. } else { 0.96 });
            for (x, y) in [
                (card.x + 10., card.y + 10.),
                card.center(),
                (card.x + card.w - 10., card.y + card.h - 10.),
            ] {
                assert_eq!(state.hit_test(&rendered.controls, x, y), None);
            }
            let (x, y) = control.rect.center();
            assert_eq!(state.hit_test(&rendered.controls, x, y), Some(target));
        }
    }
}

#[test]
fn v4_upgrade_defaults_to_close_and_requires_explicit_confirmation() {
    use crate::{i18n::Language, renderer::Draw, update::InstallStatus};
    for language in Language::ALL {
        let mut state = ready();
        state.preferences.language = language;
        state.open(2);
        state.section = crate::state::SYSTEM_SECTION;
        state.available_update = Some("4.0.0".into());
        state.focus = Target::InstallUpdate;
        assert!(state.activate().is_empty());
        assert_eq!(state.update, InstallStatus::Idle);
        assert_eq!(state.focus, Target::CloseDialog);
        let modal = scene(&state);
        assert!(modal.modal.is_some());
        assert_eq!(modal.controls.len(), 2);
        assert_eq!(modal.controls[0].target, Target::CloseDialog);
        assert_eq!(modal.controls[1].target, Target::ConfirmUpdate);
        for direction in [
            Direction::Up,
            Direction::Left,
            Direction::Down,
            Direction::Right,
        ] {
            state.direction(direction, &modal.controls);
            assert!(matches!(
                state.focus,
                Target::CloseDialog | Target::ConfirmUpdate
            ));
        }
        state.focus = Target::CloseDialog;
        for key in [
            "homeChooserUpgradeDefault",
            "homeChooserUpgradeDisable",
            "homeChooserUpgradeInstall",
            "homeChooserUpgradeSelect",
        ] {
            assert!(
                modal
                    .draw
                    .iter()
                    .any(|draw| matches!(draw, Draw::Text(value, ..) if value == language.t(key)))
            );
        }
        assert!(
            state.activate().is_empty(),
            "a second OK closes, never installs"
        );
        assert!(state.overlay.is_none());
        assert_eq!(state.focus, Target::InstallUpdate);
        assert_eq!(state.update, InstallStatus::Idle);
        assert!(state.activate().is_empty());
        assert!(state.back().is_empty());
        assert_eq!(state.focus, Target::InstallUpdate);
        assert!(state.activate().is_empty());
        state.navigate(inward(&state));
        assert_eq!(state.focus, Target::ConfirmUpdate);
        assert_eq!(
            state.activate(),
            vec![Effect::UpdateDownload("4.0.0".into())]
        );
        assert!(state.overlay.is_none());
        assert_eq!(state.update, InstallStatus::Downloading(0));
        assert!(state.activate().is_empty());
    }
}

#[test]
fn upgrade_confirmation_cannot_install_without_a_matching_pending_version() {
    let mut state = ready();
    state.available_update = Some("4.0.0".into());
    state.focus = Target::ConfirmUpdate;
    assert!(state.activate().is_empty());
    state.overlay = Some(Overlay::UpdateConfirmation {
        version: "4.0.0".into(),
    });
    state.available_update = Some("4.0.1".into());
    assert!(state.activate().is_empty());
    assert_eq!(state.update, crate::update::InstallStatus::Idle);
}

#[test]
fn pointer_upgrade_confirmation_requires_the_explicit_confirm_button() {
    let mut state = ready();
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    state.available_update = Some("4.0.1".into());
    state.focus = Target::InstallUpdate;
    assert!(state.activate().is_empty());
    let modal = scene(&state);
    assert!(state.hit_test(&modal.controls, 10., 10.).is_none());
    for target in [Target::CloseDialog, Target::ConfirmUpdate] {
        let button = modal.require_control(&target);
        let (x, y) = button.rect.center();
        assert_eq!(state.hit_test(&modal.controls, x, y), Some(target.clone()));
        state.pointer = true;
        state.focus(target.clone(), &modal.controls);
        assert_eq!(state.focus, target);
    }
    assert_eq!(
        state.activate(),
        vec![Effect::UpdateDownload("4.0.1".into())]
    );
}

#[test]
fn update_status_card_only_claims_latest_after_success_and_allows_single_flight_retry() {
    use crate::{renderer::Draw, update::Status};
    let mut state = ready();
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    state.focus = Target::CheckUpdates;
    assert_eq!(state.update_status, Status::Unchecked);
    assert!(!scene(&state).draw.iter().any(|draw| matches!(draw,
        Draw::Text(label, ..) if label == state.preferences.language.t("latestVersionInstalled")
    )));
    assert!(state.activate().is_empty());
    assert_eq!(state.update_status, Status::Checking);
    assert!(std::mem::take(&mut state.update_check_requested));
    state.activate();
    assert!(!state.update_check_requested);
    state.update_response(Err("offline".into()));
    assert_eq!(state.update_status, Status::Failed);
    assert!(!scene(&state).draw.iter().any(|draw| matches!(draw,
        Draw::Text(label, ..) if label == state.preferences.language.t("latestVersionInstalled")
    )));
    state.activate();
    assert!(std::mem::take(&mut state.update_check_requested));
    state.update_response(Ok(None));
    assert_eq!(state.update_status, Status::Checked);
    for key in ["latestVersionInstalled", "checkAgain"] {
        assert!(scene(&state).draw.iter().any(|draw| matches!(draw,
            Draw::Text(label, ..) if label == state.preferences.language.t(key)
        )));
    }
    state.activate();
    state.update_response(Ok(Some("9.0.0".into())));
    assert_eq!(state.focus, Target::InstallUpdate);
    state.update_response(Err("offline".into()));
    assert_eq!(state.available_update.as_deref(), Some("9.0.0"));
}

#[test]
fn shortcut_widget_requires_activation_and_never_enters_apps() {
    let tile = crate::model::CustomTile {
        id: "custom.lamp".into(),
        title: "Lamp".into(),
        url: "http://127.0.0.1:9/hook".into(),
        ..Default::default()
    };
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.preferences.show_weather = false;
    state.replace_tiles(vec![tile.clone()]);
    state.open(0);
    let target = Target::HomeShortcut(tile.id.clone());
    assert!(state.web_launch(&tile.id).is_empty());
    let home = controls(&state);
    let (x, y) = home
        .iter()
        .find(|c| c.target == target)
        .unwrap()
        .rect
        .center();
    assert_eq!(state.hit_test(&home, x, y), Some(target.clone()));
    assert!(matches!(state.focus, Target::App(_)));
    assert!(state.direction(Direction::Up, &home).is_empty());
    assert_eq!(state.focus, target);
    assert_eq!(state.activate(), vec![Effect::FireWebhook(tile.clone())]);
    assert!(state.overlay.is_none());
    state.navigate(Direction::Down);
    assert!(matches!(state.focus, Target::App(_)));
    state.open(1);
    assert!(!state.inventory.apps.iter().any(|a| a.id == tile.id));
    assert!(
        !state
            .preferences
            .favorites(&state.inventory.apps)
            .contains(&tile.id)
    );
    assert!(!state.has_control(&target));
    assert_eq!(state.preferences.custom_tile(&tile.id), Some(&tile));
}

#[test]
fn invoke_endpoint_is_configured_before_it_can_run() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.section = crate::state::WIDGETS_SECTION;
    state.focus = Target::WidgetCell(5);
    state.activate();
    assert!(state.has_control(&Target::ShortcutCatalog));
    state.pointer_focus(Target::ShortcutCatalog);
    state.activate();
    assert!(state.web_private());
    assert_eq!(state.focus, Target::ShortcutName);
    state.activate();
    state.text("Desk lamp");
    state.finish_text_input();
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::ShortcutUrl);
    state.activate();
    state.text("ftp://lamp.local");
    state.finish_text_input();
    state.pointer_focus(Target::SaveShortcut);
    assert!(state.activate().is_empty());
    assert!(state.preferences.custom_tiles.is_empty());
    assert_eq!(state.focus, Target::ShortcutUrl);
    state.activate();
    let url = format!("https://lamp.invalid/{}", "a".repeat(90));
    state.text(&url);
    state.finish_text_input();
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::ShortcutMethod);
    state.activate();
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::ShortcutIcon);
    state.navigate(Direction::Right);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::SaveShortcut);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.focus, Target::WidgetCell(5));
    let tile = state.preferences.shortcut(0).unwrap().clone();
    assert_eq!(tile.title, "Desk lamp");
    assert_eq!(tile.url, url);
    assert_eq!(tile.method, crate::model::TileMethod::Get);
    assert_eq!(tile.icon(), "weather-sun");
    state.activate();
    assert_eq!(
        state.focus,
        Target::ConfigureWidget(crate::model::HomeWidget::Shortcut(0))
    );
    state.activate();
    state.activate();
    state.text("Updated");
    state.finish_text_input();
    state.back();
    assert_eq!(state.preferences.shortcut(0), Some(&tile));
    state.open(0);
    state.pointer_focus(Target::HomeShortcut(tile.id.clone()));
    assert_eq!(state.activate(), vec![Effect::FireWebhook(tile)]);
}

#[test]
fn overflow_shortcuts_can_be_added_from_later_catalog_pages() {
    use crate::model::{HOME_GRID_CELLS, HomeWidget};
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.replace_tiles(
        (0..HOME_GRID_CELLS)
            .map(|i| crate::model::CustomTile {
                id: format!("custom.switch-{i}"),
                title: format!("Switch {i}"),
                url: "http://127.0.0.1:9/hook".into(),
                ..Default::default()
            })
            .collect(),
    );
    let last = HomeWidget::Shortcut((HOME_GRID_CELLS - 1) as u8);
    assert!(!state.preferences.has_widget(last));
    let first = HomeWidget::Shortcut(0);
    let cell = state.preferences.widget_position(first).cell();
    state.preferences.set_widget_present(first, false);
    state.open(2);
    state.section = crate::state::WIDGETS_SECTION;
    state.focus = Target::WidgetCell(cell);
    state.activate();
    assert!(!state.has_control(&Target::AddWidget(last)));
    state.pointer_focus(Target::ShortcutCatalog);
    state.activate();
    assert!(state.has_control(&Target::WidgetPage(7)));
    state.pointer_focus(Target::WidgetPage(7));
    state.activate();
    assert!(state.has_control(&Target::AddWidget(last)));
    state.pointer_focus(Target::AddWidget(last));
    state.activate();
    assert_eq!(state.focus, Target::Choice(cell));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.has_widget(last));
}

#[test]
fn legacy_shortcuts_are_not_imported_as_endpoints() {
    let mut preferences: Preferences = serde_json::from_value(json!({
        "custom_tiles": [{"id": "custom.tester", "title": "Tester", "url": "http://ha.local/hook"}],
        "shortcut_widgets":{"0":{"id":"custom.tester","enabled":false,"position":{"column":0,"row":0}}},
        "favorites":["custom.tester"],
        "hidden":["custom.tester"]
    }))
    .unwrap();
    preferences.sanitize();
    assert!(preferences.custom_tiles.is_empty());
    assert!(preferences.shortcut_widgets.is_empty());
    assert!(preferences.favorites.as_ref().unwrap().is_empty());
    assert!(preferences.hidden.is_empty());
    let mut state = State::new(preferences);
    state.loading = true;
    assert!(state.inventory.apps.is_empty());
    assert_eq!(
        state.inventory_failed("timeout".into()),
        Some(crate::state::INVENTORY_RETRY_DELAY)
    );
    assert!(state.loading && state.error.is_none());
}

#[test]
fn shortcut_tiles_open_a_modal_editor_for_another_device() {
    use crate::state::WIDGETS_SECTION;
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.section = WIDGETS_SECTION;
    state.focus = Target::WidgetAdd;
    state.activate();
    state.focus = Target::ShortcutCatalog;
    state.activate();
    for _ in 0..5 {
        state.navigate(Direction::Down);
    }
    assert_eq!(state.focus, Target::TileEditor);
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::TileEditor)));
    assert_eq!(state.focus, Target::CloseDialog);
    let modal = scene(&state);
    assert!(modal.modal.is_some());
    assert_eq!(modal.controls.len(), 1);
    assert_eq!(modal.controls[0].target, Target::CloseDialog);
    assert!(state.direction(Direction::Up, &modal.controls).is_empty());
    assert_eq!(state.focus, Target::CloseDialog);
    state.tile_editor = Some(Err("offline".into()));
    state.activate();
    assert!(state.overlay.is_none());
    assert!(state.tile_editor.is_none());
    assert_eq!(state.focus, Target::TileEditor);
    assert_eq!(state.section, WIDGETS_SECTION);
}

#[test]
fn endpoint_widgets_preserve_visibility_and_placement_across_edits() {
    use crate::model::CustomTile;
    use crate::model::HomeWidget::Shortcut;
    let tile = |id: &str, title: &str| CustomTile {
        id: id.into(),
        title: title.into(),
        url: "http://10.0.0.2/hook".into(),
        ..Default::default()
    };
    let mut state = ready();
    let before = state.preferences.favorites(&state.inventory.apps);
    let mut favorites = before.clone();
    favorites.push("custom.gate".into());
    state.preferences.favorites = Some(favorites);
    state.preferences.hidden.push("custom.lights".into());
    let saved = state.replace_tiles(vec![
        tile("custom.gate", "Gate"),
        tile("custom.lights", "Lights"),
    ]);
    assert_eq!(saved, vec![Effect::Save]);
    assert_eq!(state.preferences.favorites.as_ref(), Some(&before));
    assert!(state.preferences.has_widget(Shortcut(0)));
    assert!(state.preferences.has_widget(Shortcut(1)));
    state.preferences.set_widget_present(Shortcut(1), false);
    assert!(
        state
            .preferences
            .addable_widgets()
            .any(|w| w == Shortcut(1))
    );
    let position = state.preferences.widget_position(Shortcut(0));
    state.replace_tiles(vec![tile("custom.gate", "Garage")]);
    assert_eq!(state.preferences.custom_tiles[0].title, "Garage");
    assert_eq!(state.preferences.widget_at(position), Some(Shortcut(0)));
    assert!(state.preferences.shortcut(1).is_none());
    assert!(state.preferences.hidden.is_empty());
    state.apply_web_widget(crate::web_settings::WidgetChange::Remove {
        widget: Shortcut(0),
    });
    state.preferences.sanitize();
    assert!(!state.preferences.has_widget(Shortcut(0)));
    assert_eq!(state.preferences.shortcut(0).unwrap().title, "Garage");
}

#[test]
fn update_card_shows_progress_restores_retry_and_ignores_presses_while_busy() {
    use crate::update::{InstallStatus, Response, Status};
    let mut state = ready();
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    state.focus = Target::CheckUpdates;
    assert!(state.activate().is_empty());
    assert_eq!(state.update_status, Status::Checking);
    assert!(
        state.activate().is_empty(),
        "no second check while one runs"
    );
    state.update_response(Ok(Some("3.99.9".into())));
    assert!(scene(&state).draw.iter().any(|draw| {
        matches!(draw, crate::renderer::Draw::Text(text, ..) if text == "Install 3.99.9")
    }));
    let initial = scene(&state);
    assert!(
        !initial
            .controls
            .iter()
            .any(|control| control.target == Target::Setting(8))
    );
    assert_eq!(
        state.activate(),
        vec![Effect::UpdateDownload("3.99.9".into())]
    );
    assert_eq!(state.update, InstallStatus::Downloading(0));
    assert!(state.activate().is_empty());
    state.install_response(Response::Progress(45));
    assert!(scene(&state).draw.iter().any(|draw| {
        matches!(draw, crate::renderer::Draw::Text(text, ..) if text == "Downloading 45 %")
    }));
    let geometry = |items: Vec<crate::state::Control>| {
        items
            .into_iter()
            .map(|item| {
                (
                    item.target,
                    item.rect.x,
                    item.rect.y,
                    item.rect.w,
                    item.rect.h,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        geometry(controls(&state)),
        geometry(initial.controls),
        "progress must not move hit targets"
    );
    state.install_response(Response::Installing("3.99.9".into()));
    assert!(state.activate().is_empty());
    state.pressed = Some(Target::InstallUpdate);
    state.install_response(Response::Finished(Err("disk full".into())));
    assert_eq!(state.focus, Target::CheckUpdates);
    assert!(state.pressed.is_none());
    assert!(state.available_update.is_none());
    assert!(!state.update_busy());
    state.activate();
    assert_eq!(state.update_status, Status::Checking);
    assert_eq!(state.update, InstallStatus::Idle);
    state.install_response(Response::Finished(Ok(())));
    assert_eq!(state.update_status, Status::Unchecked);
}

#[test]
fn lumas_virtual_input_is_hidden_from_its_own_input_row() {
    let inputs = normalize_inputs(&json!([
        {"appId":"com.ecklf.luma", "id":"LUMA", "label":"Luma"},
        {"appId":"com.webos.app.hdmi1", "id":"HDMI_1", "port":1}
    ]))
    .unwrap();
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].id, "com.webos.app.hdmi1");
}

#[test]
fn tv_input_row_reads_once_toggles_and_rereads_after_a_failed_change() {
    use crate::state::{TV_INPUT_ROW, TvInput};
    let mut state = ready();
    assert_eq!(state.tv_input_due(), None);
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    assert_eq!(state.tv_input_due(), Some(Effect::TvInput(None)));
    assert_eq!(state.tv_input_due(), None);
    assert!(state.has_control(&Target::Setting(TV_INPUT_ROW)));
    state.focus = Target::Setting(TV_INPUT_ROW);
    assert_eq!(state.activate(), vec![]);
    assert!(state.tv_input_response(None, Ok(false)).is_empty());
    assert_eq!(state.activate(), vec![Effect::TvInput(Some(true))]);
    assert_eq!(state.tv_input, TvInput::Busy);
    assert!(state.tv_input_response(Some(true), Ok(true)).is_empty());
    assert_eq!(state.tv_input, TvInput::Known(true));
    assert_eq!(state.activate(), vec![Effect::TvInput(Some(false))]);
    assert_eq!(
        state.tv_input_response(Some(false), Err("denied".into())),
        vec![Effect::TvInput(None)]
    );
    assert!(state.notice.is_some());
    assert!(
        state
            .tv_input_response(None, Err("no root".into()))
            .is_empty()
    );
    assert_eq!(state.tv_input, TvInput::Unavailable);
    assert_eq!(state.activate(), vec![Effect::TvInput(Some(true))]);
}

#[test]
fn hovering_corner_controls_keeps_their_geometry_and_does_not_change_pages() {
    use crate::renderer::Draw;
    let mut state = ready();
    let tab = |state: &State| {
        let scene = scene(state);
        let rect = scene.require_control(&Target::SettingsMenu).rect;
        let pill = scene.draw.iter().find_map(|draw| match draw {
            Draw::Glass(r, _, color)
                if (r.x, r.y, r.w, r.h) == (rect.x, rect.y, rect.w, rect.h) =>
            {
                Some(*color)
            }
            _ => None,
        });
        (pill.unwrap(), [rect.x, rect.y, rect.w, rect.h])
    };
    let idle = tab(&state);
    state.pointer_focus(Target::SettingsMenu);
    state.hover = Some(Target::SettingsMenu);
    assert_eq!(tab(&state), idle);
    assert_eq!(state.page, Page::Home);
    state.hover = None;
    assert_eq!(tab(&state), idle);
}

#[test]
fn web_access_remote_respects_tv_only_controls() {
    let mut state = ready();
    state.open(2);
    state.section = crate::state::CONTROL_CENTER_SECTION;
    state.focus = Target::Setting(crate::state::WEB_ACCESS_SETTING);
    let rows = controls(&state);
    let rect = rows.iter().find(|c| c.target == state.focus).unwrap().rect;
    let (x, y) = (rect.x + rect.w / 2., rect.y + rect.h / 2.);
    assert_eq!(state.hit_test(&rows, x, y), Some(state.focus.clone()));
    state.web_tap(&rows, x, y);
    state.web_key("ok", &rows);
    assert!(state.subpage.is_none());
    state.activate();
    assert!(state.web_private());
    let rows = controls(&state);
    state.web_key("ok", &rows);
    assert!(!state.preferences.web_access);
    state.web_key("home", &rows);
    assert!(state.web_private());
    state.preferences.web_access = true;
    state.preferences.tv_remote = true;
    assert!(state.web_private());
    state.tv_remote = crate::tv_remote::Status::Ready;
    assert!(!state.web_private());
    assert_eq!(state.focus, Target::WebAccessPair);
    state.web_key("ok", &rows);
    assert!(matches!(state.overlay, Some(Overlay::WebAccessPair)));
    assert!(state.web_private());
    state.back();
    state.back();
    assert!(!state.web_private());
    state.web_key("up", &controls(&state));
    assert_ne!(
        state.focus,
        Target::Setting(crate::state::WEB_ACCESS_SETTING)
    );
    state.subpage = Some(crate::state::Subpage::ShortcutEdit {
        cell: 0,
        draft: Default::default(),
    });
    assert!(state.web_private());
}

#[test]
fn web_access_settings_pair_first_without_an_empty_devices_label() {
    use crate::renderer::Draw;
    let mut state = ready();
    state.open(2);
    state.navigate(Direction::Down);
    state.navigate(Direction::Right);
    assert_eq!(
        state.focus,
        Target::Setting(crate::state::WEB_ACCESS_SETTING)
    );
    assert!(state.activate().is_empty());
    assert_eq!(state.subpage, Some(crate::state::Subpage::WebAccess));
    assert_eq!(state.focus, Target::WebAccessPair);
    let rendered = scene(&state);
    let rows: Vec<_> = rendered
        .controls
        .iter()
        .filter(|row| row.scrollable)
        .collect();
    assert_eq!(
        rows.iter().map(|row| &row.target).collect::<Vec<_>>(),
        [
            &Target::WebAccessPair,
            &Target::WebAccessToggle,
            &Target::TvRemoteToggle
        ]
    );
    assert!(
        rows.windows(2)
            .all(|pair| pair[0].rect.y + pair[0].rect.h <= pair[1].rect.y)
    );
    assert!(!rendered.draw.iter().any(|draw| matches!(draw,
        Draw::Text(label, ..) if label == "No devices paired yet" || label == "webAccessNoDevices")));
    state.direction(Direction::Up, &rendered.controls);
    assert_eq!(state.focus, Target::SettingsMenu);
    state.direction(Direction::Down, &rendered.controls);
    assert_eq!(state.focus, Target::WebAccessPair);
    state.direction(Direction::Down, &rendered.controls);
    assert_eq!(state.focus, Target::WebAccessToggle);
    assert!(!state.preferences.web_access, "web access is opt-in");
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.web_access);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.web_access);

    // Whole-TV control is a separate opt-in below web access.
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::TvRemoteToggle);
    assert!(!state.preferences.tv_remote, "whole-TV control is opt-in");
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.tv_remote);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.tv_remote);

    // Down stops at the last row rather than jumping into the sidebar.
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::TvRemoteToggle);
    state.navigate(Direction::Up);
    assert_eq!(state.focus, Target::WebAccessToggle);
    state.navigate(Direction::Up);
    assert_eq!(state.focus, Target::WebAccessPair);
}

#[test]
fn web_access_settings_pair_list_and_remove_devices() {
    let mut state = ready();
    state.open(2);
    state.section = crate::state::CONTROL_CENTER_SECTION;
    state.focus = Target::Setting(crate::state::WEB_ACCESS_SETTING);
    state.activate();

    // Asking to pair turns web access on and opens the dialog.
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.web_access);
    assert!(matches!(state.overlay, Some(Overlay::WebAccessPair)));
    assert_eq!(state.focus, Target::CloseDialog);
    state.back();
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::WebAccessPair);

    state.update_web_devices(
        (0..8)
            .map(|i| {
                serde_json::from_value(json!({
                    "id": i.to_string(), "name": format!("Phone {i}"), "hash": "00", "paired": 0
                }))
                .unwrap()
            })
            .collect(),
    );
    let rendered = scene(&state);
    for label in [
        "Phone 0",
        state.preferences.language.t("webRemove"),
        state.preferences.language.t("webRevokeAll"),
    ] {
        assert!(rendered.draw.iter().any(|draw| matches!(draw,
            crate::renderer::Draw::Text(text, ..) if text == label)));
    }
    for target in [Target::WebAccessToggle, Target::TvRemoteToggle] {
        state.navigate(Direction::Down);
        assert_eq!(state.focus, target);
    }
    for i in 0..8 {
        state.navigate(Direction::Down);
        assert_eq!(state.focus, Target::WebAccessDevice(i.to_string()));
    }
    assert!(state.activate().is_empty());
    assert_eq!(state.forget_web_devices, vec![Some("7".to_owned())]);
    assert_eq!(state.web_devices.len(), 8, "wait for durable revocation");
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::WebAccessRevokeAll);
    assert!(state.scroll > 0.);
    for i in (0..8).rev() {
        state.navigate(Direction::Up);
        assert_eq!(state.focus, Target::WebAccessDevice(i.to_string()));
    }
    for _ in 0..8 {
        state.navigate(Direction::Down);
    }
    assert_eq!(state.focus, Target::WebAccessRevokeAll);
    state.activate();
    assert_eq!(state.forget_web_devices.last(), Some(&None));
    state.update_web_devices(vec![]);
    assert_eq!(state.focus, Target::WebAccessPair);

    state.navigate(Direction::Left);
    assert_eq!(state.subpage, None);
    assert_eq!(
        state.focus,
        Target::Setting(crate::state::WEB_ACCESS_SETTING)
    );
}

#[test]
fn web_control_center_switches_preserve_private_preferences() {
    let mut state = ready();
    state.preferences.web_access = true;
    state.preferences.guest_wifi_ssid = "Private guest network".into();
    state.preferences.guest_wifi_password = "private-password".into();
    let mut settings = crate::web_settings::Settings::of(&state.preferences);
    settings.guest_wifi = true;
    settings.tv_remote = true;
    assert_eq!(
        state.apply_web_settings(settings.clone()),
        vec![Effect::Save]
    );
    assert!(state.preferences.guest_wifi_payload().is_some());
    assert!(state.preferences.tv_remote);
    let listing = crate::web_settings::listing(&settings, &Default::default(), 0);
    assert_eq!(listing["settings"]["web_access"], true);
    assert_eq!(listing["settings"]["guest_wifi"], true);
    assert_eq!(listing["labels"]["controlCenter"], "Control Center");
    assert_eq!(listing["labels"]["remote"], "Remote");
    let body = listing.to_string();
    for private in [
        "guest_wifi_ssid",
        "guest_wifi_password",
        "private-password",
        "Private guest network",
    ] {
        assert!(!body.contains(private));
    }
    // Disabling either switch retains credentials and the separate whole-TV opt-in.
    settings.web_access = false;
    settings.guest_wifi = false;
    assert_eq!(state.apply_web_settings(settings), vec![Effect::Save]);
    assert!(!state.preferences.web_access);
    assert!(!state.preferences.guest_wifi);
    assert!(state.preferences.tv_remote);
    assert_eq!(state.preferences.guest_wifi_ssid, "Private guest network");
    assert_eq!(state.preferences.guest_wifi_password, "private-password");
}

#[test]
fn web_settings_apply_like_the_same_choices_on_the_tv() {
    let mut state = ready();
    let mut settings = crate::web_settings::Settings::of(&state.preferences);
    assert!(state.apply_web_settings(settings.clone()).is_empty());
    settings.hour_24 = Some(true);
    settings.language = crate::i18n::Language::De;
    settings.wallpaper_cycle = !state.preferences.wallpaper_cycle;
    assert_eq!(
        state.apply_web_settings(settings.clone()),
        vec![Effect::Save]
    );
    assert_eq!(state.preferences.clock_hour_24, Some(true));
    assert_eq!(state.preferences.language, crate::i18n::Language::De);
    // Turning rotation on starts its timer, as the TV picker does.
    assert!(state.preferences.wallpaper_changed > 0);
    assert_eq!(
        crate::web_settings::Settings::of(&state.preferences),
        settings
    );
}

#[test]
fn web_switcher_style_and_clock_round_trip_and_preserve_omitted_values() {
    use crate::{model::SwitcherStyle, web_settings::Settings};
    let mut state = ready();
    let mut settings = Settings::of(&state.preferences);
    assert_eq!(settings.switcher_style, Some(SwitcherStyle::TvOs));
    assert_eq!(settings.switcher_clock, Some(false));
    settings.switcher_style = Some(SwitcherStyle::CoverFlow);
    settings.switcher_clock = Some(true);
    assert_eq!(state.apply_web_settings(settings.clone()), [Effect::Save]);
    assert_eq!(Settings::of(&state.preferences), settings);
    settings.switcher_style = None;
    settings.switcher_clock = None;
    settings.ui_sounds = !settings.ui_sounds;
    assert_eq!(state.apply_web_settings(settings), [Effect::Save]);
    assert_eq!(state.preferences.switcher_style, SwitcherStyle::CoverFlow);
    assert!(state.preferences.switcher_clock);
}

#[test]
fn web_rotation_validates_intervals_and_preserves_older_clients() {
    use crate::web_settings::Settings;
    let mut state = ready();
    state.preferences.wallpaper_cycle = true;
    let mut settings = serde_json::to_value(Settings::of(&state.preferences)).unwrap();
    assert_eq!(settings["wallpaper_interval_minutes"], 15);
    settings["wallpaper_interval_minutes"] = serde_json::json!(1440);
    assert_eq!(
        state.apply_web_settings(serde_json::from_value(settings.clone()).unwrap()),
        vec![Effect::Save]
    );
    assert!(state.preferences.wallpaper_changed > 0);
    let selected = state.preferences.wallpaper_interval_minutes;
    assert!(selected.due(true, 0, 86400));
    assert!(!selected.due(true, 0, 86399));
    for invalid in [0, 7, 1441] {
        settings["wallpaper_interval_minutes"] = serde_json::json!(invalid);
        assert!(serde_json::from_value::<Settings>(settings.clone()).is_err());
    }
    settings
        .as_object_mut()
        .unwrap()
        .remove("wallpaper_interval_minutes");
    settings["wallpaper_cycle"] = serde_json::json!(false);
    state.apply_web_settings(serde_json::from_value(settings).unwrap());
    assert!(!state.preferences.wallpaper_cycle);
    assert_eq!(state.preferences.wallpaper_interval_minutes, selected);
}

#[test]
fn web_settings_cover_the_drawer_greeting_and_weather_display() {
    use crate::model::{AppDrawerStyle, WeatherIconStyle};
    let mut state = ready();
    let mut settings = crate::web_settings::Settings::of(&state.preferences);
    settings.app_drawer_style = AppDrawerStyle::Minimal;
    settings.show_drawer_app_names = !settings.show_drawer_app_names;
    settings.weather_show_location = !settings.weather_show_location;
    settings.weather_show_icon = !settings.weather_show_icon;
    settings.weather_icons = WeatherIconStyle::Lucide;
    // The same cleaning as the TV keyboard; an unknown icon style falls back to the default.
    settings.greeting_name = "  Max\n ".into();
    let settings = settings.cleaned();
    assert_eq!(settings.greeting_name, "Max");
    assert_eq!(
        state.apply_web_settings(settings.clone()),
        vec![Effect::Save]
    );
    let preferences = &state.preferences;
    assert_eq!(preferences.app_drawer_style, AppDrawerStyle::Minimal);
    assert_eq!(preferences.weather_icons, WeatherIconStyle::Lucide);
    assert_eq!(preferences.greeting_name, "Max");
    assert_eq!(
        crate::web_settings::Settings::of(&state.preferences),
        settings
    );
    let mut hidden = crate::web_settings::Settings::of(&state.preferences);
    hidden.weather_icons = WeatherIconStyle::None;
    assert_eq!(hidden.cleaned().weather_icons, WeatherIconStyle::default());
}

#[test]
fn web_settings_follow_the_tv_gradient_cycle_and_drawer_fade() {
    let mut state = ready();
    let mut settings = crate::web_settings::Settings::of(&state.preferences);
    assert!(settings.wallpaper_gradient && !settings.subtle_photo_gradient);
    settings.smooth_drawer_fade = !settings.smooth_drawer_fade;
    settings.subtle_photo_gradient = true;
    // Subtle needs every upload's subtle variant, as when the TV's row reaches it.
    assert_eq!(
        state.apply_web_settings(settings.clone()),
        vec![Effect::Save, Effect::PrepareSubtleWallpapers]
    );
    assert!(state.preferences.subtle_photo_gradient);
    assert_eq!(
        crate::web_settings::Settings::of(&state.preferences),
        settings
    );
    settings.wallpaper_gradient = false;
    assert_eq!(state.apply_web_settings(settings), vec![Effect::Save]);
    assert!(!state.preferences.wallpaper_gradient);
}

#[test]
fn web_content_status_uses_tv_helpers_and_redacts_account_id() {
    use crate::web_settings::{Catalog, ContentStatus, Settings, listing};
    let mut state = ready();
    state.preferences.jellyfin_server_name = "Wohnzimmer".into();
    state.preferences.jellyfin_server_url = "http://jellyfin.local".into();
    state.preferences.jellyfin_account_name = "Alex".into();
    state.preferences.jellyfin_account_id = "private-account-id".into();
    state.preferences.jellyfin_playback_app = "org.jellyfin.webos".into();
    state.preferences.jellyfin_home_rows.next_up = false;
    let content = crate::web_content(&state);
    assert_eq!(content.status, ContentStatus::Connected);
    assert_eq!(content.server_name, "Wohnzimmer");
    assert_eq!(content.account_name, "Alex");
    assert_eq!(content.playback_app, "org.jellyfin.webos");
    assert!(!content.home_rows.next_up);
    assert_eq!(
        content
            .playback_apps
            .iter()
            .map(|app| app.id.as_str())
            .collect::<Vec<_>>(),
        vec!["org.jellyfin.webos"]
    );
    let settings = Settings::of(&state.preferences);
    let catalog = Catalog {
        content,
        ..Catalog::default()
    };
    let page = listing(&settings, &catalog, 5);
    assert_eq!(page["content"]["revision"], 5);
    assert_eq!(page["content"]["status"], "connected");
    assert_eq!(page["content"]["accountName"], "Alex");
    assert_eq!(page["content"]["homeRows"]["nextUp"], false);
    assert_eq!(page["labels"]["content"], "Content");
    assert!(!page.to_string().contains("private-account-id"));
    assert!(!page["content"].to_string().contains("accountId"));
    assert!(!page.to_string().contains("serverUrl"));
    assert!(!page.to_string().contains("server_url"));
    assert!(page["content"].get("serverUrl").is_none());
    state.jellyfin_session_expired = true;
    assert_eq!(
        crate::web_content(&state).status,
        ContentStatus::SessionExpired
    );
}

#[test]
fn web_jellyfin_actions_update_preferences_and_sign_out_is_idempotent() {
    use crate::jellyfin::{Command, Event};
    use crate::model::JellyfinHomeRows;
    let mut state = ready();
    assert_eq!(
        state.apply_web_jellyfin_playback("org.jellyfin.webos"),
        vec![Effect::Save]
    );
    assert_eq!(
        state.preferences.jellyfin_playback_app,
        "org.jellyfin.webos"
    );
    assert!(
        state
            .apply_web_jellyfin_playback("not.installed")
            .is_empty()
    );
    let rows = JellyfinHomeRows {
        continue_watching: true,
        next_up: false,
        recently_added: true,
    };
    assert_eq!(state.apply_web_jellyfin_home_rows(rows), vec![Effect::Save]);
    assert_eq!(state.preferences.jellyfin_home_rows, rows);
    assert!(state.apply_web_jellyfin_home_rows(rows).is_empty());

    // Sign-out is sent to the worker and only clears preferences on SignedOut.
    let effects = state.apply_web_jellyfin_sign_out();
    let [Effect::Jellyfin(Command::SignOut { generation })] = effects.as_slice() else {
        panic!("web sign-out must dispatch a worker command");
    };
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::Connected
    );
    assert!(!state.preferences.jellyfin_signed_out);
    assert_eq!(
        state.jellyfin_event(Event::SignedOut {
            generation: *generation,
            cache_stale: false,
        }),
        vec![Effect::Save]
    );
    assert!(state.preferences.jellyfin_signed_out);
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::NotConnected
    );
    assert_eq!(
        state.preferences.jellyfin_playback_app,
        "org.jellyfin.webos"
    );
    assert_eq!(state.preferences.jellyfin_home_rows, rows);
    let mut changed = rows;
    changed.next_up = !changed.next_up;
    assert!(state.apply_web_jellyfin_home_rows(changed).is_empty());
    assert!(
        state
            .apply_web_jellyfin_playback("org.litefin.app")
            .is_empty()
    );
    assert!(state.apply_web_jellyfin_sign_out().is_empty());
}

#[test]
fn web_content_reports_persisted_worker_status() {
    use crate::web_settings::ContentStatus;
    let mut state = State::new(Preferences::default());
    state.set_inventory(crate::model::demo_inventory(), None);
    let content = crate::web_content(&state);
    assert_eq!(content.status, ContentStatus::NotConnected);
    assert!(content.server_name.is_empty());
    assert!(content.account_name.is_empty());
    assert!(content.playback_apps.is_empty());
    assert!(!content.playback_missing);
    state.preferences.jellyfin_server_name = "Room".into();
    state.preferences.jellyfin_server_url = "http://jellyfin.local".into();
    state.preferences.jellyfin_account_name = "Alex".into();
    state.preferences.jellyfin_account_id = "acct".into();
    state.preferences.jellyfin_playback_app = "org.jellyfin.webos".into();
    state.preferences.jellyfin_home_rows.next_up = false;
    assert_eq!(crate::web_content(&state).status, ContentStatus::Connected);
    assert_eq!(crate::web_content(&state).server_name, "Room");
    assert_eq!(crate::web_content(&state).account_name, "Alex");
    assert!(!crate::web_content(&state).home_rows.next_up);
    assert!(
        crate::web_content(&state)
            .playback_apps
            .iter()
            .any(|app| app.id == "org.jellyfin.webos")
    );
    assert_eq!(
        state.jellyfin_token_rejected(),
        vec![Effect::Jellyfin(crate::jellyfin::Command::TokenRejected {
            generation: 1,
        })]
    );
    // Token rejection only expires the session when the worker confirms it.
    assert_eq!(crate::web_content(&state).status, ContentStatus::Connected);
    assert_eq!(
        state.jellyfin_event(crate::jellyfin::Event::SessionExpired {
            generation: 1,
            credential_delete_failed: false,
            cache_stale: true,
        }),
        vec![Effect::Save]
    );
    assert_eq!(
        crate::web_content(&state).status,
        ContentStatus::SessionExpired
    );
    assert!(crate::web_content(&state).account_name.is_empty());
}

#[test]
fn web_sign_out_cancels_active_auth_and_ignores_late_approval() {
    use crate::jellyfin::{Command, Event, ServerInfo, SessionInfo};
    use crate::model::JellyfinHomeRows;
    use crate::state::{JellyfinAuthStage, Subpage};
    let mut state = State::new(Preferences::default());
    state.set_inventory(crate::model::demo_inventory(), None);
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.subpage = Some(Subpage::Jellyfin);
    state.focus = Target::ContentJellyfin;
    state.activate();
    state.jellyfin_server_input = "http://jellyfin.local".into();
    state.focus = Target::JellyfinConnect;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("server validation expected");
    };
    let validate_generation = *generation;
    let effects = state.jellyfin_event(Event::ServerValidated {
        generation: validate_generation,
        result: Ok(ServerInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            server_name: "Room".into(),
            version: "10.9.0".into(),
            product_name: "Jellyfin Server".into(),
            used_http_default: false,
            needs_http_consent: false,
        }),
    });
    let [Effect::Jellyfin(Command::BeginQuickConnect { generation, .. })] = effects.as_slice()
    else {
        panic!("Quick Connect start expected");
    };
    let auth_generation = *generation;
    assert!(
        state
            .jellyfin_event(Event::QuickConnectStarted {
                generation: auth_generation,
                server_url: "http://jellyfin.local".into(),
                code: "123456".into(),
            })
            .is_empty()
    );
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::QuickConnect);
    assert_eq!(state.jellyfin_quick_code, "123456");

    let effects = state.apply_web_jellyfin_sign_out();
    let [Effect::Jellyfin(Command::SignOut { generation })] = effects.as_slice() else {
        panic!("web sign-out must cancel the active auth via the worker");
    };
    let signout_generation = *generation;
    assert!(signout_generation > auth_generation);
    assert!(state.jellyfin_signout_pending());
    // A late approval from the cancelled flow cannot save a session.
    assert!(
        state
            .jellyfin_event(Event::Connected {
                generation: auth_generation,
                session: SessionInfo {
                    server_url: "http://jellyfin.local".into(),
                    server_id: "srv".into(),
                    account_id: "late-account".into(),
                    account_name: "Late".into(),
                },
            })
            .is_empty()
    );
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::NotConnected
    );
    assert!(state.preferences.jellyfin_account_id.is_empty());
    assert_eq!(
        state.jellyfin_event(Event::SignedOut {
            generation: signout_generation,
            cache_stale: true,
        }),
        vec![
            Effect::Save,
            Effect::Jellyfin(Command::ClearCache {
                generation: signout_generation,
            }),
        ]
    );
    assert!(state.preferences.jellyfin_signed_out);
    assert!(state.preferences.jellyfin_cache_stale);
    assert_eq!(state.jellyfin_error_key(), Some("jellyfinErrorCache"));
    assert_eq!(
        state.jellyfin_event(Event::CacheCleared {
            generation: signout_generation,
            result: Ok(()),
        }),
        vec![Effect::Save]
    );
    assert!(!state.preferences.jellyfin_cache_stale);
    assert_eq!(state.jellyfin_error_key(), None);
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::NotConnected
    );
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);
    assert_eq!(state.focus, Target::JellyfinConnect);
    assert!(state.jellyfin_quick_code.is_empty());
    let rows = JellyfinHomeRows::default();
    assert!(state.apply_web_jellyfin_home_rows(rows).is_empty());
}

fn saved_and_fetched_library(effects: &[Effect]) -> bool {
    match effects {
        [
            Effect::Save,
            Effect::Jellyfin(crate::jellyfin::Command::FetchLibrary { rows, .. }),
        ] => rows.iter().any(|enabled| *enabled),
        _ => false,
    }
}

#[test]
fn jellyfin_validate_http_consent_quick_connect_persists_real_session_only() {
    use crate::jellyfin::{Command, ErrorKind, Event, JellyfinError, ServerInfo, SessionInfo};
    use crate::state::JellyfinAuthStage;
    let mut state = State::new(Preferences::default());
    state.set_inventory(demo_inventory(), None);
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    assert_eq!(state.subpage, Some(crate::state::Subpage::Jellyfin));
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::NotConnected
    );
    assert!(state.home_rows().is_empty());
    assert!(state.jellyfin_playback_apps().is_empty());
    let labels = text(&scene(&state).draw);
    for expected in [
        "Not connected",
        "Server address",
        "Connect Jellyfin",
        "Use password instead",
    ] {
        assert!(
            labels.iter().any(|line| line == expected),
            "missing {expected}"
        );
    }
    assert!(!labels.iter().any(|line| line.contains("Demo Jellyfin")));
    assert!(!labels.iter().any(|line| line.contains("Demo account")));

    // Edit the server address through the TV keyboard.
    state.focus = Target::JellyfinServer;
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::Keyboard)));
    state.text("http://jellyfin.local");
    let typed = state.editing_display();
    assert!(typed.contains("http://jellyfin.local"));
    assert!(state.finish_text_input().is_empty());
    assert_eq!(state.focus, Target::JellyfinServer);
    assert_eq!(state.jellyfin_server_input, "http://jellyfin.local");

    // Validate after focusing Connect.
    state.focus = Target::JellyfinConnect;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, url })] = effects.as_slice() else {
        panic!("connect must validate server");
    };
    assert_eq!(url, "http://jellyfin.local");
    let validate_gen = *generation;
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Validating);
    let labels = text(&scene(&state).draw);
    assert!(labels.iter().any(|line| line.contains("Checking")));

    // Inline errors are localized and do not leak server bodies.
    for kind in [
        ErrorKind::InvalidUrl,
        ErrorKind::Unreachable,
        ErrorKind::Tls,
        ErrorKind::NotJellyfin,
        ErrorKind::Timeout,
    ] {
        if kind != ErrorKind::InvalidUrl {
            // Re-enter validation for each error category.
            let effects = state.activate();
            let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice()
            else {
                panic!("retry validation");
            };
            let _ = state.jellyfin_event(Event::ServerValidated {
                generation: *generation,
                result: Err(JellyfinError::new(kind)),
            });
        } else {
            let _ = state.jellyfin_event(Event::ServerValidated {
                generation: validate_gen,
                result: Err(JellyfinError::new(kind)),
            });
        }
        assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);
        assert_eq!(
            state.jellyfin_status(),
            crate::state::JellyfinStatus::NotConnected
        );
        assert!(state.jellyfin_error_key().is_some());
        let scene = scene(&state);
        let labels = text(&scene.draw);
        let expected = state
            .preferences
            .language
            .t(state.jellyfin_error_key().unwrap());
        assert!(
            labels.iter().any(|line| line.contains(expected)),
            "missing localized error {expected}"
        );
        assert!(!labels.iter().any(|line| line.contains("raw server body")));
    }

    // Successful validation on plain HTTP asks for explicit consent each flow.
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("connect retry");
    };
    let _ = state.jellyfin_event(Event::ServerValidated {
        generation: *generation,
        result: Ok(ServerInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            server_name: "Wohnzimmer".into(),
            version: "10.9".into(),
            product_name: "Jellyfin Server".into(),
            used_http_default: true,
            needs_http_consent: true,
        }),
    });
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);
    assert!(matches!(state.overlay, Some(Overlay::JellyfinHttpConsent)));
    assert_eq!(state.focus, Target::CancelDelete);
    let labels = text(&scene(&state).draw);
    assert!(labels.iter().any(|line| line == "Unencrypted connection?"));
    assert!(
        labels
            .iter()
            .any(|line| line.contains("http://jellyfin.local") && line.contains("HTTP"))
    );
    // Cancel keeps server entry, clears consent, and does not start auth.
    let cancel_effects = state.activate();
    assert!(state.overlay.is_none());
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);
    assert_eq!(state.focus, Target::JellyfinConnect);
    assert!(matches!(
        cancel_effects.as_slice(),
        [Effect::Jellyfin(Command::CancelAuth { .. })]
    ));

    // Revalidate and continue: consent is not persisted and begins Quick Connect.
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("connect after cancel");
    };
    let _ = state.jellyfin_event(Event::ServerValidated {
        generation: *generation,
        result: Ok(ServerInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            server_name: "Wohnzimmer".into(),
            version: "10.9".into(),
            product_name: "Jellyfin Server".into(),
            used_http_default: true,
            needs_http_consent: true,
        }),
    });
    assert!(matches!(state.overlay, Some(Overlay::JellyfinHttpConsent)));
    state.focus = Target::ConfirmDelete;
    let effects = state.activate();
    let [
        Effect::Jellyfin(Command::BeginQuickConnect {
            generation,
            allow_http: true,
            ..
        }),
    ] = effects.as_slice()
    else {
        panic!("consent must begin Quick Connect");
    };
    let qc_gen = *generation;
    assert_eq!(
        state.jellyfin_stage,
        JellyfinAuthStage::QuickConnectStarting
    );

    // Stale generation events are ignored.
    assert!(
        state
            .jellyfin_event(Event::QuickConnectStarted {
                generation: validate_gen,
                server_url: "http://jellyfin.local".into(),
                code: "000000".into(),
            })
            .is_empty()
    );
    assert_eq!(state.jellyfin_quick_code, "");

    assert!(
        state
            .jellyfin_event(Event::QuickConnectStarted {
                generation: qc_gen,
                server_url: "http://jellyfin.local".into(),
                code: "123456".into(),
            })
            .is_empty()
    );
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::QuickConnect);
    assert_eq!(state.jellyfin_quick_code, "123456");
    let labels = text(&scene(&state).draw);
    assert!(labels.iter().any(|line| line == "123456"));
    assert!(
        labels
            .iter()
            .any(|line| line.contains("Waiting for approval"))
    );
    assert!(labels.iter().any(|line| line.contains("Wohnzimmer")));
    assert_eq!(
        state.jellyfin_redact_text("Quick Connect 123456 ready"),
        "Quick Connect <redacted> ready"
    );

    // Expired code offers New code and repeats HTTP consent per new flow.
    assert!(
        state
            .jellyfin_event(Event::QuickConnectExpired { generation: qc_gen })
            .is_empty()
    );
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::QuickConnectExpired);
    assert!(state.jellyfin_quick_code.is_empty());
    assert_eq!(state.focus, Target::JellyfinNewCode);
    let labels = text(&scene(&state).draw);
    assert!(
        labels
            .iter()
            .any(|line| line.contains("Quick Connect code expired"))
    );
    assert!(labels.iter().any(|line| line == "Get a new code"));

    let effects = state.activate();
    assert_eq!(effects, vec![]);
    assert!(matches!(state.overlay, Some(Overlay::JellyfinHttpConsent)));
    assert_eq!(state.focus, Target::CancelDelete);
    // Cancel returns to expired state; New code starts a new generation after consent.
    assert!(matches!(
        state.back().as_slice(),
        [Effect::Jellyfin(Command::CancelAuth { .. })]
    ));
    assert!(state.overlay.is_none());
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::QuickConnectExpired);
    assert_eq!(state.focus, Target::JellyfinNewCode);
    assert_eq!(state.activate(), vec![]);
    state.focus = Target::ConfirmDelete;
    let effects = state.activate();
    let [
        Effect::Jellyfin(Command::BeginQuickConnect {
            generation,
            allow_http: true,
            ..
        }),
    ] = effects.as_slice()
    else {
        panic!("new code must start Quick Connect after fresh consent");
    };
    assert!(*generation > qc_gen);
    let new_gen = *generation;

    // Worker failure explains Quick Connect disabled and points to password fallback.
    let _ = state.jellyfin_event(Event::QuickConnectFailed {
        generation: new_gen,
        error: JellyfinError::new(ErrorKind::QuickConnectDisabled),
    });
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::QuickConnect);
    assert!(state.jellyfin_quick_code.is_empty());
    let labels = text(&scene(&state).draw);
    assert!(
        labels
            .iter()
            .any(|line| line.contains("Quick Connect is disabled"))
    );
    assert!(labels.iter().any(|line| line == "Use password instead"));
    assert_eq!(state.focus, Target::JellyfinUsePassword);

    // Password fallback switches to password entry and cancels the Quick Connect flow.
    let effects = state.activate();
    assert!(matches!(
        effects.as_slice(),
        [Effect::Jellyfin(Command::CancelAuth { .. })]
    ));
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Password);
    assert_eq!(state.focus, Target::JellyfinUsername);
    let labels = text(&scene(&state).draw);
    assert!(labels.iter().any(|line| line == "Username"));
    assert!(labels.iter().any(|line| line == "Password"));
    assert!(labels.iter().any(|line| line == "Sign in"));
    // Back returns to server entry and clears password/code drafts with a new generation.
    assert!(matches!(
        state.back().as_slice(),
        [Effect::Jellyfin(Command::CancelAuth { .. })]
    ));
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);

    // Connected saves normalized non-secret metadata and clears transient drafts.
    state.focus = Target::JellyfinConnect;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("validate");
    };
    let _ = state.jellyfin_event(Event::ServerValidated {
        generation: *generation,
        result: Ok(ServerInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            server_name: "Wohnzimmer".into(),
            version: "10.9".into(),
            product_name: "Jellyfin Server".into(),
            used_http_default: true,
            needs_http_consent: true,
        }),
    });
    state.focus = Target::ConfirmDelete;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::BeginQuickConnect { generation, .. })] = effects.as_slice()
    else {
        panic!("qc");
    };
    let _ = state.jellyfin_event(Event::QuickConnectStarted {
        generation: *generation,
        server_url: "http://jellyfin.local".into(),
        code: "654321".into(),
    });
    let qc_gen = *generation;
    let effects = state.jellyfin_event(Event::Connected {
        generation: qc_gen,
        session: SessionInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            account_id: "private-account".into(),
            account_name: "Alex".into(),
        },
    });
    assert!(saved_and_fetched_library(&effects), "{effects:?}");
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::Connected
    );
    assert_eq!(
        state.preferences.jellyfin_server_url,
        "http://jellyfin.local"
    );
    assert_eq!(state.preferences.jellyfin_server_name, "Wohnzimmer");
    assert_eq!(state.preferences.jellyfin_account_id, "private-account");
    assert_eq!(state.preferences.jellyfin_account_name, "Alex");
    assert!(!state.preferences.jellyfin_signed_out);
    assert!(!state.preferences.jellyfin_session_expired);
    assert!(state.jellyfin_quick_code.is_empty());
    assert_eq!(state.focus, Target::JellyfinPlayback);
    assert!(state.content_library_active);
    let dump = serde_json::to_string(&state.preferences.redacted_dump()).unwrap();
    assert!(!dump.contains("private-account"));
    assert!(!dump.contains("654321"));
    assert!(!dump.contains("http://jellyfin.local") || dump.contains("jellyfin_server_url"));
    assert!(!dump.to_ascii_lowercase().contains("token"));
    assert!(!dump.to_ascii_lowercase().contains("password"));
}

#[test]
fn web_tv_input_reads_and_toggles_like_the_system_row() {
    use crate::state::TvInput;
    let mut state = ready();
    assert_eq!(state.tv_input, TvInput::Unknown);
    assert_eq!(
        state.web_action("tv_input_status"),
        vec![Effect::TvInput(None)]
    );
    assert_eq!(state.tv_input, TvInput::Busy);
    // A running read or change is not started twice.
    assert!(state.web_action("tv_input_status").is_empty());
    assert!(state.web_action("tv_input").is_empty());
    state.tv_input_response(None, Ok(false));
    assert!(state.web_action("tv_input_status").is_empty());
    assert_eq!(
        state.web_action("tv_input"),
        vec![Effect::TvInput(Some(true))]
    );
    state.tv_input_response(Some(true), Ok(true));
    assert_eq!(
        crate::web_settings::TvInputStatus::of(state.tv_input),
        crate::web_settings::TvInputStatus::On
    );
    assert_eq!(
        state.web_action("tv_input"),
        vec![Effect::TvInput(Some(false))]
    );
}

#[test]
fn web_weather_size_and_style_move_the_widget_like_the_tv() {
    use crate::model::HomeWidget;
    let mut state = ready();
    let mut settings = crate::web_settings::Settings::of(&state.preferences);
    assert!(!settings.weather_small);
    settings.weather_small = true;
    assert_eq!(
        state.apply_web_settings(settings.clone()),
        vec![Effect::Save]
    );
    assert!(state.preferences.weather_small);
    // Growing back goes through the TV's relocation: the 2 × 2 widget always fits somewhere.
    settings.weather_small = false;
    state.apply_web_settings(settings);
    assert!(!state.preferences.weather_small);
    let position = state.preferences.widget_position(HomeWidget::Weather);
    assert!(
        state
            .preferences
            .can_place_widget(HomeWidget::Weather, position)
    );
}

#[test]
fn web_widgets_list_add_and_configure_further_widgets_like_the_tv() {
    use crate::model::{HomeWidget, WeatherStyle};
    use crate::web_settings::{WebWidget, WidgetChange};
    let mut state = ready();
    let listed = WebWidget::all(&state.preferences);
    // The four widgets, plus the next weather, crypto and stocks widget not yet created.
    let next = HomeWidget::ExtraWeather(0);
    let entry = listed.iter().find(|entry| entry.widget == next).unwrap();
    assert!(!entry.present && entry.weather.is_none() && entry.number == 2);
    // Only that next one can be added, not an arbitrary index.
    let far = WidgetChange::Add {
        widget: HomeWidget::ExtraWeather(5),
        column: 0,
        row: 2,
    };
    assert!(state.apply_web_widget(far).is_empty());
    assert!(state.preferences.extra_weather.is_empty());
    let free = (0..crate::model::HOME_GRID_CELLS)
        .filter_map(crate::model::WidgetPosition::from_cell)
        .find(|position| {
            let mut preferences = state.preferences.clone();
            preferences.prepare_widget(next);
            preferences.can_place_widget(next, *position)
        })
        .unwrap();
    let add = WidgetChange::Add {
        widget: next,
        column: free.column,
        row: free.row,
    };
    assert_eq!(state.apply_web_widget(add), vec![Effect::Save]);
    assert!(state.preferences.has_widget(next));
    // Its own settings, through the TV's size and style rules.
    let config = WidgetChange::Weather {
        widget: next,
        unit: crate::weather::Unit::Fahrenheit,
        style: WeatherStyle::ALL[0],
        small: true,
        show_location: false,
        show_icon: true,
        icons: crate::model::WeatherIconStyle::Kickstand,
    };
    assert_eq!(state.apply_web_widget(config), vec![Effect::Save]);
    let saved = state.preferences.weather_settings(next);
    assert!(saved.small && !saved.show_location);
    assert_eq!(saved.unit, crate::weather::Unit::Fahrenheit);
    let entry = WebWidget::all(&state.preferences)
        .into_iter()
        .find(|entry| entry.widget == next)
        .unwrap();
    assert_eq!(
        (entry.width, entry.height),
        (1, 1),
        "the grid shows the real size"
    );
    // A place for that widget leaves the first weather widget's place alone.
    let first = state.preferences.weather_location.clone();
    let place = crate::weather::Location {
        name: "Berlin".into(),
        region: String::new(),
        country: "Germany".into(),
        latitude: 52.5,
        longitude: 13.4,
    };
    assert_eq!(
        state.apply_web_weather_location(next, Some(place.clone())),
        vec![Effect::Save]
    );
    assert_eq!(
        state.preferences.weather_settings(next).location,
        Some(place)
    );
    assert_eq!(state.preferences.weather_location, first);
}

#[test]
fn web_market_widgets_take_checked_symbols_and_known_currencies() {
    use crate::model::HomeWidget;
    use crate::web_settings::WidgetChange;
    let mut state = ready();
    let market = |symbol: &str, currency: &str| WidgetChange::Market {
        widget: HomeWidget::Stocks,
        symbol: symbol.into(),
        currency: currency.into(),
    };
    assert_eq!(
        state.apply_web_widget(market(" aapl ", "EUR")),
        vec![Effect::Save]
    );
    assert_eq!(state.preferences.stocks.symbol, "AAPL");
    assert_eq!(state.preferences.stocks.currency, "EUR");
    assert!(
        state
            .apply_web_widget(market("not a symbol!", "EUR"))
            .is_empty()
    );
    assert!(state.apply_web_widget(market("MSFT", "XYZ")).is_empty());
    assert_eq!(state.preferences.stocks.symbol, "AAPL");
}

#[test]
fn paired_forecast_add_resize_and_reset_use_native_placement_without_installing_a_script() {
    use crate::model::{HomeWidget, WidgetPosition};
    use crate::web_settings::{WebWidget, WidgetChange};
    let mut state = ready();
    let widget = HomeWidget::WeatherForecast;
    let catalog = WebWidget::all(&state.preferences);
    let entry = catalog.iter().find(|entry| entry.widget == widget).unwrap();
    assert!(!entry.present && entry.lua.is_none());
    assert_eq!((entry.width, entry.height), (4, 2));
    let add = |column| WidgetChange::Add {
        widget,
        column,
        row: 1,
    };
    assert!(state.apply_web_widget(add(4)).is_empty());
    let small = serde_json::from_str(r#"{"action":"weather_forecast","small":true}"#).unwrap();
    assert_eq!(state.apply_web_widget(small), [Effect::Save]);
    assert_eq!(state.apply_web_widget(add(4)), [Effect::Save]);
    assert!(state.apply_web_widget(add(2)).is_empty());
    let mut restored: Preferences = serde_json::from_value(json!(state.preferences)).unwrap();
    restored.sanitize();
    assert_eq!(
        restored.widget_at(WidgetPosition { column: 5, row: 2 }),
        Some(widget)
    );
    let entry = WebWidget::all(&restored)
        .into_iter()
        .find(|entry| entry.widget == widget)
        .unwrap();
    assert!(entry.present);
    assert_eq!((entry.width, entry.height), (2, 2));
    let copy = luma_widget_runtime::Source {
        code: crate::widgets::export_source(&entry),
        ..Default::default()
    };
    let manifest = copy.inspect().unwrap();
    assert_eq!(manifest.name, "Weather Forecast");
    assert_eq!(manifest.width, 2);
    assert!(manifest.forecast);
    assert_eq!(
        state.apply_web_widget(WidgetChange::WeatherForecast { small: false }),
        [Effect::Save]
    );
    assert_eq!(state.preferences.widget_position(widget).column, 2);
    assert_eq!(state.preferences.widget_span(widget), (4, 2));
    assert_eq!(state.apply_web_widget(WidgetChange::Reset), [Effect::Save]);
    assert!(!state.preferences.has_widget(widget));
    assert!(state.preferences.lua_widgets.is_empty());
}

#[test]
fn web_widget_layout_follows_the_tv_placement_rules() {
    use crate::model::HomeWidget;
    use crate::web_settings::WidgetChange;
    let mut state = ready();
    // Weather is a 2×1 line below the greeting by default; the 4×1 greeting cannot move onto it.
    let blocked = WidgetChange::Move {
        widget: HomeWidget::Greeting,
        column: 0,
        row: 1,
    };
    assert!(state.apply_web_widget(blocked).is_empty());
    let moved = WidgetChange::Move {
        widget: HomeWidget::Greeting,
        column: 0,
        row: 3,
    };
    assert_eq!(state.apply_web_widget(moved), vec![Effect::Save]);
    assert_eq!(state.preferences.greeting_position.row, 3);
    // Off the grid, then back where it fits; removing keeps configuration.
    let remove = WidgetChange::Remove {
        widget: HomeWidget::Weather,
    };
    assert_eq!(state.apply_web_widget(remove), vec![Effect::Save]);
    assert!(!state.preferences.has_widget(HomeWidget::Weather));
    let outside = WidgetChange::Add {
        widget: HomeWidget::Weather,
        column: 5,
        row: 0,
    };
    assert!(
        state.apply_web_widget(outside).is_empty(),
        "a 2-wide widget cannot start in column 6"
    );
    let add = WidgetChange::Add {
        widget: HomeWidget::Weather,
        column: 0,
        row: 0,
    };
    assert_eq!(state.apply_web_widget(add), vec![Effect::Save]);
    assert!(state.preferences.has_widget(HomeWidget::Weather));
    assert_eq!(
        state.apply_web_widget(WidgetChange::Reset),
        vec![Effect::Save]
    );
    assert_eq!(
        state.preferences.greeting_position,
        HomeWidget::Greeting.default_position()
    );
}

#[test]
fn settings_app_cards_draw_shadows_faces_then_logos_like_the_drawer() {
    use crate::renderer::Draw;
    let mut state = ready();
    state.open(2);
    state.section = crate::state::APPS_SECTION;
    state.focus = Target::Sidebar(crate::state::APPS_SECTION);
    let draws = scene(&state).draw;
    let clip = draws
        .iter()
        .position(|draw| matches!(draw, Draw::Clip(Some(_))))
        .unwrap();
    let end = clip
        + draws[clip..]
            .iter()
            .position(|draw| matches!(draw, Draw::Clip(None)))
            .unwrap();
    let cards = &draws[clip..end];
    let last_shadow = cards
        .iter()
        .rposition(|draw| matches!(draw, Draw::Shadow(..)))
        .unwrap();
    let first_logo = cards
        .iter()
        .position(|draw| matches!(draw, Draw::Image(path, ..) | Draw::TintedImage(path, ..) if path.ends_with(".lvec")))
        .unwrap();
    let last_face = cards
        .iter()
        .rposition(|draw| {
            matches!(draw, Draw::AppImage(..))
                || matches!(draw, Draw::Image(path, ..) if !path.ends_with(".lvec"))
        })
        .unwrap();
    assert!(
        cards
            .iter()
            .filter(|draw| matches!(draw, Draw::Shadow(..)))
            .count()
            > 3
    );
    assert!(last_shadow < last_face && last_face < first_logo);
}

#[test]
fn jellyfin_password_fallback_errors_cancel_and_http_consent_clear_drafts() {
    use crate::jellyfin::{Command, ErrorKind, Event, JellyfinError, ServerInfo};
    use crate::state::{JellyfinAuthStage, TextField};
    let mut state = State::new(Preferences::default());
    state.set_inventory(demo_inventory(), None);
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    state.jellyfin_server_input = "http://jellyfin.local".into();
    state.focus = Target::JellyfinUsePassword;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("password fallback validates server");
    };
    let _ = state.jellyfin_event(Event::ServerValidated {
        generation: *generation,
        result: Ok(ServerInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            server_name: "Home".into(),
            version: "10".into(),
            product_name: "Jellyfin Server".into(),
            used_http_default: true,
            needs_http_consent: true,
        }),
    });
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Password);
    assert_eq!(state.focus, Target::JellyfinUsername);

    // Type username and password through the TV keyboard; password never renders raw.
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::Keyboard)));
    state.text("alice");
    assert_eq!(state.editing_text(), "alice");
    assert!(state.finish_text_input().is_empty());
    assert_eq!(state.focus, Target::JellyfinUsername);
    state.focus = Target::JellyfinPassword;
    state.activate();
    assert_eq!(state.keyboard_field, TextField::JellyfinPassword);
    state.text("s3cret!");
    let display = state.editing_display();
    assert!(display.starts_with('•'));
    assert!(!display.contains("s3cret"));
    let keyboard_scene = scene(&state);
    let keyboard_text = text(&keyboard_scene.draw);
    assert!(!keyboard_text.iter().any(|line| line.contains("s3cret")));
    assert!(keyboard_text.iter().any(|line| line.contains('•')));
    assert!(state.finish_text_input().is_empty());
    let row_scene = scene(&state);
    let labels = text(&row_scene.draw);
    assert!(!labels.iter().any(|line| line.contains("s3cret")));
    assert!(labels.iter().any(|line| line.contains('•')));

    // First Sign in on HTTP shows consent; Cancel clears password and keeps Password screen.
    state.focus = Target::JellyfinSignIn;
    assert_eq!(state.activate(), vec![]);
    assert!(matches!(state.overlay, Some(Overlay::JellyfinHttpConsent)));
    assert_eq!(state.focus, Target::CancelDelete);
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Password);
    let labels = text(&scene(&state).draw);
    assert!(labels.iter().any(|line| line.contains("HTTP")));
    assert!(!labels.iter().any(|line| line.contains("s3cret")));
    let cancel = state.activate();
    assert!(matches!(
        cancel.as_slice(),
        [Effect::Jellyfin(Command::CancelAuth { .. })]
    ));
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::JellyfinPassword);
    assert!(state.jellyfin_password_mask().is_empty());
    // Username is retained for retry.
    assert_eq!(state.jellyfin_username, "alice");

    // Re-enter password, consent Continue sends credentials once and clears the draft.
    state.activate();
    state.text("s3cret!");
    state.finish_text_input();
    state.focus = Target::JellyfinSignIn;
    assert_eq!(state.activate(), vec![]);
    state.focus = Target::ConfirmDelete;
    let effects = state.activate();
    let [
        Effect::Jellyfin(Command::AuthenticatePassword {
            generation,
            username,
            password,
            allow_http: true,
            ..
        }),
    ] = effects.as_slice()
    else {
        panic!("consent continue authenticates with password");
    };
    assert_eq!(username, "alice");
    assert_eq!(password, "s3cret!");
    let debug = format!("{:?}", effects);
    assert!(!debug.contains("s3cret"));
    assert!(state.jellyfin_password_mask().is_empty());
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::PasswordPending);
    let pending = text(&scene(&state).draw);
    assert!(pending.iter().any(|line| line.contains("Signing in")));

    // Invalid credentials vs network/server failures are distinguished.
    let _ = state.jellyfin_event(Event::PasswordFailed {
        generation: *generation,
        error: JellyfinError::new(ErrorKind::Unauthorized),
    });
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Password);
    assert_eq!(
        state.jellyfin_error_key(),
        Some("jellyfinErrorInvalidCredentials")
    );
    assert_eq!(state.focus, Target::JellyfinPassword);
    let labels = text(&scene(&state).draw);
    assert!(
        labels
            .iter()
            .any(|line| line.contains("Invalid username or password"))
    );
    // Stale failure generation is ignored.
    let _ = state.jellyfin_event(Event::PasswordFailed {
        generation: *generation,
        error: JellyfinError::new(ErrorKind::ServerError),
    });
    assert_eq!(
        state.jellyfin_error_key(),
        Some("jellyfinErrorInvalidCredentials")
    );

    // Retry with network error.
    state.activate();
    state.text("s3cret!");
    state.finish_text_input();
    state.focus = Target::JellyfinSignIn;
    assert_eq!(state.activate(), vec![]);
    state.focus = Target::ConfirmDelete;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::AuthenticatePassword { generation, .. })] = effects.as_slice()
    else {
        panic!("retry auth");
    };
    let _ = state.jellyfin_event(Event::PasswordFailed {
        generation: *generation,
        error: JellyfinError::new(ErrorKind::Unreachable),
    });
    assert_eq!(state.jellyfin_error_key(), Some("jellyfinErrorNetwork"));
    let labels = text(&scene(&state).draw);
    assert!(
        labels
            .iter()
            .any(|line| line.contains("Network or server error"))
    );

    // Back clears drafts/error, cancels the flow generation, and returns to server entry.
    let old_generation = *generation;
    let effects = state.back();
    let [Effect::Jellyfin(Command::CancelAuth { generation })] = effects.as_slice() else {
        panic!("back cancels auth");
    };
    assert!(*generation > old_generation);
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);
    assert_eq!(state.focus, Target::JellyfinConnect);
    assert!(state.jellyfin_password_mask().is_empty());
    assert_eq!(state.jellyfin_username, "");
    assert_eq!(state.jellyfin_error_key(), None);
    let dump = serde_json::to_string(&state.preferences.redacted_dump()).unwrap();
    assert!(!dump.contains("s3cret"));
}

#[test]
fn jellyfin_signout_failure_shows_retry_and_keeps_connected_session() {
    use crate::jellyfin::{Command, ErrorKind, Event, JellyfinError};
    use crate::state::JellyfinAuthStage;
    let mut state = ready();
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    state.focus = Target::JellyfinSignOut;
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::JellyfinSignOut)));
    state.focus = Target::ConfirmDelete;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::SignOut { generation })] = effects.as_slice() else {
        panic!("confirm sends sign-out");
    };
    let first_generation = *generation;
    assert!(state.jellyfin_signout_pending());
    let labels = text(&scene(&state).draw);
    assert!(labels.iter().any(|line| line.contains("Signing out")));
    let failed = state.jellyfin_event(Event::SignOutFailed {
        generation: first_generation,
        error: JellyfinError::new(ErrorKind::SignoutDeleteFailed),
    });
    assert!(failed.is_empty());
    assert!(!state.jellyfin_signout_pending());
    assert!(matches!(state.overlay, Some(Overlay::JellyfinSignOut)));
    assert_eq!(state.focus, Target::ConfirmDelete);
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::Connected
    );
    assert_eq!(state.preferences.jellyfin_account_id, "test-account");
    assert!(!state.preferences.jellyfin_signed_out);
    let scene = scene(&state);
    let labels = text(&scene.draw);
    assert!(labels.iter().any(|line| line.contains("Sign-out failed")));
    assert!(labels.iter().any(|line| line == "Try again"));
    // Retry dispatches a new sign-out generation; stale failure/events are ignored.
    let effects = state.activate();
    let [Effect::Jellyfin(Command::SignOut { generation })] = effects.as_slice() else {
        panic!("retry sends sign-out");
    };
    assert!(*generation > first_generation);
    let retry_generation = *generation;
    assert!(
        state
            .jellyfin_event(Event::SignedOut {
                generation: first_generation,
                cache_stale: false,
            })
            .is_empty()
    );
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::Connected
    );
    assert_eq!(
        state.jellyfin_event(Event::SignedOut {
            generation: retry_generation,
            cache_stale: false,
        }),
        vec![Effect::Save]
    );
    assert!(state.overlay.is_none());
    assert!(state.preferences.jellyfin_signed_out);
    assert!(state.preferences.jellyfin_account_id.is_empty());
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::NotConnected
    );
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);
    assert_eq!(state.focus, Target::JellyfinConnect);
    assert_eq!(
        state.preferences.jellyfin_server_url,
        "http://jellyfin.local"
    );
    assert_eq!(state.preferences.jellyfin_server_name, "Home Jellyfin");
}

#[test]
fn jellyfin_restore_and_signed_out_preferences_sanitize_without_fallback() {
    use crate::jellyfin::{Command, Event, RestoredSession};
    use crate::state::JellyfinAuthStage;
    // Signed-out account metadata is discarded on load.
    let mut preferences: Preferences = serde_json::from_value(serde_json::json!({
        "jellyfin_account_id": "old-account",
        "jellyfin_account_name": "Old account",
        "jellyfin_server_url": "http://jellyfin.local",
        "jellyfin_server_name": "Old server",
        "jellyfin_signed_out": true
    }))
    .unwrap();
    preferences.sanitize();
    assert!(preferences.jellyfin_account_id.is_empty());
    assert!(preferences.jellyfin_account_name.is_empty());
    let mut state = State::new(preferences);
    state.set_inventory(demo_inventory(), None);
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::NotConnected
    );
    assert!(state.jellyfin_account_name().is_empty());
    assert!(state.home_rows().is_empty());
    let preferences: Preferences = serde_json::from_value(serde_json::json!({
        "jellyfin_session_expired": true
    }))
    .unwrap();
    assert!(preferences.jellyfin_session_expired);

    // Startup restore uses a fresh generation; stale events and None leave prefs untouched.
    let mut state = State::new(Preferences::default());
    state.set_inventory(demo_inventory(), None);
    let effects = state.jellyfin_startup_restore();
    let [Effect::Jellyfin(Command::RestoreSession { generation })] = effects.as_slice() else {
        panic!("startup restore command");
    };
    assert_eq!(*generation, 1);
    assert!(
        state
            .jellyfin_event(Event::SessionRestored {
                generation: 2,
                result: Ok(Some(RestoredSession {
                    server_url: "http://wrong.local".into(),
                    server_id: String::new(),
                    account_id: "wrong".into(),
                })),
            })
            .is_empty()
    );
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::NotConnected
    );
    let restored = state.jellyfin_event(Event::SessionRestored {
        generation: *generation,
        result: Ok(Some(RestoredSession {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            account_id: "real-account".into(),
        })),
    });
    assert!(saved_and_fetched_library(&restored), "{restored:?}");
    assert_eq!(
        state.preferences.jellyfin_server_url,
        "http://jellyfin.local"
    );
    assert_eq!(state.preferences.jellyfin_account_id, "real-account");
    assert!(!state.preferences.jellyfin_signed_out);
    assert!(!state.preferences.jellyfin_session_expired);
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::Connected
    );
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Closed);
    let dump = state.preferences.redacted_dump();
    assert!(dump.get("jellyfin_account_id").is_none());
    assert!(!dump.to_string().contains("real-account"));

    // Missing credentials at startup clear stale account metadata; a retained expiry stays expired.
    let mut stale = State::new(Preferences {
        jellyfin_server_url: "http://jellyfin.local".into(),
        jellyfin_server_name: "Room".into(),
        jellyfin_account_name: "Stale".into(),
        jellyfin_account_id: "stale-account".into(),
        ..Default::default()
    });
    stale.set_inventory(demo_inventory(), None);
    assert_eq!(
        stale.jellyfin_status(),
        crate::state::JellyfinStatus::Connected
    );
    let effects = stale.jellyfin_startup_restore();
    let [Effect::Jellyfin(Command::RestoreSession { generation })] = effects.as_slice() else {
        panic!("stale restore command");
    };
    assert_eq!(
        stale.jellyfin_event(Event::SessionRestored {
            generation: *generation,
            result: Ok(None),
        }),
        vec![Effect::Save]
    );
    assert_eq!(
        stale.jellyfin_status(),
        crate::state::JellyfinStatus::NotConnected
    );
    assert!(stale.preferences.jellyfin_account_id.is_empty());
    assert!(stale.preferences.jellyfin_account_name.is_empty());
    assert_eq!(stale.preferences.jellyfin_server_name, "Room");
    assert_eq!(
        crate::web_content(&stale).status,
        crate::web_settings::ContentStatus::NotConnected
    );

    let mut expired = State::new(Preferences {
        jellyfin_account_id: "expired-account".into(),
        jellyfin_session_expired: true,
        ..Default::default()
    });
    expired.set_inventory(demo_inventory(), None);
    let effects = expired.jellyfin_startup_restore();
    let [Effect::Jellyfin(Command::RestoreSession { generation })] = effects.as_slice() else {
        panic!("expired restore command");
    };
    assert_eq!(
        expired.jellyfin_event(Event::SessionRestored {
            generation: *generation,
            result: Ok(None),
        }),
        vec![Effect::Save]
    );
    assert_eq!(
        expired.jellyfin_status(),
        crate::state::JellyfinStatus::SessionExpired
    );
    assert!(expired.preferences.jellyfin_account_id.is_empty());
    assert!(!expired.preferences.jellyfin_signed_out);
    assert_eq!(
        crate::web_content(&expired).status,
        crate::web_settings::ContentStatus::SessionExpired
    );
}

#[test]
fn startup_restore_survives_opening_and_leaving_jellyfin_settings() {
    use crate::jellyfin::{Command, Event, RestoredSession};
    let mut state = State::new(Preferences {
        jellyfin_server_url: "http://jellyfin.local".into(),
        jellyfin_server_name: "Room".into(),
        jellyfin_account_name: "Alice".into(),
        jellyfin_account_id: "real-account".into(),
        ..Default::default()
    });
    state.set_inventory(demo_inventory(), None);
    let effects = state.jellyfin_startup_restore();
    let [Effect::Jellyfin(Command::RestoreSession { generation })] = effects.as_slice() else {
        panic!("startup restore command");
    };
    let generation = *generation;

    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    let entered = state.activate();
    assert!(
        entered.iter().all(|effect| !matches!(
            effect,
            Effect::Jellyfin(
                Command::CancelAuth { .. }
                    | Command::DiscoverServers { .. }
                    | Command::RestoreSession { .. }
            )
        )),
        "entering settings must not supersede startup restore: {entered:?}"
    );
    state.open(0);
    assert!(
        state
            .take_deferred_effects()
            .iter()
            .all(|effect| !matches!(effect, Effect::Jellyfin(Command::CancelAuth { .. }))),
        "leaving settings must not cancel startup restore"
    );

    let restored = state.jellyfin_event(Event::SessionRestored {
        generation,
        result: Ok(Some(RestoredSession {
            server_url: "http://jellyfin.local".into(),
            server_id: String::new(),
            account_id: "real-account".into(),
        })),
    });
    assert!(
        restored.iter().any(|effect| matches!(
            effect,
            Effect::Jellyfin(Command::FetchLibrary { rows, .. }) if rows.iter().any(|row| *row)
        )),
        "restore result must still trigger the initial library fetch: {restored:?}"
    );
}

#[test]
fn home_row_changes_during_restore_only_save_and_keep_restore_alive() {
    use crate::discovery::home::JellyfinHomeRow;
    use crate::jellyfin::{Command, Event, RestoredSession};
    let mut state = State::new(Preferences {
        jellyfin_server_url: "http://jellyfin.local".into(),
        jellyfin_server_name: "Room".into(),
        jellyfin_account_name: "Alice".into(),
        jellyfin_account_id: "real-account".into(),
        ..Default::default()
    });
    state.set_inventory(demo_inventory(), None);
    let effects = state.jellyfin_startup_restore();
    let [Effect::Jellyfin(Command::RestoreSession { generation })] = effects.as_slice() else {
        panic!("startup restore command");
    };
    let generation = *generation;

    state.focus = Target::JellyfinHomeRow(JellyfinHomeRow::NextUp);
    assert_eq!(state.activate(), vec![Effect::Save]);
    let mut rows = state.preferences.jellyfin_home_rows;
    rows.recently_added = !rows.recently_added;
    assert_eq!(state.apply_web_jellyfin_home_rows(rows), vec![Effect::Save]);
    let expected_rows = [rows.continue_watching, rows.next_up, rows.recently_added];

    let restored = state.jellyfin_event(Event::SessionRestored {
        generation,
        result: Ok(Some(RestoredSession {
            server_url: "http://jellyfin.local".into(),
            server_id: String::new(),
            account_id: "real-account".into(),
        })),
    });
    assert_eq!(state.preferences.jellyfin_home_rows, rows);
    assert!(
        restored.iter().any(|effect| matches!(
            effect,
            Effect::Jellyfin(Command::FetchLibrary { rows, .. }) if rows == &expected_rows
        )),
        "restore must still apply the current row flags after row toggles: {restored:?}"
    );
}

#[test]
fn startup_restore_failure_repairs_open_jellyfin_settings() {
    use crate::jellyfin::{Command, Event};
    use crate::state::JellyfinAuthStage;
    let mut state = State::new(Preferences {
        jellyfin_server_url: "http://jellyfin.local".into(),
        jellyfin_server_name: "Room".into(),
        jellyfin_account_name: "Alice".into(),
        jellyfin_account_id: "real-account".into(),
        ..Default::default()
    });
    state.set_inventory(demo_inventory(), None);
    let effects = state.jellyfin_startup_restore();
    let [Effect::Jellyfin(Command::RestoreSession { generation })] = effects.as_slice() else {
        panic!("startup restore command");
    };
    let generation = *generation;
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Closed);

    let effects = state.jellyfin_event(Event::SessionRestored {
        generation,
        result: Ok(None),
    });
    assert!(!effects.is_empty());
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);
    assert_eq!(state.focus, Target::JellyfinConnect);
    assert_eq!(state.jellyfin_server_input, "http://jellyfin.local");
    assert!(
        state
            .jellyfin_setting_targets()
            .contains(&Target::JellyfinConnect)
    );
}

#[test]
fn startup_restore_survives_back_from_nonconnected_settings() {
    use crate::jellyfin::{Command, Event, RestoredSession};
    use crate::state::Subpage;
    let mut state = State::new(Preferences::default());
    state.set_inventory(demo_inventory(), None);
    let effects = state.jellyfin_startup_restore();
    let [Effect::Jellyfin(Command::RestoreSession { generation })] = effects.as_slice() else {
        panic!("startup restore command");
    };
    let generation = *generation;
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    assert_eq!(state.subpage, Some(Subpage::Jellyfin));

    let effects = state.back();
    assert!(
        effects.iter().all(|effect| !matches!(
            effect,
            Effect::Jellyfin(Command::CancelAuth { .. } | Command::DiscoverServers { .. })
        )),
        "back must leave the pending startup restore alone: {effects:?}"
    );
    assert!(state.subpage.is_none());
    let restored = state.jellyfin_event(Event::SessionRestored {
        generation,
        result: Ok(Some(RestoredSession {
            server_url: "http://jellyfin.local".into(),
            server_id: String::new(),
            account_id: "real-account".into(),
        })),
    });
    assert!(restored.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(Command::FetchLibrary { rows, .. }) if rows.iter().any(|row| *row)
    )));
}

#[test]
fn startup_restore_pending_clears_when_refresh_supersedes_it() {
    use crate::jellyfin::{Command, Event, RestoredSession};
    let mut state = State::new(Preferences::default());
    state.set_inventory(demo_inventory(), None);
    let effects = state.jellyfin_startup_restore();
    let [Effect::Jellyfin(Command::RestoreSession { generation })] = effects.as_slice() else {
        panic!("startup restore command");
    };
    let restore_generation = *generation;
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();

    let effects = state.jellyfin_start_discovery();
    let [Effect::Jellyfin(Command::DiscoverServers { generation, .. })] = effects.as_slice() else {
        panic!("discovery command");
    };
    let discovery_generation = *generation;
    assert_ne!(discovery_generation, restore_generation);
    assert!(
        state
            .jellyfin_event(Event::SessionRestored {
                generation: restore_generation,
                result: Ok(Some(RestoredSession {
                    server_url: "http://jellyfin.local".into(),
                    server_id: String::new(),
                    account_id: "real-account".into(),
                })),
            })
            .is_empty()
    );
    assert!(
        state
            .jellyfin_event(Event::ServersDiscovered {
                generation: discovery_generation,
                result: Ok(Vec::new()),
            })
            .is_empty()
    );
    assert!(!state.jellyfin_busy());
}

#[test]
fn jellyfin_auth_keyboard_navigation_and_leave_cancel_generations() {
    use crate::jellyfin::Command;
    use crate::state::{JellyfinAuthStage, TextField};
    let mut state = State::new(Preferences::default());
    state.set_inventory(demo_inventory(), None);
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    assert_eq!(state.focus, Target::JellyfinConnect);
    // Remote focus traverses server, Connect and password fallback in order.
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::JellyfinServer);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::JellyfinConnect);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::JellyfinUsePassword);
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::JellyfinConnect);

    // Server keyboard edits the draft and Clear/Done work; saved URL prefills on re-entry.
    state.preferences.jellyfin_server_url = "http://saved.local".into();
    state.focus = Target::ContentJellyfin;
    state.activate();
    assert_eq!(state.jellyfin_server_input, "http://saved.local");
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::JellyfinServer);
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::Keyboard)));
    assert_eq!(state.keyboard_field, TextField::JellyfinServer);
    state.text("/jellyfin");
    assert_eq!(state.editing_text(), "http://saved.local/jellyfin");
    state.focus = Target::Key(38);
    state.activate();
    assert_eq!(state.editing_text(), "");
    state.text("http://typed.local");
    state.focus = Target::Key(39);
    assert!(state.activate().is_empty());
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::JellyfinServer);
    assert_eq!(state.jellyfin_server_input, "http://typed.local");

    // Leaving the page cancels any active generation and clears transient drafts.
    state.focus = Target::JellyfinConnect;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("validate");
    };
    let active_generation = *generation;
    // Ignore a second auth command while validation is in flight.
    state.focus = Target::JellyfinUsePassword;
    assert_eq!(state.activate(), vec![]);
    state.focus = Target::JellyfinConnect;
    let effects = state.back();
    let [Effect::Jellyfin(Command::CancelAuth { generation })] = effects.as_slice() else {
        panic!("back cancels active validation");
    };
    assert!(*generation > active_generation);
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);
    // Requesting password fallback validates under a fresh generation.
    state.focus = Target::JellyfinUsePassword;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("validate password");
    };
    let active_generation = *generation;
    let effects = state.back();
    let [Effect::Jellyfin(Command::CancelAuth { generation })] = effects.as_slice() else {
        panic!("back cancels password validation");
    };
    assert!(*generation > active_generation);
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);
    // Back from idle server entry closes the subpage and cancels with a fresh generation.
    let effects = state.back();
    let [Effect::Jellyfin(Command::CancelAuth { generation })] = effects.as_slice() else {
        panic!("leaving subpage cancels");
    };
    assert!(*generation > active_generation);
    assert_eq!(state.subpage, None);
    assert_eq!(state.focus, Target::ContentJellyfin);
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Closed);
    assert_eq!(state.jellyfin_server_input, "");

    // Home relaunch while auth is active also cancels and clears drafts.
    state.focus = Target::ContentJellyfin;
    state.activate();
    state.jellyfin_server_input = "http://jellyfin.local".into();
    state.focus = Target::JellyfinConnect;
    let _ = state.activate();
    let effects = state.return_home();
    let [Effect::Jellyfin(Command::CancelAuth { .. })] = effects.as_slice() else {
        panic!("Home relaunch cancels active auth");
    };
    assert_eq!(state.page, crate::state::Page::Home);
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Closed);
    assert_eq!(state.jellyfin_server_input, "");
}

#[test]
fn jellyfin_http_consent_per_flow_and_model_redaction() {
    use crate::jellyfin::{Command, Event, ServerInfo};
    use crate::state::JellyfinAuthStage;
    let mut state = State::new(Preferences::default());
    state.set_inventory(demo_inventory(), None);
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    state.jellyfin_server_input = "http://jellyfin.local".into();
    state.focus = Target::JellyfinConnect;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("validate");
    };
    let _ = state.jellyfin_event(Event::ServerValidated {
        generation: *generation,
        result: Ok(ServerInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            server_name: "Home".into(),
            version: "10".into(),
            product_name: "Jellyfin Server".into(),
            used_http_default: true,
            needs_http_consent: true,
        }),
    });
    assert!(matches!(state.overlay, Some(Overlay::JellyfinHttpConsent)));
    // Nothing about the one-flow consent was persisted.
    assert!(
        !serde_json::to_string(&state.preferences)
            .unwrap()
            .contains("allow_http")
    );
    assert!(
        !state
            .preferences
            .redacted_dump()
            .to_string()
            .contains("allow_http")
    );
    assert!(
        !state
            .preferences
            .redacted_dump()
            .to_string()
            .contains("http_consent")
    );
    assert!(state.back().len() == 1);
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);
    assert!(state.overlay.is_none());
    // A new flow asks again rather than remembering consent.
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("validate again");
    };
    let _ = state.jellyfin_event(Event::ServerValidated {
        generation: *generation,
        result: Ok(ServerInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            server_name: "Home".into(),
            version: "10".into(),
            product_name: "Jellyfin Server".into(),
            used_http_default: true,
            needs_http_consent: true,
        }),
    });
    assert!(matches!(state.overlay, Some(Overlay::JellyfinHttpConsent)));
    state.focus = Target::ConfirmDelete;
    let effects = state.activate();
    let [
        Effect::Jellyfin(Command::BeginQuickConnect {
            generation,
            allow_http: true,
            ..
        }),
    ] = effects.as_slice()
    else {
        panic!("consent allows this flow");
    };
    let _ = state.jellyfin_event(Event::QuickConnectStarted {
        generation: *generation,
        server_url: "http://jellyfin.local".into(),
        code: "424242".into(),
    });
    assert_eq!(state.jellyfin_quick_code, "424242");
    // Leaving clears QC code and password drafts; dump redaction includes it.
    let effects = state.back();
    assert!(matches!(
        effects.as_slice(),
        [Effect::Jellyfin(Command::CancelAuth { .. })]
    ));
    assert!(state.jellyfin_quick_code.is_empty());
    assert_eq!(
        state.jellyfin_redact_text("nothing secret"),
        "nothing secret"
    );
    let prefs: Preferences = serde_json::from_value(serde_json::json!({
        "jellyfin_password": "pw",
        "jellyfin_quick_code": "123456",
        "jellyfin_token": "tok",
        "jellyfin_account_id": "acct",
        "jellyfin_server_url": "http://jellyfin.local",
        "jellyfin_session_expired": true
    }))
    .unwrap();
    let redacted = prefs.redacted_dump().to_string();
    for secret in [
        "jellyfin_password",
        "jellyfin_quick_code",
        "jellyfin_token",
        "jellyfin_account_id",
        "acct",
        "123456",
        "pw",
        "tok",
    ] {
        assert!(
            !redacted.contains(secret),
            "redacted dump leaked {secret}: {redacted}"
        );
    }
    assert!(redacted.contains("jellyfin_server_url"));
    assert!(redacted.contains("jellyfin_session_expired"));
}

#[test]
fn jellyfin_worker_and_state_loopback_quick_connect_signout_flow() {
    use crate::jellyfin::{Client, Command, Event, Service, ServiceConfig};
    use crate::state::JellyfinAuthStage;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::Duration,
    };
    let directory = std::env::temp_dir().join(format!(
        "luma-jellyfin-state-loopback-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let preferences_path = directory.join("preferences.json");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let server_stop = stop.clone();
    let server = thread::spawn(move || {
        while !server_stop.load(Ordering::SeqCst) {
            let Ok((mut stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(2));
                continue;
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buffer = vec![0u8; 8192];
            let read = stream.read(&mut buffer).unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]);
            let line = request.lines().next().unwrap_or("");
            let mut parts = line.split_whitespace();
            let method = parts.next().unwrap_or("");
            let target = parts.next().unwrap_or("");
            let path = target.split('?').next().unwrap_or(target);
            let (status, content_type, body) = match (method, path) {
                ("GET", "/System/Info/Public") => (
                    200,
                    "application/json",
                    serde_json::json!({
                        "ProductName": "Jellyfin Server",
                        "Id": "srv-loop",
                        "ServerName": "Loopback",
                        "Version": "10.9.0"
                    })
                    .to_string(),
                ),
                ("GET", "/QuickConnect/Enabled") => (200, "application/json", "true".into()),
                ("POST", "/QuickConnect/Initiate") => (
                    200,
                    "application/json",
                    serde_json::json!({
                        "Secret": "qc-secret",
                        "Code": "246810",
                        "Authenticated": false
                    })
                    .to_string(),
                ),
                ("GET", "/QuickConnect/Connect") => (
                    200,
                    "application/json",
                    serde_json::json!({
                        "Secret": "qc-secret",
                        "Code": "246810",
                        "Authenticated": true
                    })
                    .to_string(),
                ),
                ("POST", "/Users/AuthenticateWithQuickConnect") => (
                    200,
                    "application/json",
                    serde_json::json!({
                        "User": { "Id": "acct-loop", "Name": "Loop" },
                        "AccessToken": "loop-token",
                        "ServerId": "srv-loop"
                    })
                    .to_string(),
                ),
                ("POST", "/Sessions/Logout") => (204, "application/json", String::new()),
                _ => (404, "application/json", "{}".into()),
            };
            let response = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        assert!(Client::new(&preferences_path, Some("http://example.com:8096")).is_err());
        let client = Client::new(&preferences_path, Some(&origin)).unwrap();
        let service = Service::with_config(
            client,
            &preferences_path,
            ServiceConfig {
                quick_connect_poll_initial: Duration::from_millis(10),
                quick_connect_poll_backoff: Duration::from_millis(50),
                quick_connect_max_duration: Duration::from_secs(5),
            },
        );
        let mut state = State::new(Preferences::default());
        state.set_inventory(demo_inventory(), None);
        state.open(2);
        state.section = crate::state::CONTENT_SECTION;
        state.focus = Target::ContentJellyfin;
        state.activate();
        let send = |effects: Vec<Effect>| {
            for effect in effects {
                if let Effect::Jellyfin(command) = effect {
                    match &command {
                        Command::SignOut { .. } | Command::CancelAuth { .. } => {
                            service.send(command);
                        }
                        _ => service.send(command),
                    }
                }
            }
        };
        send(state.jellyfin_startup_restore());
        let restored = service
            .receiver
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        assert!(matches!(restored, Event::SessionRestored { .. }));
        assert!(state.jellyfin_event(restored).is_empty());

        state.jellyfin_server_input = origin.clone();
        state.focus = Target::JellyfinConnect;
        send(state.activate());
        let validated = service
            .receiver
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        assert!(
            matches!(validated, Event::ServerValidated { result: Ok(_), .. }),
            "{validated:?}"
        );
        assert!(state.jellyfin_event(validated).is_empty());
        assert!(matches!(state.overlay, Some(Overlay::JellyfinHttpConsent)));

        state.focus = Target::ConfirmDelete;
        send(state.activate());
        let started = service
            .receiver
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        assert!(
            matches!(started, Event::QuickConnectStarted { .. }),
            "{started:?}"
        );
        assert!(state.jellyfin_event(started).is_empty());
        assert_eq!(state.jellyfin_stage, JellyfinAuthStage::QuickConnect);
        assert_eq!(state.jellyfin_quick_code, "246810");
        let connected = service
            .receiver
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        assert!(
            matches!(connected, Event::Connected { .. }),
            "{connected:?}"
        );
        let effects = state.jellyfin_event(connected);
        assert!(saved_and_fetched_library(&effects), "{effects:?}");
        assert_eq!(
            state.jellyfin_status(),
            crate::state::JellyfinStatus::Connected
        );
        assert_eq!(state.preferences.jellyfin_server_name, "Loopback");
        assert_eq!(state.preferences.jellyfin_server_url, origin);
        assert_eq!(state.preferences.jellyfin_account_name, "Loop");
        assert_eq!(state.preferences.jellyfin_account_id, "acct-loop");
        assert!(crate::jellyfin::credentials_path(&preferences_path).exists());

        // Sign out deletes local credentials through the real worker.
        state.focus = Target::JellyfinSignOut;
        state.activate();
        state.focus = Target::ConfirmDelete;
        send(state.activate());
        let signed_out = service
            .receiver
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        assert!(
            matches!(signed_out, Event::SignedOut { .. }),
            "{signed_out:?}"
        );
        assert_eq!(state.jellyfin_event(signed_out), vec![Effect::Save]);
        assert_eq!(
            state.jellyfin_status(),
            crate::state::JellyfinStatus::NotConnected
        );
        assert!(state.preferences.jellyfin_signed_out);
        assert!(state.preferences.jellyfin_account_id.is_empty());
        assert_eq!(state.preferences.jellyfin_server_url, origin);
        assert!(!crate::jellyfin::credentials_path(&preferences_path).exists());
        drop(service);
    }));
    stop.store(true, Ordering::SeqCst);
    let _ = server.join();
    let _ = std::fs::remove_dir_all(&directory);
    if let Err(payload) = result {
        std::panic::resume_unwind(payload);
    }
}

#[test]
fn jellyfin_session_expiry_clears_account_persists_gate_and_blocks_rejected_restore() {
    use crate::jellyfin::{Command, ErrorKind, Event, JellyfinError, RestoredSession};
    use crate::state::JellyfinAuthStage;
    let mut state = ready();
    state.preferences.jellyfin_playback_app = "org.jellyfin.webos".into();
    state.preferences.jellyfin_home_rows.next_up = false;
    state.preferences.jellyfin_server_url = "http://jellyfin.local".into();
    state.preferences.jellyfin_server_name = "Home Jellyfin".into();
    state.preferences.jellyfin_account_id = "test-account".into();
    state.preferences.jellyfin_account_name = "Alex".into();
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    let effects = state.jellyfin_token_rejected();
    let [Effect::Jellyfin(Command::TokenRejected { generation })] = effects.as_slice() else {
        panic!("token rejection command");
    };
    let expired = state.jellyfin_event(Event::SessionExpired {
        generation: *generation,
        credential_delete_failed: true,
        cache_stale: true,
    });
    assert_eq!(expired, vec![Effect::Save]);
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::SessionExpired
    );
    assert!(state.preferences.jellyfin_session_expired);
    assert!(state.preferences.jellyfin_credential_delete_failed);
    assert!(state.preferences.jellyfin_cache_stale);
    assert!(state.preferences.jellyfin_account_id.is_empty());
    assert!(state.preferences.jellyfin_account_name.is_empty());
    assert_eq!(
        state.preferences.jellyfin_server_url,
        "http://jellyfin.local"
    );
    assert_eq!(state.preferences.jellyfin_server_name, "Home Jellyfin");
    assert_eq!(
        state.preferences.jellyfin_playback_app,
        "org.jellyfin.webos"
    );
    assert!(!state.preferences.jellyfin_home_rows.next_up);
    assert_eq!(state.jellyfin_error_key(), Some("jellyfinErrorCredential"));
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Server);
    assert_eq!(state.focus, Target::JellyfinConnect);
    assert_eq!(state.jellyfin_server_input, "http://jellyfin.local");
    assert!(state.home_rows().is_empty());

    // Restart with a rejected token still on disk: the expired gate persists,
    // account metadata stays clear and deletion is retried under a new generation.
    let mut restarted = State::new(state.preferences.clone());
    restarted.set_inventory(demo_inventory(), None);
    let effects = restarted.jellyfin_startup_restore();
    let [
        Effect::Jellyfin(Command::RestoreSession {
            generation: restore_generation,
        }),
        Effect::Jellyfin(Command::ClearCache {
            generation: clear_generation,
        }),
    ] = effects.as_slice()
    else {
        panic!("startup restore + stale cache retry expected: {effects:?}");
    };
    assert_eq!(restore_generation, clear_generation);
    let effects = restarted.jellyfin_event(Event::SessionRestored {
        generation: *restore_generation,
        result: Ok(Some(RestoredSession {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            account_id: "rejected-account".into(),
        })),
    });
    let rejected_generation = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Jellyfin(Command::TokenRejected { generation }) => Some(*generation),
            _ => None,
        })
        .expect("expired restore must retry credential deletion");
    assert!(rejected_generation > *restore_generation);
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(Command::ClearCache { generation })
            if *generation == rejected_generation
    )));
    assert!(restarted.preferences.jellyfin_session_expired);
    assert!(!restarted.preferences.jellyfin_signed_out);
    assert!(restarted.preferences.jellyfin_account_id.is_empty());
    assert!(restarted.preferences.jellyfin_account_name.is_empty());
    assert_eq!(
        restarted.jellyfin_status(),
        crate::state::JellyfinStatus::SessionExpired
    );
    assert_eq!(
        restarted.jellyfin_error_key(),
        Some("jellyfinErrorCredential")
    );
    assert_eq!(restarted.jellyfin_server_url(), "http://jellyfin.local");

    // A successful retried delete clears the failure flags while staying expired.
    let effects = restarted.jellyfin_event(Event::SessionExpired {
        generation: rejected_generation,
        credential_delete_failed: false,
        cache_stale: false,
    });
    assert_eq!(effects, vec![Effect::Save]);
    assert!(!restarted.preferences.jellyfin_credential_delete_failed);
    assert!(!restarted.preferences.jellyfin_cache_stale);
    assert!(restarted.preferences.jellyfin_session_expired);
    assert_eq!(restarted.jellyfin_error_key(), None);
    assert_eq!(
        restarted.jellyfin_status(),
        crate::state::JellyfinStatus::SessionExpired
    );

    // A credential read error under the expired gate is surfaced and retried too.
    let mut unreadable = State::new(restarted.preferences.clone());
    let effects = unreadable.jellyfin_startup_restore();
    let [
        Effect::Jellyfin(Command::RestoreSession { generation, .. }),
        ..,
    ] = effects.as_slice()
    else {
        panic!("restore expected");
    };
    let effects = unreadable.jellyfin_event(Event::SessionRestored {
        generation: *generation,
        result: Err(JellyfinError::new(ErrorKind::CredentialError)),
    });
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Jellyfin(Command::TokenRejected { .. })))
    );
    assert!(unreadable.preferences.jellyfin_credential_delete_failed);
    assert_eq!(
        unreadable.jellyfin_error_key(),
        Some("jellyfinErrorCredential")
    );
    assert!(unreadable.preferences.jellyfin_session_expired);
}

#[test]
fn jellyfin_cache_stale_surfaces_and_retries_on_sign_out_startup_and_clear() {
    use crate::jellyfin::{Command, ErrorKind, Event, JellyfinError};
    // Sign-out with stale cache reports error and retries ClearCache.
    let mut state = ready();
    let effects = state.apply_web_jellyfin_sign_out();
    let [Effect::Jellyfin(Command::SignOut { generation })] = effects.as_slice() else {
        panic!("web signout command");
    };
    let effects = state.jellyfin_event(Event::SignedOut {
        generation: *generation,
        cache_stale: true,
    });
    assert_eq!(
        effects,
        vec![
            Effect::Save,
            Effect::Jellyfin(Command::ClearCache {
                generation: *generation,
            }),
        ]
    );
    assert!(state.preferences.jellyfin_cache_stale);
    assert_eq!(state.jellyfin_error_key(), Some("jellyfinErrorCache"));
    let effects = state.jellyfin_event(Event::CacheCleared {
        generation: *generation,
        result: Err(JellyfinError::new(ErrorKind::CacheError)),
    });
    assert!(effects.is_empty());
    assert!(state.preferences.jellyfin_cache_stale);
    assert_eq!(state.jellyfin_error_key(), Some("jellyfinErrorCache"));
    let effects = state.jellyfin_event(Event::CacheCleared {
        generation: *generation,
        result: Ok(()),
    });
    assert_eq!(effects, vec![Effect::Save]);
    assert!(!state.preferences.jellyfin_cache_stale);
    assert_eq!(state.jellyfin_error_key(), None);

    // A persisted stale flag retries ClearCache at startup.
    let mut state = State::new(Preferences {
        jellyfin_cache_stale: true,
        ..Default::default()
    });
    state.set_inventory(demo_inventory(), None);
    let effects = state.jellyfin_startup_restore();
    let [
        Effect::Jellyfin(Command::RestoreSession {
            generation: restore_generation,
        }),
        Effect::Jellyfin(Command::ClearCache {
            generation: clear_generation,
        }),
    ] = effects.as_slice()
    else {
        panic!("startup must retry stale cache: {effects:?}");
    };
    assert_eq!(restore_generation, clear_generation);
    assert!(
        state
            .jellyfin_event(Event::SessionRestored {
                generation: *restore_generation,
                result: Ok(None),
            })
            .is_empty()
    );
    assert_eq!(
        state.jellyfin_event(Event::CacheCleared {
            generation: *clear_generation,
            result: Ok(()),
        }),
        vec![Effect::Save]
    );
    assert!(!state.preferences.jellyfin_cache_stale);

    // A failed cache gate surfaces the error, but a successful re-auth before
    // restart clears the flag/error so startup cannot clear the fresh cache.
    let mut reauth = State::new(Preferences::default());
    reauth.set_inventory(demo_inventory(), None);
    let effects = reauth.jellyfin_startup_restore();
    let [
        Effect::Jellyfin(Command::RestoreSession {
            generation: restore_generation,
        }),
        ..,
    ] = effects.as_slice()
    else {
        panic!("startup restore expected: {effects:?}");
    };
    assert_eq!(
        reauth.jellyfin_event(Event::SessionExpired {
            generation: *restore_generation,
            credential_delete_failed: false,
            cache_stale: true,
        }),
        vec![Effect::Save]
    );
    assert!(reauth.preferences.jellyfin_cache_stale);
    assert_eq!(reauth.jellyfin_error_key(), Some("jellyfinErrorCache"));
    let effects = reauth.jellyfin_event(Event::Connected {
        generation: *restore_generation,
        session: crate::jellyfin::SessionInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            account_id: "acct".into(),
            account_name: "Alex".into(),
        },
    });
    assert!(saved_and_fetched_library(&effects), "{effects:?}");
    assert!(!reauth.preferences.jellyfin_cache_stale);
    assert_eq!(reauth.jellyfin_error_key(), None);
    assert_eq!(reauth.preferences.jellyfin_account_id, "acct");
}

#[test]
fn jellyfin_leaving_auth_page_propagates_cancel_effects_for_pointer_focus_and_open() {
    use crate::jellyfin::{Command, Event, ServerInfo};
    use crate::state::JellyfinAuthStage;
    let server_info = |needs_http_consent: bool| ServerInfo {
        server_url: "https://jellyfin.example".into(),
        server_id: "srv".into(),
        server_name: "Room".into(),
        version: "10".into(),
        product_name: "Jellyfin Server".into(),
        used_http_default: false,
        needs_http_consent,
    };
    let open_jellyfin = |server_input: &str| {
        let mut state = State::new(Preferences::default());
        state.set_inventory(demo_inventory(), None);
        state.open(2);
        state.section = crate::state::CONTENT_SECTION;
        state.focus = Target::ContentJellyfin;
        state.activate();
        state.jellyfin_server_input = server_input.into();
        state
    };
    let only_cancel = |state: &mut State, previous_generation: u64| {
        let effects = state.take_deferred_effects();
        let [Effect::Jellyfin(Command::CancelAuth { generation })] = effects.as_slice() else {
            panic!("expected deferred CancelAuth, got {effects:?}");
        };
        assert!(*generation > previous_generation);
        assert!(state.take_deferred_effects().is_empty());
    };

    // Sidebar pointer hover leaves server validation in flight.
    let mut state = open_jellyfin("https://jellyfin.example");
    state.focus = Target::JellyfinConnect;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("validate");
    };
    let validating_generation = *generation;
    state.pointer_focus(Target::Sidebar(0));
    only_cancel(&mut state, validating_generation);
    assert_eq!(state.subpage, None);
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Closed);
    assert_eq!(state.jellyfin_server_input, "");

    // Sidebar pointer hover leaves Quick Connect waiting with a visible code.
    let mut state = open_jellyfin("https://jellyfin.example");
    state.focus = Target::JellyfinConnect;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("validate");
    };
    let effects = state.jellyfin_event(Event::ServerValidated {
        generation: *generation,
        result: Ok(server_info(false)),
    });
    let [Effect::Jellyfin(Command::BeginQuickConnect { generation, .. })] = effects.as_slice()
    else {
        panic!("QC begin: {effects:?}");
    };
    let _ = state.jellyfin_event(Event::QuickConnectStarted {
        generation: *generation,
        server_url: "https://jellyfin.example".into(),
        code: "123456".into(),
    });
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::QuickConnect);
    state.pointer_focus(Target::Sidebar(0));
    only_cancel(&mut state, *generation);
    assert!(state.jellyfin_quick_code.is_empty());
    assert_eq!(state.subpage, None);

    // Sidebar focus and pointer paths both cancel a password draft.
    for pointer in [false, true] {
        let mut state = open_jellyfin("https://jellyfin.example");
        state.focus = Target::JellyfinUsePassword;
        let effects = state.activate();
        let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice()
        else {
            panic!("validate password");
        };
        let _ = state.jellyfin_event(Event::ServerValidated {
            generation: *generation,
            result: Ok(server_info(false)),
        });
        state.focus = Target::JellyfinPassword;
        state.activate();
        state.text("pw");
        state.finish_text_input();
        assert!(!state.jellyfin_password_mask().is_empty());
        let generation = state.jellyfin_generation();
        if pointer {
            state.pointer_focus(Target::Sidebar(0));
        } else {
            let controls = controls(&state);
            state.focus(Target::Sidebar(0), &controls);
        }
        only_cancel(&mut state, generation);
        assert!(state.jellyfin_password_mask().is_empty());
        assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Closed);
    }

    // Opening another page/Home during auth defers the cancellation too.
    let mut state = open_jellyfin("https://jellyfin.example");
    state.focus = Target::JellyfinConnect;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("validate");
    };
    let validating_generation = *generation;
    state.open(0);
    only_cancel(&mut state, validating_generation);
    assert_eq!(state.page, crate::state::Page::Home);
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::Closed);
}

#[test]
fn jellyfin_password_pending_ignores_duplicate_and_edit_actions() {
    use crate::jellyfin::{Command, Event, ServerInfo};
    use crate::state::{JellyfinAuthStage, TextField};
    let mut state = State::new(Preferences::default());
    state.set_inventory(demo_inventory(), None);
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    state.jellyfin_server_input = "https://jellyfin.example".into();
    state.focus = Target::JellyfinUsePassword;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("validate");
    };
    let _ = state.jellyfin_event(Event::ServerValidated {
        generation: *generation,
        result: Ok(ServerInfo {
            server_url: "https://jellyfin.example".into(),
            server_id: "srv".into(),
            server_name: "Room".into(),
            version: "10".into(),
            product_name: "Jellyfin Server".into(),
            used_http_default: false,
            needs_http_consent: false,
        }),
    });
    state.focus = Target::JellyfinUsername;
    state.activate();
    state.text("alice");
    state.finish_text_input();
    state.focus = Target::JellyfinPassword;
    state.activate();
    state.text("pw");
    state.finish_text_input();
    state.focus = Target::JellyfinSignIn;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::AuthenticatePassword { generation, .. })] = effects.as_slice()
    else {
        panic!("password submit: {effects:?}");
    };
    let submitted_generation = *generation;
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::PasswordPending);
    assert!(state.jellyfin_password_mask().is_empty());

    // Duplicate SignIn and password fallback actions are ignored while pending.
    assert!(state.activate().is_empty());
    state.focus = Target::JellyfinUsePassword;
    assert!(state.activate().is_empty());
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::PasswordPending);
    assert_eq!(state.jellyfin_generation(), submitted_generation);
    assert_eq!(state.jellyfin_error_key(), None);

    // Editing the username/password fields is ignored while the request runs.
    state.focus = Target::JellyfinPassword;
    assert!(state.activate().is_empty());
    assert!(state.overlay.is_none());
    state.open_keyboard(TextField::JellyfinPassword);
    assert!(state.overlay.is_none());
    state.text("extra");
    state.delete();
    assert!(state.jellyfin_password_mask().is_empty());
    state.finish_text_input();
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::PasswordPending);
    assert_eq!(state.jellyfin_generation(), submitted_generation);
    assert_eq!(state.jellyfin_error_key(), None);
}

#[test]
fn jellyfin_quick_connect_failure_clears_code_and_disabled_guides_to_password() {
    use crate::jellyfin::{Command, ErrorKind, Event, JellyfinError, ServerInfo};
    use crate::state::JellyfinAuthStage;
    let mut state = State::new(Preferences::default());
    state.set_inventory(demo_inventory(), None);
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    state.jellyfin_server_input = "https://jellyfin.example".into();
    state.focus = Target::JellyfinConnect;
    let effects = state.activate();
    let [Effect::Jellyfin(Command::ValidateServer { generation, .. })] = effects.as_slice() else {
        panic!("validate");
    };
    let effects = state.jellyfin_event(Event::ServerValidated {
        generation: *generation,
        result: Ok(ServerInfo {
            server_url: "https://jellyfin.example".into(),
            server_id: "srv".into(),
            server_name: "Room".into(),
            version: "10".into(),
            product_name: "Jellyfin Server".into(),
            used_http_default: false,
            needs_http_consent: false,
        }),
    });
    let [Effect::Jellyfin(Command::BeginQuickConnect { generation, .. })] = effects.as_slice()
    else {
        panic!("QC begin: {effects:?}");
    };
    let _ = state.jellyfin_event(Event::QuickConnectStarted {
        generation: *generation,
        server_url: "https://jellyfin.example".into(),
        code: "123456".into(),
    });
    assert_eq!(state.jellyfin_quick_code, "123456");
    let _ = state.jellyfin_event(Event::QuickConnectFailed {
        generation: *generation,
        error: JellyfinError::new(ErrorKind::QuickConnectDisabled),
    });
    assert!(state.jellyfin_quick_code.is_empty());
    assert_eq!(state.jellyfin_stage, JellyfinAuthStage::QuickConnect);
    assert_eq!(
        state.jellyfin_error_key(),
        Some("jellyfinQuickConnectDisabled")
    );
    assert_eq!(state.focus, Target::JellyfinUsePassword);
}

#[test]
fn main_effects_drain_deferred_cancel_after_state_open() {
    // Verified via State::take_deferred_effects; main's effects() prepends the
    // queue on every dispatch so no page-leave cancellation is orphaned.
    let mut state = State::new(Preferences::default());
    state.set_inventory(demo_inventory(), None);
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    state.jellyfin_server_input = "https://jellyfin.example".into();
    state.focus = Target::JellyfinConnect;
    let _ = state.activate();
    let before = state.jellyfin_generation();
    state.open(0);
    let deferred = state.take_deferred_effects();
    assert!(matches!(
        deferred.as_slice(),
        [Effect::Jellyfin(crate::jellyfin::Command::CancelAuth { generation })] if *generation > before
    ));
}

#[test]
fn the_clock_follows_the_language_until_a_format_is_chosen() {
    use crate::i18n::Language;
    let mut state = ready();
    assert!(!state.hour_24_clock(), "English: 12 hours");
    state.preferences.language = Language::De;
    assert!(state.hour_24_clock(), "German: 24 hours");
    state.preferences.clock_hour_24 = Some(false);
    assert!(!state.hour_24_clock(), "a chosen format wins");
    state.preferences.language = Language::En;
    state.preferences.clock_hour_24 = Some(true);
    assert!(state.hour_24_clock());

    // Migration from legacy `hour_24` to `clock_hour_24`:
    // - legacy `true` -> explicit 24h choice (`Some(true)`), legacy key never written back
    let mut legacy_24: Preferences =
        serde_json::from_str(r#"{"hour_24": true, "language": "en"}"#).unwrap();
    legacy_24.sanitize();
    assert_eq!(legacy_24.clock_hour_24, Some(true));
    assert!(State::new(legacy_24.clone()).hour_24_clock());
    let saved_24 = serde_json::to_value(&legacy_24).unwrap();
    assert_eq!(saved_24.get("clock_hour_24"), Some(&json!(true)));
    assert!(saved_24.get("hour_24").is_none());

    // - legacy `false` -> treated as unset (`None`) so existing installs follow the TV/language
    let mut legacy_12: Preferences =
        serde_json::from_str(r#"{"hour_24": false, "language": "de"}"#).unwrap();
    legacy_12.sanitize();
    assert!(legacy_12.clock_hour_24.is_none());
    let mut migrated = State::new(legacy_12.clone());
    assert!(migrated.hour_24_clock(), "legacy false follows German 24h");
    migrated.preferences.language = Language::En;
    migrated.tv_clock_response(Some(true));
    assert!(migrated.hour_24_clock(), "legacy false follows TV 24h");
    let saved_legacy_12 = serde_json::to_value(&legacy_12).unwrap();
    assert!(saved_legacy_12.get("clock_hour_24").is_none());
    assert!(saved_legacy_12.get("hour_24").is_none());

    // - new key wins over legacy key in both directions, and legacy key is never written back
    let mut new_12_over_legacy_24: Preferences =
        serde_json::from_str(r#"{"hour_24": true, "clock_hour_24": false, "language": "de"}"#)
            .unwrap();
    new_12_over_legacy_24.sanitize();
    assert_eq!(new_12_over_legacy_24.clock_hour_24, Some(false));
    let mut state_new_12 = State::new(new_12_over_legacy_24.clone());
    state_new_12.tv_clock_response(Some(true));
    assert!(!state_new_12.hour_24_clock(), "explicit new 12h beats TV");
    let saved_new_12 = serde_json::to_value(&new_12_over_legacy_24).unwrap();
    assert_eq!(saved_new_12.get("clock_hour_24"), Some(&json!(false)));
    assert!(saved_new_12.get("hour_24").is_none());

    let mut new_24_over_legacy_12: Preferences =
        serde_json::from_str(r#"{"hour_24": false, "clock_hour_24": true, "language": "en"}"#)
            .unwrap();
    new_24_over_legacy_12.sanitize();
    assert_eq!(new_24_over_legacy_12.clock_hour_24, Some(true));
    let saved_new_24 = serde_json::to_value(&new_24_over_legacy_12).unwrap();
    assert_eq!(saved_new_24.get("clock_hour_24"), Some(&json!(true)));
    assert!(saved_new_24.get("hour_24").is_none());

    // - fresh files omit both keys
    let mut fresh: Preferences = serde_json::from_str(r#"{"language": "de"}"#).unwrap();
    fresh.sanitize();
    assert!(fresh.clock_hour_24.is_none());
    assert!(State::new(fresh.clone()).hour_24_clock());
    let saved_fresh = serde_json::to_value(&fresh).unwrap();
    assert!(saved_fresh.get("clock_hour_24").is_none());
    assert!(saved_fresh.get("hour_24").is_none());
}

#[test]
fn the_clock_follows_the_tv_region_before_the_language() {
    use crate::i18n::Language;
    use crate::model::tv_hour_24;
    let regions = crate::model::TWELVE_HOUR_REGIONS;
    assert!(
        regions.windows(2).all(|pair| pair[0] < pair[1]),
        "sorted for binary_search"
    );
    let locales =
        |fmt: &str, ui: &str| json!({"clock": "locale", "locales": {"FMT": fmt, "UI": ui}});
    assert_eq!(tv_hour_24(&locales("en-GB", "de-DE")), Some(true));
    assert_eq!(tv_hour_24(&locales("en-US", "en-US")), Some(false));
    assert_eq!(tv_hour_24(&locales("en-us", "de-DE")), Some(false));
    assert_eq!(
        tv_hour_24(&locales("en-AU", "de-DE")),
        Some(false),
        "FMT wins over UI"
    );
    assert_eq!(tv_hour_24(&locales("zh-Hans-CN", "zh-Hans-CN")), Some(true));
    assert_eq!(
        tv_hour_24(&json!({"locales": {"UI": "en-CA"}})),
        Some(false)
    );
    assert_eq!(
        tv_hour_24(&json!({"clock": "24", "locales": {"FMT": "en-US"}})),
        Some(true)
    );
    assert_eq!(
        tv_hour_24(&json!({"clock": "12", "locales": {"FMT": "de-DE"}})),
        Some(false)
    );
    assert_eq!(
        tv_hour_24(&json!({"locales": {"FMT": "en"}})),
        None,
        "no region"
    );
    assert_eq!(
        tv_hour_24(&locales("en", "en-GB")),
        Some(true),
        "UI's region when FMT names none"
    );
    assert_eq!(
        tv_hour_24(&locales("en-US-u-ca-gregory", "de-DE")),
        Some(false),
        "region before -u- extension"
    );
    assert_eq!(
        tv_hour_24(&locales("ca-ES-valencia", "en-US")),
        Some(true),
        "region before variant subtag"
    );
    assert_eq!(
        tv_hour_24(&locales("en-GB.UTF-8", "en-US")),
        Some(true),
        "strip codeset suffix"
    );
    assert_eq!(
        tv_hour_24(&json!({"locales": {"FMT": "EN"}})),
        None,
        "bare tag without separator has no region"
    );
    assert_eq!(
        tv_hour_24(&locales("zh-Hans-TW", "de-DE")),
        Some(false),
        "region after script subtag"
    );
    assert_eq!(
        tv_hour_24(&json!({"locales": {"FMT": "en-u-rg-GB"}})),
        None,
        "stop at singleton extension"
    );
    assert_eq!(
        tv_hour_24(&json!({"locales": {"FMT": "es-419"}})),
        None,
        "UN M.49 numeric region counts as no region"
    );
    assert_eq!(
        tv_hour_24(&locales("es-419", "es-MX")),
        Some(false),
        "UI fallback after UN M.49 numeric region in FMT"
    );
    assert_eq!(
        tv_hour_24(&locales("de_DE@euro", "en-US")),
        Some(true),
        "strip modifier suffix"
    );
    for region in ["MX", "CO", "CR", "KR", "TW", "EG"] {
        assert_eq!(
            tv_hour_24(&locales(&format!("es-{region}"), "de-DE")),
            Some(false),
            "{region} uses 12-hour"
        );
    }
    for region in ["GB", "DE", "BR", "JP", "CN", "ZA"] {
        assert_eq!(
            tv_hour_24(&locales(&format!("en-{region}"), "en-US")),
            Some(true),
            "{region} uses 24-hour"
        );
    }
    assert_eq!(tv_hour_24(&json!({})), None);

    // Real webOS 5.6.2 reply: FMT is en-GB, clock is "locale" -> 24-hour.
    let webos5_reply = json!({
        "settings": {
            "localeInfo": {
                "locales": {"UI": "de-DE", "TV": "en-GB", "FMT": "en-GB"},
                "clock": "locale"
            }
        },
        "returnValue": true
    });
    let webos5_clock = tv_hour_24(
        webos5_reply
            .get("settings")
            .unwrap()
            .get("localeInfo")
            .unwrap(),
    );
    assert_eq!(webos5_clock, Some(true));

    // TV value beats the language and is kept runtime-only (never saved to preferences).
    let mut state = ready();
    state.preferences = serde_json::from_str(r#"{"language": "en"}"#).unwrap();
    assert!(!state.hour_24_clock(), "before TV reply, English uses 12h");
    state.dirty = false;
    state.tv_clock_response(webos5_clock);
    assert!(state.dirty);
    assert!(
        state.hour_24_clock(),
        "an English UI on a British TV: 24 hours"
    );
    assert!(
        state.preferences.clock_hour_24.is_none(),
        "runtime TV value must not be written into preferences"
    );
    let saved = serde_json::to_value(&state.preferences).unwrap();
    assert!(
        saved.get("clock_hour_24").is_none() && saved.get("hour_24").is_none(),
        "serialized preferences omit runtime TV value"
    );

    // German UI with a 12-hour TV: TV value beats the language too.
    state.preferences.language = Language::De;
    state.tv_clock_response(tv_hour_24(&locales("en-US", "en-US")));
    assert!(!state.hour_24_clock(), "TV 12h beats German fallback");
    assert!(state.preferences.clock_hour_24.is_none());

    // A transient failure (None) preserves the last known TV value.
    state.dirty = false;
    state.tv_clock_response(None);
    assert!(!state.dirty);
    assert!(!state.hour_24_clock(), "last known TV 12h is preserved");

    // The header uses the TV value while the picker distinguishes Auto from an override.
    state.preferences.language = Language::En;
    state.tv_clock_response(Some(true));
    let home = scene(&state);
    let expected_24 = Language::En.clock(time::OffsetDateTime::UNIX_EPOCH, true, false);
    assert!(home.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Text(text, ..) if text == &expected_24
    )));
    state.open(2);
    state.focus = Target::Setting(1);
    state.activate();
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert!(scene(&state).draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Text(text, ..) if text == "Auto"
    )));
    state.activate();
    assert_eq!(state.subpage, Some(crate::state::Subpage::ClockFormat));
    assert_eq!(state.focus, Target::Choice(0));

    // Choosing 12-hour in Settings stores Some(false) in `clock_hour_24` and beats the TV value.
    state.navigate(Direction::Down);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.clock_hour_24, Some(false));
    assert!(!state.hour_24_clock(), "chosen 12h beats TV 24h");
    let saved = serde_json::to_value(&state.preferences).unwrap();
    assert_eq!(saved.get("clock_hour_24"), Some(&json!(false)));
    assert!(saved.get("hour_24").is_none());

    state.activate();
    assert_eq!(state.focus, Target::Choice(1));
    state.navigate(Direction::Up);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.clock_hour_24, None);
    assert!(state.hour_24_clock());

    // A saved choice beats any TV value without marking dirty.
    state.preferences.clock_hour_24 = Some(true);
    state.dirty = false;
    state.tv_clock_response(Some(false));
    assert!(state.hour_24_clock(), "chosen 24h beats TV 12h");
    assert!(!state.dirty);
}

#[test]
fn clock_refresh_only_waits_on_first_automatic_read() {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let mut refresh = crate::TvClockRefresh::default();
    assert!(refresh.request(true, false, now));
    assert!(refresh.pending(now));
    assert!(!refresh.request(true, false, now));
    assert!(refresh.request(true, true, now + Duration::from_secs(1)));
    assert!(
        !refresh.pending(now + Duration::from_secs(2)),
        "focus must not extend the deadline"
    );
    assert!(!refresh.request(false, true, now));
    assert!(
        refresh.request(true, false, now),
        "returning to Auto refreshes immediately"
    );
    assert!(!refresh.pending(now));
    let mut fast = crate::TvClockRefresh::default();
    assert!(fast.request(true, false, now));
    fast.completed();
    assert!(!fast.pending(now));
    assert!(fast.request(true, true, now));
    assert!(!fast.pending(now));
}

#[test]
fn header_hides_clock_text_only_while_startup_tv_clock_fallback_is_pending() {
    use crate::i18n::Language;
    use crate::renderer::Draw;

    let mut state = ready();
    state.preferences.language = Language::En;
    let label_12 = Language::En.clock(time::OffsetDateTime::UNIX_EPOCH, false, false);
    let label_24 = Language::En.clock(time::OffsetDateTime::UNIX_EPOCH, true, false);

    // Pending async fallback with no saved or TV value: keep pill control, omit clock text.
    state.set_tv_clock_pending(true);
    let hidden = scene(&state);
    assert!(
        hidden
            .controls
            .iter()
            .any(|c| c.target == Target::SettingsMenu)
    );
    assert!(!hidden.draw.iter().any(
        |draw| matches!(draw, Draw::Text(text, ..) if text == &label_12 || text == &label_24)
    ));

    // When the TV reply arrives, the clock draws directly in the TV's format (24h).
    state.set_tv_clock_pending(false);
    state.tv_clock_response(Some(true));
    let shown_tv = scene(&state);
    assert!(
        shown_tv
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Text(text, ..) if text == &label_24))
    );

    // After timeout with no TV reply, the language fallback draws (12h).
    let mut timed_out = ready();
    timed_out.preferences.language = Language::En;
    timed_out.set_tv_clock_pending(true);
    timed_out.set_tv_clock_pending(false);
    let shown_fallback = scene(&timed_out);
    assert!(
        shown_fallback
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Text(text, ..) if text == &label_12))
    );

    // An explicit choice always shows the clock even if pending was set.
    let mut chosen = ready();
    chosen.preferences.clock_hour_24 = Some(false);
    chosen.set_tv_clock_pending(true);
    assert!(!chosen.hide_header_clock());
    assert!(
        scene(&chosen)
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Text(text, ..) if text == &label_12))
    );
}

#[test]
fn remote_first_frame_uses_the_settings_status_and_shortcut() {
    use crate::state::{REMOTE_SECTION, REMOTE_SHORTCUT_ROW};
    let mut s = ready();
    assert_eq!(s.button_mapper_due(), None);
    s.open(2);
    assert_eq!(s.button_mapper_due(), Some(Effect::ButtonMapper(false)));
    let job = s.buttons.take(false).unwrap();
    assert_eq!(s.button_mapper_due(), None);
    s.button_reply(
        job,
        Ok(json!({"status":{"installed":true,"active":true},"shortcut":"red"})),
    );
    assert_eq!(s.focus, Target::Sidebar(0));
    s.pointer_focus(Target::Sidebar(REMOTE_SECTION));
    let frame = scene(&s);
    assert!(
        frame
            .controls
            .iter()
            .any(|c| c.target == Target::Setting(REMOTE_SHORTCUT_ROW))
    );
    assert!(
        frame
            .draw
            .iter()
            .any(|d| matches!(d, crate::renderer::Draw::Text(t, ..) if t == "Map button"))
    );
    assert!(!frame.draw.iter().any(|d| matches!(d, crate::renderer::Draw::Text(t, ..) if t == s.preferences.language.t("pleaseWait"))));
    assert_eq!(s.shortcut, "red");
    assert_eq!(s.button_mapper_due(), None);
    assert_eq!(s.shortcut_due(), None);
    s.navigate(Direction::Right);
    assert_eq!(s.focus, Target::Setting(REMOTE_SHORTCUT_ROW));
}

#[test]
fn remote_prefetch_reuses_pending_work_and_ignores_late_replies() {
    use crate::state::{REMOTE_SECTION, REMOTE_SHORTCUT_ROW};
    let mut s = ready();
    s.open(2);
    s.button_mapper_due().unwrap();
    let old = s.buttons.take(false).unwrap();
    assert!(old.prefetch);
    s.open(0);
    s.open(2);
    s.button_mapper_due().unwrap();
    let fresh = s.buttons.take(false).unwrap();
    s.button_reply(
        old,
        Ok(json!({"status":{"installed":true,"active":true},"shortcut":"red"})),
    );
    assert_eq!(s.shortcut, "unknown");
    s.pointer_focus(Target::Sidebar(REMOTE_SECTION));
    s.navigate(Direction::Right);
    assert!(s.button_mapper_due().is_none());
    s.button_reply(
        fresh,
        Ok(json!({"status":{"installed":true,"active":true},"shortcut":"blue"})),
    );
    assert_eq!(s.focus, Target::Setting(REMOTE_SHORTCUT_ROW));
    assert_eq!(s.shortcut, "blue");
    s.pointer_focus(Target::Sidebar(0));
    s.button_mapper_due().unwrap();
    let next = s.buttons.take(false).unwrap();
    s.button_reply(next, Ok(json!({"status":{"conflict":"native"}})));
    s.pointer_focus(Target::Sidebar(REMOTE_SECTION));
    assert!(!s.buttons.shortcut_visible());
    assert_eq!(
        s.buttons.snapshot(s.preferences.language, &s.inventory)["rows"][0]["title"],
        "Check again"
    );
}

#[test]
fn remote_refresh_does_not_keep_an_obsolete_shortcut() {
    for (value, expected) in [
        (json!("conflict"), "conflict"),
        (json!(null), "unknown"),
        (json!("invalid"), "unknown"),
    ] {
        let mut s = ready();
        s.shortcut = "red".into();
        s.open(2);
        s.button_mapper_due().unwrap();
        let job = s.buttons.take(false).unwrap();
        s.button_reply(
            job,
            Ok(json!({"status":{"installed":true,"active":true},"shortcut":value})),
        );
        s.pointer_focus(Target::Sidebar(crate::state::REMOTE_SECTION));
        assert_eq!(s.shortcut, expected);
        assert_eq!(s.shortcut_due().is_some(), expected == "unknown");
    }
}

#[test]
fn remote_read_falls_back_once_on_entry_after_a_failed_or_deferred_prefetch() {
    for reply in [
        Err("offline".into()),
        Err("The TV service timed out".into()),
        Ok(json!({})),
    ] {
        let mut s = ready();
        s.open(2);
        s.button_mapper_due().unwrap();
        let job = s.buttons.take(false).unwrap();
        assert!(job.prefetch);
        s.button_reply(job, reply);
        assert!(s.button_mapper_due().is_none());
        s.pointer_focus(Target::Sidebar(crate::state::REMOTE_SECTION));
        s.button_mapper_due().unwrap();
        let retry = s.buttons.take(false).unwrap();
        assert!(!retry.prefetch);
        s.button_reply(retry, Ok(json!({"status":{"installed":false}})));
        assert!(s.button_mapper_due().is_none());
        assert_eq!(
            s.buttons.snapshot(s.preferences.language, &s.inventory)["rows"][0]["title"],
            "Set up mapper"
        );
    }
}

#[test]
fn remote_category_starts_with_setup_and_only_shows_a_plain_shortcut_when_running() {
    use crate::state::{REMOTE_SECTION, REMOTE_SHORTCUT_ROW};
    let mut state = ready();
    state.open(2);
    state.pointer_focus(Target::Sidebar(REMOTE_SECTION));
    assert_eq!(state.button_mapper_due(), Some(Effect::ButtonMapper(false)));
    assert_eq!(state.button_mapper_due(), None);
    let loading = scene(&state);
    assert!(
        !loading
            .controls
            .iter()
            .any(|control| matches!(control.target, Target::Choice(_)))
    );
    assert!(
        !loading
            .draw
            .iter()
            .any(|draw| matches!(draw, crate::renderer::Draw::Text(t, ..) if t == "…"))
    );
    assert!(loading.draw.iter().any(|draw| matches!(
        draw, crate::renderer::Draw::Glass(rect, ..) if rect.x == SETTINGS_X && rect.h == 60.
    )));
    let job = state.buttons.take(false).unwrap();
    state.button_reply(job, Ok(json!({"status":{"installed":false}})));
    assert_eq!(state.focus, Target::Sidebar(REMOTE_SECTION));
    for (language, inward, outward) in [
        (crate::i18n::Language::He, "left", "right"),
        (crate::i18n::Language::En, "right", "left"),
    ] {
        state.preferences.language = language;
        for enter in [inward, "ok"] {
            assert!(state.web_key(enter, &controls(&state)).is_empty());
            assert_eq!(state.focus, Target::Choice(1));
            assert!(!state.web_private());
            // Entering the overview must not let a web key install the mapper.
            for key in ["ok", inward] {
                assert!(state.web_key(key, &controls(&state)).is_empty());
                assert!(state.buttons.take(false).is_none());
            }
            state.web_key(outward, &controls(&state));
            assert_eq!(state.focus, Target::Sidebar(REMOTE_SECTION));
        }
    }
    state.navigate(Direction::Right);
    assert_eq!(state.focus, Target::Choice(1));
    for direction in [Direction::Up, Direction::Down, Direction::Right] {
        state.navigate(direction);
        assert_eq!(state.focus, Target::Choice(1));
    }
    let setup = state
        .buttons
        .snapshot(state.preferences.language, &state.inventory);
    assert_eq!(setup["title"], "");
    assert_eq!(setup["hint"], "");
    assert_eq!(setup["rows"].as_array().unwrap().len(), 1);
    assert_eq!(setup["rows"][0]["title"], "Set up mapper");
    assert_eq!(setup["shortcut"], false);
    assert!(state.shortcut_due().is_none());
    assert!(state.web_action("shortcut_home").is_empty());
    assert!(
        !controls(&state)
            .iter()
            .any(|c| c.target == Target::Setting(REMOTE_SHORTCUT_ROW))
    );
    assert_eq!(state.activate(), vec![Effect::ButtonMapper(false)]);
    let job = state.buttons.take(false).unwrap();
    assert!(matches!(
        job.request,
        magic_mapper_runtime::editor::Request::Install
    ));
    state.button_reply(job, Ok(json!({"status":{"installed":true,"active":true}})));
    assert_eq!(state.focus, Target::Setting(REMOTE_SHORTCUT_ROW));
    let page = scene(&state);
    let rect = page.require_control(&state.focus).rect;
    assert!(!page.draw.iter().any(|draw| matches!(draw,
        crate::renderer::Draw::TintedImage(path, icon, ..)
            if path.ends_with("ui-icons/remote-control.lvec")
                && icon.y >= rect.y && icon.y + icon.h <= rect.y + rect.h
    )));
    state.navigate(Direction::Down);
    {
        assert_eq!(state.focus, Target::Setting(crate::state::SWITCHER_ROW));
        state.activate();
        assert_eq!(state.subpage, Some(crate::state::Subpage::SwitcherShortcut));
        state.back();
        assert_eq!(state.focus, Target::Setting(crate::state::SWITCHER_ROW));
        state.navigate(Direction::Down);
        assert_eq!(state.focus, Target::Setting(crate::state::QUICK_ROW));
        state.activate();
        assert_eq!(state.subpage, Some(crate::state::Subpage::QuickShortcut));
        state.back();
        assert_eq!(state.focus, Target::Setting(crate::state::QUICK_ROW));
        state.navigate(Direction::Down);
        assert_eq!(state.focus, Target::Setting(crate::state::ADVANCED_ROW));
        state.activate();
        assert_eq!(state.subpage, Some(crate::state::Subpage::AdvancedShortcut));
        state.back();
        assert_eq!(state.focus, Target::Setting(crate::state::ADVANCED_ROW));
        state.navigate(Direction::Down);
    }
    assert_eq!(state.focus, Target::Choice(1));
    state.navigate(Direction::Up);
    state.navigate(Direction::Up);
    state.navigate(Direction::Up);
    state.navigate(Direction::Up);
    assert_eq!(state.focus, Target::Setting(REMOTE_SHORTCUT_ROW));
    state.activate();
    state.back();
    assert_eq!(state.focus, Target::Setting(REMOTE_SHORTCUT_ROW));
    assert_eq!(state.button_mapper_due(), None);
    state.back();
    assert_eq!(state.focus, Target::Sidebar(REMOTE_SECTION));
}

#[test]
fn web_remote_browses_the_remote_overview_and_backs_out_with_or_without_full_control() {
    use crate::state::{REMOTE_SECTION, REMOTE_SHORTCUT_ROW, SWITCHER_ROW, SYSTEM_SECTION};
    for whole in [false, true] {
        let mut s = ready();
        s.preferences.web_access = true;
        s.preferences.tv_remote = whole;
        s.tv_remote = crate::tv_remote::Status::Ready;
        enter_remote(&mut s);
        let job = s.buttons.take(false).unwrap();
        s.button_reply(
            job,
            Ok(json!({"status":{"active":true,"installed":true,"config":{}}})),
        );
        assert_eq!(s.focus, Target::Setting(REMOTE_SHORTCUT_ROW));
        assert_eq!(s.web_key_to_tv("volume_up", true), whole);
        assert_eq!(s.web_key_to_tv("back", false), whole);
        let press = |s: &mut State, key: &str| {
            assert!(!s.web_private(), "overview must be previewable");
            assert!(!s.web_key_to_tv(key, true));
            assert!(s.web_key(key, &controls(s)).is_empty());
        };
        press(&mut s, "down");
        assert_eq!(s.focus, Target::Setting(SWITCHER_ROW));
        press(&mut s, "down");
        assert_eq!(s.focus, Target::Setting(crate::state::QUICK_ROW));
        press(&mut s, "down");
        assert_eq!(s.focus, Target::Setting(crate::state::ADVANCED_ROW));
        press(&mut s, "down");
        assert_eq!(s.focus, Target::Choice(1));
        for key in ["ok", "right"] {
            press(&mut s, key);
            assert!(s.buttons.take(false).is_none());
        }
        press(&mut s, "up");
        assert_eq!(s.focus, Target::Setting(crate::state::ADVANCED_ROW));
        press(&mut s, "up");
        assert_eq!(s.focus, Target::Setting(crate::state::QUICK_ROW));
        press(&mut s, "up");
        assert_eq!(s.focus, Target::Setting(SWITCHER_ROW));
        press(&mut s, "back");
        assert_eq!(s.focus, Target::Sidebar(REMOTE_SECTION));
        press(&mut s, "down");
        assert_eq!(s.focus, Target::Sidebar(SYSTEM_SECTION));
        assert_eq!(s.web_key_to_tv("back", true), whole);
    }
}

#[test]
fn remote_shortcut_uses_the_same_picker_and_worker_for_tv_and_web() {
    use crate::state::{REMOTE_SECTION, REMOTE_SHORTCUT_ROW, Subpage};
    let mut state = ready();
    assert!(state.shortcut_due().is_none());
    enter_remote(&mut state);
    assert_eq!(state.section, REMOTE_SECTION);
    let job = state.buttons.take(false).unwrap();
    let active = json!({"status":{"installed":true,"active":true}});
    state.button_reply(job, Ok(active.clone()));
    state.web_action("buttons_open");
    let job = state.web_buttons.take(true).unwrap();
    state.button_reply(job, Ok(active));
    let read = Effect::Shortcut("status".into());
    assert_eq!(
        state.shortcut_due(),
        Some(Effect::Shortcut("status".into()))
    );
    assert!(state.shortcut_due().is_none());
    assert!(state.web_action("shortcut_home").is_empty());
    state.shortcut_response(Ok("red".into()));
    state.focus = Target::Setting(REMOTE_SHORTCUT_ROW);
    assert_eq!(state.activate(), vec![read]);
    assert_eq!(state.subpage, Some(Subpage::RemoteShortcut));
    assert_eq!(state.focus, Target::Choice(1));
    assert!(scene(&state).draw.iter().any(|draw| matches!(draw,
        crate::renderer::Draw::Text(t, ..) if t == state.preferences.language.t("remoteShortcutHelp")
    )));
    assert!(state.activate().is_empty());
    state.shortcut_response(Ok("red".into()));
    state.navigate(Direction::Down);
    assert_eq!(state.activate(), vec![Effect::Shortcut("green".into())]);
    state.shortcut_response(Ok("conflict".into()));
    assert_eq!(state.shortcut, "conflict");
    assert_eq!(state.subpage, Some(Subpage::RemoteShortcut));
    assert_eq!(
        state.web_action("shortcut_home"),
        vec![Effect::Shortcut("home".into())]
    );
    state.shortcut_response(Ok("home".into()));
    assert_eq!(state.subpage, Some(Subpage::RemoteShortcut));
    assert_eq!(
        state.web_action("shortcut_off"),
        vec![Effect::Shortcut("off".into())]
    );
    state.shortcut_response(Err("offline".into()));
    assert_eq!(state.shortcut, "unavailable");
    assert_eq!(state.activate(), vec![Effect::Shortcut("green".into())]);
    assert!(state.activate().is_empty());
    state.shortcut_response(Ok("green".into()));
    assert!(state.remote_page());
    assert_eq!(state.focus, Target::Setting(REMOTE_SHORTCUT_ROW));
}

#[test]
fn remote_picker_opens_with_right_or_context_click_and_returns_to_row() {
    use crate::state::{REMOTE_SECTION, REMOTE_SHORTCUT_ROW, Subpage};
    let mut s = ready();
    enter_remote(&mut s);
    assert_eq!(s.section, REMOTE_SECTION);
    let job = s.buttons.take(false).unwrap();
    s.button_reply(job, Ok(json!({"status":{"installed":true,"active":true}})));
    for mouse in [false, true] {
        s.shortcut_response(Ok("blue".into()));
        let request = if mouse {
            s.context_click()
        } else {
            s.direction(Direction::Right, &controls(&s))
        };
        assert_eq!(request, vec![Effect::Shortcut("status".into())]);
        assert_eq!(s.subpage, Some(Subpage::RemoteShortcut));
        assert_eq!(s.focus, Target::Choice(4));
        s.back();
        assert_eq!(s.focus, Target::Setting(REMOTE_SHORTCUT_ROW));
    }
}

#[test]
fn setup_opens_the_same_button_from_either_receiver_without_a_settings_write() {
    use crate::button_mapper::Preview;
    use magic_mapper_runtime::editor::Request;
    for source in ["ir", "bluetooth"] {
        for (key, code) in [("home", 773), ("ok", 28)] {
            let mut s = ready();
            let mut preview = Preview::desktop();
            enter_remote(&mut s);
            let job = s.buttons.take(false).unwrap();
            s.button_reply(job, preview.handle(&Request::Status));
            s.activate();
            let job = s.buttons.take(false).unwrap();
            assert!(matches!(job.request, Request::Install));
            s.button_reply(job, preview.handle(&Request::Install));
            s.web_action("buttons_open");
            let job = s.web_buttons.take(true).unwrap();
            s.button_reply(job, preview.handle(&Request::Status));
            let menu = s.web_buttons.snapshot(s.preferences.language, &s.inventory);
            assert!(
                s.web_buttons
                    .command(&format!("buttons_{}_pick_2", menu["revision"]))
            );
            let job = s.buttons.take(false).unwrap();
            assert!(matches!(job.request, Request::Discover { target: false }));
            assert!(!s.buttons.listening());
            let row = s.focus.clone();
            s.navigate(Direction::Up);
            assert_eq!(s.focus, row);
            s.pointer_focus(Target::Setting(crate::state::SWITCHER_ROW));
            assert_eq!(s.focus, row);
            s.pointer_focus(Target::Sidebar(crate::state::REMOTE_SECTION));
            s.activate();
            assert_eq!(s.focus, row);
            s.buttons
                .discovery_ready(job.revision.wrapping_sub(1), false);
            assert!(!s.buttons.listening());
            s.buttons.discovery_ready(job.revision, false);
            assert!(s.buttons.listening());
            let revision = job.revision;
            s.button_reply(job, Ok(json!({"source":source,"button":key,"code":code})));
            s.buttons.discovery_ready(revision, false);
            assert!(matches!(s.focus, Target::Choice(_)));
            assert!(!s.buttons.listening());
            let menu = s.buttons.snapshot(s.preferences.language, &s.inventory);
            if key == "home" {
                assert_eq!(menu["rows"][0]["title"], "Single press");
                assert!(menu["hint"].as_str().unwrap().contains("773"));
            } else {
                assert!(
                    menu["title"]
                        .as_str()
                        .unwrap()
                        .ends_with("Choose a button by name")
                );
            }
            assert!(s.buttons.take(false).is_none());
            let other = s.web_buttons.snapshot(s.preferences.language, &s.inventory);
            assert_eq!(other["rows"][1]["title"], "View recent log");
            assert!(!menu.to_string().contains("BLUETOOTH"));
            assert!(!menu.to_string().contains(" · IR"));
            assert!(!other.to_string().contains("IR remote input"));
        }
    }
}

fn enter_remote(s: &mut State) {
    s.open(2);
    s.pointer_focus(Target::Sidebar(crate::state::REMOTE_SECTION));
    s.navigate(Direction::Right);
    assert_eq!(s.button_mapper_due(), Some(Effect::ButtonMapper(false)));
}

#[test]
fn switcher_binding_round_trips_between_remote_editors() {
    let mut s = ready();
    let mut preview = crate::button_mapper::Preview::desktop();
    let complete = |s: &mut State, preview: &mut crate::button_mapper::Preview, paired| {
        let session = if paired {
            &mut s.web_buttons
        } else {
            &mut s.buttons
        };
        let job = session.take(paired).unwrap();
        let reply = preview.handle(&job.request);
        s.button_reply(job, reply);
    };
    assert!(s.web_action("switcher_back_long").is_empty());
    enter_remote(&mut s);
    complete(&mut s, &mut preview, false);
    assert_eq!(s.activate(), vec![Effect::ButtonMapper(false)]);
    complete(&mut s, &mut preview, false);
    assert_eq!(s.switcher_shortcut, "back_long");
    assert!(s.buttons.awaiting_preview_button());
    complete(&mut s, &mut preview, false); // Back skips first-run discovery.
    assert_eq!(s.focus, Target::Choice(1));
    s.navigate(Direction::Up);
    assert_eq!(s.advanced_shortcut, "off");
    s.activate();
    assert_eq!(s.focus, Target::Choice(0));
    s.focus = Target::Choice(
        crate::web_settings::switcher_options(s.preferences.language)
            .iter()
            .position(|(key, _)| key == "settings_long")
            .unwrap(),
    );
    assert_eq!(s.activate(), vec![Effect::ButtonMapper(false)]);
    complete(&mut s, &mut preview, false);
    assert_eq!(s.advanced_shortcut, "settings_long");
    assert!(s.remote_page());
    assert_eq!(s.focus, Target::Setting(crate::state::ADVANCED_ROW));
    s.navigate(Direction::Up);
    assert_eq!(s.quick_shortcut, "off");
    s.activate();
    assert_eq!(s.focus, Target::Choice(0));
    s.focus = Target::Choice(
        crate::web_settings::switcher_options(s.preferences.language)
            .iter()
            .position(|(key, _)| key == "settings_short")
            .unwrap(),
    );
    assert_eq!(s.activate(), vec![Effect::ButtonMapper(false)]);
    complete(&mut s, &mut preview, false);
    assert_eq!(s.quick_shortcut, "settings_short");
    assert!(s.remote_page());
    assert_eq!(s.focus, Target::Setting(crate::state::QUICK_ROW));
    s.navigate(Direction::Up);
    s.activate();
    assert_eq!(s.focus, Target::Choice(1));
    s.navigate(Direction::Down);
    assert_eq!(s.activate(), vec![Effect::ButtonMapper(false)]);
    assert_eq!(s.subpage, Some(crate::state::Subpage::SwitcherShortcut));
    complete(&mut s, &mut preview, false);
    assert_eq!(s.switcher_shortcut, "back_double");
    assert!(s.remote_page());
    assert_eq!(s.focus, Target::Setting(crate::state::SWITCHER_ROW));
    s.activate();
    s.web_action("buttons_open");
    complete(&mut s, &mut preview, true);
    assert_eq!(
        s.web_action("quick_back_double"),
        vec![Effect::ButtonMapper(true)]
    );
    complete(&mut s, &mut preview, true);
    assert_eq!(s.quick_notice, Some("shortcutConflict"));
    assert_eq!(
        s.web_action("advanced_settings_short"),
        vec![Effect::ButtonMapper(true)]
    );
    complete(&mut s, &mut preview, true);
    assert_eq!(s.advanced_notice, Some("shortcutConflict"));
    assert_eq!(s.advanced_shortcut, "settings_long");
    assert_eq!(
        s.web_action("advanced_off"),
        vec![Effect::ButtonMapper(true)]
    );
    complete(&mut s, &mut preview, true);
    assert_eq!(s.advanced_shortcut, "off");
    assert_eq!(s.quick_shortcut, "settings_short");
    assert_eq!(s.switcher_shortcut, "back_double");
    assert_eq!(s.web_action("quick_off"), vec![Effect::ButtonMapper(true)]);
    complete(&mut s, &mut preview, true);
    assert_eq!(s.quick_shortcut, "off");
    assert!(s.web_action("switcher_back_short").is_empty());
    assert_eq!(
        s.web_action("switcher_off"),
        vec![Effect::ButtonMapper(true)]
    );
    complete(&mut s, &mut preview, true);
    assert_eq!(s.switcher_shortcut, "off");
    assert_eq!(s.subpage, Some(crate::state::Subpage::SwitcherShortcut));
    s.back();
    assert_eq!(s.focus, Target::Setting(crate::state::SWITCHER_ROW));
}

#[test]
fn shortcut_picker_ignores_failed_saves_and_replies_from_a_previous_visit() {
    use crate::state::Subpage;
    let mut s = ready();
    enter_remote(&mut s);
    let job = s.buttons.take(false).unwrap();
    let status = json!({"installed":true,"active":true,"config":{}});
    s.button_reply(job, Ok(json!({"status":status})));
    s.navigate(Direction::Down);
    s.activate();
    for reply in [
        Err("offline".into()),
        Ok(json!({"status":status,"switcherConflict":true})),
        Ok(json!({"status":status,"stale":true})),
    ] {
        assert_eq!(s.activate(), vec![Effect::ButtonMapper(false)]);
        let job = s.buttons.take(false).unwrap();
        s.button_reply(job, reply);
        assert_eq!(s.subpage, Some(Subpage::SwitcherShortcut));
        assert_eq!(s.focus, Target::Choice(0));
    }
    assert_eq!(s.activate(), vec![Effect::ButtonMapper(false)]);
    let job = s.buttons.take(false).unwrap();
    s.back();
    s.activate();
    s.button_reply(job, Ok(json!({"status":status})));
    assert_eq!(s.subpage, Some(Subpage::SwitcherShortcut));
}

fn select_mapper_action(s: &mut State) {
    for row in crate::state::REMOTE_SHORTCUT_ROW..=crate::state::ADVANCED_ROW {
        if s.focus == Target::Setting(row) {
            s.navigate(Direction::Down);
        }
    }
    assert_eq!(s.focus, Target::Choice(1));
}

#[test]
fn mapper_conflict_without_a_script_skips_the_disabled_action() {
    use magic_mapper_runtime::editor::Request;
    for (code, expected) in [
        ("native", "Magic Mapper is installed"),
        ("python", "Magic Mapper (Python) detected"),
        ("inputhook", "LG Input Hook detected"),
        ("both", "Magic Mapper (Python) + LG Input Hook detected"),
        ("live-inputhook", "Restart your TV"),
        ("live-python", "Restart your TV"),
        ("live-both", "Restart your TV"),
        ("paused", "Restart your TV"),
        ("blocked", "Unknown startup script"),
    ] {
        let mut s = ready();
        enter_remote(&mut s);
        s.web_action("buttons_open");
        let mut reply = json!({"status":{"conflict":code}});
        if code == "native" {
            // Older helpers reported the script alongside an installed app.
            reply["status"]["startup"] = json!({"files":"z-magic-mapper","digest":"test-marker"});
        }
        let job = s.buttons.take(false).unwrap();
        s.button_reply(job, Ok(reply.clone()));
        let job = s.web_buttons.take(true).unwrap();
        s.button_reply(job, Ok(reply));
        let menu = s.web_buttons.snapshot(s.preferences.language, &s.inventory);
        let title = menu["title"].as_str().unwrap();
        let hint = menu["hint"].as_str().unwrap();
        let page = scene(&s);
        let text_y = |prefix: &str| {
            page.draw
                .iter()
                .find_map(|draw| match draw {
                    crate::renderer::Draw::Text(t, rect, ..) if t.starts_with(prefix) => {
                        Some(rect.y)
                    }
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(title, expected);
        match code {
            "native" => assert_eq!(
                hint,
                "Uninstall Magic Mapper to use Luma's built-in button mapping."
            ),
            "python" | "inputhook" | "both" => {
                assert_eq!(hint, "Please uninstall, then come back and check again");
            }
            "blocked" => assert_eq!(hint, "Nothing changed."),
            _ => assert!(hint.contains("Fully restart")),
        }
        assert!(text_y(title) < text_y(hint) && text_y(hint) < text_y("Check again"));
        assert_eq!(menu["shortcut"], false);
        assert_eq!(menu["rows"].as_array().unwrap().len(), 1);
        assert_eq!(menu["rows"][0]["title"], "Check again");
        assert!(s.shortcut_due().is_none());
        assert!(s.web_action("shortcut_home").is_empty());
        assert!(s.web_action("mapper_pause-both").is_empty());
        s.navigate(Direction::Up);
        assert_eq!(s.focus, Target::Choice(1));
        let revision = &menu["revision"];
        assert!(
            s.web_action(&format!("buttons_{revision}_pick_1"))
                .is_empty()
        );
        assert_eq!(
            s.web_action(&format!("buttons_{revision}_pick_0")),
            vec![Effect::ButtonMapper(true)]
        );
        assert_eq!(s.activate(), vec![Effect::ButtonMapper(false)]);
        for session in [&mut s.buttons, &mut s.web_buttons] {
            let job = session.take(false).unwrap();
            assert!(matches!(job.request, Request::Status));
            session.complete(job, Ok(json!({"status":{"installed":false}})));
            let menu = session.snapshot(s.preferences.language, &s.inventory);
            assert_eq!(menu["hint"], "");
            assert_eq!(menu["rows"][0]["title"], "Set up mapper");
            assert!(!session.command(&format!("buttons_{revision}_pick_0")));
        }
    }
}

#[test]
fn mapper_startup_change_is_bound_to_a_confirmed_revision_on_both_devices() {
    for code in ["blocked", "python", "inputhook", "both", "paused"] {
        let mut s = ready();
        enter_remote(&mut s);
        s.web_action("buttons_open");
        let status = json!({"status":{"conflict":code,"startup":{"files":"z-magic-mapper","digest":"test-marker","restore":code=="paused"}}});
        for job in [
            s.buttons.take(false).unwrap(),
            s.web_buttons.take(true).unwrap(),
        ] {
            s.button_reply(job, Ok(status.clone()));
        }
        let snapshot = |s: &State| s.web_buttons.snapshot(s.preferences.language, &s.inventory);
        let menu = snapshot(&s);
        let action = usize::from(code == "paused");
        if code == "paused" {
            assert_eq!(menu["rows"][0]["title"], "Check again");
            assert_eq!(menu["rows"][1]["title"], "Restore at startup");
            assert_eq!(s.focus, Target::Choice(1));
            s.navigate(Direction::Down);
        } else {
            assert_eq!(menu["rows"].as_array().unwrap().len(), 1);
            assert_eq!(menu["rows"][0]["title"], "Disable at startup");
            assert_eq!(menu["title"], "Previous mapper startup detected");
            assert_eq!(menu["hint"], "Disable it to let Luma manage your remote.");
        }
        assert_eq!(s.focus, Target::Choice(0));
        assert_eq!(
            s.buttons.snapshot(s.preferences.language, &s.inventory)["rows"],
            menu["rows"]
        );
        assert!(!menu.to_string().contains("z-magic-mapper"));
        assert!(!menu.to_string().contains("test-marker"));
        s.navigate(Direction::Right);
        assert!(!s.buttons.nested());
        s.activate();
        assert!(s.buttons.nested());
        assert!(s.buttons.take(false).is_none());
        s.back();
        assert!(!s.buttons.nested());
        s.activate();
        let pick = format!("buttons_{}_pick_{action}", menu["revision"]);
        s.web_action(&pick);
        assert!(s.web_action(&pick).is_empty());
        let confirm = snapshot(&s);
        assert_eq!(
            confirm["title"],
            format!(
                "{} · z-magic-mapper",
                menu["rows"][action]["title"].as_str().unwrap()
            )
        );
        assert!(
            confirm["title"]
                .as_str()
                .unwrap()
                .contains("z-magic-mapper")
        );
        assert_eq!(confirm["rows"][0]["title"], "Cancel");
        assert_eq!(confirm["rows"][1]["title"], "Confirm");
        assert_eq!(
            confirm["rows"],
            s.buttons.snapshot(s.preferences.language, &s.inventory)["rows"]
        );
        s.navigate(Direction::Down);
        assert!(s.direction(Direction::Right, &controls(&s)).is_empty());
        assert!(s.buttons.take(false).is_none());
        s.activate();
        s.web_action(&format!("buttons_{}_pick_1", confirm["revision"]));
        for session in [&mut s.buttons, &mut s.web_buttons] {
            let job = session.take(false).unwrap();
            assert_eq!(job.startup.as_deref(), Some("test-marker"));
            assert!(session.complete(job, Ok(json!({}))));
            let refresh = session.take(false).unwrap();
            assert!(refresh.startup.is_none());
            assert!(matches!(
                refresh.request,
                magic_mapper_runtime::editor::Request::Status
            ));
        }
    }
}

#[test]
fn mapper_rechecks_after_a_conflict_during_setup_without_replaying_install() {
    use magic_mapper_runtime::editor::Request;
    let mut s = ready();
    enter_remote(&mut s);
    let job = s.buttons.take(false).unwrap();
    s.button_reply(job, Ok(json!({"status":{"installed":false}})));
    s.activate();
    let job = s.buttons.take(false).unwrap();
    assert!(matches!(job.request, Request::Install));
    s.button_reply(job, Err(crate::button_mapper::MAPPER_BLOCKED.into()));
    let job = s.buttons.take(false).unwrap();
    assert!(matches!(job.request, Request::Status));
    s.button_reply(job, Ok(json!({"status":{"conflict":"native"}})));
    assert!(s.buttons.take(false).is_none());
    assert_eq!(
        s.buttons.snapshot(s.preferences.language, &s.inventory)["rows"][0]["title"],
        "Check again"
    );
}

#[test]
fn mapper_stop_returns_to_setup_and_invalidates_the_other_picker() {
    let mut s = ready();
    enter_remote(&mut s);
    s.web_action("buttons_open");
    for job in [
        s.buttons.take(false).unwrap(),
        s.web_buttons.take(true).unwrap(),
    ] {
        s.button_reply(job, Ok(json!({"status":{"installed":true,"active":true}})));
    }
    s.activate();
    assert_eq!(s.subpage, Some(crate::state::Subpage::RemoteShortcut));
    for title in ["Settings", "Disable mapper"] {
        let menu = s.web_buttons.snapshot(s.preferences.language, &s.inventory);
        let i = menu["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|row| row["title"] == title)
            .unwrap();
        assert_eq!(
            s.web_action(&format!("buttons_{}_pick_{i}", menu["revision"])),
            vec![Effect::ButtonMapper(true)]
        );
    }
    let stop = s.web_buttons.take(true).unwrap();
    assert!(matches!(
        stop.request,
        magic_mapper_runtime::editor::Request::Stop
    ));
    s.button_reply(
        stop,
        Ok(json!({"status":{"installed":false,"config":{"red":"disabled"}}})),
    );
    let menu = s.web_buttons.snapshot(s.preferences.language, &s.inventory);
    assert_eq!(menu["root"], true);
    assert_eq!(menu["rows"].as_array().unwrap().len(), 1);
    assert_eq!(menu["rows"][0]["title"], "Set up mapper");
    assert!(s.remote_page());
    assert!(s.shortcut_due().is_none());
    assert!(s.web_action("shortcut_red").is_empty());
    assert_eq!(s.button_mapper_due(), Some(Effect::ButtonMapper(false)));
}

#[test]
fn rule_labels_distinguish_duplicate_apps_only() {
    use magic_mapper_runtime::editor::{Op, Row};
    let mut s = ready();
    let label = |s: &State, title: &str, op| {
        crate::button_mapper::row_title(
            s.preferences.language,
            &s.inventory,
            &Row {
                title: title.into(),
                detail: String::new(),
                op,
            },
        )
    };
    assert_eq!(label(&s, "netflix", Op::EditRule(0)), "Netflix");
    let mut second = s
        .inventory
        .apps
        .iter()
        .find(|a| a.id == "netflix")
        .unwrap()
        .clone();
    second.id = "netflix.second".into();
    s.inventory.apps.push(second);
    assert_eq!(
        label(&s, "netflix", Op::EditRule(0)),
        "1 · Netflix (netflix)"
    );
    assert_eq!(
        label(&s, "Netflix", Op::AddRule("netflix.second".into())),
        "2 · Netflix (netflix.second)"
    );
    s.inventory.apps.reverse();
    for app in &mut s.inventory.apps {
        if app.title == "Netflix" {
            app.title = "Long name ".repeat(20);
        }
    }
    assert!(label(&s, "netflix", Op::EditRule(0)).starts_with("1 · "));
    assert!(label(&s, "netflix.second", Op::EditRule(1)).starts_with("2 · "));
}

#[test]
fn mapper_refreshes_open_app_lists_and_rejects_stale_indices() {
    use crate::button_mapper::Session;
    use magic_mapper_runtime::editor::{Op, Request};
    let mut s = ready();
    enter_remote(&mut s);
    let picker = |s: &State, paired: bool| {
        let mut session = Session::default();
        session.open();
        let job = session.take(paired).unwrap();
        session.complete(
            job,
            Ok(json!({"status":{"installed":true,"active":true,"config":{}}})),
        );
        let m = session.model.as_mut().unwrap();
        m.activate();
        let req = m.next.take().unwrap();
        m.complete(req, Ok(json!({"button":"blue","code":401})));
        m.activate();
        let i = m
            .rows()
            .iter()
            .position(|r| matches!(&r.op,Op::Choose(id) if id=="launch_app"))
            .unwrap();
        m.select(i);
        m.activate();
        let job = session.take(paired).unwrap();
        assert!(matches!(job.request, Request::Apps));
        session.complete(job, Ok(s.mapper_apps(false)));
        session
    };
    let mut second = s
        .inventory
        .apps
        .iter()
        .find(|app| app.id == "netflix")
        .unwrap()
        .clone();
    second.id = "netflix.second".into();
    s.inventory.apps.push(second);
    let mut duplicate_picker = picker(&s, false);
    duplicate_picker.filter_apps("NETFLIX.SECOND");
    let matches = duplicate_picker.snapshot(s.preferences.language, &s.inventory);
    assert_eq!(matches["rows"].as_array().unwrap().len(), 1);
    assert_eq!(matches["rows"][0]["title"], "2 · Netflix (netflix.second)");
    s.inventory.apps.pop();
    let inventory = s.inventory.clone();
    s.inventory.apps.clear();
    s.web_buttons = picker(&s, true);
    s.buttons = picker(&s, false);
    s.focus = Target::Choice(0);
    assert_eq!(s.buttons.model.as_ref().unwrap().rows().len(), 1);
    s.set_inventory(inventory, None);
    s.buttons.filter_apps("Netflix");
    assert!(s.buttons.has_results());
    let before = s.web_buttons.snapshot(s.preferences.language, &s.inventory);
    let index = before["rows"]
        .as_array()
        .unwrap()
        .iter()
        .position(|row| row["appId"] == "netflix")
        .unwrap();
    s.apply_web_arrangement(vec![], vec!["netflix".into()]);
    assert!(!s.buttons.has_results());
    assert_eq!(s.focus, Target::MapperSearch);
    let after = s.web_buttons.snapshot(s.preferences.language, &s.inventory);
    assert_ne!(before["revision"], after["revision"]);
    assert!(
        !after["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["appId"] == "netflix")
    );
    assert!(
        !s.web_buttons
            .command(&format!("buttons_{}_pick_{index}", before["revision"]))
    );
    s.buttons.filter_apps("");
    assert!(
        s.buttons
            .model
            .as_ref()
            .unwrap()
            .rows()
            .iter()
            .all(|row| row.title != "Netflix")
    );
    assert_eq!(
        s.buttons.model.as_ref().unwrap().status["config"],
        json!({})
    );
}

#[test]
fn mapper_refresh_keeps_a_paired_webhook_draft_only_while_its_app_remains() {
    let mut s = ready();
    s.web_buttons.open();
    let job = s.web_buttons.take(true).unwrap();
    let config = json!({"blue":{"function":"disabled"}});
    s.web_buttons.complete(
        job,
        Ok(json!({"status":{"installed":true,"active":true,"config":config}})),
    );
    let menu = |s: &State| s.web_buttons.snapshot(s.preferences.language, &s.inventory);
    for title in [
        "Blue",
        "App rules",
        "Choose an app",
        "Netflix",
        "Devices & automation",
        "Home Assistant",
    ] {
        let panel = menu(&s);
        let index = panel["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|row| row["title"] == title)
            .unwrap_or_else(|| panic!("missing {title} in {panel}"));
        assert!(
            s.web_buttons
                .command(&format!("buttons_{}_pick_{index}", panel["revision"]))
        );
        if let Some(job) = s.web_buttons.take(true) {
            s.web_buttons.complete(job, Ok(s.mapper_apps(true)));
        }
    }
    assert!(
        s.web_buttons
            .command(&format!("buttons_{}_pick_0", menu(&s)["revision"]))
    );
    let field = menu(&s);
    assert!(field["field"].is_object());
    let other = s
        .inventory
        .apps
        .iter()
        .find(|app| app.id != "netflix")
        .unwrap()
        .id
        .clone();
    s.apply_web_arrangement(vec![], vec![other]);
    assert_eq!(menu(&s)["revision"], field["revision"]);
    s.apply_web_arrangement(vec![], vec!["netflix".into()]);
    assert!(menu(&s)["field"].is_null());
    assert!(
        !s.web_buttons
            .command(&format!("buttons_{}_text_draft", field["revision"]))
    );
}

#[test]
fn mapper_filters_nested_pickers_and_retains_the_original_selection() {
    use crate::button_mapper::Session;
    use magic_mapper_runtime::editor::{Op, Request};
    let s = ready();
    let mut session = Session::default();
    session.open();
    let job = session.take(false).unwrap();
    let config = json!({"blue":{"short":[{"appId":"netflix"},{"appId":"!"}, {"function":"disabled"}],
        "long":[{"appId":"netflix"},{"appId":"missing.app"}]}});
    let status = json!({"installed":true,"active":true,"config":config});
    session.complete(job, Ok(json!({"status":status})));
    let pick = |session: &mut Session, label: &str| {
        let menu = session.snapshot(s.preferences.language, &s.inventory);
        let index = menu["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|row| row["title"] == label)
            .unwrap_or_else(|| panic!("missing {label} in {menu}"));
        assert!(session.command(&format!("buttons_{}_pick_{index}", menu["revision"])));
    };
    let back = |session: &mut Session| {
        let revision = session.snapshot(s.preferences.language, &s.inventory)["revision"].clone();
        assert!(session.command(&format!("buttons_{revision}_back")));
    };
    let count = |session: &Session| {
        let menu = session.snapshot(s.preferences.language, &s.inventory);
        menu["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["title"] == "App rules")
            .unwrap()["detail"]
            .clone()
    };
    pick(&mut session, "Blue");
    assert_eq!(count(&session), "1");
    pick(&mut session, "Long press");
    assert_eq!(count(&session), "2");
    back(&mut session);
    pick(&mut session, "App rules");
    pick(&mut session, "Choose an app");
    let job = session.take(false).unwrap();
    assert!(matches!(job.request, Request::Apps));
    session.complete(job, Ok(s.mapper_apps(true)));
    session.filter_apps("not-an-installed-app");
    assert!(!session.has_results() && session.picking_app());
    session.filter_apps("NeTf");
    let filtered = session.snapshot(s.preferences.language, &s.inventory);
    assert_eq!(filtered["rows"][0]["appId"], "netflix");
    session.filter_apps("");
    session.filter_apps("apple");
    let launch = |session: &mut Session| {
        let m = session.model.as_mut().unwrap();
        m.select(1);
        m.activate();
        let common = m
            .rows()
            .iter()
            .position(|r| matches!(&r.op,Op::Category(id) if id=="common"))
            .unwrap();
        m.select(common);
        m.activate();
        pick(session, "Open an app");
        let job = session.take(false).unwrap();
        session.complete(job, Ok(s.mapper_apps(false)));
    };
    launch(&mut session);
    session.filter_apps("luma");
    assert_eq!(session.model.as_ref().unwrap().rows()[0].title, "Luma");
    for _ in 0..3 {
        back(&mut session);
    }
    assert_eq!(session.query(), "apple");
    assert_eq!(
        session.snapshot(s.preferences.language, &s.inventory)["selected"],
        1
    );
    assert_eq!(session.model.as_ref().unwrap().status, status);
    launch(&mut session);
    let mut tv = ready();
    enter_remote(&mut tv);
    tv.buttons = session;
    tv.focus = Target::MapperSearch;
    tv.activate();
    tv.text("draft");
    assert!(tv.text_input_active());
    let hidden = tv.inventory.apps.iter().map(|app| app.id.clone()).collect();
    tv.apply_web_arrangement(vec![], hidden);
    assert!(!tv.text_input_active());
    assert_eq!(tv.focus, Target::Choice(0));
    assert!(tv.has_control(&tv.focus));
    assert_eq!(tv.buttons.query(), "apple");
    assert!(!tv.buttons.picking_app());
    assert_eq!(tv.buttons.model.as_ref().unwrap().status, status);
}

#[test]
fn mapper_only_offers_piccap_when_available() {
    use magic_mapper_runtime::editor::{Model, Op, Request};
    for installed in [false, true] {
        let mut model = Model::launcher();
        model.complete(
            Request::Status,
            Ok(json!({"piccap":installed,"status":{"installed":true,"active":true,"config":{}}})),
        );
        model.activate();
        let request = model.next.take().unwrap();
        model.complete(request, Ok(json!({"button":"blue","code":401})));
        let automation = model
            .rows()
            .iter()
            .position(|r| matches!(&r.op,Op::Category(id) if id=="automation"))
            .unwrap();
        model.select(automation);
        model.activate();
        crate::button_mapper::adapt_panel(&mut model, &mut None, None);
        assert_eq!(
            model.rows().iter().any(|r| r.title.contains("PicCap")),
            installed
        );
        assert!(
            model
                .rows()
                .iter()
                .any(|r| matches!(r.op, Op::HomeAssistant))
        );
    }
}

#[test]
fn rule_picker_only_lists_visible_apps_in_title_order() {
    let mut s = ready();
    s.preferences.hidden.push("netflix".into());
    for id in [
        "luma.usb.test".to_owned(),
        format!("{}demo", crate::model::CUSTOM_TILE_PREFIX),
    ] {
        let mut tile = s.inventory.apps[0].clone();
        tile.id = id;
        s.inventory.apps.push(tile);
    }
    let launch = s.mapper_apps(false);
    let result = s.mapper_apps(true);
    assert!(
        launch["apps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == crate::platform::APP_ID)
    );
    assert!(
        !result["apps"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["id"] == crate::platform::APP_ID)
    );
    assert_eq!(
        launch["apps"].as_array().unwrap().len(),
        result["apps"].as_array().unwrap().len() + 1
    );
    let apps = result["apps"].as_array().unwrap();
    assert_eq!(apps.len(), s.inventory.apps.len() - 3);
    assert!(apps.iter().all(|a| a["id"] != "netflix"));
    let names = apps
        .iter()
        .map(|a| a["title"].as_str().unwrap().to_lowercase());
    assert!(names.is_sorted());
}

#[test]
fn button_mapper_keeps_tv_and_paired_navigation_separate() {
    use crate::button_mapper::Preview;
    let mut s = ready();
    enter_remote(&mut s);
    let mut preview = Preview::default();
    for _ in 0..3 {
        let job = s.buttons.take(false).unwrap();
        let reply = if matches!(
            job.request,
            magic_mapper_runtime::editor::Request::Discover { target: false }
        ) {
            assert!(!s.buttons.listening());
            assert!(scene(&s).modal.is_none());
            s.buttons.discovery_ready(job.revision, false);
            let menu = s.buttons.snapshot(s.preferences.language, &s.inventory);
            assert_eq!(menu["title"], "Press a button to continue");
            assert_eq!(menu["hint"], "OK · Choose by name    Back · Cancel");
            assert_eq!(menu["rows"], json!([]));
            assert_eq!(menu["listening"], true);
            let waiting = scene(&s);
            let panel = waiting.modal.expect("key discovery should be modal");
            assert!(waiting.controls.is_empty());
            assert!(waiting.draw.iter().any(|draw| matches!(draw, crate::renderer::Draw::RoundedGradient(rect, ..) if rect.x == panel.x && rect.y == panel.y)));
            assert_eq!(waiting.draw.iter().filter(|draw| matches!(draw, crate::renderer::Draw::Text(t, ..) if t == "Press a button to continue")).count(), 1);
            Ok(json!({"button":"red","code":398,"source":"bluetooth"}))
        } else {
            preview.handle(&job.request)
        };
        s.button_reply(job, reply);
        if s.buttons.model.as_ref().unwrap().panels.is_empty() {
            if matches!(s.focus, Target::Setting(_)) {
                select_mapper_action(&mut s);
            }
            assert_eq!(s.activate(), vec![Effect::ButtonMapper(false)]);
        }
    }
    assert!(s.web_private());
    let before = s.focus.clone();
    s.web_key("down", &controls(&s));
    assert_eq!(s.focus, before);
    let tv = s.buttons.snapshot(s.preferences.language, &s.inventory);
    assert_eq!(tv["root"], false);
    for (i, (label, detail)) in [
        ("Single press", "Not set"),
        ("Long press", "Not set"),
        ("Double press", "Not set"),
        ("App rules", ""),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(tv["rows"][i]["title"], label);
        assert_eq!(tv["rows"][i]["detail"], detail);
    }
    assert_eq!(tv["rows"][3]["group"], true);
    let controls = controls(&s);
    let rect = |i| {
        controls
            .iter()
            .find(|c| c.target == Target::Choice(i))
            .unwrap()
            .rect
    };
    assert_eq!(rect(3).h, 60.);
    assert_eq!(rect(3).y - rect(2).y, 88.);
    assert_eq!(rect(2).y - rect(1).y, 72.);
    assert_eq!(tv["title"], "Red");
    assert!(tv["hint"].as_str().unwrap().contains("398"));
    for language in crate::i18n::Language::ALL {
        let menu = s.buttons.snapshot(language, &s.inventory);
        assert_eq!(menu["title"], language.t("shortcutRed"));
        let hint = menu["hint"].as_str().unwrap();
        assert!(hint.contains("398") && hint.ends_with(language.t("mapperRegion")));
    }
    s.navigate(Direction::Right);
    for language in crate::i18n::Language::ALL {
        let menu = s.buttons.snapshot(language, &s.inventory);
        assert!(
            menu["title"]
                .as_str()
                .unwrap()
                .ends_with(language.t("mapperActionQuestion"))
        );
        for (index, key) in [
            "mapperPicture",
            "mapperAutomation",
            "mapperExperimental",
            "mapperAdvanced",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(
                menu["rows"][index + 3]["title"],
                language.t(key),
                "{language:?}"
            );
        }
    }
    s.back();
    assert_eq!(
        s.web_action("buttons_open"),
        vec![Effect::ButtonMapper(true)]
    );
    let job = s.web_buttons.take(true).unwrap();
    let reply = preview.handle(&job.request);
    s.button_reply(job, reply);
    let snapshot = s.web_buttons.snapshot(s.preferences.language, &s.inventory);
    assert_eq!(snapshot["root"], true);
    assert_eq!(snapshot["rows"][0]["title"], "Map button");
    assert_eq!(snapshot["rows"][1]["title"], "Settings");
    let command = format!("buttons_{}_pick_0", snapshot["revision"]);
    assert_eq!(s.web_action(&command), vec![Effect::ButtonMapper(true)]);
    let job = s.web_buttons.take(true).unwrap();
    assert!(!s.web_buttons.listening());
    s.web_buttons.discovery_ready(job.revision, false);
    assert!(s.web_buttons.listening());
    assert!(s.web_action(&command).is_empty());
    assert_eq!(s.buttons.snapshot(s.preferences.language, &s.inventory), tv);
    s.back();
    assert!(s.remote_page());
    s.back();
    assert_eq!(s.focus, Target::Sidebar(crate::state::REMOTE_SECTION));
}

#[test]
fn web_remote_cannot_start_or_interfere_with_tv_button_capture() {
    use crate::state::REMOTE_SECTION;
    let mut s = ready();
    s.preferences.web_access = true;
    s.preferences.tv_remote = true;
    s.tv_remote = crate::tv_remote::Status::Ready;
    s.open(2);
    let tap = |s: &mut State, target| {
        let (x, y) = scene(s).require_control(&target).rect.center();
        assert!(s.web_tap(&controls(s), x, y).is_empty());
    };
    tap(&mut s, Target::Sidebar(REMOTE_SECTION));
    s.button_mapper_due();
    let job = s.buttons.take(false).unwrap();
    s.button_reply(
        job,
        Ok(json!({"status":{"active":true,"installed":true,"config":{}}})),
    );
    tap(&mut s, Target::Choice(1));
    assert_eq!(s.focus, Target::Choice(1));
    assert!(s.buttons.take(false).is_none());

    // The physical remote starts capture. The browser must not feed keys to
    // the receiver while it arms, while listening, or inside the editor.
    assert_eq!(s.activate(), vec![Effect::ButtonMapper(false)]);
    let job = s.buttons.take(false).unwrap();
    let private = |s: &mut State| {
        let focus = s.focus.clone();
        assert!(s.web_private());
        for key in ["back", "home", "ok", "down", "volume_up"] {
            assert!(!s.web_key_to_tv(key, true));
            assert!(s.web_key(key, &controls(s)).is_empty());
        }
        assert_eq!(s.focus, focus);
        assert!(s.web_key_to_tv("back", false));
    };
    private(&mut s);
    s.buttons.discovery_ready(job.revision, false);
    private(&mut s);
    s.button_reply(
        job,
        Ok(json!({"button":"red","code":398,"source":"bluetooth"})),
    );
    private(&mut s);
    s.back();
    assert!(!s.web_private());
    s.web_key("back", &controls(&s));
    assert_eq!(s.focus, Target::Sidebar(REMOTE_SECTION));
}

#[test]
fn button_mapper_discovery_opens_the_pressed_override_without_saving() {
    use magic_mapper_runtime::editor::Request;
    let mut s = ready();
    enter_remote(&mut s);
    let job = s.buttons.take(false).unwrap();
    let config =
        json!({"blue":{"function":"press_button","inputs":{"button":"green"}}, "red":"disabled"});
    s.button_reply(
        job,
        Ok(json!({"status":{"active":true,"installed":true,"config":config}})),
    );
    select_mapper_action(&mut s);
    s.activate();
    assert!(s.buttons.awaiting_preview_button());
    let job = s.buttons.take(false).unwrap();
    assert!(matches!(job.request, Request::Discover { target: false }));
    s.button_reply(
        job,
        Ok(json!({"button":"blue","code":401,"source":"bluetooth"})),
    );
    let menu = s.buttons.snapshot(s.preferences.language, &s.inventory);
    assert!(menu["hint"].as_str().unwrap().contains("401"));
    assert_eq!(menu["rows"][0]["title"], "Single press");
    assert_eq!(menu["rows"][0]["detail"], "Acts like Green");
    assert_eq!(s.buttons.model.as_ref().unwrap().status["config"], config);
    assert!(s.buttons.take(false).is_none());
}

#[test]
fn mapper_picker_keeps_numeric_button_ids_across_languages() {
    use crate::button_mapper::Session;
    use crate::i18n::Language;
    use magic_mapper_runtime::editor::Request;
    let s = ready();
    let mut session = Session::default();
    session.open();
    let job = session.take(true).unwrap();
    session.complete(
        job,
        Ok(json!({"status":{"installed":true,"active":true,"config":{}}})),
    );
    let pick = |session: &mut Session, title: &str| {
        let menu = session.snapshot(Language::En, &s.inventory);
        let i = menu["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|row| row["title"] == title)
            .unwrap();
        assert!(session.command(&format!("buttons_{}_pick_{i}", menu["revision"])));
    };
    pick(&mut session, "Map button");
    let job = session.take(true).unwrap();
    session.complete(job, Ok(json!({"button":"red","code":398})));
    pick(&mut session, "Single press");
    pick(&mut session, "Advanced");
    pick(&mut session, "Copy a button by name");
    for language in Language::ALL {
        let menu = session.snapshot(language, &s.inventory);
        let toggle = format!(
            "{}/{}",
            language.t("webRemotePlay"),
            language.t("webRemotePause")
        );
        for (code, title) in [
            (113, language.t("webMute")),
            (164, toggle.as_str()),
            (241, language.t("inputs")),
            (813, language.t("mapperPrevious")),
            (814, language.t("mapperNext")),
        ] {
            let detail = language.format("mapperKey", &[("code", &code.to_string())]);
            assert!(
                menu["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| row["title"] == title && row["detail"] == detail),
                "{language:?} {title}"
            );
        }
    }
    pick(&mut session, "Next");
    let job = session.take(true).unwrap();
    let Request::Configure(edit) = &job.request else {
        panic!()
    };
    assert_eq!(edit["key"], "red");
    assert_eq!(edit["binding"]["inputs"]["button"], "code_814");
    let status = json!({"active":true,"installed":true,"config":{"red":edit["binding"]}});
    session.complete(job, Ok(json!({"status":status})));
    pick(&mut session, "Red");
    let menu = session.snapshot(Language::Pt, &s.inventory);
    assert_eq!(menu["rows"][0]["detail"], "Funciona como Próximo");
}

#[test]
fn mapper_translates_each_copied_button_in_a_saved_gesture_summary() {
    use crate::button_mapper::Session;
    use crate::i18n::Language;
    let s = ready();
    let mut session = Session::default();
    session.open();
    let job = session.take(true).unwrap();
    let red = json!({
        "short":{"function":"press_button","inputs":{"button":"code_814"}},
        "long":{"function":"press_button","inputs":{"button":"code_813"}}
    });
    session.complete(
        job,
        Ok(json!({"status":{"installed":true,"active":true,"config":{"red":red}}})),
    );
    let saved = session.snapshot(Language::Pt, &s.inventory);
    assert_eq!(
        saved["rows"][1]["detail"],
        "Pressão simples · Funciona como Próximo / Pressão longa · Funciona como Anterior"
    );
}

#[test]
fn mapper_manual_selection_and_app_saves_preserve_gestures_and_later_edits() {
    use crate::button_mapper::{Preview, Session};
    use magic_mapper_runtime::editor::{Op, Request};
    let s = ready();
    let snapshot = |session: &Session| session.snapshot(s.preferences.language, &s.inventory);
    let pick = |session: &mut Session, label: &str| {
        let menu = snapshot(session);
        let index = menu["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|row| row["title"] == label)
            .unwrap_or_else(|| panic!("missing {label} in {menu}"));
        let command = format!("buttons_{}_pick_{index}", menu["revision"]);
        assert!(session.command(&command));
        assert!(!session.command(&command));
    };
    let complete = |session: &mut Session, preview: &mut Preview| {
        let job = session.take(true).unwrap();
        let reply = preview.handle(&job.request);
        assert!(session.complete(job, reply));
    };
    let mut preview = Preview::default();
    let mut session = Session::default();
    session.open();
    complete(&mut session, &mut preview);
    pick(&mut session, "Set up mapper");
    complete(&mut session, &mut preview);
    pick(&mut session, "Map button");
    let discovery = session.take(true).unwrap();
    assert!(session.complete(
        discovery,
        Ok(json!({"button":"ok","code":28,"source":"ir"}))
    ));
    let model = session.model.as_ref().unwrap();
    assert!(matches!(
        model.rows()[model.selection()].op,
        Op::Pick("ok", false)
    ));
    for language in crate::i18n::Language::ALL {
        let picker = session.snapshot(language, &s.inventory);
        assert!(
            picker["title"]
                .as_str()
                .unwrap()
                .ends_with(language.t("mapperByName"))
        );
    }
    assert!(session.take(true).is_none());
    pick(&mut session, "Blue");
    pick(&mut session, "Single press");
    let actions = snapshot(&session);
    assert_eq!(actions["rows"].as_array().unwrap().len(), 7);
    assert_eq!(actions["rows"][4]["title"], "Devices & automation");
    pick(&mut session, "Advanced");
    assert_eq!(snapshot(&session)["rows"].as_array().unwrap().len(), 3);
    pick(&mut session, "Open an app with parameters");
    complete(&mut session, &mut preview);
    assert!(
        snapshot(&session)["title"]
            .as_str()
            .unwrap()
            .ends_with("Open an app with parameters")
    );
    let m = session.model.as_mut().unwrap();
    assert!(crate::button_mapper::chevron(m, &m.rows()[m.selection()]));
    crate::button_mapper::navigate(m, Direction::Right);
    assert!(m.rows().iter().any(|r| matches!(r.op, Op::Save)));
    assert!(m.next.is_none());
    m.back();
    pick(&mut session, "Browser");
    assert!(session.take(true).is_none());
    let editor = snapshot(&session);
    for title in ["Launch parameters (JSON)", "Save action", "Test action"] {
        assert!(
            editor["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["title"] == title)
        );
    }
    pick(&mut session, "Test action");
    for language in crate::i18n::Language::ALL {
        let dialog = session.snapshot(language, &s.inventory);
        assert!(
            dialog["title"]
                .as_str()
                .unwrap()
                .ends_with(language.t("mapperRunQuestion"))
        );
        assert_eq!(dialog["hint"], language.t("mapperRunHint"));
        assert_eq!(dialog["rows"][1]["title"], language.t("mapperRunTest"));
    }
    for _ in 0..5 {
        assert!(session.command(&format!("buttons_{}_back", snapshot(&session)["revision"])));
    }
    pick(&mut session, "Double press");
    pick(&mut session, "Disable button");
    complete(&mut session, &mut preview);
    let previous = session.model.as_ref().unwrap().status["config"]["blue"].clone();
    assert!(previous.get("double").is_some());
    for (app, id) in [
        ("Browser", "com.webos.app.browser"),
        ("Luma", "com.ecklf.luma"),
    ] {
        pick(&mut session, "Blue");
        pick(&mut session, "Single press");
        pick(&mut session, "Open an app");
        complete(&mut session, &mut preview);
        assert_eq!(
            snapshot(&session)["hint"],
            "Choose an app to save this mapping."
        );
        let m = session.model.as_mut().unwrap();
        assert!(!crate::button_mapper::chevron(m, &m.rows()[m.selection()]));
        crate::button_mapper::navigate(m, Direction::Right);
        assert!(m.next.is_none() && matches!(m.rows()[0].op, Op::App(_)));
        pick(&mut session, app);
        complete(&mut session, &mut preview);
        let model = session.model.as_ref().unwrap();
        let saved = &model.status["config"]["blue"];
        assert_eq!(saved["double"], previous["double"]);
        assert_eq!(saved["short"]["inputs"]["app_id"], id);
        assert_eq!(model.rows()[model.selection()].title, "Blue");
        let menu = snapshot(&session);
        assert_eq!(menu["selected"], 1);
        assert_eq!(menu["rows"][1]["title"], "Blue");
        assert!(menu["rows"][1]["detail"].as_str().unwrap().contains(app));
        assert!(!menu.to_string().contains("Undo"));
        assert!(!menu.to_string().contains("app_id"));
    }
    pick(&mut session, "Blue");
    pick(&mut session, "Restore default action");
    pick(&mut session, "Restore default action");
    complete(&mut session, &mut preview);
    assert_eq!(
        session.model.as_ref().unwrap().status["config"]["blue"],
        previous
    );

    // Another device changed the same button while the app picker was open.
    pick(&mut session, "Blue");
    pick(&mut session, "Single press");
    pick(&mut session, "Open an app");
    complete(&mut session, &mut preview);
    preview
        .handle(&Request::Configure(
            json!({"key":"blue","previous":previous,"binding":"disabled"}),
        ))
        .unwrap();
    pick(&mut session, "Browser");
    complete(&mut session, &mut preview);
    let model = session.model.as_ref().unwrap();
    assert_eq!(model.status["config"]["blue"], "disabled");
    assert_eq!(model.rows()[model.selection()].title, "Blue");
    assert!(
        snapshot(&session)
            .to_string()
            .contains("This button changed.")
    );
}

#[test]
fn button_mapper_bounds_text_and_hides_webhook_fields() {
    use crate::button_mapper::{Preview, Session, valid};
    assert!(valid(&format!("buttons_1_text_{}", "é".repeat(2048))));
    assert!(!valid(&format!("buttons_1_text_{}", "é".repeat(2049))));
    for invalid in [
        "buttons_1_text_\0",
        "buttons_1_uninstall",
        "buttons_1_pick_-1",
        "buttons_1_pick_65536",
        "buttons_1_reset",
        "buttons_1_reset_1_extra",
    ] {
        assert!(!valid(invalid));
    }
    let mut session = Session::default();
    let mut preview = Preview::default();
    let language = ready().preferences.language;
    session.open();
    for title in [
        "Set up mapper",
        "Map button",
        "Single press",
        "Devices & automation",
        "Home Assistant",
    ] {
        if let Some(job) = session.take(true) {
            let reply = if matches!(
                job.request,
                magic_mapper_runtime::editor::Request::Discover { target: false }
            ) {
                Ok(json!({"button":"blue","code":401,"source":"bluetooth"}))
            } else {
                preview.handle(&job.request)
            };
            session.complete(job, reply);
        }
        let menu = session.snapshot(language, &demo_inventory());
        let index = menu["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|v| v["title"] == title)
            .unwrap();
        assert!(session.command(&format!("buttons_{}_pick_{index}", menu["revision"])));
    }
    let menu = session.snapshot(language, &demo_inventory());
    let save = menu["rows"]
        .as_array()
        .unwrap()
        .iter()
        .position(|row| row["title"] == "Save action")
        .unwrap();
    assert!(session.command(&format!("buttons_{}_pick_{save}", menu["revision"])));
    let menu = session.snapshot(language, &demo_inventory());
    assert!(
        menu["rows"][save]["detail"]
            .as_str()
            .unwrap()
            .contains("webhook ID")
    );
    assert!(session.command(&format!("buttons_{}_pick_0", menu["revision"])));
    let field = session.snapshot(language, &demo_inventory());
    assert!(field["field"].is_object());
    assert!(session.command(&format!(
        "buttons_{}_text_http://example.test/api/webhook/private-test-value",
        field["revision"]
    )));
    let menu = session.snapshot(language, &demo_inventory());
    assert!(menu["field"].is_null());
    assert!(!menu.to_string().contains("private-test-value"));
}

#[test]
fn inactive_mapper_only_offers_to_disable_lumas_own_startup() {
    use magic_mapper_runtime::editor::Request;
    for owned in [false, true] {
        let mut s = ready();
        let status = json!({"status":{"installed":true,"active":false,"lumaStartup":owned,"config":{"blue":"disabled"}}});
        enter_remote(&mut s);
        let job = s.buttons.take(false).unwrap();
        s.button_reply(job, Ok(status.clone()));
        let web = &mut s.web_buttons;
        web.open();
        let job = web.take(true).unwrap();
        web.complete(job, Ok(status));
        let menu = web.snapshot(s.preferences.language, &s.inventory);
        assert_eq!(menu["shortcut"], false);
        assert_eq!(menu["rows"][0]["title"], "Start mapper");
        assert!(!menu.to_string().contains("Settings"));
        let rows = menu["rows"].as_array().unwrap();
        assert!(rows.iter().any(|r| r["title"] == "Start mapper"));
        let disable = rows.iter().position(|r| r["title"] == "Disable mapper");
        assert_eq!(disable.is_some(), owned);
        assert_eq!(
            menu["rows"],
            s.buttons.snapshot(s.preferences.language, &s.inventory)["rows"]
        );
        if let Some(i) = disable {
            assert!(web.command(&format!("buttons_{}_pick_{i}", menu["revision"])));
            assert!(matches!(web.take(true).unwrap().request, Request::Stop));
            s.focus = Target::Choice(i);
            s.activate();
            assert!(matches!(
                s.buttons.take(false).unwrap().request,
                Request::Stop
            ));
        }
    }
}

#[test]
fn button_mapper_settings_use_luma_navigation_on_both_devices() {
    let mut s = ready();
    enter_remote(&mut s);
    let job = s.buttons.take(false).unwrap();
    s.button_reply(
        job,
        Ok(json!({"status":{"installed":true,"active":true,"config":{}}})),
    );
    select_mapper_action(&mut s);
    for d in [Direction::Down, Direction::Right] {
        s.direction(d, &controls(&s));
    }
    let check = |menu: serde_json::Value| {
        assert_eq!(menu["title"], "");
        assert_eq!(menu["hint"], "");
        assert_eq!(menu["message"], "");
        let rows = menu["rows"].as_array().unwrap();
        let backup = rows
            .iter()
            .position(|row| row["title"] == "Backup and restore")
            .unwrap();
        assert_eq!(rows[backup - 1]["title"], "View recent log");
        assert_eq!(rows[backup - 1]["detail"], "");
        assert_eq!(rows[backup]["detail"], "");
        assert_eq!(rows[backup + 1]["title"], "Reset to defaults");
        assert_eq!(rows[backup + 1]["reset"], true);
        assert!(!menu.to_string().contains("Mapper running"));
        assert!(!menu.to_string().to_lowercase().contains("magic mapper"));
        assert!(
            !menu["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["title"] == "Done")
        );
    };
    check(s.buttons.snapshot(s.preferences.language, &s.inventory));
    let cs = s.buttons.snapshot(crate::i18n::Language::Cs, &s.inventory);
    assert_eq!(cs["rows"][0]["title"], "Ukazatel ovladače Magic Remote");
    assert_eq!(cs["rows"][1]["title"], "Zobrazit poslední záznamy");
    assert_eq!(cs["rows"][2]["title"], "Záloha a obnovení");
    for language in crate::i18n::Language::ALL {
        let menu = s.buttons.snapshot(language, &s.inventory);
        for (index, key) in [
            "mapperPointer",
            "mapperLogs",
            "mapperBackup",
            "resetWidgets",
            "mapperDisable",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(
                menu["rows"][index]["title"],
                language.t(key),
                "{language:?}"
            );
        }
        assert_eq!(menu["rows"].as_array().unwrap().len(), 5);
    }
    for blocked in [true, false] {
        assert!(s.direction(Direction::Right, &controls(&s)).is_empty());
        assert_eq!(s.activate(), vec![Effect::ButtonMapper(false)]);
        let job = s.buttons.take(false).unwrap();
        assert!(
            matches!(&job.request, magic_mapper_runtime::editor::Request::Settings(patch) if patch == &json!({"block_mouse":blocked}))
        );
        s.button_reply(job, Ok(json!({"status":{"installed":true,"active":true,"settings":{"block_mouse":blocked},"config":{}}})));
        let menu = s.buttons.snapshot(s.preferences.language, &s.inventory);
        assert_eq!(menu["root"], false);
        assert_eq!(
            menu["rows"][0]["detail"],
            if blocked { "Off" } else { "On" }
        );
        assert_eq!(s.focus, Target::Choice(0));
    }

    s.back();
    assert_eq!(s.focus, Target::Choice(0));
    assert!(s.buttons.model.as_ref().unwrap().panels.is_empty());
    let mut preview = crate::button_mapper::Preview::default();
    let session = &mut s.web_buttons;
    session.open();
    let opening = session.snapshot(s.preferences.language, &s.inventory);
    assert_eq!(opening["message"], "");
    assert_eq!(opening["hint"], "");
    assert_eq!(opening["busy"], true);
    let snapshot = |session: &crate::button_mapper::Session| {
        session.snapshot(s.preferences.language, &s.inventory)
    };
    let complete = |session: &mut crate::button_mapper::Session,
                    preview: &mut crate::button_mapper::Preview| {
        let job = session.take(true).unwrap();
        let reply = preview.handle(&job.request);
        assert!(session.complete(job, reply));
    };
    complete(session, &mut preview);
    let menu = snapshot(session);
    assert_eq!(menu["rows"][0]["title"], "Set up mapper");
    assert!(session.command(&format!("buttons_{}_pick_0", menu["revision"])));
    complete(session, &mut preview);
    let menu = snapshot(session);
    assert_eq!(menu["shortcut"], true);
    assert_eq!(menu["rows"][1]["title"], "Settings");
    assert_eq!(menu["rows"][1]["group"], true);
    assert!(session.command(&format!("buttons_{}_pick_1", menu["revision"])));
    let menu = snapshot(session);
    assert_eq!(menu["rows"][0]["detail"], "On");
    assert!(session.command(&format!("buttons_{}_pick_0", menu["revision"])));
    complete(session, &mut preview);
    let menu = snapshot(session);
    assert_eq!(menu["rows"][0]["detail"], "Off");

    check(snapshot(session));
    let pick = |session: &mut crate::button_mapper::Session, title: &str| {
        let menu = snapshot(session);
        let index = menu["rows"]
            .as_array()
            .unwrap()
            .iter()
            .position(|row| row["title"] == title)
            .unwrap();
        assert!(session.command(&format!("buttons_{}_pick_{index}", menu["revision"])));
    };
    pick(session, "Backup and restore");
    let menu = snapshot(session);
    assert_eq!(menu["rows"].as_array().unwrap().len(), 2);
    assert_eq!(menu["rows"][0]["title"], "Export mappings");
    pick(session, "Import mappings");
    complete(session, &mut preview);
    assert_eq!(snapshot(session)["rows"][1]["detail"], "No backup yet");
    for (index, title, result) in [
        (0, "Export mappings", "Saved mappings.json"),
        (1, "Import mappings", "Mappings imported"),
        (1, "Import mappings", "Mappings imported"),
    ] {
        pick(session, title);
        complete(session, &mut preview);
        let menu = snapshot(session);
        assert_eq!(menu["message"], "");
        assert_eq!(menu["rows"][index]["detail"], result);
    }
    let menu = snapshot(session);
    assert!(session.command(&format!("buttons_{}_back", menu["revision"])));
    let menu = snapshot(session);
    check(menu.clone());
    assert!(session.command(&format!("buttons_{}_back", menu["revision"])));
    assert_eq!(snapshot(session)["root"], true);
}

#[test]
fn mapper_reset_requires_confirmation_and_keeps_the_backup() {
    use magic_mapper_runtime::editor::Request;
    let mut preview = crate::button_mapper::Preview::default();
    preview.handle(&Request::Install).unwrap();
    preview
        .handle(&Request::Configure(
            json!({"key":"blue","previous":null,"binding":"disabled"}),
        ))
        .unwrap();
    preview
        .handle(&Request::Settings(
            json!({"block_mouse":true,"ir_input_enabled":true}),
        ))
        .unwrap();
    preview.handle(&Request::Export).unwrap();
    let mut s = ready();
    enter_remote(&mut s);
    let job = s.buttons.take(false).unwrap();
    s.button_reply(job, preview.handle(&Request::Status));
    s.shortcut_response(Ok("red".into()));
    s.web_action("buttons_open");
    let job = s.web_buttons.take(true).unwrap();
    s.button_reply(job, preview.handle(&Request::Status));
    s.pointer_focus(Target::Choice(0));
    s.activate();
    let reset = Target::Choice(3);
    assert!(s.has_control(&reset));
    s.pointer_focus(reset.clone());
    for back in [true, false] {
        assert!(s.activate().is_empty());
        assert_eq!(s.focus, Target::CancelDelete);
        let modal = scene(&s);
        assert!(modal.modal.is_some());
        assert_eq!(modal.controls.len(), 2);
        assert!(modal.draw.iter().any(|draw| matches!(draw,
            crate::renderer::Draw::Text(t, ..) if t == s.preferences.language.t("mapperResetHint"))));
        if back {
            s.back();
        } else {
            s.activate();
        }
        assert_eq!(s.focus, reset);
        assert!(s.buttons.take(false).is_none());
    }
    s.activate();
    s.navigate(Direction::Up);
    assert_eq!(s.focus, Target::ConfirmDelete);
    assert_eq!(s.activate(), vec![Effect::ButtonMapper(false)]);
    assert!(s.overlay.is_none());
    assert_eq!(s.focus, reset);
    let job = s.buttons.take(false).unwrap();
    assert!(s.activate().is_empty());
    assert!(s.buttons.take(false).is_none());
    let menu = |s: &State| s.buttons.snapshot(s.preferences.language, &s.inventory);
    assert_eq!(menu(&s)["rows"][3]["detail"], "Please wait");
    let reply = preview.reset(job.reset.as_ref().unwrap());
    s.button_reply(job, reply);
    assert_eq!(s.focus, reset);
    assert_eq!(menu(&s)["rows"][3]["detail"], "Done");

    assert!(s.web_buttons.model.is_none());
    assert_eq!(s.shortcut, "unknown");
    let status = &s.buttons.model.as_ref().unwrap().status;
    assert_eq!(status["settings"]["ir_input_enabled"], true);
    assert_eq!(status["config"], json!({}));
    let digest = status["configDigest"].as_str().unwrap().to_owned();
    assert_eq!(menu(&s)["rows"][0]["detail"], "On");
    s.back();
    assert_eq!(menu(&s)["rows"].as_array().unwrap().len(), 2);
    let restored = preview.handle(&Request::Import(digest)).unwrap();
    assert_eq!(restored["status"]["config"]["blue"], "disabled");
}

#[test]
fn paired_mapper_reset_checks_the_revision_and_rejects_changed_settings() {
    use magic_mapper_runtime::editor::Request;
    let mut preview = crate::button_mapper::Preview::default();
    let mut s = ready();
    let session = &mut s.web_buttons;
    let snapshot = |session: &crate::button_mapper::Session| {
        session.snapshot(s.preferences.language, &s.inventory)
    };
    session.open();
    let job = session.take(true).unwrap();
    session.complete(job, preview.handle(&Request::Install));
    let root = snapshot(session)["revision"].clone();
    assert!(!session.command(&format!("buttons_{root}_reset_1")));
    assert!(session.command(&format!("buttons_{root}_pick_1")));
    let revision = snapshot(session)["revision"].clone();
    assert!(!session.command(&format!("buttons_{root}_reset_3")));
    assert!(!session.command(&format!("buttons_{revision}_reset_1")));
    assert!(!session.command(&format!("buttons_{revision}_pick_3")));
    assert!(session.take(true).is_none());
    let confirm = format!("buttons_{revision}_reset_3");
    assert!(session.command(&confirm));
    assert!(!session.command(&confirm));
    let job = session.take(true).unwrap();
    // A different controller edited the mapper while the dialog was open.
    preview
        .handle(&Request::Settings(json!({"block_mouse":true})))
        .unwrap();
    let reply = preview.reset(job.reset.as_ref().unwrap());
    assert!(session.complete(job, reply));
    assert_eq!(
        session.model.as_ref().unwrap().status["settings"]["block_mouse"],
        true
    );
    assert_eq!(
        snapshot(session)["rows"][3]["detail"],
        s.preferences.language.t("mapperResetChanged")
    );
    assert!(!session.command(&confirm));
    assert!(session.take(true).is_none());
}

#[test]
fn existing_mapping_groups_actions_and_keeps_each_press_independent() {
    use crate::button_mapper::Session;
    use crate::i18n::Language;
    use magic_mapper_runtime::editor::Request;
    let s = ready();
    let snapshot = |session: &Session| session.snapshot(s.preferences.language, &s.inventory);
    let pick = |session: &mut Session, index| {
        let menu = snapshot(session);
        assert!(session.command(&format!("buttons_{}_pick_{index}", menu["revision"])));
    };
    let open = |binding: serde_json::Value| {
        let mut session = Session::default();
        session.open();
        let job = session.take(true).unwrap();
        assert!(session.complete(
            job,
            Ok(json!({"status":{"installed":true,"active":true,"config":{"red":binding}}}))
        ));
        let menu = snapshot(&session);
        assert_eq!(menu["rows"][0]["title"], "Map button");
        assert_eq!(menu["rows"][1]["title"], "Red");
        assert_eq!(menu["rows"][2]["title"], "Settings");
        assert_eq!(menu["rows"][1]["group"], false);
        assert_eq!(menu["rows"][2]["group"], true);
        pick(&mut session, 1);
        session
    };
    let short = json!({"function":"press_button","inputs":{"button":"green"}});
    let long = json!({"function":"launch_app","inputs":{"app_id":"netflix","app_title":"Netflix"}});
    let mut session = open(
        json!({"short":short,"long":long,"double":{"function":"set_oled_backlight","inputs":{"backlight":50}}}),
    );
    let menu = snapshot(&session);
    assert_eq!(menu["hint"], "");
    let rows = menu["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    for (i, (title, detail)) in [
        ("Single press", "Acts like Green"),
        ("Long press", "Opens Netflix"),
        ("Double press", "Set OLED light to 50"),
        ("App rules", ""),
        ("Restore default action", ""),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(rows[i]["title"], title);
        assert_eq!(rows[i]["detail"], detail);
        assert_eq!(rows[i]["group"], i == 3);
        assert_eq!(rows[i]["press"], i < 3);
    }
    for language in Language::ALL {
        let menu = session.snapshot(language, &s.inventory);
        assert_eq!(
            menu["rows"][1]["detail"],
            language.format("mapperOpens", &[("app", "Netflix")])
        );
        assert_eq!(menu["rows"][4]["title"], language.t("mapperRestoreAction"));
    }
    pick(&mut session, 4);
    for language in Language::ALL {
        let confirmation = session.snapshot(language, &s.inventory);
        assert!(
            confirmation["title"]
                .as_str()
                .unwrap()
                .ends_with(language.t("mapperRestoreActionQuestion"))
        );
        assert_eq!(confirmation["hint"], language.t("mapperRestoreActionHint"));
        assert_eq!(
            confirmation["rows"][1]["title"],
            language.t("mapperRestoreAction")
        );
        if language != Language::En {
            for key in [
                "mapperRestoreAction",
                "mapperRestoreActionQuestion",
                "mapperRestoreActionHint",
            ] {
                assert_ne!(language.t(key), Language::En.t(key), "{language:?}: {key}");
            }
        }
    }
    assert!(
        snapshot(&session)["title"]
            .as_str()
            .unwrap()
            .contains("SINGLE PRESS")
    );
    pick(&mut session, 1);
    let job = session.take(true).unwrap();
    let Request::Configure(edit) = job.request else {
        panic!("expected edit")
    };
    assert!(edit["binding"].get("short").is_none());
    assert_eq!(edit["binding"]["long"], long);
    assert_eq!(edit["binding"]["double"]["inputs"]["backlight"], 50);

    let mut session = open(short.clone());
    let menu = snapshot(&session);
    assert_eq!(menu["rows"][0]["detail"], "Acts like Green");
    assert_eq!(menu["rows"][1]["detail"], "Not set");
    assert_eq!(menu["rows"][2]["detail"], "Not set");
    pick(&mut session, 1);
    assert!(
        snapshot(&session)["title"]
            .as_str()
            .unwrap()
            .ends_with("What should it do?")
    );

    let mut session = open(json!({"long":long}));
    let menu = snapshot(&session);
    assert_eq!(menu["rows"][0]["detail"], "Not set");
    assert_eq!(menu["rows"][1]["detail"], "Opens Netflix");
    assert_eq!(menu["rows"].as_array().unwrap().len(), 4);
    assert!(session.command(&format!("buttons_{}_back", menu["revision"])));
    pick(&mut session, 0);
    let discover = session.take(true).unwrap();
    assert!(session.complete(
        discover,
        Ok(json!({"button":"red","source":"bluetooth","code":398}))
    ));
    let discovered = snapshot(&session);
    assert!(discovered["hint"].as_str().unwrap().contains("398"));
    assert_eq!(discovered["rows"], menu["rows"]);
    pick(&mut session, 1);
    for language in Language::ALL {
        let menu = session.snapshot(language, &s.inventory);
        assert_eq!(menu["rows"][0]["detail"], language.t("mapperLong"));
        let gesture = if language == Language::En {
            "long press"
        } else {
            language.t("mapperLong")
        };
        assert_eq!(
            menu["rows"][1]["detail"],
            language.format("mapperRemoveMapping", &[("gesture", gesture)])
        );
    }

    let mut session = open(json!([short, long]));
    let menu = snapshot(&session);
    assert_eq!(menu["rows"][0]["detail"], "2 custom actions");
    for language in Language::ALL {
        let menu = session.snapshot(language, &s.inventory);
        assert_eq!(
            menu["rows"][0]["detail"],
            language.format("mapperCustomCount", &[("count", "2")])
        );
    }
    pick(&mut session, 0);
    for language in Language::ALL {
        let dialog = session.snapshot(language, &s.inventory);
        assert!(
            dialog["title"]
                .as_str()
                .unwrap()
                .ends_with(language.t("mapperReplaceQuestion"))
        );
        assert_eq!(dialog["hint"], language.t("mapperReplaceHint"));
        assert_eq!(dialog["rows"][1]["title"], language.t("mapperChangeAction"));
    }
    assert!(
        snapshot(&session)["title"]
            .as_str()
            .unwrap()
            .contains("Replace custom rule?")
    );
    let menu = snapshot(&session);
    assert_eq!(menu["rows"][1]["detail"], "");
    assert_eq!(menu["rows"][1]["press"], false);
    assert!(session.command(&format!("buttons_{}_back", menu["revision"])));
    pick(&mut session, 3);
    assert!(
        snapshot(&session)["title"]
            .as_str()
            .unwrap()
            .ends_with("App rules")
    );
    for language in Language::ALL {
        let menu = session.snapshot(language, &s.inventory);
        assert_eq!(menu["hint"], language.t("mapperEveryHint"));
        assert_eq!(menu["rows"][0]["title"], language.t("mapperChooseApp"));
        assert_eq!(menu["rows"][1]["title"], language.t("mapperEveryApp"));
    }
    pick(&mut session, 1);
    for language in Language::ALL {
        let menu = session.snapshot(language, &s.inventory);
        assert_eq!(menu["rows"][1]["title"], language.t("mapperRemoveRule"));
        assert_eq!(menu["rows"][1]["detail"], language.t("mapperKeepOthers"));
    }
}

#[test]
fn button_mapper_settings_stay_last_when_saved_keys_scroll() {
    use magic_mapper_runtime::editor::HOME_ROWS;
    let mut s = ready();
    enter_remote(&mut s);
    let job = s.buttons.take(false).unwrap();
    let config: serde_json::Value = (0..10)
        .map(|i| (i.to_string(), json!("disabled")))
        .collect();
    s.button_reply(
        job,
        Ok(json!({"status":{"installed":true,"active":true,"config":config}})),
    );
    select_mapper_action(&mut s);
    for index in 2..12 {
        s.navigate(Direction::Down);
        assert_eq!(s.focus, Target::Choice(index));
    }
    let visible = |state: &State| {
        controls(state)
            .into_iter()
            .filter_map(|control| match control.target {
                Target::Choice(i) => Some(i),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let last_page: Vec<_> = [1]
        .into_iter()
        .chain(12 - HOME_ROWS..12)
        .chain([0])
        .collect();
    assert_eq!(visible(&s), last_page);
    let page = scene(&s);
    let y = |index| page.require_control(&Target::Choice(index)).rect.y;
    let pitch = y(11) - y(10);
    assert!(y(0) + page.require_control(&Target::Choice(0)).rect.h <= 1080.);
    assert!((y(last_page[1]) - y(1) - pitch).abs() < 0.01);
    assert!(y(0) - y(11) > pitch);
    for _ in 0..2 {
        s.navigate(Direction::Down);
        assert_eq!(s.focus, Target::Choice(0));
        assert_eq!(visible(&s), last_page);
    }
    s.navigate(Direction::Up);
    assert_eq!(s.focus, Target::Choice(11));
}

#[test]
fn button_mapper_right_opens_and_left_returns_to_the_same_row() {
    use magic_mapper_runtime::editor::Request;
    let mut s = ready();
    enter_remote(&mut s);
    let job = s.buttons.take(false).unwrap();
    s.button_reply(
        job,
        Ok(json!({"status":{"installed":true,"active":true,"config":{"red":"disabled"}}})),
    );
    select_mapper_action(&mut s);
    let step = |s: &mut State, d| s.direction(d, &controls(s));
    step(&mut s, Direction::Down);
    assert_eq!(s.focus, Target::Choice(2));
    step(&mut s, Direction::Right);
    assert_eq!(s.buttons.model.as_ref().unwrap().panels.len(), 1);
    step(&mut s, Direction::Right);
    assert_eq!(s.buttons.model.as_ref().unwrap().panels.len(), 2);
    step(&mut s, Direction::Left);
    assert_eq!(s.buttons.model.as_ref().unwrap().panels.len(), 1);
    step(&mut s, Direction::Left);
    assert_eq!(s.focus, Target::Choice(2));
    step(&mut s, Direction::Up);
    assert_eq!(
        step(&mut s, Direction::Right),
        vec![Effect::ButtonMapper(false)]
    );
    let job = s.buttons.take(false).unwrap();
    assert!(matches!(job.request, Request::Discover { target: false }));
    s.button_reply(job, Err("cancelled".into()));
    step(&mut s, Direction::Left);
    assert_eq!(s.subpage, None);
    assert_eq!(s.focus, Target::Sidebar(crate::state::REMOTE_SECTION));
}

#[test]
fn button_mapper_arrows_edit_fields_without_triggering_commands() {
    use crate::button_mapper::{chevron, navigate};
    use magic_mapper_runtime::editor::{Model, Op, Request};
    let mut m = Model::launcher();
    m.complete(
        Request::Status,
        Ok(json!({"status":{"installed":true,"active":true,"config":{}}})),
    );
    navigate(&mut m, Direction::Right);
    let req = m.next.take().unwrap();
    m.complete(
        req,
        Ok(json!({"button":"red","code":398,"source":"bluetooth"})),
    );
    crate::button_mapper::adapt_panel(&mut m, &mut None, Some("red"));
    navigate(&mut m, Direction::Right);
    crate::button_mapper::adapt_panel(&mut m, &mut None, None);
    assert_eq!(m.rows()[0].title, "Open an app");
    assert_eq!(m.rows()[1].title, "Copy another button");
    assert_eq!(m.rows()[2].title, "Disable button");
    assert_eq!(m.rows()[6].title, "Advanced");
    m.select(6);
    navigate(&mut m, Direction::Right);
    crate::button_mapper::adapt_panel(&mut m, &mut None, None);
    assert!(
        m.rows()
            .iter()
            .any(|r| matches!(r.op, Op::ListButtons(true)))
    );
    assert!(
        m.rows()
            .iter()
            .any(|r| matches!(&r.op, Op::Choose(id) if id=="play_media"))
    );
    navigate(&mut m, Direction::Left);
    assert_eq!(m.selection(), 6);
    m.select(2);
    navigate(&mut m, Direction::Right);
    assert!(m.next.is_none());
    m.select(
        m.rows()
            .iter()
            .position(|row| matches!(&row.op, Op::Choose(id) if id == "press_button"))
            .unwrap(),
    );
    navigate(&mut m, Direction::Right);
    assert!(m.next.is_none() && m.discovery.is_none());
    m.activate();
    let target = m.next.take().unwrap();
    assert!(matches!(target, Request::Discover { target: true }));
    m.complete(target, Err("timeout".into()));
    crate::button_mapper::adapt_panel(&mut m, &mut None, None);
    assert_eq!(m.panels.last().unwrap().title, "No button detected");
    assert_eq!(m.rows()[1].title, "Copy a button by name");
    assert_eq!(
        crate::button_mapper::label(crate::i18n::Language::Pt, &m.rows()[1].title),
        "Copiar um botão pelo nome"
    );
    m.activate();
    let retry = m.next.take().unwrap();
    assert!(matches!(retry, Request::Discover { target: true }));
    m.complete(retry, Err("cancelled".into()));
    m.select(
        m.rows()
            .iter()
            .position(|r| matches!(&r.op, Op::Category(id) if id=="automation"))
            .unwrap(),
    );
    navigate(&mut m, Direction::Right);
    m.select(
        m.rows()
            .iter()
            .position(|row| matches!(row.op, Op::HomeAssistant))
            .unwrap(),
    );
    navigate(&mut m, Direction::Right);
    assert!(chevron(&m, &m.rows()[0]));
    navigate(&mut m, Direction::Right);
    navigate(&mut m, Direction::Right);
    assert_eq!(m.keyboard.as_ref().unwrap().focus, 1);
    navigate(&mut m, Direction::Left);
    assert_eq!(m.keyboard.as_ref().unwrap().focus, 0);
    m.back();
    let method = m
        .rows()
        .iter()
        .position(|row| matches!(row.op,Op::Field(f) if f["name"]=="method"))
        .unwrap();
    m.select(method);
    let before = m.rows()[method].detail.clone();
    navigate(&mut m, Direction::Right);
    assert_ne!(before, m.rows()[method].detail);
    navigate(&mut m, Direction::Left);
    assert_eq!(before, m.rows()[method].detail);
}

#[test]
fn hebrew_mirrors_layout_icons_and_remote_but_keeps_the_keyboard_left_to_right() {
    use crate::{i18n::Language, renderer::Draw};
    let sidebar = |state: &State| {
        controls(state)
            .into_iter()
            .find(|control| control.target == Target::Sidebar(0))
            .unwrap()
            .rect
    };
    let mut english = ready();
    english.open(2);
    let mut hebrew = ready();
    hebrew.preferences.language = Language::He;
    hebrew.open(2);
    assert!(hebrew.layout_rtl() && !english.layout_rtl());
    let (ltr, rtl) = (sidebar(&english), sidebar(&hebrew));
    assert_eq!(rtl.x, 1920. - ltr.x - ltr.w);
    assert!(ltr.x + ltr.w < 960. && rtl.x > 960.);

    // Start-aligned settings text becomes right-aligned, and chevrons point left.
    let rendered = scene(&hebrew);
    let title = Language::He.t("clock");
    assert!(rendered.draw.iter().any(|draw| matches!(draw,
        Draw::Text(value, _, style, _, false) if value == title && style.align_right)));
    assert!(rendered.draw.iter().any(|draw| matches!(draw,
        Draw::TintedImage(path, ..) if path.ends_with("ui-icons/chevron-left.lvec"))));
    assert!(!rendered.draw.iter().any(|draw| matches!(draw,
        Draw::TintedImage(path, ..) if path.ends_with("ui-icons/right.lvec"))));

    // The content sits left of the sidebar, so Left moves into it and Right back out.
    hebrew.focus = Target::Sidebar(0);
    hebrew.direction(Direction::Right, &controls(&hebrew));
    assert_eq!(hebrew.focus, Target::Sidebar(0));
    hebrew.direction(Direction::Left, &controls(&hebrew));
    assert!(matches!(hebrew.focus, Target::Setting(_)));
    hebrew.direction(Direction::Right, &controls(&hebrew));
    assert_eq!(hebrew.focus, Target::Sidebar(0));

    // The Latin on-screen keyboard keeps its layout and remote directions.
    for state in [&mut english, &mut hebrew] {
        state.overlay = Some(Overlay::Keyboard);
        state.focus = Target::Key(0);
    }
    let keys = |state: &State| -> Vec<_> {
        controls(state)
            .into_iter()
            .filter(|control| matches!(control.target, Target::Key(_)))
            .map(|control| (control.target, control.rect.x, control.rect.y))
            .collect()
    };
    assert!(!keys(&english).is_empty());
    assert_eq!(keys(&english), keys(&hebrew));
    english.direction(Direction::Right, &controls(&english));
    hebrew.direction(Direction::Right, &controls(&hebrew));
    assert_eq!(english.focus, hebrew.focus);
    // The page behind the keyboard stays mirrored.
    assert!(hebrew.layout_rtl());
    let behind = scene(&hebrew);
    assert!(behind.draw.iter().any(|draw| matches!(draw,
        Draw::TintedImage(path, ..) if path.ends_with("ui-icons/chevron-left.lvec"))));
}

#[test]
fn hebrew_weather_widget_keeps_its_icon_beside_the_text() {
    use crate::{i18n::Language, renderer::Draw};
    for language in [Language::En, Language::He] {
        let mut state = ready();
        state.preferences.language = language;
        let rendered = scene(&state);
        let icon = rendered
            .draw
            .iter()
            .find_map(|draw| match draw {
                Draw::TintedImage(path, rect, ..) | Draw::Image(path, rect, ..)
                    if path.contains("weather") =>
                {
                    Some(*rect)
                }
                _ => None,
            })
            .unwrap();
        let label = language.t("setWeatherLocation");
        let text = rendered.draw.iter().find_map(|draw| match draw {
            Draw::Text(value, rect, style, ..) if value == label => Some((*rect, *style)),
            _ => None,
        });
        if language.is_rtl() {
            assert!(icon.x > 960., "Hebrew weather icon sits on the right");
            if let Some((rect, style)) = text {
                assert!(style.align_right && rect.x + rect.w <= icon.x + icon.w + 1.);
            }
        } else {
            assert!(icon.x < 960.);
        }
    }
}
