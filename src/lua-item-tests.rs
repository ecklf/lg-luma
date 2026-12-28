use super::*;
use crate::{
    model::{HomeWidget, WidgetPosition},
    renderer::Draw,
    state::Control,
    widgets::{Card, Installed},
};
use luma_widget_runtime::{Action, Line, Method, Source};

fn list() -> State {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.preferences.show_weather = false;
    let source = Source {
        code: r#"return {name='Studio', size={1,1}, refresh=60, render=function()
            return ui.card {
                ui.text('Studio'),
                ui.item('Movie', {id='movie', detail='Watch the trailer', action='open'}),
                ui.item('Light', {id='light', action='toggle'}),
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

fn item(state: &mut State, n: usize) -> &mut luma_widget_runtime::Item {
    let Line::Item(item) = &mut state.lua_cards.get_mut(&0).unwrap().rows[n] else {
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
        assert_eq!(first.rect.y + first.rect.h, second.rect.y);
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
    state.lua_cards.get_mut(&0).unwrap().rows[0] = Line::Item(luma_widget_runtime::Item {
        tile: None,
        id: "note".into(),
        label: "Note".into(),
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

#[test]
fn buttons_beside_a_picture_stack_on_the_right_and_keep_their_navigation() {
    let mut state = list();
    let widget = state.preferences.lua_widgets.get_mut(&0).unwrap();
    widget.source.code = r#"return {name='House', size={2,2}, render=function()
        return ui.card {
            side={width=0.6, ui.image('plan', {width=320,height=192})},
            ui.item('Living room · on', {id='living', action='toggle'}),
            ui.item('Kitchen · off', {id='kitchen', action='toggle'})
        }
    end}"#
        .into();
    widget.position = WidgetPosition { column: 0, row: 1 };
    let (manifest, rows) = widget.source.run(&json!({}), &json!({})).unwrap();
    widget.manifest = manifest;
    state.lua_cards.get_mut(&0).unwrap().rows = rows;
    let (living, kitchen) = (row(&state, "living"), row(&state, "kitchen"));
    assert_eq!(
        (living.rect.x, living.rect.w),
        (kitchen.rect.x, kitchen.rect.w)
    );
    assert!(living.rect.y + living.rect.h <= kitchen.rect.y);
    // The picture waits for its image as a placeholder, entirely left of the buttons.
    let picture = scene(&state)
        .draw
        .into_iter()
        .find_map(|draw| match draw {
            Draw::Shape(rect, 8., ..) if rect.h == 192. => Some(rect),
            _ => None,
        })
        .unwrap();
    assert_eq!(picture.w, 320.);
    assert!(picture.x + picture.w < living.rect.x);
    let middle = |r: crate::state::Rect| r.y + r.h / 2.;
    let buttons = (living.rect.y + kitchen.rect.y + kitchen.rect.h) / 2.;
    assert!((middle(picture) - buttons).abs() < 1.);
    state.focus = living.target;
    assert!(state.navigate(Direction::Down).is_empty());
    assert_eq!(state.focus, kitchen.target);
    assert!(state.navigate(Direction::Up).is_empty());
    assert_eq!(state.focus, row(&state, "living").target);
}

#[test]
fn tiles_are_square_and_send_only_what_the_viewer_presses() {
    let mut state = list();
    let widget = state.preferences.lua_widgets.get_mut(&0).unwrap();
    widget.source.code = r#"return {name='House', size={2,2}, render=function()
        return ui.card {
            side=ui.image('plan', {width=412,height=248}),
            ui.tile('Living', {id='living', state='on', action='toggle'}),
            ui.tile('Kitchen', {id='kitchen', state='unknown'})
        }
    end}"#
        .into();
    widget.position = WidgetPosition { column: 0, row: 1 };
    let (manifest, rows) = widget.source.run(&json!({}), &json!({})).unwrap();
    widget.manifest = manifest;
    state.lua_cards.get_mut(&0).unwrap().rows = rows;
    let (living, kitchen) = (row(&state, "living"), row(&state, "kitchen"));
    assert_eq!(living.rect.w, living.rect.h);
    assert_eq!(
        (living.rect.x, living.rect.w),
        (kitchen.rect.x, kitchen.rect.w)
    );
    assert!(living.rect.y + living.rect.h < kitchen.rect.y);
    // The picture is no control.
    let beside = (living.rect.x - 60., living.rect.y + 40.);
    assert!(!matches!(
        state.hit_test(&controls(&state), beside.0, beside.1),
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
    assert_eq!(row(&state, "living").rect.center(), living.rect.center());
    state.lua_cards.get_mut(&0).unwrap().request = None;
    assert!(state.activate().is_empty());
    assert!(state.lua_cards[&0].request.is_none());
}
