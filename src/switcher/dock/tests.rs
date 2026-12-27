use super::*;
use crate::{
    model::{App, InputMode, Preferences, demo_inventory},
    renderer::fingerprint,
    switcher::test_assets as assets,
};
use sdl2::keyboard::Keycode;

fn dock(prefs: &Preferences, count: usize) -> Dock<'_> {
    let mut dock = Dock::new(prefs);
    dock.reveal = 1.;
    let apps = (0..count)
        .map(|i| App::new(&format!("app.{i}"), "Test"))
        .collect();
    dock.set_history(Ok(apps));
    dock
}

#[test]
fn recents_pulse_three_fixed_bars_only_while_visible_and_loading() {
    use std::time::Duration;
    let assets = assets();
    let prefs = Preferences::default();
    let mut d = Dock::new(&prefs);
    d.reveal = 1.;
    let opacities = |d: &Dock<'_>, seconds| {
        let mut scene = Scene::new();
        d.paint_loading(&mut scene, seconds);
        assert_eq!(scene.draw.len(), 3);
        std::array::from_fn::<_, 3, _>(|i| {
            let Draw::Shape(r, 4., 0., color) = scene.draw[i] else {
                panic!("expected a rounded bar");
            };
            assert_eq!((r.w, r.h), (32., 10.));
            assert_eq!(r.center(), (918. + i as f32 * 42., MID));
            color[3]
        })
    };
    assert!(d.history_animating(d.opened));
    assert_eq!(d.hit(960., MID), None);
    assert_eq!(opacities(&d, 0.), [0.; 3]);
    for i in 0..3 {
        let pulse = opacities(&d, 0.43 + i as f32 * 0.16);
        assert!(pulse[i] > 0.99 && pulse.iter().filter(|&&a| a > 0.99).count() == 1);
    }
    assert!(
        !d.scene(&assets, "", "")
            .iter()
            .any(|cmd| matches!(cmd, Draw::Text(..)))
    );
    d.picker_progress = 1.;
    assert!(!d.history_animating(d.opened));
    d.picker_progress = 0.;
    d.settings.reduced_motion = true;
    assert!(!d.history_animating(d.opened));
    assert_eq!(opacities(&d, 0.), opacities(&d, 0.59));
    assert!(opacities(&d, 0.).iter().all(|&a| a > 0.));
    d.settings.reduced_motion = false;
    d.opened -= Duration::from_secs(1);
    d.set_history(Ok(vec![App::new("netflix", "Netflix")]));
    let ready = d.history_ready.unwrap();
    assert!(d.history_animating(ready));
    assert!(!d.history_animating(ready + Duration::from_millis(200)));
    assert_eq!(d.hit(960., MID), Some(0));
}

#[test]
fn empty_and_failed_reads_show_messages_instead_of_loading_bars() {
    let prefs = Preferences::default();
    let assets = assets();
    for (reply, key) in [
        (Ok(vec![]), "switcherEmpty"),
        (Err("offline".into()), "switcherUnavailable"),
    ] {
        let mut d = Dock::new(&prefs);
        d.reveal = 1.;
        d.set_history(reply);
        let scene = d.scene(&assets, "", "");
        assert!(
            scene
                .iter()
                .any(|cmd| matches!(cmd, Draw::Text(t, ..) if t == prefs.language.t(key)))
        );
        assert!(!scene.iter().any(|cmd| matches!(cmd, Draw::Shape(..))));
        assert!(!d.history_animating(d.opened));
    }
}

#[test]
fn shelf_has_no_settings_shortcut_or_invisible_pointer_target() {
    let assets = assets();
    for style in Style::ALL {
        for clock in [false, true] {
            let prefs = Preferences {
                switcher_style: style,
                switcher_clock: clock,
                ..Default::default()
            };
            for count in [0, 1, 5, 100] {
                let mut d = dock(&prefs, count);
                assert!(!d.pointer(48., MID, false).0);
                assert!(!d.pointer(48., MID, true).0);
                assert!(d.picker.is_none());
                let draws = d.scene(&assets, "8:41 PM", "Wed, Oct 21");
                assert!(!draws.iter().any(|cmd| match cmd {
                    Draw::TintedImage(path, ..) => path.ends_with("/chevron-left.lvec"),
                    Draw::Text(text, ..) => text == prefs.language.t("settings"),
                    _ => false,
                }));
                if count == 100 {
                    if clock {
                        assert_eq!(d.hit(130., MID), None);
                    }
                    let x = d.strip().x + 72.;
                    assert!(
                        matches!(d.pointer(x, MID, true).1, Some(crate::switcher::Action::Recent(id)) if id == "app.0")
                    );
                }
            }
        }
    }
}

#[test]
fn advanced_reveal_interpolates_from_the_combined_panel_and_clips_only_during_resize() {
    use crate::{i18n::Language, switcher::quick::Focus};
    let assets = assets();
    for language in [Language::En, Language::He] {
        let prefs = Preferences {
            language,
            ..Default::default()
        };
        let mut d = dock(&prefs, 5);
        d.open_quick();
        d.picker_progress = 1.;
        d.set_inputs(Ok(demo_inventory().inputs));
        d.menu.focus = Focus::ScreenOff;
        d.step(1);
        d.menu.expansion = 0.5;
        let draws = d.scene(&assets, "", "");
        let Draw::RoundedGradient(frame, 42., ..) = draws[1] else {
            panic!("missing panel")
        };
        assert_eq!(
            (frame.x, frame.y + frame.h, frame.w, frame.h),
            (60., 932., 747., 748.)
        );
        assert!(
            draws
                .iter()
                .any(|cmd| matches!(cmd, Draw::Clip(Some(r)) if r.center() == frame.center()))
        );
        assert!(matches!(draws.last(), Some(Draw::Clip(None))));
        d.settings.reduced_motion = true;
        assert!(!d.animate_picker());
        let full = d.scene(&assets, "", "");
        assert!(matches!(full[1], Draw::RoundedGradient(r, 42., ..) if r.w == 980. && r.h == 784.));
        assert!(!full.iter().any(|cmd| matches!(cmd, Draw::Clip(_))));
    }
}

#[test]
fn quick_and_advanced_share_a_bottom_edge_through_expansion_and_collapse() {
    let assets = assets();
    let prefs = Preferences::default();
    let mut d = dock(&prefs, 5);
    d.open_quick();
    d.picker_progress = 1.;
    let check = |d: &Dock<'_>| {
        let draws = d.scene(&assets, "", "");
        let Draw::RoundedGradient(frame, 42., ..) = draws[1] else {
            panic!("missing panel")
        };
        assert!(frame.y >= 28.);
        assert_eq!(frame.y + frame.h, 932.);
    };
    for count in [0, 1, 2, 3, 4, 5, 8] {
        d.set_inputs(Ok(vec![demo_inventory().inputs.remove(0); count]));
        check(&d);
        d.menu.focus = crate::switcher::quick::Focus::ScreenOff;
        d.step(1);
        for t in [0., 0.25, 0.5, 0.75, 1.] {
            d.menu.expansion = t;
            check(&d);
        }
        assert!(d.back());
        for t in [1., 0.75, 0.5, 0.25, 0.] {
            d.menu.expansion = t;
            check(&d);
        }
    }
}

#[test]
fn video_marks_are_only_shown_in_information_and_atmos_labels_the_sound_control() {
    use crate::{i18n::Language, switcher::advanced::Section};
    let assets = assets();
    for language in [Language::En, Language::He] {
        let prefs = Preferences {
            language,
            reduced_motion: true,
            ..Default::default()
        };
        let mut d = dock(&prefs, 5);
        d.open_quick();
        d.animate_picker();
        let quick = d.scene(&assets, "", "");
        assert!(!quick.iter().any(|cmd|matches!(cmd,Draw::TintedImage(path,..) if path.contains("/format-") || path.ends_with("/gear.lvec"))));
        let advanced = quick
            .iter()
            .find_map(|cmd| match cmd {
                Draw::Text(label, r, ..) if label == language.t("mapperAdvanced") => Some(*r),
                _ => None,
            })
            .unwrap();
        assert!(
            quick
                .iter()
                .all(|cmd| !matches!(cmd,Draw::Text(_,r,..) if r.y>advanced.y))
        );
        assert!(quick.iter().any(|cmd| matches!(cmd, Draw::TintedImage(path,r,..)
            if path.ends_with("/chevron-down.lvec") && (r.center().1 - advanced.center().1).abs() < 0.01)));
        for section in Section::ALL {
            d.menu.switch_page(section);
            if section == Section::Info {
                continue;
            }
            let scene = d.scene(&assets, "", "");
            assert!(
                !scene
                    .iter()
                    .any(|cmd| matches!(cmd,Draw::Text(label,..) if label.ends_with(" Hz")))
            );
            let marks: Vec<_> = scene
                .iter()
                .filter_map(|cmd| match cmd {
                    Draw::TintedImage(path, ..) if path.contains("/format-") => Some(path),
                    _ => None,
                })
                .collect();
            if section == Section::Sound {
                assert_eq!(marks.len(), 1);
                assert!(marks[0].ends_with("format-dolby-atmos.lvec"));
            } else {
                assert!(marks.is_empty());
            }
        }
        d.menu.switch_page(Section::Info);
        for (value, icon) in [
            ("HDR", "hdr"),
            ("HDR10", "hdr10"),
            ("HDR10+", "hdr10-plus"),
            ("Dolby Vision", "dolby-vision"),
        ] {
            d.menu.panel.as_mut().unwrap().status.signal =
                vec!["4K".into(), "120 Hz".into(), value.into(), "ALLM".into()];
            let scene = d.scene(&assets, "", "");
            let mut marks: Vec<_> = scene
                .iter()
                .filter_map(|cmd| match cmd {
                    Draw::TintedImage(path, r, ..) if path.contains("/format-") => Some((path, r)),
                    _ => None,
                })
                .collect();
            assert_eq!(marks.len(), 2);
            assert!(marks[0].0.ends_with("format-4k.lvec"));
            assert!(marks[1].0.ends_with(&format!("format-{icon}.lvec")));
            marks.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
            let (left, right) = if language.is_rtl() {
                (109., 434.)
            } else {
                (666., 991.)
            };
            assert!(marks[0].1.x >= left - 0.01 && marks[1].1.x + marks[1].1.w <= right + 0.01);
            assert!(marks[0].1.x + marks[0].1.w < marks[1].1.x);
            assert!(
                scene
                    .iter()
                    .any(|cmd| matches!(cmd,Draw::Text(t,..) if t=="120 Hz"))
            );
        }
    }
}

#[test]
fn quick_pointer_shares_inputs_slider_and_modal_choices_in_both_directions() {
    use crate::{i18n::Language, platform::quick::Control::*};
    for language in [Language::En, Language::He] {
        let prefs = Preferences {
            language,
            reduced_motion: true,
            ..Default::default()
        };
        let mut d = dock(&prefs, 5);
        d.open_quick();
        d.animate_picker();
        // A late inventory response must not move the slider or steal focus.
        let x = |v| if language.is_rtl() { 634. - v } else { v };
        d.pointer(x(211.), 464., false);
        d.set_inputs(Ok(demo_inventory().inputs));
        assert_eq!(
            d.menu.focus,
            crate::switcher::quick::Focus::Value(Brightness)
        );
        assert_eq!(d.menu.values.value(Brightness), Some("80"));
        d.pointer(x(211.), 464., true);
        assert_eq!(d.menu.values.value(Brightness), Some("25"));
        assert!(d.pointer(x(140.), 338., false).0);
        assert!(
            matches!(d.pointer(x(140.), 338., true).1, Some(crate::switcher::Action::Input(input)) if input.port == "HDMI 2")
        );
        d.pointer(x(140.), 550., true);
        assert!(d.menu.choice.is_some());
        // Clicking an input beneath a modal must dismiss only the modal.
        assert!(d.pointer(x(140.), 338., true).1.is_none());
        assert!(d.menu.choice.is_none());
        d.pointer(x(140.), 550., true);
        d.pointer(700., 408., false);
        assert_eq!(d.menu.values.value(Picture), Some("cinema"));
        assert!(d.pointer(700., 408., true).1.is_none());
        assert_eq!(d.menu.values.value(Picture), Some("vivid"));
        d.pointer(x(140.), 550., true);
        // Clicking outside both panels must not launch the third app underneath.
        let (app_x, app_y) = d
            .covers()
            .into_iter()
            .find(|c| c.index == 2)
            .unwrap()
            .rect
            .center();
        assert!(d.pointer(app_x, app_y, true).1.is_none());
        assert!(d.picker.is_some());
        assert!(d.menu.choice.is_none());
        assert!(d.pointer(app_x, app_y, true).1.is_none());
        assert!(d.picker.is_none());
        assert_eq!(d.recents.selected, 0);
    }
}

#[test]
fn switches_toggle_in_place_on_click_not_hover_in_both_directions() {
    use crate::{i18n::Language, switcher::advanced::Section};
    let assets = assets();
    for language in [Language::En, Language::He] {
        let prefs = Preferences {
            language,
            reduced_motion: true,
            ..Default::default()
        };
        let mut d = dock(&prefs, 5);
        d.open_quick();
        d.menu.show(Some(Section::Menu));
        d.animate_picker();
        let x = if language.is_rtl() {
            1100. - 960.
        } else {
            960.
        };
        assert!(d.pointer(x, 281., false).0);
        assert!(!d.settings.clock);
        for expected in [true, false] {
            assert!(d.pointer(x, 281., true).1.is_none());
            assert_eq!(d.settings.clock, expected);
            let p = d.menu.panel.as_ref().unwrap();
            assert_eq!(p.row, Some(1));
            assert!(p.draft.is_none());
            assert!(
                !d.scene(&assets, "", "")
                    .iter()
                    .any(|cmd| matches!(cmd, Draw::Text(_, r, ..) if r.y > 932.))
            );
        }
        assert!(d.back());
        assert!(d.menu.panel.as_ref().unwrap().row.is_none());
    }
}

#[test]
fn advanced_pointer_edits_and_dismissals_stay_within_each_layer_in_both_directions() {
    use crate::{i18n::Language, platform::quick::Control, switcher::advanced::Section};
    for language in [Language::En, Language::He] {
        let prefs = Preferences {
            language,
            reduced_motion: true,
            ..Default::default()
        };
        let mut d = dock(&prefs, 5);
        d.open_quick();
        d.animate_picker();
        assert!(d.pointer(317., 877., false).0);
        assert_eq!(d.menu.focus, crate::switcher::quick::Focus::Advanced);
        assert!(d.pointer(317., 877., true).1.is_none());
        assert_eq!(d.menu.section(), Some(Section::Picture));
        let x = |v| if language.is_rtl() { 1100. - v } else { v };
        d.pointer(x(180.), 651., true);
        assert_eq!(d.menu.section(), Some(Section::Calibration));
        d.pointer(x(530.), 281., true);
        assert_eq!(d.menu.panel.as_ref().unwrap().draft, Some(50));
        d.pointer(x(829.), 293., true);
        assert_eq!(d.menu.values.value(Control::RedGain), Some("0"));
        d.pointer(x(534.), 376., true);
        assert!(d.menu.panel.as_ref().unwrap().draft.is_none());
        assert_eq!(d.menu.values.value(Control::RedGain), Some("0"));
        d.pointer(x(530.), 281., true);
        d.pointer(x(829.), 293., true);
        d.pointer(x(834.), 376., true);
        assert_eq!(d.menu.values.value(Control::RedGain), Some("25"));
        for _ in 0..2 {
            assert!(d.pointer(1500., 490., true).1.is_none());
        }
        assert!(d.menu.panel.is_none());
        assert!(d.picker.is_some());
    }
}

#[test]
fn all_advanced_pages_fit_and_use_bundled_font_weights_for_every_language() {
    use crate::{i18n::Language, switcher::advanced::Section};
    let assets = assets();
    for language in Language::ALL {
        let prefs = Preferences {
            language,
            reduced_motion: true,
            ..Default::default()
        };
        let mut d = dock(&prefs, 5);
        d.open_quick();
        d.animate_picker();
        for s in Section::ALL {
            d.menu.switch_page(s);
            for key in s.items().iter().map(|item| item.key()).chain([s.title().0]) {
                if key.starts_with("adv") {
                    assert_ne!(language.t(key), key);
                }
            }
            let scene = d.scene(&assets, "", "");
            for draw in scene {
                if let Draw::Text(label, r, style, ..) = draw {
                    assert!(matches!(
                        style.weight,
                        350 | 400 | 450 | 500 | 550 | 600 | 650 | 800
                    ));
                    assert!(
                        r.x >= 60. && r.x + r.w <= 1040. && r.y >= 90. && r.y + r.h <= 990.,
                        "{label}: {r:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn remote_and_number_keys_choose_the_same_styles() {
    for (i, style) in Style::ALL.into_iter().enumerate() {
        for code in [49 + i as i32, (1 << 30) | (486 + i as i32)] {
            assert_eq!(Style::key(Keycode::from_i32(code).unwrap()), Some(style));
        }
    }
    for code in [52, 53, (1 << 30) | 489] {
        assert_eq!(Style::key(Keycode::from_i32(code).unwrap()), None);
    }
}

#[test]
fn balanced_stack_centres_logos_in_the_exposed_width_on_both_wings() {
    let prefs = Preferences {
        switcher_clock: true,
        ..Default::default()
    };
    let mut d = dock(&prefs, 0);
    let assets = assets();
    let apps = [
        "netflix",
        "youtube.leanback.v4",
        "amazon",
        "com.apple.appletv",
        "spotify-beehive",
    ];
    d.set_history(Ok(apps.map(|id| App::new(id, id)).into()));
    for focus in 0..apps.len() {
        d.focus(focus, true);
        d.animate(1.);
        let mut cards = d.covers();
        assert_eq!(cards.last().unwrap().index, focus);
        cards.sort_by_key(|c| c.index);
        assert_centered(&d, &cards);
        if focus == 2 {
            let front = cards[focus].rect;
            assert_eq!(front.center(), (960., MID));
            assert!((cards[0].rect.x - 419.094).abs() < 0.001);
            assert!((cards[4].rect.x + cards[4].rect.w - 1500.906).abs() < 0.001);
        }
        for card in &cards {
            let depth = card.index.abs_diff(focus).min(3);
            let r = card.rect;
            assert_eq!(r.w, [298., 264., 238., 226.][depth] * SCALE);
            assert!((r.h - r.w * HOME_TILE_HEIGHT / HOME_TILE_WIDTH).abs() < 0.001);
            assert_eq!(r.center().1, MID);
            let visible = card.exposed();
            if depth != 0 {
                let nearer = &cards[if card.index < focus {
                    card.index + 1
                } else {
                    card.index - 1
                }];
                let overlap =
                    (r.w + nearer.rect.w) / 2. - (r.center().0 - nearer.rect.center().0).abs();
                assert!((overlap - [0., 30., 24., 20.][depth] * SCALE).abs() < 0.001);
                let hidden = [0., 34., 24., 20.][depth] * SCALE;
                assert!((r.w - visible.w - hidden).abs() < 0.001);
            }
            let mut scene = Scene::new();
            d.paint_card(&mut scene, &assets, card);
            let logo = scene
                .draw
                .iter()
                .find_map(|draw| match draw {
                    Draw::Image(_, r, _, true) => Some(r),
                    _ => None,
                })
                .unwrap();
            assert!((logo.center().0 - visible.center().0).abs() < 0.001);
            assert!(depth == 0 || logo.w <= visible.w * 0.74 + 0.001);
        }
    }
}

// Measure the rendered outside edges, including perspective, rather than the
// unprojected card rectangles or the position of the current focus.
fn assert_centered(d: &Dock<'_>, cards: &[Cover]) {
    let first = cards.iter().min_by_key(|c| c.index).unwrap();
    let last = cards.iter().max_by_key(|c| c.index).unwrap();
    let edge = |card: &Cover, side: f32| {
        let dx = side * card.rect.w / 2.;
        card.rect.center().0 + dx / (1. + dx * card.tilt)
    };
    let left = edge(first, -1.);
    let right = 1920. - edge(last, 1.);
    assert!(
        left > d.strip().x + RING && (left - right).abs() < 0.001,
        "{left} vs {right}"
    );
}

#[test]
fn short_stacks_stay_centered_through_focus_changes_in_every_style() {
    for style in Style::ALL {
        for clock in [false, true] {
            let prefs = Preferences {
                switcher_style: style,
                switcher_clock: clock,
                ..Default::default()
            };
            for count in 1..=5 {
                let mut d = dock(&prefs, count);
                for i in 0..count {
                    d.focus(i, true);
                    for t in [0., 0.25, 0.5, 0.75, 1.] {
                        d.animate(t);
                        let cards = d.covers();
                        assert_eq!(cards.len(), count);
                        assert_centered(&d, &cards);
                    }
                }
            }
        }
    }
}

#[test]
fn animated_focus_stays_in_the_strip_with_or_without_the_clock() {
    for clock in [false, true] {
        let prefs = Preferences {
            switcher_clock: clock,
            ..Default::default()
        };
        let mut d = dock(&prefs, 256);
        let margin = if clock { CLOCK_MARGIN } else { STRIP_MARGIN };
        let end = 1920. - margin;
        assert_eq!(d.strip().x, margin);
        assert_eq!(d.strip().x + d.strip().w, end);
        for style in Style::ALL {
            d.style = style;
            for index in [0, 1, 2, 3, 4, 175, 254, 255] {
                d.focus(index, true);
                for t in [0., 0.25, 0.5, 0.75, 1.] {
                    d.animate(t);
                    let cards = d.covers();
                    assert!(cards.len() <= 16);
                    let front = cards.last().unwrap();
                    assert!(front.depth <= 0.5);
                    let r = front.rect;
                    assert!(r.y - RING > 867. && r.y + r.h + RING <= 1030.);
                    assert_eq!(front.opacity(d.strip()), 1.);
                    assert!(d.strip().contains(r.x - RING, MID));
                    assert!(d.strip().contains(r.x + r.w + RING, MID));
                    assert_eq!(d.hit(d.strip().x - 1., MID), None);
                    assert_eq!(d.hit(end, MID), None);
                    assert_eq!(d.hit(r.center().0, MID), Some(front.index));
                    if t == 1. {
                        assert_eq!(front.index, index);
                        assert_eq!((r.w, r.h), (HOME_TILE_WIDTH, HOME_TILE_HEIGHT));
                        assert_eq!(r.y + r.h + RING, 1030.);
                        assert_eq!(d.hit(r.center().0, r.y + 1.), Some(index));
                        assert_eq!(d.hit(r.center().0, r.y - RING - 1.), None);
                    }
                }
            }
        }
    }
}

#[test]
fn partially_exposed_cards_fade_and_hidden_slivers_are_not_clickable() {
    let prefs = Preferences {
        switcher_clock: true,
        ..Default::default()
    };
    let mut d = dock(&prefs, 12);
    d.focus(4, true);
    // Halfway to the fifth card, only a sliver of the eighth fits.
    let end = 1920. - CLOCK_MARGIN;
    d.recents.position = 3.5;
    assert_eq!(d.hit(end - 2., MID), None);
    let cards = d.covers();
    // The left edge is already scrolling. The last visible card on the right is still whole.
    let last = cards.iter().max_by_key(|c| c.index).unwrap();
    assert_eq!(last.index, 6);
    assert_eq!(last.opacity(d.strip()), 1.);

    d.animate(1.);
    let partial = d.covers().into_iter().find(|c| c.index == 7).unwrap();
    let opacity = partial.opacity(d.strip());
    assert!(opacity > 0. && opacity < 1.);
    assert_eq!(d.hit(end - 2., MID), Some(7));
    assert_eq!(d.hit(end + 2., MID), None);
    let draw = d.scene(&assets(), "8:41 PM", "Thu, Oct 22");
    assert!(draw.iter().any(|cmd| matches!(cmd,
        Draw::Shadow(r, _, _, color) if r.x == partial.rect.x && color[3] == 0.55 * opacity
    )));
}

#[test]
fn perspective_matches_the_shader_and_the_front_wins_overlapping_hits() {
    let prefs = Preferences::default();
    let mut d = dock(&prefs, 3);
    d.focus(1, true);
    d.animate(1.);
    for style in [Style::Wings, Style::CoverFlow] {
        d.style = style;
        let cards = d.covers();
        let front = &cards[2];
        for side in &cards[..2] {
            let (x, y) = side.rect.center();
            let half = side.rect.w / 2.;
            let dx = 0.98 * half * side.tilt.signum();
            let w = 1. + dx * side.tilt;
            assert!(side.contains(x + dx / w, y + 0.49 * side.rect.h / w));
            assert!(!side.contains(x + dx / w, y + 0.51 * side.rect.h / w));
            let gap = (x - front.rect.center().0).abs()
                - half / (1. + side.tilt.abs() * half)
                - front.rect.w / 2.;
            if style == Style::Wings {
                assert!((6. ..=12.).contains(&(gap / SCALE - RING)));
            } else {
                assert!((gap / SCALE + 12.).abs() < 0.5);
                let direction = (x - front.rect.center().0).signum();
                let overlap = front.rect.center().0 + direction * (front.rect.w + gap) / 2.;
                assert!(side.contains(overlap, y));
                assert_eq!(d.hit(overlap, y), Some(1));
            }
        }
    }
}

#[test]
fn hovering_an_app_keeps_the_same_hit_and_card_positions() {
    let prefs = Preferences::default();
    let mut d = dock(&prefs, 5);
    let bounds = |d: &Dock<'_>| {
        d.covers()
            .iter()
            .map(|c| (c.index, c.rect.x, c.rect.w, c.tilt))
            .collect::<Vec<_>>()
    };
    let before = bounds(&d);
    let start = d.covers().last().unwrap().rect.x;
    assert_eq!(d.hit(start + 269. * SCALE, MID), Some(0));
    let x = start + 349. * SCALE;
    assert_eq!(d.hit(x, MID), Some(1));
    d.focus(1, false);
    d.animate(1.);
    assert_eq!(d.hit(x, MID), Some(1));
    assert_eq!(before, bounds(&d));
    d.focus(1, true);
    d.animate(0.3);
    assert!(d.recents.position > 0. && d.recents.position < 1.);
    assert_centered(&d, &d.covers());
}

#[test]
fn scrolling_the_input_list_keeps_every_source_reachable_without_moving_the_apps() {
    use crate::switcher::navigation::VISIBLE_INPUTS;
    let prefs = Preferences::default();
    let mut d = dock(&prefs, 5);
    d.focus(2, true);
    d.animate(1.);
    let mut inputs = vec![demo_inventory().inputs.remove(0); 36];
    inputs[35].signal = Some(true);
    d.set_inputs(Ok(inputs));
    d.picker_progress = 1.;
    for index in (0..36).rev().chain(0..36) {
        d.focus(index, true);
        let picker = d.picker.as_ref().unwrap();
        let panel = d.input_panel(picker);
        assert!(panel.y >= 50. && panel.y + panel.h < 388.);
        let first = picker.first;
        assert!((first..first + VISIBLE_INPUTS).contains(&index));
        let rows: Vec<_> = picker.rows(panel).collect();
        assert_eq!(rows.len(), VISIBLE_INPUTS);
        for (i, row) in rows {
            let (x, y) = row.center();
            assert_eq!(d.hit(x, y), Some(i));
            d.focus(i, false);
            assert_eq!(d.hit(x, y), Some(i));
            assert_eq!(d.picker.as_ref().unwrap().first, first);
        }
        assert_eq!(d.hit(panel.x - 1., panel.center().1), None);
        assert_eq!(d.hit(panel.center().0, MID), None);
        assert_eq!(d.recents.selected, 2);
        assert_eq!(d.recents.position, 2.);
    }
}

#[test]
fn empty_or_failed_input_list_never_hits_an_app_or_a_placeholder() {
    let prefs = Preferences::default();
    let mut d = dock(&prefs, 3);
    for result in [Ok(vec![]), Err("offline".into())] {
        d.set_inputs(result);
        d.picker_progress = 1.;
        let picker = d.picker.as_ref().unwrap();
        let (x, y) = d.input_panel(picker).center();
        assert_eq!(d.hit(x, y), None);
        assert_eq!(d.hit(x, MID), None);
        assert!(!picker.status.is_empty());
        assert!(d.scene(&assets(), "", "").iter().any(|cmd| matches!(cmd,
            Draw::Text(text, rect, _, _, true) if text == picker.status && rect.contains(x,y))));
    }
}

#[test]
fn confirmed_removal_tucks_in_place_and_closes_the_gap_in_every_style() {
    for style in Style::ALL {
        for (count, index) in [(2, 0), (5, 2), (5, 4), (30, 13), (30, 29)] {
            let prefs = Preferences {
                switcher_style: style,
                ..Default::default()
            };
            let mut d = dock(&prefs, count);
            d.focus(index, true);
            d.animate(1.);
            let start = d.covers().last().unwrap().rect;
            let next = if index + 1 < count {
                index + 1
            } else {
                index - 1
            };
            let successor = d.apps[next].id.clone();
            d.dismiss();
            d.animate(0.2);
            let early = d.covers();
            assert_eq!(early.last().unwrap().index, index);
            assert!(early.last().unwrap().rect.w < start.w);
            d.animate(0.6);
            let cards = d.covers();
            let leaving = &cards[0];
            assert_eq!(leaving.index, index);
            assert!((leaving.rect.center().0 - start.center().0).abs() < 0.001);
            assert_eq!(leaving.rect.center().1, MID);
            assert!(leaving.rect.w < early.last().unwrap().rect.w);
            let incoming = |cards: &[Cover]| cards.iter().find(|c| c.index == next).unwrap().rect;
            assert!(incoming(&cards).w > incoming(&early).w);
            d.animate(0.999);
            let end = incoming(&d.covers());
            d.animate(1.);
            let front = d.covers().last().unwrap().rect;
            assert!((end.x - front.x).abs() < 0.01 && (end.w - front.w).abs() < 0.01);
            assert_eq!(d.apps[d.recents.selected].id, successor);
            assert_eq!(d.hit(front.center().0, MID), Some(d.recents.selected));
        }
    }
}

#[test]
fn hovered_side_card_keeps_its_projected_origin_as_it_recedes() {
    let prefs = Preferences {
        switcher_style: Style::CoverFlow,
        switcher_clock: true,
        ..Default::default()
    };
    let mut d = dock(&prefs, 5);
    let side = d.covers().into_iter().find(|c| c.index == 2).unwrap();
    d.focus(side.index, false);
    d.dismiss();
    d.animate(0.65);
    let cards = d.covers();
    let leaving = &cards[0];
    assert_eq!(leaving.index, side.index);
    assert!((leaving.rect.center().0 - side.rect.center().0).abs() < 0.001);
    assert!((leaving.rect.w * leaving.tilt - side.rect.w * side.tilt).abs() < 0.001);
    d.animate(1.);
    assert_eq!(d.apps[d.recents.selected].id, "app.3");
}

#[test]
fn input_list_fits_names_and_ports_and_keeps_the_home_status_colors() {
    let assets = assets();
    let mut inputs = demo_inventory().inputs;
    let mut prefs = Preferences::default();
    inputs[0].signal = Some(true);
    inputs[1].signal = Some(false);
    prefs
        .input_modes
        .insert(inputs[2].id.clone(), InputMode::On);
    prefs.set_input_name(&inputs[0].id, "Living room entertainment system");
    prefs.set_input_icon(&inputs[0].id, "switch");
    let mut d = dock(&prefs, 0);
    d.set_inputs(Ok(inputs));
    d.picker_progress = 1.;
    for focus in 0..3 {
        d.focus(focus, true);
        let picker = d.picker.as_ref().unwrap();
        let panel = d.input_panel(picker);
        assert_eq!((panel.w, panel.h), (470., 192.));
        let mut scene = Scene::new();
        d.paint_inputs(&mut scene.draw, &assets, picker, panel);
        for (i, row) in picker.rows(panel) {
            assert_eq!((row.x - panel.x, row.w, row.h), (0., 470., 64.));
            assert_eq!(row.y - panel.y, i as f32 * 64.);
            assert_eq!(d.hit(row.x + 1., row.center().1), Some(i));
            assert_eq!(d.hit(row.center().0, row.y + row.h - 1.), Some(i));
            let input = &picker.inputs[i];
            let items: Vec<_> = scene
                .draw
                .iter()
                .filter(|draw| match draw {
                    Draw::TintedImage(_, r, ..) | Draw::Text(_, r, ..) | Draw::Shape(r, 6., ..) => {
                        row.contains(r.center().0, r.center().1)
                    }
                    _ => false,
                })
                .collect();
            let [
                Draw::TintedImage(path, icon, ..),
                Draw::Text(name, title, style, ..),
                Draw::Text(detail, port, port_style, ..),
                Draw::Shape(dot, 6., 0., color),
            ] = &items[..]
            else {
                panic!("expected an icon, device name, port and connection dot")
            };
            assert!(icon.x + icon.w < title.x && title.x + title.w < dot.x);
            assert!(assets.width(name, *style) <= title.w && style.size >= 21.);
            assert!(assets.width(detail, *port_style) <= port.w && port_style.size >= 18.);
            assert!(dot.x + dot.w < port.x && port.x + port.w < row.x + row.w);
            assert_eq!((dot.w, dot.h), (12., 12.));
            assert_eq!(d.hit(dot.center().0, dot.center().1), Some(i));
            assert_eq!(dot.center().1, port.center().1);
            assert_eq!(*color, view::c(view::input_status_color(input), 1.));
            if i == 0 {
                assert!(path.ends_with("input-switch.lvec") && name.starts_with("Living"));
            } else if i == 2 {
                assert_eq!(name, &input.port);
                assert_ne!(detail, name);
            }
            assert_eq!(
                scene.draw.iter().any(
                    |draw| matches!(draw, Draw::Shape(r,_,0.,_) if r.y == row.y && r.w == row.w)
                ),
                i == focus
            );
        }
    }
}

#[test]
fn clock_is_hidden_by_default_with_and_without_the_list() {
    let prefs: Preferences = serde_json::from_str("{}").unwrap();
    assert!(!prefs.switcher_clock);
    let assets = assets();
    let mut d = dock(&prefs, 5);
    d.focus(2, true);
    d.animate(1.);
    for inputs in [false, true] {
        if inputs {
            d.set_inputs(Ok(demo_inventory().inputs));
            d.picker_progress = 1.;
        }
        assert_eq!(d.strip().center().0, 960.);
        assert_centered(&d, &d.covers());
        let draws = d.scene(&assets, "8:41 PM", "Thu, Oct 22");
        assert!(!draws.iter().any(|draw| matches!(draw,
            Draw::Text(s, ..) if s == "8:41 PM" || s == "Thu, Oct 22"
        )));
    }
}

#[test]
fn combined_panel_fades_the_shelf_and_clock_and_restores_both_on_back() {
    let prefs = Preferences {
        switcher_clock: true,
        ..Default::default()
    };
    let assets = assets();
    let mut d = dock(&prefs, 30);
    d.style = Style::Wings;
    let render = |d: &Dock<'_>| d.scene(&assets, "11:59:59 PM", "quinta-feira, 22 de outubro");
    let apps = render(&d);
    for (i, y, strength) in [(0, 780., 0.83), (1, 806., 0.52)] {
        let Draw::RoundedGradient(r, 0., start, end) = apps[i] else {
            panic!("missing shelf gradient")
        };
        assert_eq!((r.x, r.y, r.w, r.y + r.h), (0., y, 1920., 1080.));
        assert_eq!(start, [0.022, 0.032, 0.056, 0.]);
        assert_eq!(end, [0.022, 0.032, 0.056, strength]);
    }
    assert!(apps.iter().any(|cmd| matches!(cmd,
        Draw::Clip(Some(r)) if r.x == CLOCK_MARGIN && r.x + r.w == 1920. - CLOCK_MARGIN
    )));
    assert!(matches!(apps[apps.len() - 3], Draw::Clip(None)));
    for (draw, dy) in apps[apps.len() - 2..].iter().zip([-17., 23.]) {
        let Draw::Text(label, r, style, ..) = draw else {
            panic!("missing clock")
        };
        assert!(style.align_right && r.x > 1920. - CLOCK_MARGIN && r.x + r.w == 1846.);
        assert_eq!(r.w, 196. * 1.13);
        assert!((r.center().1 - (MID + dy * 1.13)).abs() < 0.001);
        assert!(assets.width(label, *style) <= r.w);
    }
    let positions = |d: &Dock<'_>| {
        d.covers()
            .iter()
            .map(|c| (c.index, c.rect.x, c.rect.y, c.rect.w, c.tilt))
            .collect::<Vec<_>>()
    };
    let initial = positions(&d);
    d.set_inputs(Ok(demo_inventory().inputs));
    for t in [0., 0.5, 1.] {
        d.picker_progress = t;
        let inputs = render(&d);
        let alpha = inputs.iter().find_map(|cmd| match cmd {
            Draw::Text(text, _, _, color, _) if text == "11:59:59 PM" => Some(color[3]),
            _ => None,
        });
        assert_eq!(alpha, (t < 1.).then_some(0.99 * (1. - t)));
        assert_eq!(
            inputs.iter().any(|cmd| matches!(cmd, Draw::Perspective(_))),
            t < 1.
        );
        assert_eq!(positions(&d), initial);
        let front = d.covers().last().unwrap().rect;
        assert_eq!(d.hit(front.center().0, front.center().1), None);
    }
    assert!(!d.pointer(70., 530., true).0);
    assert!(d.pointer(1500., MID, true).0);
    d.picker_progress = 0.;
    assert_eq!(fingerprint(&render(&d)), fingerprint(&apps));
}
