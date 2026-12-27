use super::{controls, ready, scene};
use crate::{
    i18n::Language,
    input_refresh::Refresh,
    model::{InputMode, Preferences, demo_inventory},
    platform::normalize_inputs,
    renderer::Draw,
    state::{Overlay, Subpage, Target},
    view::input_status,
};
use serde_json::json;
use std::time::{Duration, Instant};

#[test]
fn av_sources_are_discovered_alongside_hdmi_without_synthetic_ports() {
    let inputs = normalize_inputs(&json!([
        {"appId":"com.webos.app.hdmi1","id":"HDMI_1","port":1,"connected":true},
        {"appId":"com.webos.app.externalinput.av1","id":"AV_1","port":"1","label":" PS2\n ","connected":true},
        {"appId":"com.webos.app.externalinput.av2","id":"AV_2","port":2}
    ]))
    .unwrap();
    assert_eq!(inputs.len(), 3);
    assert_eq!(inputs[0].port, "HDMI 1");
    assert_eq!(inputs[1].id, "com.webos.app.externalinput.av1");
    assert_eq!(inputs[1].port, "AV 1");
    assert_eq!(inputs[1].title, "PS2");
    assert_eq!(inputs[2].port, "AV 2");
    assert_eq!(inputs[2].title, "AV 2");
    assert!(normalize_inputs(&json!([])).unwrap().is_empty());
    assert!(normalize_inputs(&json!({"devices":[]})).is_err());
}

#[test]
fn av_sources_reject_duplicates_conflicting_metadata_and_noncanonical_ids() {
    let entries = [
        json!({"appId":"com.webos.app.externalinput.av0"}),
        json!({"appId":"com.webos.app.externalinput.av01"}),
        json!({"appId":"com.webos.app.externalinput.av100"}),
        json!({"appId":"com.webos.app.externalinput.av-1"}),
        json!({"appId":"com.webos.app.externalinput.av1;bad"}),
        json!({"appId":"com.webos.app.externalinput.av1.extra"}),
        json!({"appId":"com.webos.app.externalinput.unknown"}),
        json!({"appId":"com.webos.app.externalinput.av1","id":"HDMI_1"}),
        json!({"appId":"com.webos.app.externalinput.av1","id":"AV_2"}),
        json!({"appId":"com.webos.app.externalinput.av1","port":2}),
        json!({"appId":"com.webos.app.externalinput.av1","port":null}),
        json!({"id":"AV_1","port":1}),
    ];
    for entry in entries {
        assert!(
            normalize_inputs(&json!([entry])).unwrap().is_empty(),
            "{entry}"
        );
    }
    assert!(
        normalize_inputs(&json!([
            {"appId":"com.webos.app.externalinput.av1","connected":true},
            {"appId":"com.webos.app.externalinput.av1","connected":false}
        ]))
        .unwrap()
        .is_empty()
    );
}

#[test]
fn av_visibility_uses_connected_not_hdmi_status_fields() {
    for connected in [Some(true), Some(false), None] {
        let mut raw = json!({
            "appId":"com.webos.app.externalinput.av1",
            "hdmiPlugIn": connected != Some(true),
            "hdmiSignalExist": false
        });
        if let Some(connected) = connected {
            raw["connected"] = json!(connected);
        }
        let input = normalize_inputs(&json!([raw])).unwrap().remove(0);
        assert_eq!(input.connected, connected);
        assert_eq!(input.signal, None);
        let mut preferences = Preferences::default();
        assert_eq!(preferences.input_visible(&input), connected == Some(true));
        preferences
            .input_modes
            .insert(input.id.clone(), InputMode::On);
        assert!(preferences.input_visible(&input));
        preferences
            .input_modes
            .insert(input.id.clone(), InputMode::Off);
        assert!(!preferences.input_visible(&input));
    }
}

#[test]
fn av_inputs_reuse_names_icons_settings_and_launch_the_original_app_id() {
    use crate::state::Effect;

    let mut state = ready();
    let id = "com.webos.app.externalinput.av1".to_string();
    state.set_inputs(normalize_inputs(&json!([{"appId":id,"connected":true}])).unwrap());
    state.open(2);
    state.section = crate::state::INPUTS_SECTION;
    state.focus = Target::InputMode(id.clone());
    assert!(state.has_control(&state.focus));
    state.activate();
    assert_eq!(state.subpage, Some(Subpage::Input(id.clone())));
    state.focus = Target::InputRename;
    state.activate();
    state.text("PS2");
    assert_eq!(state.back(), vec![Effect::Save]);
    assert_eq!(
        state.preferences.input_title(&state.inventory.inputs[0]),
        "PS2"
    );
    assert_eq!(
        crate::view::input_icon(&state.inventory.inputs[0], Some("PS2")),
        "playstation"
    );
    state.focus = Target::InputIcon;
    state.activate();
    assert_eq!(state.subpage, Some(Subpage::InputIcons(id.clone())));
    let icon_index = crate::model::INPUT_ICONS
        .iter()
        .position(|(icon, _)| *icon == "console")
        .unwrap();
    state.focus = Target::Choice(icon_index + 1);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.input_icon(&id), Some("console"));

    let mut restored: Preferences =
        serde_json::from_value(serde_json::to_value(&state.preferences).unwrap()).unwrap();
    restored.sanitize();
    assert_eq!(restored.input_names[&id], "PS2");
    assert_eq!(restored.input_icon(&id), Some("console"));
    state.open(0);
    state.focus = Target::Input(id.clone());
    assert!(state.has_control(&state.focus));
    assert_eq!(state.activate(), vec![Effect::Launch(id)]);
}

#[test]
fn signal_never_overrides_the_official_cable_state_or_auto_visibility() {
    let cases = [
        (
            json!({"connected":true,"hdmiPlugIn":false,"hdmiSignalExist":true,"activate":true}),
            Some(false),
            Some(true),
            "noDevice",
        ),
        (
            json!({"connected":false,"hdmiPlugIn":true,"hdmiSignalExist":true}),
            Some(true),
            Some(true),
            "connected",
        ),
        (
            json!({"connected":true,"hdmiPlugIn":true,"hdmiSignalExist":false,"activate":false}),
            Some(true),
            Some(false),
            "noSignal",
        ),
        (
            json!({"hdmiPlugIn":true,"hdmiSignalExist":false,"activate":true}),
            Some(true),
            Some(false),
            "noSignal",
        ),
        (
            json!({"connected":true,"hdmiSignalExist":false}),
            Some(true),
            Some(false),
            "noSignal",
        ),
        (
            json!({"connected":false,"hdmiPlugIn":"false","hdmiSignalExist":true}),
            Some(false),
            Some(true),
            "noDevice",
        ),
        (
            json!({"hdmiSignalExist":true}),
            None,
            Some(true),
            "externalInput",
        ),
        (
            json!({"hdmiPlugIn":true,"hdmiSignalExist":"false"}),
            Some(true),
            None,
            "connected",
        ),
        (json!({"hdmiPlugIn":true}), Some(true), None, "connected"),
        (json!({"connected":false}), Some(false), None, "noDevice"),
        (json!({}), None, None, "externalInput"),
    ];
    for (mut raw, cable, signal, key) in cases {
        raw["appId"] = json!("com.webos.app.hdmi1");
        let input = normalize_inputs(&json!([raw])).unwrap().remove(0);
        assert_eq!((input.connected, input.signal), (cable, signal));
        let mut preferences = Preferences::default();
        assert_eq!(preferences.input_visible(&input), cable == Some(true));
        for language in Language::ALL {
            assert_eq!(input_status(&input, false, language), language.t(key));
        }
        preferences
            .input_modes
            .insert(input.id.clone(), InputMode::On);
        assert!(preferences.input_visible(&input));
        preferences
            .input_modes
            .insert(input.id.clone(), InputMode::Off);
        assert!(!preferences.input_visible(&input));
    }
}

#[test]
fn live_signal_keeps_card_geometry_names_apps_and_preferences() {
    let mut state = ready();
    state.overlay = Some(crate::state::Overlay::Inputs);
    let id = state.inventory.inputs[0].id.clone();
    state.preferences.set_input_name(&id, "Mac");
    state.focus = Target::Input(id.clone());
    let previous = controls(&state);
    let preferences = serde_json::to_value(&state.preferences).unwrap();
    let apps = serde_json::to_value(&state.inventory.apps).unwrap();
    let mut inputs = state.inventory.inputs.clone();
    inputs[0].signal = Some(false);
    state.set_inputs(inputs.clone());
    assert_eq!(state.focus, Target::Input(id));
    let next = controls(&state);
    for before in &previous {
        let after = next.iter().find(|c| c.target == before.target).unwrap();
        assert_eq!(
            (before.rect.x, before.rect.y, before.rect.w, before.rect.h),
            (after.rect.x, after.rect.y, after.rect.w, after.rect.h)
        );
    }
    assert!(
        scene(&state)
            .draw
            .iter()
            .any(|d| matches!(d, Draw::Text(t, ..) if t == "Mac"))
    );
    state.open(2);
    state.section = crate::state::INPUTS_SECTION;
    state.subpage = None;
    inputs[0].signal = Some(true);
    state.set_inputs(inputs.clone());
    assert!(
        scene(&state)
            .draw
            .iter()
            .any(|d| matches!(d, Draw::Text(t, ..) if t.ends_with("HDMI 1 · Connected")))
    );
    assert_eq!(
        serde_json::to_value(&state.preferences).unwrap(),
        preferences
    );
    assert_eq!(serde_json::to_value(&state.inventory.apps).unwrap(), apps);
    state.dirty = false;
    state.set_inputs(inputs);
    assert!(!state.dirty, "unchanged polls must not redraw");
}

#[test]
fn disconnect_reconciles_home_focus_and_preserves_visibility_overrides() {
    let mut state = ready();
    state.overlay = Some(crate::state::Overlay::Inputs);
    let id = state.inventory.inputs[0].id.clone();
    state.focus = Target::Input(id.clone());
    let mut inputs = state.inventory.inputs.clone();
    inputs[0].connected = Some(false);
    inputs[0].signal = Some(true);
    state.set_inputs(inputs.clone());
    assert_ne!(state.focus, Target::Input(id.clone()));
    assert!(!state.has_control(&Target::Input(id.clone())));
    state
        .preferences
        .input_modes
        .insert(id.clone(), InputMode::On);
    assert!(state.has_control(&Target::Input(id.clone())));
    state
        .preferences
        .input_modes
        .insert(id.clone(), InputMode::Off);
    inputs[0].connected = Some(true);
    state.set_inputs(inputs);
    assert!(!state.has_control(&Target::Input(id.clone())));
}

#[test]
fn a_removed_port_restores_valid_input_settings_focus() {
    for detail in [false, true] {
        let mut state = ready();
        let id = state.inventory.inputs[0].id.clone();
        state.open(2);
        state.section = crate::state::INPUTS_SECTION;
        state.subpage = detail.then(|| Subpage::Input(id.clone()));
        state.focus = if detail {
            Target::Choice(2)
        } else {
            Target::InputMode(id)
        };
        let mut inputs = state.inventory.inputs.clone();
        inputs.remove(0);
        let next = inputs[0].id.clone();
        state.set_inputs(inputs);
        assert_eq!(state.subpage, None);
        assert_eq!(state.focus, Target::InputMode(next));
        state.set_inputs(vec![]);
        assert_eq!(state.focus, Target::Sidebar(crate::state::INPUTS_SECTION));
    }
}

#[test]
fn polling_only_runs_on_visible_focused_tv_input_screens_outside_interactions() {
    let mut state = ready();
    let active = |s: &crate::state::State| crate::input_refresh_active(s, true, true, true);
    assert!(active(&state));
    assert!(!crate::input_refresh_active(&state, false, true, true));
    assert!(!crate::input_refresh_active(&state, true, false, true));
    assert!(!crate::input_refresh_active(&state, true, true, false));
    state.loading = true;
    assert!(!active(&state));
    state.loading = false;
    state.overlay = Some(Overlay::Settings);
    assert!(!active(&state));
    state.overlay = None;
    state.moving = Some(state.inventory.apps[0].id.clone());
    assert!(!active(&state));
    state.moving = None;
    state.pressed = Some(Target::Input(state.inventory.inputs[0].id.clone()));
    assert!(!active(&state));
    state.pressed = None;
    state.open(1);
    assert!(active(&state));
    state.open(2);
    assert!(active(&state));
    state.section = crate::state::INPUTS_SECTION;
    assert!(active(&state));
    state.subpage = Some(Subpage::Input(state.inventory.inputs[0].id.clone()));
    assert!(active(&state));
    state.subpage = Some(Subpage::Clock);
    assert!(active(&state));
}

#[test]
fn transient_interactions_do_not_restart_the_polling_deadline() {
    let now = Instant::now();
    let mut refresh = Refresh::default();
    assert!(!refresh.due(now, true));
    assert!(!refresh.due(now + Duration::from_secs(1), false));
    assert!(refresh.due(now + Duration::from_secs(2), true));
}

#[test]
fn input_notifications_coalesce_and_wait_for_interactions_and_in_flight_reads() {
    let now = Instant::now();
    let mut refresh = Refresh::default();
    for _ in 0..10 {
        refresh.invalidate(now);
    }
    assert!(!refresh.due(now, false));
    assert!(refresh.due(now, true));
    refresh.invalidate(now);
    assert!(!refresh.due(now, true));
    assert!(refresh.completed(now, 1, Ok(vec![])).unwrap());
    assert!(!refresh.due(now, true));
    refresh.invalidate(now);
    assert!(refresh.due(now, true));
}

#[test]
fn slow_reads_are_bounded_and_errors_preserve_the_last_valid_snapshot() {
    let now = Instant::now();
    let mut refresh = Refresh::default();
    assert!(!refresh.due(now, true));
    assert!(refresh.due(now + Duration::from_secs(2), true));
    assert!(!refresh.due(now + Duration::from_secs(60), true));
    let inputs = demo_inventory().inputs;
    assert!(
        refresh
            .completed(now + Duration::from_secs(60), 1, Ok(inputs.clone()))
            .unwrap()
    );
    assert!(!refresh.due(now + Duration::from_secs(61), true));
    assert!(refresh.due(now + Duration::from_secs(62), true));
    assert!(
        refresh
            .completed(now + Duration::from_secs(63), 2, Err("unavailable".into()))
            .is_err()
    );
    assert!(!refresh.due(now + Duration::from_secs(72), true));
    assert_eq!(refresh.take_pending(true).unwrap(), inputs);
    assert!(refresh.due(now + Duration::from_secs(73), true));
}

#[test]
fn snapshots_wait_for_release_and_yield_to_a_newer_full_inventory() {
    let now = Instant::now();
    let mut refresh = Refresh::default();
    let mut inputs = demo_inventory().inputs;
    assert!(refresh.completed(now, 1, Ok(inputs.clone())).unwrap());
    assert!(refresh.take_pending(false).is_none());
    inputs[0].connected = Some(false);
    assert!(refresh.completed(now, 2, Ok(inputs.clone())).unwrap());
    assert_eq!(refresh.take_pending(true).unwrap(), inputs);
    assert!(refresh.take_pending(true).is_none());
    assert!(refresh.completed(now, 3, Ok(inputs)).unwrap());
    refresh.superseded(now);
    assert!(refresh.take_pending(true).is_none());
    assert!(!refresh.due(now + Duration::from_secs(1), true));
    assert!(refresh.due(now + Duration::from_secs(2), true));
}

#[test]
fn a_disconnect_snapshot_cannot_move_the_pressed_card_before_release() {
    let mut state = ready();
    state.overlay = Some(crate::state::Overlay::Inputs);
    let id = state.inventory.inputs[0].id.clone();
    state.pressed = Some(Target::Input(id.clone()));
    let mut inputs = state.inventory.inputs.clone();
    inputs[0].connected = Some(false);
    let mut refresh = Refresh::default();
    assert!(refresh.completed(Instant::now(), 1, Ok(inputs)).unwrap());
    assert!(
        refresh
            .take_pending(crate::input_snapshot_ready(&state, true, true, false))
            .is_none()
    );
    assert!(state.has_control(&Target::Input(id.clone())));
    state.pressed = None;
    state.set_inputs(
        refresh
            .take_pending(crate::input_snapshot_ready(&state, true, true, false))
            .unwrap(),
    );
    assert!(!state.has_control(&Target::Input(id.clone())));
}

#[test]
fn hidden_screens_pause_reads_without_losing_the_deadline_or_duplicating_requests() {
    let now = Instant::now();
    let mut refresh = Refresh::default();
    assert!(!refresh.due(now, false));
    assert!(!refresh.due(now + Duration::from_secs(10), true));
    assert!(!refresh.due(now + Duration::from_secs(11), false));
    assert!(refresh.due(now + Duration::from_secs(20), true));
    assert!(!refresh.due(now + Duration::from_secs(22), true));
    assert!(!refresh.due(now + Duration::from_secs(30), false));
    assert!(!refresh.due(now + Duration::from_secs(40), true));
    assert!(
        refresh
            .completed(now + Duration::from_secs(41), 1, Ok(vec![]))
            .unwrap()
    );
    assert!(!refresh.due(now + Duration::from_secs(42), true));
    assert!(refresh.due(now + Duration::from_secs(43), true));
}

#[test]
fn later_apps_only_refresh_preserves_shown_inputs_usb_and_focus() {
    let mut state = ready();
    let mut inputs = state.inventory.inputs.clone();
    inputs.push(crate::model::Input {
        id: "luma.usb.0123456789abcdef".into(),
        title: "USB Drive".into(),
        port: "USB".into(),
        connected: Some(true),
        signal: None,
    });
    state.set_inputs(inputs.clone());
    state.overlay = Some(Overlay::Inputs);
    let focused_input = inputs[0].id.clone();
    state.focus = Target::Input(focused_input.clone());

    // A later apps-only refresh must update apps without dropping or reordering inputs.
    let mut updated_apps = state.inventory.apps.clone();
    updated_apps.push(crate::model::App::new("com.example.fresh", "Fresh App"));
    state.set_apps(updated_apps.clone());

    assert!(!state.loading);
    assert!(state.error.is_none());
    assert_eq!(state.inventory.apps.len(), updated_apps.len());
    assert_eq!(state.inventory.inputs, inputs);
    assert_eq!(state.focus, Target::Input(focused_input.clone()));

    // When the follow-up inputs match what is already shown, no redraw is triggered.
    state.dirty = false;
    state.set_inputs(inputs.clone());
    assert!(!state.dirty);

    // When inputs actually change afterwards, apps stay intact and inputs update.
    inputs[0].signal = Some(false);
    state.set_inputs(inputs.clone());
    assert!(state.dirty);
    assert_eq!(state.inventory.inputs, inputs);
    assert_eq!(state.inventory.apps.len(), updated_apps.len());
    assert_eq!(state.focus, Target::Input(focused_input));
}

#[test]
fn cold_boot_apps_arrive_before_inputs_and_input_timeout_does_not_retry_apps() {
    let now = Instant::now();
    let mut state = crate::state::State::new(Preferences::default());
    // Startup Effect::Refresh sets loading before sending Request::Refresh.
    state.loading = true;
    let mut refresh = Refresh::default();

    // While listApps is retrying, state stays loading and input polling stays inactive.
    assert!(state.loading);
    assert!(
        state
            .inventory_failed("The TV service timed out".into())
            .is_some()
    );
    assert!(state.loading);
    assert!(!crate::input_refresh_active(&state, true, true, true));

    // listApps succeeds: apps appear immediately and inputs are marked in flight.
    let demo = demo_inventory();
    state.set_apps(demo.apps.clone());
    refresh.started(1);
    assert!(!state.loading);
    assert!(state.error.is_none());
    assert_eq!(state.inventory.apps.len(), demo.apps.len());
    assert!(state.inventory.inputs.is_empty());

    // Periodic input polling must not queue a duplicate refresh while the initial one runs.
    assert!(!refresh.due(now + Duration::from_secs(5), true));

    // A timed-out input read backs off for 10s without touching apps or setting an error.
    assert!(
        refresh
            .completed(now + Duration::from_secs(6), 1, Err("timed out".into()))
            .is_err()
    );
    assert!(!state.loading);
    assert!(state.error.is_none());
    assert_eq!(state.inventory.apps.len(), demo.apps.len());
    assert!(!refresh.due(now + Duration::from_secs(15), true));
    assert!(refresh.due(now + Duration::from_secs(16), true));

    // When the retry succeeds, inputs merge in while apps remain untouched.
    assert!(
        refresh
            .completed(now + Duration::from_secs(17), 2, Ok(demo.inputs.clone()))
            .unwrap()
    );
    let pending = refresh
        .take_pending(crate::input_snapshot_ready(&state, true, true, true))
        .unwrap();
    state.set_inputs(pending);
    assert_eq!(state.inventory.inputs, demo.inputs);
    assert_eq!(state.inventory.apps.len(), demo.apps.len());
}

#[test]
fn startup_guide_allows_initial_inputs_without_moving_focus_or_starting_polls() {
    let mut state = crate::state::State::new(Preferences::default());
    state.show_whats_new(0);
    let focus = state.focus.clone();
    let demo = demo_inventory();
    state.set_apps(demo.apps);
    let mut refresh = Refresh::default();
    refresh.started(1);
    assert!(
        refresh
            .completed(Instant::now(), 1, Ok(demo.inputs))
            .unwrap()
    );
    assert!(!crate::input_refresh_active(&state, true, true, true));
    assert!(!crate::input_snapshot_ready(&state, true, true, false));
    state.pressed = Some(focus.clone());
    assert!(!crate::input_snapshot_ready(&state, true, true, true));
    state.pressed = None;
    let inputs = refresh
        .take_pending(crate::input_snapshot_ready(&state, true, true, true))
        .unwrap();
    state.set_inputs(inputs);
    assert!(!crate::web_inputs(&state).is_empty());
    assert!(state.showing_whats_new());
    assert_eq!(state.focus, focus);
}

#[test]
fn hidden_preload_merges_inputs_for_paired_devices_while_deferring_interactions() {
    let now = Instant::now();
    let mut state = crate::state::State::new(Preferences::default());
    let demo = demo_inventory();
    state.set_apps(demo.apps.clone());

    let mut refresh = Refresh::default();
    refresh.started(1);
    assert!(refresh.completed(now, 1, Ok(demo.inputs.clone())).unwrap());

    // Hidden/unfocused Home preload must NOT poll every 2s, yet MUST apply completed
    // input snapshots so paired companion devices can see and launch inputs immediately.
    assert!(!crate::input_refresh_active(&state, true, false, false));
    assert!(!crate::input_refresh_active(&state, true, false, true));
    assert!(crate::input_snapshot_ready(&state, false, false, true));
    assert!(crate::input_snapshot_ready(&state, false, true, true));
    let pending = refresh
        .take_pending(crate::input_snapshot_ready(&state, false, false, true))
        .unwrap();
    state.set_inputs(pending);
    assert_eq!(state.inventory.inputs, demo.inputs);
    assert_eq!(crate::web_inputs(&state).len(), demo.inputs.len());

    // Active interactions on a visible, focused window still defer snapshot application.
    state.moving = Some(state.inventory.apps[0].id.clone());
    assert!(!crate::input_snapshot_ready(&state, true, true, true));
    state.moving = None;
    state.pressed = Some(Target::Input(state.inventory.inputs[0].id.clone()));
    assert!(!crate::input_snapshot_ready(&state, true, true, true));
    state.pressed = None;
    state.overlay = Some(Overlay::Settings);
    assert!(!crate::input_snapshot_ready(&state, true, true, true));
    state.overlay = Some(Overlay::Inputs);
    assert!(crate::input_snapshot_ready(&state, true, true, true));
}

#[test]
fn superseded_input_completion_does_not_publish_stale_snapshot_or_clear_backoff() {
    let now = Instant::now();
    let mut refresh = Refresh::default();
    let mut stale = demo_inventory().inputs;
    stale[0].connected = Some(false);

    // Periodic poll A (generation 1) starts.
    refresh.invalidate(now);
    assert!(refresh.due_with(now, true, || 1));

    // While A is still running, an apps refresh starts generation 2.
    refresh.started(2);

    // A completes with a stale snapshot: ignored, nothing queued, gen 2 stays in flight.
    assert!(
        !refresh
            .completed(now + Duration::from_secs(1), 1, Ok(stale))
            .unwrap()
    );
    assert!(refresh.take_pending(true).is_none());
    assert!(!refresh.due_with(now + Duration::from_secs(10), true, || 3));

    // Generation 2 fails: 10s backoff applies without being bypassed by A's completion.
    assert!(
        refresh
            .completed(now + Duration::from_secs(2), 2, Err("timeout".into()))
            .is_err()
    );
    assert!(!refresh.due_with(now + Duration::from_secs(11), true, || 3));
    assert!(refresh.due_with(now + Duration::from_secs(12), true, || 3));
}

#[test]
fn deferred_pending_snapshot_waits_for_newer_generation_and_recovers_on_failure() {
    let now = Instant::now();
    let mut snapshot_a = demo_inventory().inputs;
    snapshot_a[0].connected = Some(false);
    let mut snapshot_b = demo_inventory().inputs;
    snapshot_b[0].connected = Some(true);
    snapshot_b[0].signal = Some(true);

    // Case 1: generation 1 completes during an interaction, generation 2 starts before release,
    // then generation 2 succeeds -> snapshot A must never flash; snapshot B is published.
    let mut refresh = Refresh::default();
    refresh.started(1);
    assert!(refresh.completed(now, 1, Ok(snapshot_a.clone())).unwrap());
    assert!(refresh.take_pending(false).is_none());
    refresh.started(2);
    // Releasing the interaction while gen 2 is still in flight must defer gen 1.
    assert!(refresh.take_pending(true).is_none());
    assert!(
        refresh
            .completed(now + Duration::from_secs(1), 2, Ok(snapshot_b.clone()))
            .unwrap()
    );
    assert_eq!(refresh.take_pending(true).unwrap(), snapshot_b);

    // Case 2: generation 1 completes during an interaction, generation 2 starts before release,
    // then generation 2 fails -> snapshot A stays deferred while gen 2 runs, then is published
    // as the last valid snapshot once gen 2 fails.
    let mut refresh = Refresh::default();
    refresh.started(1);
    assert!(refresh.completed(now, 1, Ok(snapshot_a.clone())).unwrap());
    assert!(refresh.take_pending(false).is_none());
    refresh.started(2);
    assert!(refresh.take_pending(true).is_none());
    assert!(
        refresh
            .completed(now + Duration::from_secs(1), 2, Err("timeout".into()))
            .is_err()
    );
    assert_eq!(refresh.take_pending(true).unwrap(), snapshot_a);
    assert!(refresh.take_pending(true).is_none());
}
