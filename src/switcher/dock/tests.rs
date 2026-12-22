use super::*;
use crate::{
    model::{App, InputMode, Preferences, demo_inventory},
    renderer::fingerprint,
};
use sdl2::keyboard::Keycode;

fn assets() -> Assets {
    Assets {
        root: Default::default(),
        version: "test".into(),
        metrics: Default::default(),
        artwork: crate::app_artwork::Service::new(false),
    }
}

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
            assert_eq!(front.center(), (834., 921.));
            assert!((front.w - 375.48).abs() < 0.001 && (front.h - 211.2075).abs() < 0.001);
            assert!((cards[0].rect.x - 81.78).abs() < 0.001);
            assert!((cards[4].rect.x + cards[4].rect.w - 1586.22).abs() < 0.001);
        }
        for card in &cards {
            let depth = card.index.abs_diff(focus).min(3);
            let r = card.rect;
            assert_eq!(r.w, [298., 264., 238., 226.][depth] * SCALE);
            assert!((r.h - r.w * 9. / 16.).abs() < 0.001);
            assert_eq!(r.center().1, 921.);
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
    let strip = d.strip();
    let left = edge(first, -1.) - strip.x;
    let right = strip.x + strip.w - edge(last, 1.);
    assert!(
        left > RING && (left - right).abs() < 0.001,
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
        let end = if clock {
            CLOCK_STRIP_END
        } else {
            1920. - STRIP_MARGIN
        };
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
                    assert!(r.y - RING > 810. && r.y + r.h + RING < 1031.);
                    assert_eq!(front.opacity(d.strip()), 1.);
                    assert!(d.strip().contains(r.x - RING, MID));
                    assert!(d.strip().contains(r.x + r.w + RING, MID));
                    assert_eq!(d.hit(d.strip().x - 1., MID), None);
                    assert_eq!(d.hit(end, MID), None);
                    assert_eq!(d.hit(r.center().0, MID), Some(front.index));
                    if t == 1. {
                        assert_eq!(front.index, index);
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
    d.focus(2, true);
    d.animate(1.);
    assert_eq!(d.hit(CLOCK_STRIP_END - 2., MID), None);
    assert!(d.covers().iter().all(|c| c.opacity(d.strip()) == 1.));

    d.recents.position = 2.5;
    let partial = d.covers().into_iter().find(|c| c.index == 5).unwrap();
    let opacity = partial.opacity(d.strip());
    assert!(opacity > 0. && opacity < 1.);
    assert_eq!(d.hit(CLOCK_STRIP_END - 2., MID), Some(5));
    assert_eq!(d.hit(CLOCK_STRIP_END + 2., MID), None);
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
fn hovering_a_neighbour_keeps_the_same_hit_and_card_positions_on_both_rows() {
    let prefs = Preferences::default();
    let mut d = dock(&prefs, 5);
    for inputs in [false, true] {
        if inputs {
            d.style = Style::CoverFlow;
            d.set_inputs(Ok(demo_inventory().inputs));
            d.row_progress = 1.;
        }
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
        let position = d.row().position;
        assert!(position > 0. && position < 1.);
        assert_centered(&d, &d.covers());
    }
}

#[test]
fn long_input_rows_reveal_the_last_source_without_reusing_the_app_layout() {
    let prefs = Preferences::default();
    let mut d = dock(&prefs, 1);
    let mut inputs = vec![demo_inventory().inputs.remove(0); 36];
    inputs[35].signal = Some(true);
    d.set_inputs(Ok(inputs));
    d.row_progress = 1.;
    for style in Style::ALL {
        d.style = style;
        for index in [35, 23, 0] {
            d.focus(index, true);
            d.animate(1.);
            let cards = d.covers();
            assert!(cards.len() < 10 && cards.iter().all(|c| c.tilt == 0.));
            let r = cards.last().unwrap().rect;
            assert_eq!(d.hit(r.center().0, MID), Some(index));
            let end = 1920. - STRIP_MARGIN;
            assert!(r.x - RING > STRIP_MARGIN && r.x + r.w + RING < end);
            match index {
                0 => assert!((r.x - STRIP_MARGIN - GUTTER).abs() < 0.001),
                35 => {
                    assert!((end - r.x - r.w - GUTTER).abs() < 0.001);
                    assert_eq!(d.hit(1800., MID), Some(index));
                }
                _ => assert_eq!(r.center().0, d.strip().center().0),
            }
        }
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
            assert_eq!(d.apps[d.row().selected].id, successor);
            assert_eq!(d.hit(front.center().0, MID), Some(d.row().selected));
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
    assert_eq!(d.apps[d.row().selected].id, "app.3");
}

#[test]
fn inputs_fit_both_lines_and_keep_a_native_status_dot_at_every_depth() {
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
    d.row_progress = 1.;
    for focus in 0..3 {
        d.focus(focus, true);
        d.animate(1.);
        for card in d.covers() {
            let input = &d.inputs().unwrap()[card.index];
            let mut scene = Scene::new();
            d.paint_card(&mut scene, &assets, &card);
            let [
                _,
                _,
                Draw::TintedImage(path, icon, ..),
                Draw::Text(name, title, style, ..),
                Draw::Text(detail, port, port_style, ..),
                ..,
                Draw::Shape(dot, 3., 0., color),
            ] = &scene.draw[..]
            else {
                panic!("expected an icon, two labels and a dot after the depth shading");
            };
            let visible = card.exposed();
            let left = icon.x - visible.x;
            let right = visible.x + visible.w - (title.x + title.w - 3.);
            assert!(left >= 25. * SCALE && (left - right).abs() < 0.001);
            assert!(assets.width(name, *style) < title.w);
            assert!(assets.width(detail, *port_style) < port.w);
            assert!(style.size >= 17. * SCALE && port_style.size >= 15. * SCALE);
            if card.index == 1 && focus == 1 {
                assert_eq!(icon.h, 47. * SCALE);
                assert_eq!(style.size, 25. * SCALE);
                assert_eq!(port_style.size, 20. * SCALE);
            }
            assert_eq!((dot.w, dot.h), (6., 6.));
            assert_eq!(dot.center().1, port.center().1);
            assert_eq!(dot.x + 13. * SCALE, port.x);
            assert_eq!(*color, view::c(view::input_status_color(input), 1.));
            if card.index == 0 {
                assert!(path.ends_with("input-switch.lvec") && name.starts_with("Living"));
            } else if card.index == 2 {
                assert_eq!(name, &input.port);
                assert_ne!(detail, name);
            }
        }
    }
}

#[test]
fn clock_is_hidden_by_default_and_both_rows_use_the_full_shelf() {
    let prefs: Preferences = serde_json::from_str("{}").unwrap();
    assert!(!prefs.switcher_clock);
    let assets = assets();
    let mut d = dock(&prefs, 5);
    d.focus(2, true);
    d.animate(1.);
    for inputs in [false, true] {
        if inputs {
            d.set_inputs(Ok(demo_inventory().inputs));
            d.row_progress = 1.;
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
fn row_switch_keeps_both_soft_gradients_and_the_clock_fixed() {
    let prefs = Preferences {
        switcher_clock: true,
        ..Default::default()
    };
    let assets = assets();
    let mut d = dock(&prefs, 30);
    d.style = Style::Wings;
    let render = |d: &Dock<'_>| d.scene(&assets, "11:59:59 PM", "quinta-feira, 22 de outubro");
    let apps = render(&d);
    for (i, y, strength) in [(0, 670., 0.83), (1, 706., 0.52)] {
        let Draw::RoundedGradient(r, 0., start, end) = apps[i] else {
            panic!("missing shelf gradient")
        };
        assert_eq!((r.x, r.y, r.w, r.y + r.h), (0., y, 1920., 1080.));
        assert_eq!(start, [0.022, 0.032, 0.056, 0.]);
        assert_eq!(end, [0.022, 0.032, 0.056, strength]);
    }
    assert!(apps.iter().any(|cmd| matches!(cmd,
        Draw::Clip(Some(r)) if r.x == STRIP_MARGIN && r.x + r.w == CLOCK_STRIP_END
    )));
    assert!(matches!(apps[apps.len() - 3], Draw::Clip(None)));
    let clock = |scene: &[Draw]| fingerprint(&scene[scene.len() - 2..]);
    for (draw, dy) in apps[apps.len() - 2..].iter().zip([-17., 23.]) {
        let Draw::Text(label, r, style, ..) = draw else {
            panic!("missing clock")
        };
        assert!(style.align_right && r.x > CLOCK_STRIP_END && r.x + r.w == 1846.);
        assert_eq!(r.w, 196. * 1.13);
        assert!((r.center().1 - (921. + dy * 1.13)).abs() < 0.001);
        assert!(assets.width(label, *style) <= r.w);
    }
    d.set_inputs(Ok(demo_inventory().inputs));
    for t in [0., 0.5, 1.] {
        d.row_progress = t;
        let inputs = render(&d);
        assert_eq!(fingerprint(&apps[..2]), fingerprint(&inputs[..2]));
        assert_eq!(clock(&apps), clock(&inputs));
        assert!(!inputs.iter().any(|cmd| matches!(cmd, Draw::Perspective(_))));
        let cards = d.covers();
        assert_centered(&d, &cards);
        let front = cards.last().unwrap().rect;
        assert_eq!((front.w, front.h), (298. * SCALE, 167.625 * SCALE));
        assert_eq!(d.hit(front.center().0, front.center().1), Some(0));
    }
    assert!(d.close_picker());
    d.row_progress = 0.;
    assert_eq!(fingerprint(&render(&d)), fingerprint(&apps));
}
