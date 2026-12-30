use super::*;
use crate::{i18n::Language, switcher::quick::Focus};
use Keycode as K;

#[test]
fn direct_advanced_preserves_edits_then_dismisses_from_the_category_list() {
    use crate::switcher::Destination;
    let prefs = Preferences::default();
    for from_quick in [false, true] {
        let mut d = Dock::new(&prefs);
        if from_quick {
            d.open_quick();
        }
        d.open_settings(Destination::Advanced);
        d.set_inputs(Ok(vec![]));
        assert_eq!(d.menu.section(), Some(Section::Picture));
        d.menu.detail(1);
        d.key(K::Return, false);
        d.key(K::Left, false);
        d.open_settings(Destination::Advanced);
        assert_eq!(d.menu.panel.as_ref().unwrap().draft, Some(79));
        assert!(d.back());
        assert_eq!(d.menu.panel.as_ref().unwrap().row, Some(1));
        assert_eq!(d.menu.values.value(Control::Brightness), Some("80"));
        assert!(d.back());
        assert!(d.menu.panel.as_ref().unwrap().row.is_none());
        assert!(!d.back());
        assert_eq!(d.menu.section(), Some(Section::Picture));
    }
}

fn open(prefs: &Preferences) -> Dock<'_> {
    let mut d = Dock::new(prefs);
    d.set_history(Ok(crate::recents::demo()
        .into_iter()
        .map(|e| e.app)
        .collect()));
    assert!(d.key(K::Down, false).is_none());
    d.set_inputs(Ok(crate::model::demo_inventory().inputs));
    assert_eq!(d.menu.focus, Focus::Inputs);
    assert!(d.key(K::Up, false).is_none());
    assert_eq!(d.menu.focus, Focus::Advanced);
    assert!(d.activate().is_none());
    assert!(d.key(K::Return, false).is_none());
    assert_eq!(d.menu.section(), Some(Section::Picture));
    d
}

#[test]
fn advanced_rows_launch_lg_settings_only_from_network_and_information() {
    let prefs = Preferences::default();
    let mut d = open(&prefs);
    for section in Section::ALL {
        assert_eq!(d.menu.section(), Some(section));
        assert!(d.key(K::Right, false).is_none());
        for (i, &item) in section.items().iter().enumerate() {
            if !item.editable(&d.menu.values) {
                assert!(!matches!(item, Item::Tv(..)), "sample missing {item:?}");
                continue;
            }
            assert_eq!(d.menu.panel.as_ref().unwrap().row, Some(i));
            let before = d.switch_state(item);
            assert!(d.key(K::Return, true).is_none());
            assert_eq!(d.switch_state(item), before);
            let request = d.key(K::Return, false);
            if item == Item::OpenLg {
                assert_eq!(section, Section::Info);
                assert!(matches!(request, Some(Action::Tv(Command::Settings))));
            } else if item == Item::OpenNetwork {
                assert_eq!(section, Section::Network);
                assert!(matches!(
                    request,
                    Some(Action::Tv(Command::NetworkSettings))
                ));
            } else if let Some(on) = before {
                assert!(request.is_none());
                assert_eq!(d.switch_state(item), Some(!on));
                assert_eq!(d.menu.panel.as_ref().unwrap().row, Some(i));
                assert!(d.menu.panel.as_ref().unwrap().draft.is_none());
            } else {
                assert!(request.is_none());
                assert!(d.menu.panel.as_ref().unwrap().draft.is_some());
                assert!(d.back());
            }
            assert!(d.key(K::Down, false).is_none());
        }
        assert!(d.back());
        assert!(d.menu.panel.as_ref().unwrap().row.is_none());
        d.step(1);
    }
    assert!(d.back());
    assert!(d.picker.is_some());
    assert_eq!(d.menu.focus, Focus::Advanced);
    assert!(d.activate().is_none());
    assert!(d.back());
    assert!(!d.back());
    assert!(matches!(d.activate(),Some(Action::Recent(id)) if id=="netflix"));
}

#[test]
fn advanced_edits_require_confirmation_and_share_the_current_quick_values() {
    let prefs = Preferences::default();
    let mut d = open(&prefs);
    d.key(K::Return, false);
    d.key(K::Down, false);
    d.key(K::Return, false);
    d.key(K::Left, false);
    d.key(K::Left, true);
    assert_eq!(d.menu.panel.as_ref().unwrap().draft, Some(74));
    assert_eq!(d.menu.values.value(Control::Brightness), Some("80"));
    assert!(d.back());
    d.key(K::Return, false);
    d.key(K::Right, false);
    d.key(K::Return, false);
    assert_eq!(d.menu.values.value(Control::Brightness), Some("81"));
    d.key(K::Up, false);
    d.key(K::Return, false);
    for _ in 0..20 {
        d.step(1);
    }
    let editor = d.menu.panel.as_ref().unwrap();
    assert!(editor.first > 0);
    assert_eq!(d.menu.values.value(Control::Picture), Some("cinema"));
    d.key(K::Return, false);
    assert!(d.back());
    assert!(d.back());
    assert_eq!(d.menu.values.value(Control::Picture), Some("expert2"));
    assert_eq!(d.menu.values.value(Control::Brightness), Some("81"));
}

#[test]
fn advanced_menu_merges_only_confirmed_preferences_not_transient_styles() {
    let prefs = Preferences::default();
    let mut d = open(&prefs);
    let mut changed = prefs.clone();
    d.style = Style::CoverFlow;
    assert!(!d.settings.apply(&mut changed));
    d.menu.switch_page(Section::Menu);
    d.key(K::Return, false);
    d.key(K::Return, false);
    d.step(1);
    assert_eq!(d.style, Style::CoverFlow);
    d.key(K::Return, false);
    assert_eq!(d.style, Style::Wings);
    for item in [Item::Clock, Item::Motion] {
        d.step(1);
        assert_eq!(d.menu.panel.as_ref().unwrap().item(), Some(item));
        d.key(K::Right, false);
        assert_eq!(d.switch_state(item), Some(false));
        d.key(K::Return, false);
        d.key(K::Return, true);
        assert_eq!(d.switch_state(item), Some(true));
        assert!(d.menu.panel.as_ref().unwrap().draft.is_none());
    }
    assert!(d.back());
    assert!(d.menu.panel.as_ref().unwrap().row.is_none());
    assert!(d.settings.apply(&mut changed));
    assert!(!d.settings.apply(&mut changed));
    assert_eq!(changed.switcher_style, Style::Wings);
    assert!(changed.switcher_clock && changed.reduced_motion);
    assert_eq!(changed.language, prefs.language);
    let saved = serde_json::to_value(&changed).unwrap();
    assert!(saved.get("backlight").is_none());
    assert!(saved.get("pictureMode").is_none());
}

#[test]
fn only_boolean_tv_choices_toggle_without_a_draft() {
    let prefs = Preferences::default();
    let mut d = open(&prefs);
    d.menu.switch_page(Section::Gaming);
    d.menu.detail(0);
    assert_eq!(d.menu.values.value(Control::Vrr), Some("on"));
    d.key(K::Right, false);
    assert_eq!(d.menu.values.value(Control::Vrr), Some("on"));
    d.key(K::Return, false);
    assert_eq!(d.menu.values.value(Control::Vrr), Some("off"));
    assert!(d.menu.panel.as_ref().unwrap().draft.is_none());
    d.step(1);
    // Auto and On is a choice list, even though there are only two values.
    d.key(K::Return, false);
    assert_eq!(d.menu.panel.as_ref().unwrap().draft, Some(0));
    d.step(1);
    assert!(d.back());
    assert_eq!(d.menu.values.value(Control::InputDelay), Some("auto"));
    d.menu.switch_page(Section::Network);
    d.key(K::Return, false);
    d.key(K::Down, false);
    d.key(K::KpEnter, false);
    assert_eq!(d.menu.values.value(Control::WakeOnLan), Some("false"));
    assert!(d.menu.panel.as_ref().unwrap().draft.is_none());
}

#[test]
fn network_settings_are_reachable_without_tv_capabilities_and_require_ok() {
    let prefs = Preferences::default();
    let mut d = open(&prefs);
    d.menu.switch_page(Section::Network);
    d.menu.values = Snapshot::default();
    assert!(d.key(K::Right, false).is_none());
    assert_eq!(
        d.menu.panel.as_ref().unwrap().item(),
        Some(Item::OpenNetwork)
    );
    assert!(d.key(K::Right, false).is_none());
    assert!(d.key(K::Return, true).is_none());
    assert!(matches!(
        d.key(K::Return, false),
        Some(Action::Tv(Command::NetworkSettings))
    ));
}

#[test]
fn no_capabilities_leave_the_rail_usable_and_navigation_mirrors_in_hebrew() {
    let prefs = Preferences {
        language: Language::He,
        ..Default::default()
    };
    let mut d = open(&prefs);
    d.menu.values = Snapshot::default();
    d.key(K::Left, false);
    assert_eq!(d.menu.panel.as_ref().unwrap().row, None);
    d.menu.switch_page(Section::Menu);
    d.key(K::Left, false);
    assert_eq!(d.menu.panel.as_ref().unwrap().row, Some(0));
    d.key(K::Right, false);
    assert_eq!(d.menu.panel.as_ref().unwrap().row, None);
    d.key(K::Right, false);
    assert!(d.menu.panel.is_none());
}
