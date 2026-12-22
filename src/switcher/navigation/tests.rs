use super::*;
use crate::model::{InputMode, demo_inventory};

fn apps() -> Vec<App> {
    crate::recents::demo().into_iter().map(|e| e.app).collect()
}

#[test]
fn switcher_opens_with_the_saved_style_but_remote_previews_only_last_one_session() {
    let legacy: Preferences = serde_json::from_str("{}").unwrap();
    assert_eq!(Dock::new(&legacy).active_style(), Style::TvOs);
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
        assert_eq!(dock.active_style(), saved);
        dock.key(Keycode::Right, false);
        dock.animate(1.);
        for (key, preview) in [
            (Keycode::Num3, Style::CoverFlow),
            (Keycode::Num2, Style::Wings),
        ] {
            dock.key(key, false);
            assert_eq!(dock.active_style(), preview);
            dock.set_inputs(Ok(demo_inventory().inputs));
            dock.key(Keycode::Num1, false);
            assert_eq!(dock.active_style(), Style::TvOs);
            assert!(dock.close_picker());
            assert_eq!(dock.active_style(), preview);
            assert_eq!(dock.row().selected, 1);
        }
        assert_eq!(Dock::new(&prefs).active_style(), saved);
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
    assert!(dock.shortcuts().is_empty());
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
    assert!(dock.up().is_none());
    assert!(dock.picker.is_none());
}

#[test]
fn down_browses_visible_inputs_and_up_does_not_leak_into_removal() {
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
    let before = dock.row().position;
    let app = dock.apps[2].id.clone();
    dock.key(Keycode::Down, false);
    assert!(dock.activate().is_none());
    assert!(!dock.animate_row());
    assert_eq!(dock.row_progress, 1.);
    dock.set_inputs(Ok(inputs));
    assert_eq!(dock.inputs().unwrap().len(), 2);
    assert!(matches!(dock.activate(),Some(Action::Input(i)) if i.port=="HDMI 2"));
    dock.key(Keycode::Right, false);
    dock.key(Keycode::Down, false);
    assert!(matches!(dock.activate(),Some(Action::Input(i)) if i.port=="HDMI 3"));
    assert!(dock.key(Keycode::Up, false).is_none());
    assert!(dock.key(Keycode::Up, true).is_none());
    assert!(dock.key(Keycode::Return, true).is_none());
    assert!(dock.picker.is_none());
    assert_eq!(dock.row().position, before);
    assert!(matches!(dock.activate(),Some(Action::Recent(id)) if id==app));
    assert!(!dock.animate_row());
    assert_eq!(dock.row_progress, 0.);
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
            assert!(!dock.row().status.is_empty());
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
fn opt_in_shortcuts_never_replace_the_first_recent_or_become_removable() {
    for mask in 0..8 {
        let prefs = Preferences {
            switcher_luma: mask & 1 != 0,
            switcher_network: mask & 2 != 0,
            switcher_settings: mask & 4 != 0,
            ..Default::default()
        };
        let mut dock = Dock::new(&prefs);
        dock.set_history(Ok(vec![App::new("netflix", "Netflix")]));
        let start = dock.shortcuts().len();
        assert_eq!(dock.row().selected, start);
        assert!(matches!(dock.activate(),Some(Action::Recent(id)) if id=="netflix"));
        for i in (0..start).rev() {
            dock.step(-1);
            assert!(dock.up().is_none());
            assert!(matches!(
                (dock.shortcuts()[i], dock.activate()),
                (Shortcut::Luma, Some(Action::Luma))
                    | (Shortcut::Network, Some(Action::Network))
                    | (Shortcut::Settings, Some(Action::Settings))
            ));
        }
        dock.focus(start, true);
        dock.dismiss();
        dock.animate(1.);
        assert!(dock.apps.is_empty());
        assert_eq!(dock.activate().is_some(), start > 0);
        assert!(dock.up().is_none());
    }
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
