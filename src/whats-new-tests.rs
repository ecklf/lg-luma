use super::*;
use crate::{i18n::Language, renderer::Draw, whats_new::SLIDES};

fn upgrade() -> State {
    let mut state = ready();
    state.preferences = serde_json::from_str("{}").unwrap();
    assert!(state.preferences.whats_new.pending());
    state.show_whats_new(0);
    state
}

#[test]
fn finishing_the_last_slide_acknowledges_the_current_build() {
    let mut state = upgrade();
    assert_eq!(state.focus, Target::WhatsNewNext(1));
    for _ in 0..SLIDES.len() {
        assert!(state.navigate(Direction::Right).is_empty());
        assert!(state.preferences.whats_new.pending());
    }
    assert_eq!(state.focus, Target::WhatsNewFinish);
    assert!(state.navigate(Direction::Left).is_empty());
    assert!(state.activate().is_empty());
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.focus, state.first_content());
    assert!(!state.showing_whats_new());
    let mut stored = serde_json::to_value(&state.preferences).unwrap();
    assert_eq!(
        stored["whats_new"]["confirmed_version"],
        crate::update::CURRENT
    );
    // A routine binary change must not replay the same edition.
    stored["whats_new"]["confirmed_version"] = json!("1.0.0");
    let restored: Preferences = serde_json::from_value(stored).unwrap();
    assert!(!restored.whats_new.pending());
}

#[test]
fn first_slide_exit_opens_the_back_prompt_without_stealing_default_focus() {
    let mut state = upgrade();
    let first = scene(&state);
    let exit = first.require_control(&Target::WhatsNewExit).rect;
    let next = first.require_control(&Target::WhatsNewNext(1)).rect;
    assert!(exit.x > 960. && exit.x + exit.w < next.x);
    assert_eq!(state.focus, Target::WhatsNewNext(1));
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::WhatsNewExit);
    state.navigate(Direction::Right);
    assert_eq!(state.focus, Target::WhatsNewNext(1));
    state.navigate(Direction::Left);
    assert!(state.activate().is_empty());
    assert_eq!(state.focus, Target::CloseDialog);
    assert!(state.back().is_empty());
    let (x, y) = exit.center();
    assert!(state.web_tap(&first.controls, x, y).is_empty());
    assert_eq!(state.focus, Target::CloseDialog);
    assert!(state.activate().is_empty());
    assert!(state.whats_new_due());
    for page in 1..SLIDES.len() {
        state.show_whats_new(page);
        assert!(!state.has_control(&Target::WhatsNewExit));
    }
}

#[test]
fn back_prompts_on_every_slide_and_cancel_preserves_the_page() {
    let mut state = upgrade();
    for lang in Language::ALL {
        state.preferences.language = lang;
        for page in 0..SLIDES.len() {
            state.show_whats_new(page);
            let original = state.focus.clone();
            assert!(state.back().is_empty());
            let modal = scene(&state);
            assert_eq!(state.focus, Target::CloseDialog);
            assert_eq!(modal.controls.len(), 2);
            modal.require_control(&Target::CloseDialog);
            modal.require_control(&Target::WhatsNewFinish);
            assert!(state.hit_test(&modal.controls, 1694., 930.).is_none());
            let path = format!(
                "{} › {} › {}",
                lang.t("settings"),
                lang.t("system"),
                lang.t("whatsNew")
            );
            for label in [path.as_str(), lang.t("whatsNewAutomatic")] {
                assert!(
                    modal.draw.iter().any(|d| matches!(d,
                        Draw::Text(s, _, style, ..) if s == label && style.weight == 650
                    )),
                    "{lang:?}: {label}"
                );
            }
            assert!(state.activate().is_empty());
            assert_eq!(state.focus, original);
            assert!(state.back().is_empty());
            state.navigate(inward(&state));
            assert_eq!(state.focus, Target::WhatsNewFinish);
            assert!(state.back().is_empty());
            assert_eq!(state.focus, original);
            assert!(state.whats_new_due());
        }
    }
}

#[test]
fn early_finish_uses_the_same_receipt_as_the_final_button() {
    let mut state = upgrade();
    state.navigate(Direction::Right);
    state.web_key("back", &controls(&state));
    let modal = scene(&state);
    let (x, y) = modal.require_control(&Target::WhatsNewFinish).rect.center();
    assert_eq!(state.web_tap(&modal.controls, x, y), [Effect::Save]);
    assert!(!state.showing_whats_new());
    assert_eq!(state.focus, state.first_content());
    let mut completed = upgrade();
    completed.show_whats_new(SLIDES.len() - 1);
    assert_eq!(completed.activate(), [Effect::Save]);
    assert_eq!(
        serde_json::to_value(&state.preferences).unwrap(),
        serde_json::to_value(&completed.preferences).unwrap()
    );
}

#[test]
fn fresh_install_skips_the_guide_without_claiming_confirmation() {
    let prefs = Preferences::default();
    assert!(!prefs.whats_new.pending());
    let stored = serde_json::to_value(&prefs).unwrap();
    assert!(stored["whats_new"].get("confirmed_version").is_none());
    let restored: Preferences = serde_json::from_value(stored).unwrap();
    assert!(!restored.whats_new.pending());
}

#[test]
fn guide_owns_input_and_supports_mirrored_navigation_and_pointer_jumps() {
    let mut state = upgrade();
    state.preferences.language = Language::He;
    state.preferences.reduced_motion = true;
    state.hold();
    state.set_inventory(demo_inventory(), None);
    assert!(state.web_key("left", &controls(&state)).is_empty());
    assert_eq!(state.focus, Target::WhatsNewNext(2));
    assert!(state.panel_started.is_none());
    let slide = scene(&state);
    let next = slide.require_control(&state.focus).rect;
    assert!(next.x < 960.);
    assert!(slide.controls.iter().all(|control| matches!(
        control.target,
        Target::WhatsNewPage(_) | Target::WhatsNewPrevious | Target::WhatsNewNext(_)
    )));
    let (x, y) = slide
        .require_control(&Target::WhatsNewPage(SLIDES.len() - 1))
        .rect
        .center();
    assert!(state.web_tap(&slide.controls, x, y).is_empty());
    let last = scene(&state);
    assert!(
        last.draw
            .iter()
            .any(|draw| matches!(draw, Draw::Image(path, ..) if path.ends_with("signature.lvec")))
    );
    let (x, y) = last.require_control(&Target::WhatsNewFinish).rect.center();
    assert_eq!((x, y), next.center());
    assert_eq!(state.web_tap(&last.controls, x, y), vec![Effect::Save]);
}

#[test]
fn indicators_morph_in_place_even_on_jumps_and_reversals() {
    use crate::whats_new::{INDICATOR_DURATION, Indicators};
    let duration = INDICATOR_DURATION;
    let first = Indicators::at(0);
    assert_eq!(first.toward(3, Duration::ZERO).activity, first.activity);
    assert!(first.toward(3, duration / 4).activity[3] < 0.25);
    let middle = first.toward(3, duration / 2);
    let mut expected = [0.; SLIDES.len()];
    expected[0] = 0.5;
    expected[3] = 0.5;
    assert_eq!(middle.activity, expected);
    assert_eq!(middle.toward(0, Duration::ZERO).activity, middle.activity);
    expected[0] = 0.75;
    expected[3] = 0.25;
    assert_eq!(middle.toward(0, duration / 2).activity, expected);
    assert_eq!(middle.toward(0, duration * 2).activity, first.activity);

    for lang in [Language::En, Language::He] {
        let mut state = upgrade();
        state.preferences.language = lang;
        let targets = |state: &State| {
            let frame = scene(state);
            (0..SLIDES.len())
                .map(|i| {
                    frame
                        .require_control(&Target::WhatsNewPage(i))
                        .rect
                        .center()
                })
                .collect::<Vec<_>>()
        };
        let initial = targets(&state);
        state.show_whats_new(3);
        assert!(state.panel_started.is_some());
        assert_eq!(targets(&state), initial);
        state.panel_started = Some(Instant::now() - duration);
        state.tick();
        assert!(state.panel_started.is_none());
        assert_eq!(targets(&state), initial);
        state.preferences.reduced_motion = true;
        state.show_whats_new(0);
        assert!(state.panel_started.is_none());
    }
}

#[test]
fn guide_shows_four_native_previews_then_signs_off_in_place() {
    let mut state = upgrade();
    state.preferences.reduced_motion = true;
    let next = scene(&state).require_control(&state.focus).rect.center();
    let previews = [
        ("app-switcher.jpg", "Settings › General › App Switcher"),
        ("quick-settings.jpg", "Inspired by webOS Quick Menu."),
        ("advanced-settings.jpg", "“Screen off” to open Advanced"),
        (
            "weather-forecast.jpg",
            "Settings › Widgets › Add widget › Weather Forecast",
        ),
    ];
    assert_eq!(SLIDES.len(), previews.len() + 1);
    for (page, (file, detail)) in previews.into_iter().enumerate() {
        let slide = scene(&state);
        assert_eq!(slide.require_control(&state.focus).rect.center(), next);
        assert!(slide.draw.iter().any(|draw| matches!(draw,
            Draw::Image(path, ..) if path.ends_with(&format!("whats-new/{file}"))
        )));
        assert!(
            slide.draw.iter().any(|draw| matches!(draw,
                Draw::Text(s, _, style, ..) if s.contains(detail)
                    && (!detail.starts_with("Settings ›") || style.weight == 650)
            )),
            "{file}: {detail}"
        );
        assert_eq!(
            slide.draw.iter().any(|draw| matches!(draw,
                Draw::Text(s, ..) if s.starts_with("What’s new")
            )),
            page == 0
        );
        assert!(state.activate().is_empty());
    }
    let last = scene(&state);
    assert_eq!(state.focus, Target::WhatsNewFinish);
    let button = last.require_control(&state.focus).rect;
    assert_eq!(button.center(), next);
    assert!(last.draw.iter().any(|draw| matches!(draw,
        Draw::TintedImage(path, icon, ..) if path.ends_with("ui-icons/check.lvec")
            && button.contains(icon.center().0, icon.center().1)
    )));
    assert!(last.draw.iter().any(|draw| matches!(draw,
        Draw::Text(s, ..) if s == "Thanks for using Luma."
    )));
    for (value, weight) in [
        ("You can revisit this guide in ", 400),
        ("Settings › System › What’s new", 650),
        ("To stop seeing guides, turn off “", 400),
        ("Show What’s new updates", 650),
    ] {
        assert!(
            last.draw.iter().any(|draw| matches!(draw,
                Draw::Text(s, _, style, ..) if s == value && style.weight == weight
            )),
            "{value}"
        );
    }
}

#[test]
fn forecast_guide_pairs_each_size_with_its_hourly_and_daily_range() {
    let forecast = crate::model::HomeWidget::WeatherForecast;
    for lang in Language::ALL {
        let body = SLIDES[3].localized(lang).body.unwrap();
        let (summary, sizes) = body.split_once("\n\n").unwrap();
        assert!(!summary.is_empty());
        let (compact, wide) = sizes.split_once('\n').unwrap();
        for (line, small, hours, days) in [(compact, true, "12", "3"), (wide, false, "24", "6")] {
            assert!(
                line.contains(forecast.weather_size_label(small))
                    && line.contains(hours)
                    && line.contains(days),
                "{lang:?}: {line}"
            );
        }
    }
}

#[test]
fn previous_edition_is_offered_once_without_comparing_app_versions() {
    let mut state = State::new(
        serde_json::from_value(json!({
            "whats_new": {"edition": 1, "confirmed_version": crate::update::CURRENT}
        }))
        .unwrap(),
    );
    assert!(state.whats_new_due());
    state.show_whats_new(SLIDES.len() - 1);
    assert_eq!(state.activate(), [Effect::Save]);
    let saved = serde_json::to_value(&state.preferences).unwrap();
    assert_eq!(saved["whats_new"]["edition"], 2);
    assert!(!State::new(serde_json::from_value(saved).unwrap()).whats_new_due());
}

#[test]
fn system_replay_restores_the_row_and_preserves_the_original_receipt() {
    let mut state = upgrade();
    state.show_whats_new(SLIDES.len() - 1);
    assert_eq!(state.activate(), [Effect::Save]);
    let mut stored = serde_json::to_value(&state.preferences).unwrap();
    stored["whats_new"]["confirmed_version"] = json!("1.0.0");
    state.preferences = serde_json::from_value(stored.clone()).unwrap();
    state.open(2);
    state.pointer_focus(Target::Sidebar(crate::state::SYSTEM_SECTION));
    state.activate();
    assert_eq!(state.focus, Target::CheckUpdates);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::WhatsNew);
    state.navigate(Direction::Right);
    assert_eq!(state.focus, Target::WhatsNewNext(1));
    assert!(state.back().is_empty());
    assert_eq!(state.focus, Target::CloseDialog);
    state.navigate(Direction::Right);
    assert!(state.activate().is_empty());
    assert_eq!(state.focus, Target::WhatsNew);
    state.activate();
    for _ in 0..SLIDES.len() {
        assert!(state.activate().is_empty());
    }
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.section, crate::state::SYSTEM_SECTION);
    assert_eq!(state.focus, Target::WhatsNew);
    assert!(!state.showing_whats_new());
    assert_eq!(serde_json::to_value(&state.preferences).unwrap(), stored);
}

#[test]
fn automatic_guides_can_be_disabled_without_blocking_replay_or_update_checks() {
    let mut state = State::new(serde_json::from_str("{}").unwrap());
    assert!(state.whats_new_due());
    state.open(2);
    state.pointer_focus(Target::Sidebar(crate::state::SYSTEM_SECTION));
    state.activate();
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::WhatsNew);
    state.navigate(Direction::Down);
    assert_eq!(state.focus, Target::WhatsNewAutomatic);
    let system = scene(&state);
    let rect = system.require_control(&state.focus).rect;
    assert!(system.draw.iter().any(|draw| matches!(draw,
        Draw::TintedImage(path, icon, ..) if path.ends_with("ui-icons/bell.lvec")
            && rect.contains(icon.center().0, icon.center().1)
    )));
    assert_eq!(state.activate(), [Effect::Save]);
    let stored = serde_json::to_value(&state.preferences).unwrap();
    state.preferences = serde_json::from_value(stored).unwrap();
    assert!(!state.whats_new_due());
    assert_eq!(
        scene(&state).require_control(&state.focus).rect.center(),
        rect.center()
    );
    state.navigate(Direction::Up);
    assert_eq!(state.focus, Target::WhatsNew);
    state.navigate(Direction::Up);
    assert_eq!(state.focus, Target::CheckUpdates);
    state.activate();
    assert!(state.update_check_requested);
    state.navigate(Direction::Down);
    state.activate();
    assert!(state.showing_whats_new());
    state.back();
    let mut settings = crate::web_settings::Settings::of(&state.preferences);
    assert_eq!(settings.show_whats_new, Some(false));
    settings.show_whats_new = Some(true);
    assert_eq!(state.apply_web_settings(settings), [Effect::Save]);
    assert!(state.whats_new_due());
}

#[test]
fn every_guide_page_has_localized_text_and_a_primary_action() {
    let mut state = upgrade();
    for lang in Language::ALL {
        state.preferences.language = lang;
        for (page, slide) in SLIDES.iter().enumerate() {
            let copy = slide.localized(lang);
            if page == SLIDES.len() - 1 {
                let note = copy.note.unwrap();
                let path = format!(
                    "{} › {} › {}",
                    lang.t("settings"),
                    lang.t("system"),
                    lang.t("whatsNew")
                );
                let expected = lang.format(
                    "whatsNewReplay",
                    &[("path", &path), ("automatic", lang.t("whatsNewAutomatic"))],
                );
                assert_eq!(note, expected, "{lang:?}");
            } else {
                assert!(copy.body.is_some_and(|body| !body.is_empty()));
            }
            state.show_whats_new(page);
            let frame = scene(&state);
            frame.require_control(&state.focus);
            assert!(
                frame.draw.iter().any(
                    |draw| matches!(draw, Draw::Text(title, ..) if title == lang.t(slide.title))
                )
            );
            for draw in &frame.draw {
                if let Draw::Text(value, rect, ..) = draw {
                    assert!(
                        !value.contains(['{', '}']) && !value.starts_with("whatsNew"),
                        "{lang:?}: {value}"
                    );
                    assert!(
                        rect.y >= 0. && rect.y + rect.h <= 1080.,
                        "{lang:?}: {value}"
                    );
                }
            }
        }
    }
}
