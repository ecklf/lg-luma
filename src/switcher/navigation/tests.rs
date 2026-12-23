use super::*;
use crate::model::{InputMode, demo_inventory};

fn apps() -> Vec<App> {
    crate::recents::demo().into_iter().map(|e| e.app).collect()
}

#[test]
fn switcher_opens_with_the_saved_style_but_remote_previews_only_last_one_session() {
    let legacy: Preferences = serde_json::from_str("{}").unwrap();
    assert_eq!(Dock::new(&legacy).style, Style::TvOs);
    for (saved, value) in [
        (Style::TvOs, "tvos"),
        (Style::Wings, "wings"),
        (Style::CoverFlow, "cover_flow"),
    ] {
        let prefs: Preferences = serde_json::from_value(serde_json::json!({
            "switcher_style": value,
        }))
        .unwrap();
        let mut dock = Dock::new(&prefs);
        dock.set_history(Ok(apps()));
        assert_eq!(dock.style, saved);
        dock.key(Keycode::Right, false);
        dock.animate(1.);
        for (key, preview) in [
            (Keycode::Num3, Style::CoverFlow),
            (Keycode::Num2, Style::Wings),
        ] {
            dock.key(key, false);
            assert_eq!(dock.style, preview);
            dock.set_inputs(Ok(demo_inventory().inputs));
            dock.key(Keycode::Num1, false);
            assert_eq!(dock.style, preview);
            assert!(dock.close_picker());
            assert_eq!(dock.recents.selected, 1);
        }
        assert_eq!(Dock::new(&prefs).style, saved);
        assert_eq!(
            serde_json::to_value(&prefs).unwrap()["switcher_style"],
            value
        );
    }
}

#[test]
fn first_recent_launches_and_every_card_can_be_removed_including_the_last() {
    let prefs = Preferences::default();
    let mut dock = Dock::new(&prefs);
    assert!(dock.activate().is_none());
    dock.set_history(Ok(apps()));
    assert!(matches!(dock.activate(), Some(Action::Recent(id)) if id == "netflix"));
    while !dock.apps.is_empty() {
        let first = dock.apps[0].id.clone();
        assert!(matches!(dock.key(Keycode::Up,false), Some(Action::Close(id)) if id == first));
        // No optimistic changes on service failure or while waiting for confirmation.
        assert!(matches!(dock.activate(), Some(Action::Recent(id)) if id == first));
        dock.dismiss();
        dock.animate(0.5);
        assert_eq!(dock.apps[0].id, first);
        dock.animate(1.);
        assert!(dock.apps.iter().all(|app| app.id != first));
    }
    assert_eq!(dock.recents.status, "No recent apps");
    assert!(dock.activate().is_none());
    assert!(dock.key(Keycode::Up, false).is_none());
    assert!(dock.picker.is_none());
}

#[test]
fn up_and_down_browse_only_visible_inputs_without_leaking_into_app_removal() {
    let mut inputs = demo_inventory().inputs;
    let mut prefs = Preferences {
        reduced_motion: true,
        ..Default::default()
    };
    prefs
        .input_modes
        .insert(inputs[0].id.clone(), InputMode::Off);
    prefs
        .input_modes
        .insert(inputs[2].id.clone(), InputMode::On);
    inputs[0].signal = Some(true);
    inputs[1].signal = Some(false);
    let mut dock = Dock::new(&prefs);
    dock.set_history(Ok(apps()));
    dock.key(Keycode::Right, false);
    dock.key(Keycode::Right, true);
    dock.animate(1.);
    let before = dock.recents.position;
    let app = dock.apps[2].id.clone();
    dock.key(Keycode::Down, false);
    assert!(dock.activate().is_none());
    assert!(!dock.animate_picker());
    assert_eq!(dock.picker_progress, 1.);
    dock.set_inputs(Ok(inputs));
    assert_eq!(dock.picker.as_ref().unwrap().inputs.len(), 2);
    assert!(matches!(dock.activate(),Some(Action::Input(i)) if i.port=="HDMI 2"));
    dock.key(Keycode::Down, false);
    dock.key(Keycode::Down, true);
    assert!(matches!(dock.key(Keycode::Return, false),Some(Action::Input(i)) if i.port=="HDMI 3"));
    assert!(dock.key(Keycode::Up, false).is_none());
    assert!(dock.key(Keycode::Up, true).is_none());
    assert!(dock.key(Keycode::Return, true).is_none());
    assert!(matches!(dock.activate(),Some(Action::Input(i)) if i.port=="HDMI 2"));
    assert!(dock.close_picker());
    assert!(dock.visible_picker().is_none());
    assert_eq!(dock.recents.position, before);
    assert!(matches!(dock.activate(),Some(Action::Recent(id)) if id==app));
    assert!(!dock.animate_picker());
    assert_eq!(dock.picker_progress, 0.);
}

#[test]
fn signal_first_scrolling_and_hover_use_indices_after_filtering() {
    let mut prefs = Preferences::default();
    let mut inputs = vec![demo_inventory().inputs.remove(0); 10];
    for (i, input) in inputs.iter_mut().enumerate() {
        input.id = format!("source.{i}");
        input.signal = Some(i == 0 || i == 8);
    }
    prefs
        .input_modes
        .insert(inputs[0].id.clone(), InputMode::Off);
    let mut dock = Dock::new(&prefs);
    dock.set_inputs(Ok(inputs));
    let window = |dock: &Dock<'_>| {
        let p = dock.picker.as_ref().unwrap();
        (p.selected, p.first)
    };
    assert_eq!(window(&dock), (7, 2));
    assert!(matches!(dock.activate(), Some(Action::Input(i)) if i.id == "source.8"));
    assert!(dock.focus(2, false));
    assert_eq!(window(&dock), (2, 2));
    assert!(!dock.focus(0, false));
    dock.step(-1);
    assert_eq!(window(&dock), (1, 1));
    dock.key(Keycode::Up, true);
    assert_eq!(window(&dock), (0, 0));
    for _ in 0..10 {
        dock.key(Keycode::Down, true);
    }
    assert_eq!(window(&dock), (8, 3));
}

#[test]
fn horizontal_close_and_held_repeats_preserve_pointer_focus_and_scroll() {
    let prefs = Preferences::default();
    for key in [Keycode::Left, Keycode::Right] {
        let mut dock = Dock::new(&prefs);
        dock.set_history(Ok(apps()));
        dock.focus(2, true);
        dock.animate(1.);
        dock.focus(3, false);
        dock.set_inputs(Ok(demo_inventory().inputs));
        dock.key(key, true);
        assert!(dock.picker.is_some());
        dock.key(key, false);
        assert!(dock.picker.is_none());
        dock.key(key, true);
        assert!(dock.key(Keycode::Up, true).is_none());
        dock.key(Keycode::Down, true);
        assert!(dock.picker.is_none());
        assert_eq!(dock.recents.selected, 3);
        assert_eq!((dock.recents.position, dock.recents.target), (2., 2.));
        dock.key(key, false);
        assert_eq!(
            dock.recents.selected,
            if key == Keycode::Left { 2 } else { 4 }
        );
    }
}

#[test]
fn late_app_focus_animates_independently_behind_the_picker() {
    let prefs = Preferences::default();
    let mut dock = Dock::new(&prefs);
    dock.style = Style::Wings;
    dock.set_inputs(Ok(demo_inventory().inputs));
    dock.set_history(Ok(apps()));
    dock.focus_recent(2, true);
    dock.animate(0.25);
    let started = dock.focused_at;
    dock.step(1);
    assert_eq!(dock.focused_at, started);
    assert_eq!(dock.recents.position, 2. * Style::Wings.progress(0.25));
    dock.animate(1.);
    assert_eq!(dock.recents.position, 2.);
    assert!(matches!(dock.activate(), Some(Action::Input(i)) if i.port == "HDMI 2"));
    dock.close_picker();
    assert!(matches!(dock.activate(), Some(Action::Recent(id)) if id == "amazon"));
}

#[test]
fn fading_list_cannot_be_clicked_or_reused_after_reopening() {
    let prefs = Preferences::default();
    let mut dock = Dock::new(&prefs);
    dock.reveal = 1.;
    dock.set_history(Ok(apps()));
    dock.set_inputs(Ok(demo_inventory().inputs));
    assert!(!dock.animate_picker());
    assert!(dock.pointer_ready());
    assert!(dock.close_picker());
    assert!(dock.picker.is_none());
    assert!(dock.visible_picker().is_some());
    assert!(!dock.pointer_ready());
    assert!(matches!(dock.activate(), Some(Action::Recent(_))));

    // The first opening's unfinished read must never refill the new list.
    let (tx, rx) = mpsc::channel();
    dock.loading = Some(rx);
    dock.open_inputs();
    assert!(!dock.pointer_ready());
    assert!(dock.visible_picker().unwrap().inputs.is_empty());
    tx.send(Ok(demo_inventory().inputs)).unwrap();
    assert!(!dock.poll_inputs());
    assert!(dock.loading.is_some());
    assert!(dock.activate().is_none());
    dock.close_picker();
    dock.picker_transition = Some((Instant::now() - std::time::Duration::from_secs(1), 1.));
    assert!(!dock.animate_picker());
    assert!(dock.visible_picker().is_none());
    assert!(dock.pointer_ready());
}

#[test]
fn missing_rows_and_late_history_never_select_a_hidden_or_placeholder_card() {
    let prefs = Preferences::default();
    for history in [Ok(vec![]), Err("missing".to_owned())] {
        let mut dock = Dock::new(&prefs);
        dock.set_history(history);
        dock.step(1);
        dock.animate(1.);
        assert!(dock.activate().is_none());
        dock.key(Keycode::Down, false);
        for inputs in [Ok(vec![]), Err("missing".to_owned())] {
            dock.set_inputs(inputs);
            dock.step(-1);
            dock.animate(1.);
            assert!(dock.activate().is_none());
            assert!(!dock.picker.as_ref().unwrap().status.is_empty());
        }
        assert!(dock.close_picker());
        assert!(!dock.close_picker());
    }
    let mut dock = Dock::new(&prefs);
    dock.set_inputs(Ok(demo_inventory().inputs));
    dock.step(1);
    dock.set_history(Ok(apps()));
    assert!(matches!(dock.activate(),Some(Action::Input(i)) if i.port=="HDMI 2"));
    assert!(dock.close_picker());
    assert!(matches!(dock.activate(),Some(Action::Recent(id)) if id=="netflix"));
}

#[test]
fn only_a_fresh_left_at_the_first_recent_opens_quick_settings_even_with_no_apps() {
    let prefs = Preferences::default();
    let mut dock = Dock::new(&prefs);
    dock.set_history(Ok(apps()));
    dock.key(Keycode::Right, false);
    dock.key(Keycode::Left, false);
    dock.key(Keycode::Left, true);
    assert_eq!(dock.recents.selected, 0);
    assert!(!dock.quick_open());
    dock.key(Keycode::Left, false);
    assert!(dock.quick_open());
    assert!(dock.key(Keycode::Up, false).is_none());
    assert!(dock.back());
    assert!(matches!(dock.activate(), Some(Action::Recent(id)) if id == "netflix"));
    dock.apps.truncate(1);
    dock.dismiss();
    dock.animate(1.);
    assert!(dock.activate().is_none());
    dock.key(Keycode::Left, false);
    assert!(dock.quick_open());
    assert!(dock.back());
    dock.key(Keycode::Down, false);
    dock.set_inputs(Ok(demo_inventory().inputs));
    assert!(matches!(dock.activate(), Some(Action::Input(_))));
    assert!(dock.close_picker());
    assert!(dock.activate().is_none());
}

#[test]
fn quick_controls_keep_modes_unmodified_until_ok_and_back_returns_one_level() {
    use crate::{
        platform::quick::{Command, Control::*},
        switcher::quick::Focus,
    };
    let prefs = Preferences {
        reduced_motion: true,
        ..Default::default()
    };
    let mut dock = Dock::new(&prefs);
    dock.set_history(Ok(apps()));
    dock.key(Keycode::Left, false);
    assert!(dock.loading.is_none());
    assert!(!dock.animate_picker());
    assert_eq!(dock.picker_progress, 1.);
    assert_eq!(dock.menu.focus, Focus::Value(Brightness));
    dock.key(Keycode::Left, true);
    assert_eq!(dock.menu.values.value(Brightness), Some("80"));
    assert!(dock.key(Keycode::Return, false).is_none());
    dock.key(Keycode::Right, false);
    dock.key(Keycode::Right, true);
    assert_eq!(dock.menu.values.value(Brightness), Some("86"));
    for c in [Picture, Sound, Sleep] {
        dock.key(Keycode::Down, false);
        assert_eq!(dock.menu.focus, Focus::Value(c));
        let before = dock.menu.index(c);
        dock.key(Keycode::Right, false);
        assert_eq!(dock.menu.choice, before);
        for _ in 0..20 {
            dock.key(Keycode::Down, true);
        }
        let last = dock.menu.values.choices(c).len() - 1;
        assert_eq!(dock.menu.choice, Some(last));
        assert!(last < dock.menu.first + crate::switcher::quick::OPTIONS);
        assert_eq!(dock.menu.index(c), before);
        assert!(dock.back());
        assert_eq!(dock.menu.focus, Focus::Value(c));
        assert!(dock.menu.choice.is_none());
        dock.key(Keycode::Return, false);
        dock.step(1);
        dock.key(Keycode::Return, true);
        assert_eq!(dock.menu.index(c), before);
        dock.key(Keycode::Return, false);
        assert_eq!(dock.menu.index(c), before.map(|i| i + 1));
    }
    dock.key(Keycode::Down, false);
    assert!(dock.key(Keycode::Return, true).is_none());
    assert!(matches!(
        dock.key(Keycode::Return, false),
        Some(Action::Tv(Command::ScreenOff))
    ));
    assert_eq!(dock.menu.focus, Focus::ScreenOff);
    assert!(dock.key(Keycode::Down, false).is_none());
    assert!(!dock.animate_picker());
    assert_eq!(dock.menu.expansion, 1.);
    assert_eq!(
        dock.menu.section(),
        Some(crate::switcher::advanced::Section::Picture)
    );
    assert!(dock.menu.panel.as_ref().unwrap().row.is_none());
    assert!(dock.back());
    assert!(dock.menu.panel.is_none());
    assert_eq!(dock.menu.focus, Focus::ScreenOff);
    assert!(dock.back());
    assert!(!dock.back());
    assert!(matches!(dock.activate(),Some(Action::Recent(id)) if id=="netflix"));
}

#[test]
fn down_expands_once_and_back_collapses_to_the_originating_control() {
    use crate::switcher::{advanced::Section, quick::Focus};
    let prefs = Preferences::default();
    let mut d = Dock::new(&prefs);
    d.reveal = 1.;
    d.open_quick();
    d.picker_transition = None;
    d.animate_picker();
    d.menu.focus = Focus::ScreenOff;
    for _ in 0..4 {
        assert!(d.key(Keycode::Down, true).is_none());
        assert_eq!(d.menu.section(), Some(Section::Picture));
    }
    assert!(!d.pointer_ready());
    let past = Instant::now() - std::time::Duration::from_secs(1);
    d.menu.resize = Some((past, 0.));
    assert!(!d.animate_picker());
    assert!(d.pointer_ready());
    assert_eq!(d.menu.expansion, 1.);
    d.key(Keycode::Down, false);
    d.key(Keycode::Down, true);
    assert_eq!(d.menu.section(), Some(Section::Network));
    assert!(d.menu.resize.is_none());
    assert!(d.back());
    assert_eq!(d.menu.focus, Focus::ScreenOff);
    assert!(!d.pointer_ready());
    d.menu.resize = Some((past, 1.));
    assert!(!d.animate_picker());
    assert_eq!(d.menu.expansion, 0.);
    assert!(d.pointer_ready());
    d.step(1); // One wheel step past Screen off also expands without OK.
    assert_eq!(d.menu.section(), Some(Section::Picture));
    assert!(d.back());
    assert!(!d.animate_picker());
    assert!(d.pointer_ready());
}

#[test]
fn late_input_inventory_cannot_replace_quick_settings() {
    use crate::{platform::quick::Control::Brightness, switcher::quick::Focus};
    let prefs = Preferences::default();
    let mut dock = Dock::new(&prefs);
    dock.set_history(Ok(apps()));
    let (tx, rx) = mpsc::channel();
    dock.loading = Some(rx);
    dock.open_inputs();
    assert!(dock.back());
    dock.key(Keycode::Left, false);
    tx.send(Ok(demo_inventory().inputs)).unwrap();
    assert!(!dock.poll_inputs());
    assert!(dock.loading.is_none());
    assert!(dock.quick_open());
    assert_eq!(dock.menu.focus, Focus::Value(Brightness));
    assert!(dock.key(Keycode::Return, false).is_none());
    assert!(dock.back());
    dock.key(Keycode::Down, false);
    assert!(dock.loading.is_some());
    assert!(!dock.quick_open());
}

#[test]
fn recent_row_excludes_only_exact_physical_port_ids() {
    assert_eq!(
        platform::physical_port("com.webos.app.hdmi1"),
        Some(("HDMI", 1))
    );
    assert_eq!(
        platform::physical_port("com.webos.app.externalinput.av2"),
        Some(("AV", 2))
    );
    for id in [
        "com.webos.app.hdmi01",
        "com.webos.app.hdmi0",
        "com.webos.app.hdmi1.tools",
        "com.webos.app.hdmi100",
        "com.webos.app.livetv",
    ] {
        assert!(platform::physical_port(id).is_none());
    }
}
