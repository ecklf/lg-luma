use super::*;
use crate::{
    model::{HomeWidget, WidgetPosition},
    renderer::Draw,
    state::Control,
    widgets::{Card, Installed},
};
use luma_widget_runtime::{Action, BUTTON_GAP, Button, Line, Method, Source};

fn list() -> State {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.preferences.show_weather = false;
    let source = Source {
        code: r#"return {name='Studio', size={1,1}, refresh=60, render=function()
            return ui.card {
                ui.text('Studio'),
                ui.button {label='Movie', id='movie', detail='Watch the trailer', action='open'},
                ui.button {label='Light', id='light', action='toggle'},
            }
        end}"#
            .into(),
        actions: BTreeMap::from([
            (
                "open".into(),
                Action::App {
                    app: "netflix".into(),
                },
            ),
            (
                "toggle".into(),
                Action::Endpoint {
                    url: "https://example.invalid/go".into(),
                    lan: false,
                    method: Method::Post,
                },
            ),
        ]),
        ..Default::default()
    };
    let (manifest, rows) = source.run(&json!({}), &json!({})).unwrap();
    state.preferences.lua_widgets.insert(
        0,
        Installed {
            origin: None,
            manifest,
            source,
            enabled: true,
            position: WidgetPosition { column: 0, row: 3 },
            revision: "12345678".into(),
        },
    );
    state.lua_cards.insert(
        0,
        Card {
            rows,
            revision: "12345678".into(),
            ..Default::default()
        },
    );
    state.open(0);
    state
}

fn row(state: &State, id: &str) -> Control {
    controls(state)
        .into_iter()
        .find(|c| matches!(&c.target, Target::LuaItem(0, selection) if selection.item.id == id))
        .unwrap()
}

fn item(state: &mut State, n: usize) -> &mut Button {
    let Line::Button(item) = &mut state.lua_cards.get_mut(&0).unwrap().rows[n] else {
        panic!()
    };
    item
}

#[test]
fn native_rows_follow_list_order_and_keep_home_routes_in_both_directions() {
    for lang in [crate::i18n::Language::En, crate::i18n::Language::He] {
        let mut state = list();
        state.preferences.language = lang;
        let dock = state.focus.clone();
        let first = row(&state, "movie");
        let second = row(&state, "light");
        // Closer than usual, as three lines share one grid row.
        assert_eq!(first.rect.y + first.rect.h + BUTTON_GAP / 2., second.rect.y);
        assert!(first.rect.h >= 32., "{}", first.rect.h);
        assert_eq!(first.rect.h, second.rect.h);
        assert!(matches!(dock, Target::App(_)));
        for (dir, target) in [
            (Direction::Up, &second.target),
            (Direction::Up, &first.target),
            (Direction::Up, &state.first_input_target()),
            (Direction::Down, &first.target),
            (Direction::Down, &second.target),
            (Direction::Down, &dock),
        ] {
            assert!(state.navigate(dir).is_empty());
            assert_eq!(&state.focus, target);
        }
        assert!(state.lua_cards[&0].request.is_none());
        state.inventory.apps.clear();
        state.open(0);
        assert_eq!(state.focus, first.target);
    }
}

#[test]
fn adjacent_lists_have_separate_focus_even_for_identical_item_ids() {
    for lang in [crate::i18n::Language::En, crate::i18n::Language::He] {
        let mut state = list();
        state.preferences.language = lang;
        let mut adjacent = state.preferences.lua_widgets[&0].clone();
        adjacent.position.column = 1;
        adjacent.position.row = 2;
        adjacent.manifest.height = 2;
        state.preferences.lua_widgets.insert(1, adjacent);
        let mut rows = state.lua_cards[&0].rows.clone();
        rows.splice(
            2..2,
            [
                Line::Caption("Interleaved".into()),
                Line::Divider("secondary".into()),
                Line::Text("Other".into()),
            ],
        );
        state.lua_cards.insert(
            1,
            Card {
                rows,
                revision: "12345678".into(),
                ..Default::default()
            },
        );
        let light = row(&state, "light").target;
        state.focus = light.clone();
        let (across, back) = if lang.is_rtl() {
            (Direction::Left, Direction::Right)
        } else {
            (Direction::Right, Direction::Left)
        };
        state.navigate(across);
        assert!(matches!(&state.focus, Target::LuaItem(1, s) if s.item.id == "light"));
        // The other card is nearer, but Up must prefer the same list.
        state.navigate(Direction::Up);
        assert!(matches!(&state.focus, Target::LuaItem(1, s) if s.item.id == "movie"));
        state.navigate(Direction::Down);
        state.navigate(back);
        assert_eq!(state.focus, light);
    }
}

#[test]
fn detail_requires_deliberate_confirmation_and_back_restores_the_item() {
    let mut state = list();
    let movie = row(&state, "movie");
    let (x, y) = movie.rect.center();
    let home = controls(&state);
    assert!(state.web_tap(&home, x, y).is_empty());
    let confirm = Target::LuaAction(0, "movie".into());
    assert_eq!(state.focus, confirm);
    let modal = scene(&state);
    assert_eq!(modal.controls.len(), 2);
    assert!(
        modal
            .draw
            .iter()
            .any(|d| matches!(d, Draw::Text(label, ..) if label == "Watch the trailer"))
    );
    assert!(state.hit_test(&home, x, y).is_none());
    assert!(state.hit_test(&modal.controls, x, y).is_none());
    state.navigate(Direction::Left);
    assert_eq!(state.focus, Target::CloseDialog);
    state.navigate(Direction::Right);
    assert_eq!(state.focus, confirm);
    assert!(state.back().is_empty());
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, movie.target);
    assert!(state.activate().is_empty());
    let (x, y) = modal.require_control(&confirm).rect.center();
    assert_eq!(
        state.web_tap(&modal.controls, x, y),
        vec![Effect::Launch("netflix".into())]
    );
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, movie.target);
    assert!(state.activate().is_empty());
    assert_eq!(state.activate(), vec![Effect::Launch("netflix".into())]);
    assert_eq!(state.focus, movie.target);
}

#[test]
fn detail_paging_wraps_skips_plain_actions_and_preserves_pointer_positions() {
    let mut state = list();
    state.lua_cards.get_mut(&0).unwrap().rows[0] = Line::Button(Button {
        id: "note".into(),
        label: "Note".into(),
        icon: None,
        image: None,
        caption: true,
        state: None,
        value: None,
        color: None,
        detail: Some("A fairly long note. ".repeat(4)),
        action: None,
    });
    let note = row(&state, "note").target;
    let movie = row(&state, "movie").target;
    state.focus = movie.clone();
    assert!(state.activate().is_empty());
    let modal = scene(&state);
    let (x, y) = modal.require_control(&Target::LuaNext).rect.center();
    assert!(state.web_tap(&modal.controls, x, y).is_empty());
    assert_eq!(state.focus, Target::CloseDialog);
    let after = scene(&state);
    assert_eq!(state.hit_test(&after.controls, x, y), Some(Target::LuaNext));
    assert!(
        after
            .draw
            .iter()
            .any(|d| matches!(d, Draw::Text(s, ..) if s == "1 / 2"))
    );
    assert!(state.back().is_empty());
    assert_eq!(state.focus, note);
    assert!(state.activate().is_empty());
    let (x, y) = after.require_control(&Target::LuaPrevious).rect.center();
    assert!(state.web_tap(&after.controls, x, y).is_empty());
    assert_eq!(state.focus, Target::LuaAction(0, "movie".into()));
    assert!(state.back().is_empty());
    assert_eq!(state.focus, movie);
    assert!(state.lua_cards[&0].request.is_none());
}

#[test]
fn ok_held_while_switching_details_cannot_activate_the_new_item() {
    let mut state = list();
    item(&mut state, 2).detail = Some("Toggle light".into());
    state.focus = row(&state, "movie").target;
    assert!(state.activate().is_empty());
    let mut press = Some(crate::Press {
        target: state.focus.clone(),
        start: Instant::now(),
        held: false,
        pointer: false,
        pointer_gap: None,
    });
    crate::sync_press(&mut press, &mut state);
    assert!(state.navigate(Direction::Down).is_empty());
    assert_eq!(state.focus, Target::LuaAction(0, "light".into()));
    assert!(state.activate().is_empty());
    assert!(state.lua_cards[&0].request.is_none());
    crate::sync_press(&mut press, &mut state);
    assert!(press.is_none());
    assert!(state.navigate(Direction::Up).is_empty());
    assert_eq!(state.focus, Target::LuaAction(0, "movie".into()));
    state.navigate(Direction::Down);
    assert!(state.activate().is_empty());
    assert!(state.lua_cards[&0].pending);
    assert_eq!(state.focus, row(&state, "light").target);
}

#[test]
fn pointer_hover_and_hold_are_inert_and_a_request_never_moves_or_repeats() {
    let mut state = list();
    let light = row(&state, "light");
    let (x, y) = light.rect.center();
    let target = state.hit_test(&controls(&state), x, y).unwrap();
    state.pointer_focus(target.clone());
    state.hold();
    assert!(state.overlay.is_none());
    assert!(state.lua_cards[&0].request.is_none());
    state.pressed = Some(target.clone());
    assert_eq!(state.hit_test(&controls(&state), x, y), Some(target));
    assert!(state.activate().is_empty());
    state.pressed = None;
    assert!(state.lua_cards[&0].pending);
    let card = state.lua_cards.get_mut(&0).unwrap();
    assert!(matches!(
        card.request.take(),
        Some(crate::widgets::Invocation::Owner(Action::Endpoint { .. }))
    ));
    assert!(state.activate().is_empty());
    assert!(state.lua_cards[&0].request.is_none());
    let rect = row(&state, "light").rect;
    assert_eq!(
        (rect.x, rect.y, rect.w, rect.h),
        (light.rect.x, light.rect.y, light.rect.w, light.rect.h)
    );
    let card = state.lua_cards.get_mut(&0).unwrap();
    card.pending = false;
    card.action_failed = true;
    state.reconcile_lua_focus();
    let error = state
        .preferences
        .language
        .format("tileFailed", &[("tile", "Studio")]);
    assert!(scene(&state).draw.iter().any(
        |d| matches!(d, Draw::Text(label, r, ..) if label == &error && r.y >= rect.y + rect.h)
    ));
    assert_eq!(row(&state, "light").rect.center(), (x, y));
    assert!(state.activate().is_empty());
    assert!(state.lua_cards[&0].pending);
    assert!(!state.lua_cards[&0].action_failed);
}

#[test]
fn a_removed_detail_or_pager_never_leaves_invisible_focus() {
    let mut state = list();
    item(&mut state, 2).detail = Some("Toggle light".into());
    state.focus = row(&state, "movie").target;
    state.activate();
    state.pointer_focus(Target::LuaNext);
    item(&mut state, 2).detail = None;
    state.reconcile_lua_focus();
    assert_eq!(state.focus, Target::CloseDialog);
    assert!(!state.has_control(&Target::LuaNext));
    state.lua_cards.get_mut(&0).unwrap().rows.remove(1);
    state.reconcile_lua_focus();
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, state.first_content());
    assert!(state.has_control(&state.focus));
}

#[test]
fn a_changed_item_cancels_held_ok_or_pointer_even_if_its_id_survives() {
    for pointer in [false, true] {
        let mut state = list();
        state.focus = row(&state, "light").target;
        let mut press = Some(crate::Press {
            target: state.focus.clone(),
            start: Instant::now(),
            held: false,
            pointer,
            pointer_gap: None,
        });
        crate::sync_press(&mut press, &mut state);
        item(&mut state, 2).action = Some("open".into());
        state.reconcile_lua_focus();
        assert_eq!(state.focus, row(&state, "light").target);
        assert!(state.activate().is_empty());
        crate::sync_press(&mut press, &mut state);
        assert!(press.is_none() && state.pressed.is_none());
        assert_eq!(state.activate(), vec![Effect::Launch("netflix".into())]);
        item(&mut state, 2).label = "New reading".into();
        assert!(
            state.activate().is_empty(),
            "stale scene before reconciliation"
        );
        state.lua_cards.get_mut(&0).unwrap().rows.swap(1, 2);
        state.reconcile_lua_focus();
        assert_eq!(state.focus, row(&state, "light").target);
        assert!(state.lua_cards[&0].request.is_none());
    }
}

#[test]
fn stale_missing_or_unbound_actions_do_not_disable_reading_details() {
    for disable in 0..6 {
        let mut state = list();
        let card = state.lua_cards.get_mut(&0).unwrap();
        match disable {
            0 => card.failed = true,
            1 => card.pending = true,
            2 => card.refreshing = true,
            3 => card.expires = Some(Instant::now()),
            4 => state
                .preferences
                .lua_widgets
                .get_mut(&0)
                .unwrap()
                .source
                .actions
                .clear(),
            _ => {
                item(&mut state, 1).action = None;
                item(&mut state, 2).action = None;
            }
        }
        state.focus = row(&state, "light").target;
        assert!(state.activate().is_empty());
        assert!(state.lua_cards[&0].request.is_none());
        let movie = row(&state, "movie").target;
        state.focus = movie.clone();
        assert!(state.activate().is_empty());
        assert_eq!(state.focus, Target::CloseDialog);
        assert!(!state.has_control(&Target::LuaAction(0, "movie".into())));
        assert!(state.activate().is_empty());
        assert_eq!(state.focus, movie);
    }
}

#[test]
fn a_detail_never_transfers_confirmation_to_a_new_binding_or_hidden_widget() {
    let mut state = list();
    state.focus = row(&state, "movie").target;
    assert!(state.activate().is_empty());
    state.lua_cards.get_mut(&0).unwrap().refreshing = true;
    state.reconcile_lua_focus();
    assert_eq!(state.focus, Target::CloseDialog);
    let confirm = Target::LuaAction(0, "movie".into());
    assert!(!state.has_control(&confirm));
    state.lua_cards.get_mut(&0).unwrap().refreshing = false;
    state.reconcile_lua_focus();
    assert_eq!(state.focus, Target::CloseDialog);
    state.navigate(Direction::Right);
    assert_eq!(state.focus, confirm);
    item(&mut state, 1).action = Some("toggle".into());
    assert!(state.activate().is_empty());
    assert!(state.lua_cards[&0].request.is_none());
    let movie = row(&state, "movie").target;
    assert_eq!(state.focus, movie);
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::LuaDetail { .. })));
    state.apply_web_widget(crate::web_settings::WidgetChange::Remove {
        widget: HomeWidget::Lua(0),
    });
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, state.first_content());
    assert!(!state.has_control(&movie));
    state.focus = movie;
    assert!(state.activate().is_empty());
    assert!(state.lua_cards[&0].request.is_none());
}

#[test]
fn stale_controls_are_inert_away_from_home_and_after_replacement() {
    let mut state = list();
    let light = row(&state, "light").target;
    for page in [Page::Settings, Page::Apps] {
        state.page = page;
        state.focus = light.clone();
        assert!(!state.has_control(&light));
        assert!(state.activate().is_empty());
    }
    state.page = Page::Home;
    state.overlay = Some(Overlay::Settings);
    assert!(state.activate().is_empty());
    state.overlay = None;
    state.preferences.lua_widgets.get_mut(&0).unwrap().revision = "87654321".into();
    assert!(state.activate().is_empty());
    assert!(state.lua_cards[&0].request.is_none());
    assert!(matches!(state.focus, Target::App(_)));
}

/// The list's card with this script instead, two rows high.
fn show(state: &mut State, body: &str) {
    let widget = state.preferences.lua_widgets.get_mut(&0).unwrap();
    widget.source.code = format!(
        "return {{name='House', size={{2,2}}, render=function() return ui.card {{{body}}} end}}"
    );
    widget.position = WidgetPosition { column: 0, row: 1 };
    let (manifest, rows) = widget.source.run(&json!({}), &json!({})).unwrap();
    widget.manifest = manifest;
    state.lua_cards.get_mut(&0).unwrap().rows = rows;
}

const PLAN: &str = "ui.grid {widths={3,1}, ui.image('plan'), ui.column {
    ui.button {label='Living', state='on', action='toggle'},
    ui.button {label='Kitchen', state='unknown', action='toggle'}
}}";

#[test]
fn buttons_beside_a_picture_send_only_what_the_viewer_presses() {
    let mut state = list();
    show(&mut state, PLAN);
    let (living, kitchen) = (row(&state, "Living"), row(&state, "Kitchen"));
    assert_eq!(
        (living.rect.x, living.rect.w),
        (kitchen.rect.x, kitchen.rect.w)
    );
    assert_eq!(living.rect.y + living.rect.h + BUTTON_GAP, kitchen.rect.y);
    // The picture gets three times their width, and is no control.
    let picture = scene(&state)
        .draw
        .into_iter()
        .find_map(|draw| match draw {
            Draw::Shape(rect, 18., ..) if rect.h > 200. => Some(rect),
            _ => None,
        })
        .unwrap();
    assert!((picture.w - 3. * living.rect.w).abs() < 0.1);
    assert!((picture.x + picture.w + BUTTON_GAP - living.rect.x).abs() < 0.1);
    let (x, y) = picture.center();
    assert!(!matches!(
        state.hit_test(&controls(&state), x, y),
        Some(Target::LuaItem(..))
    ));
    state.focus = living.target.clone();
    assert!(state.navigate(Direction::Down).is_empty());
    assert_eq!(state.focus, kitchen.target);
    assert!(state.activate().is_empty());
    assert!(state.lua_cards[&0].request.is_none());
    assert!(state.navigate(Direction::Up).is_empty());
    assert_eq!(state.focus, living.target);
    assert!(state.activate().is_empty());
    assert!(state.lua_cards[&0].request.is_some());
    // Waiting for the answer moves nothing and sends nothing twice.
    assert_eq!(row(&state, "Living").rect.center(), living.rect.center());
    state.lua_cards.get_mut(&0).unwrap().request = None;
    assert!(state.activate().is_empty());
    assert!(state.lua_cards[&0].request.is_none());
}

#[test]
fn an_image_becomes_the_button_once_it_has_loaded() {
    let mut state = list();
    show(
        &mut state,
        "ui.grid {
            ui.button {label='Film', icon='play', image='poster', value='Paused', action='toggle'},
            ui.button {label='Other', image='missing', action='toggle'}
        }",
    );
    let sides = |rect: crate::state::Rect| [rect.x, rect.y, rect.w, rect.h];
    let pictures = |state: &State| {
        let images = scene(state).draw.into_iter().filter_map(|draw| match draw {
            Draw::AppImage(image, rect, ..) if image.key == "poster" => Some(rect),
            _ => None,
        });
        images.collect::<Vec<_>>()
    };
    let says = |state: &State, words: &str| {
        let is = |draw: &Draw| matches!(draw, Draw::Text(text, ..) if text == words);
        scene(state).draw.iter().any(is)
    };
    // Until then it is a button like any other, and so is one whose image never arrives.
    let (before, other) = (row(&state, "Film").rect, row(&state, "Other").rect);
    let edge = before.x + 4.;
    let (x, y) = before.center();
    let hovered = state.hit_test(&controls(&state), edge, y);
    assert_eq!(hovered, Some(row(&state, "Film").target));
    assert!(pictures(&state).is_empty() && says(&state, "Film"));
    let poster = std::sync::Arc::new(crate::app_artwork::Artwork {
        key: "poster".into(),
        pixels: image::RgbaImage::new(200, 300),
        backdrop: [[0; 3]; 2],
    });
    let card = state.lua_cards.get_mut(&0).unwrap();
    card.images.insert("poster".into(), poster);
    let film = row(&state, "Film");
    assert_eq!(sides(row(&state, "Other").rect), sides(other));
    // The poster fits inside the button without shrinking the target under the pointer.
    assert_eq!(sides(film.rect), sides(before));
    assert_eq!(pictures(&state).len(), 1);
    let picture = pictures(&state)[0];
    assert!((picture.w * 1.5 - picture.h).abs() < 0.1);
    assert!((picture.center().0 - x).abs() < 0.1);
    assert!(edge < picture.x);
    let all = controls(&state);
    assert_eq!(state.hit_test(&all, x, y), Some(film.target.clone()));
    assert_eq!(state.hit_test(&all, edge, y), hovered);
    // A poster already has the title on it, so the name only appears with the focus.
    assert!(says(&state, "Paused") && !says(&state, "Film"));
    state.focus = film.target.clone();
    assert!(says(&state, "Paused") && says(&state, "Film"));
    // The focus frames the picture without moving or enlarging the button.
    assert_eq!(sides(row(&state, "Film").rect), sides(film.rect));
    assert!(pictures(&state)[0].w < picture.w);
    assert!(state.activate().is_empty());
    assert!(state.lua_cards[&0].request.is_some());
    // Every large picture says its name, a small one never, so pictures of one size look alike.
    let long = "A film whose name is much longer than its poster is wide";
    let button = |label: &str| format!("ui.button {{label='{label}', image='poster'}}");
    let large = button("Film");
    let narrow = format!(
        "ui.grid {{widths={{1,4}}, {}, ui.text('Rest')}}",
        button("Film")
    );
    for (body, label, shown) in [
        (large, "Film", true),
        (button(long), "A film", true),
        (
            "ui.button {label='Film', image='poster', caption=false}".into(),
            "Film",
            false,
        ),
        (narrow, "Film", false),
    ] {
        show(&mut state, &body);
        let name = if label == "Film" { label } else { long };
        state.focus = row(&state, name).target;
        assert_eq!(pictures(&state).len(), 1);
        let said = scene(&state)
            .draw
            .iter()
            .any(|d| matches!(d, Draw::Text(words, ..) if words.starts_with(label)));
        assert_eq!(said, shown, "{body}");
    }
    // A name that is always there, as the value, is not repeated with the focus.
    show(
        &mut state,
        "ui.button {label='Film', image='poster', value='Film'}",
    );
    state.focus = row(&state, "Film").target;
    let names = scene(&state)
        .draw
        .iter()
        .filter(|d| matches!(d, Draw::Text(words, ..) if words == "Film"))
        .count();
    assert_eq!(names, 1);
}

#[test]
fn the_remote_reaches_every_button_of_a_grid() {
    for lang in [crate::i18n::Language::En, crate::i18n::Language::He] {
        let mut state = list();
        state.preferences.language = lang;
        show(
            &mut state,
            "ui.text('Room'), ui.grid {columns=2,
                ui.button {label='A', action='toggle'}, ui.button {label='B', action='toggle'},
                ui.button {label='C', action='toggle'}, ui.button {label='D', action='toggle'}}",
        );
        let at = |state: &State| match &state.focus {
            Target::LuaItem(_, selection) => selection.item.id.clone(),
            other => format!("{other:?}"),
        };
        let (forth, back) = if lang.is_rtl() {
            (Direction::Left, Direction::Right)
        } else {
            (Direction::Right, Direction::Left)
        };
        state.focus = row(&state, "A").target;
        for (direction, expected) in [
            (forth, "B"),
            (Direction::Down, "D"),
            (back, "C"),
            (Direction::Up, "A"),
        ] {
            state.navigate(direction);
            assert_eq!(at(&state), expected);
        }
    }
}

#[test]
fn a_button_says_its_state_in_words_and_a_failed_press_what_happened() {
    let mut state = list();
    state.preferences.language = crate::i18n::Language::De;
    show(&mut state, PLAN);
    let words = |state: &State| {
        scene(state)
            .draw
            .into_iter()
            .filter_map(|draw| match draw {
                Draw::Text(text, ..) => Some(text),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let shown = words(&state);
    let t = |key: &str| state.preferences.language.t(key).to_owned();
    assert!(shown.contains(&t("stateOn")) && shown.contains(&t("advUnavailable")));
    let failed = "Living konnte nicht gesendet werden.".to_owned();
    assert!(!shown.contains(&failed));
    let before = row(&state, "Living").rect.center();
    let card = state.lua_cards.get_mut(&0).unwrap();
    card.pressed = "Living".into();
    card.action_failed = true;
    assert!(words(&state).contains(&failed));
    // The message covers and moves nothing.
    assert_eq!(row(&state, "Living").rect.center(), before);
}

#[test]
fn rows_a_script_placed_itself_are_never_cut_off() {
    let mut state = list();
    show(
        &mut state,
        "ui.row {top=150, ui.text('Low')}, ui.row {top=20, ui.text('High')}",
    );
    let mut clip = None;
    let mut seen = 0;
    for draw in scene(&state).draw {
        match draw {
            Draw::Clip(rect) => clip = rect,
            Draw::Text(text, rect, ..) if text == "Low" || text == "High" => {
                let clip = clip.unwrap();
                assert!(
                    clip.y <= rect.y && rect.y + rect.h <= clip.y + clip.h,
                    "{text}"
                );
                seen += 1;
            }
            _ => {}
        }
    }
    assert_eq!(seen, 2);
}

#[test]
fn icons_stay_in_the_middle_of_their_circles_at_every_size() {
    let button = "ui.button {label='A', icon='lock', state='on'}";
    let others = "ui.text('x'), ui.text('y'), ui.text('z')";
    let more = "ui.button {label='B'}, ui.button {label='C'}, ui.button {label='D'}";
    let mut sizes = std::collections::BTreeSet::new();
    for body in [
        button.to_owned(),
        format!("ui.grid {{widths={{2.7,1}}, ui.image('plan'), ui.column {{{button}, {more}}}}}"),
        format!("ui.text('Room'), ui.grid {{columns=2, {button}, {others}}}"),
        format!("ui.text('Room'), {button}, {more}"),
        format!("ui.grid {{columns=3, {button}, {others}}}"),
    ] {
        let mut state = list();
        show(&mut state, &body);
        let draw = scene(&state).draw;
        let lock =
            |d: &Draw| matches!(d, Draw::TintedImage(path, ..) if path.ends_with("/lock.lvec"));
        let at = draw.iter().position(lock).unwrap();
        let (Draw::TintedImage(_, icon, ..), Draw::Shape(circle, ..)) = (&draw[at], &draw[at - 1])
        else {
            panic!("{body}");
        };
        assert_eq!(icon.center(), circle.center());
        // Drawing rounds positions, so half a pixel here would move the icon off center.
        for value in [circle.x, circle.y, circle.w, icon.x, icon.y, icon.w] {
            assert_eq!(value.fract(), 0., "{body}");
        }
        sizes.insert(circle.w as u32);
    }
    assert!(sizes.len() > 1, "{sizes:?}");
}
