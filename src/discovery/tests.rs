use super::*;
use crate::discovery::home::JellyfinHomeRow;
use crate::discovery::model::{ContentItem, ContentKind, ContentRef, Provider};
use crate::jellyfin::{Command, Event};
use crate::state::Effect;
use crate::state::{Direction, Overlay, Page, State, Target};
use crate::view;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn ready_state() -> State {
    let preferences = crate::model::Preferences {
        jellyfin_server_url: "http://jellyfin.local".into(),
        jellyfin_server_name: "Home Jellyfin".into(),
        jellyfin_account_name: "Alex".into(),
        jellyfin_account_id: "test-account".into(),
        ..crate::model::Preferences::default()
    };
    let mut state = State::new(preferences);
    state.set_inventory(crate::model::demo_inventory(), None);
    state
}

fn test_scene(state: &State) -> view::Scene {
    let assets = view::Assets {
        root: PathBuf::new(),
        version: "test".into(),
        metrics: BTreeMap::new(),
        artwork: crate::app_artwork::Service::new(false),
    };
    view::scene(state, &assets, time::OffsetDateTime::UNIX_EPOCH)
}

fn controls(state: &State) -> Vec<crate::state::Control> {
    test_scene(state).controls
}

fn expand_home(state: &mut State) {
    state.open(1);
    state.drawer_visibility = 1.;
    state.focus = state.first_content();
}

fn text(draw: &[crate::renderer::Draw]) -> Vec<String> {
    draw.iter()
        .filter_map(|command| match command {
            crate::renderer::Draw::Text(value, ..) => Some(value.clone()),
            _ => None,
        })
        .collect()
}

fn full_screen_image(draw: &[crate::renderer::Draw], expected: &str) -> bool {
    draw.iter().any(|command| {
        matches!(
            command,
            crate::renderer::Draw::Image(path, rect, 0., false)
                if path == expected && rect.w == 1920. && rect.h == 1080.
        )
    })
}

fn full_screen_tinted(draw: &[crate::renderer::Draw], expected: &str) -> Option<f32> {
    draw.iter().find_map(|command| match command {
        crate::renderer::Draw::TintedImage(path, rect, 0., false, tint)
            if path == expected && rect.w == 1920. && rect.h == 1080. =>
        {
            Some(tint[3])
        }
        _ => None,
    })
}

#[test]
fn mock_providers_cover_required_examples_without_launch_knowledge() {
    let items = providers::all_items(Scenario::Ready);
    let ids: Vec<_> = items.iter().map(|item| item.id.as_str()).collect();
    for required in [
        "jellyfin-movie",
        "jellyfin-episode",
        "immich-photo",
        "immich-album",
        "youtube-rust-tv",
    ] {
        assert!(ids.contains(&required), "missing mock item {required}");
    }
    let episode = providers::find_item(Scenario::Ready, "jellyfin-episode").unwrap();
    assert!(episode.progress.is_some_and(|value| value > 0.5));
    assert!(
        providers::find_item(Scenario::MissingArtwork, "jellyfin-movie")
            .unwrap()
            .missing_artwork
    );

    assert!(
        providers::catalog(Scenario::Loading)
            .iter()
            .all(|row| matches!(row.state, providers::RowState::Loading))
    );
    assert!(
        providers::catalog(Scenario::Empty)
            .iter()
            .all(|row| matches!(row.state, providers::RowState::Empty))
    );
    let error_rows = providers::catalog(Scenario::ProviderError);
    assert!(
        error_rows
            .iter()
            .any(|row| matches!(row.state, providers::RowState::Error(_)))
    );
    assert!(
        error_rows
            .iter()
            .any(|row| matches!(row.state, providers::RowState::Ready(_)))
    );
}

#[test]
fn adapters_build_requests_and_resolver_intersects_installed_apps() {
    let movie = providers::find_item(Scenario::Ready, "jellyfin-movie").unwrap();
    let installed = installed_app_ids(Scenario::Ready);
    let mut preferred = BTreeMap::new();
    preferred.insert(
        "jellyfin:jellyfin-movie".to_string(),
        "org.jellyfin.webos".to_string(),
    );
    let choices = resolver::resolve(&movie, &installed, &preferred);
    assert_eq!(
        choices.len(),
        2,
        "Jellyfin item must offer at least two mock apps"
    );
    let litefin = choices
        .iter()
        .find(|app| app.app_id == "org.litefin.app")
        .unwrap();
    assert_eq!(litefin.handoff, playback::Handoff::Item);
    assert_eq!(
        litefin.request.params,
        serde_json::json!({ "itemId": "mock-matrix-001", "play": true })
    );
    assert!(!litefin.preferred);
    let jellyfin = choices
        .iter()
        .find(|app| app.app_id == "org.jellyfin.webos")
        .unwrap();
    assert_eq!(jellyfin.handoff, playback::Handoff::AppOnly);
    assert_eq!(jellyfin.request.params, serde_json::json!({}));
    assert!(jellyfin.preferred);

    let video = providers::find_item(Scenario::Ready, "youtube-rust-tv").unwrap();
    let youtube = resolver::resolve(&video, &installed, &preferred);
    assert_eq!(youtube.len(), 1);
    assert_eq!(
        youtube[0].request.params,
        serde_json::json!({ "contentTarget": "v=F8PGWLvn1mQ" })
    );

    let photo = providers::find_item(Scenario::Ready, "immich-photo").unwrap();
    let immich = resolver::resolve(&photo, &installed, &preferred);
    assert_eq!(immich.len(), 1);
    assert_eq!(immich[0].handoff, playback::Handoff::AppOnly);
    assert_eq!(immich[0].request.params, serde_json::json!({}));

    assert!(
        resolver::resolve(
            &movie,
            &installed_app_ids(Scenario::NoCompatibleApp),
            &preferred
        )
        .is_empty()
    );
}

#[test]
fn state_mock_flow_records_launch_and_remembers_preference() {
    let mut state = ready_state();
    state.open_discovery();
    assert!(matches!(state.overlay, Some(Overlay::Discover)));
    assert_eq!(state.focus, Target::DiscoverItem("jellyfin-movie".into()));

    state.activate();
    assert_eq!(
        state.discovery.selected_item.as_deref(),
        Some("jellyfin-movie")
    );
    assert_eq!(state.focus, Target::DiscoverApp("org.litefin.app".into()));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(
        state.focus,
        Target::DiscoverApp("org.jellyfin.webos".into())
    );
    let effects = state.activate();
    assert_eq!(effects, vec![crate::state::Effect::Save]);
    assert!(state.discovery.selected_item.is_none());
    assert_eq!(state.focus, Target::DiscoverItem("jellyfin-movie".into()));
    let recorded = state.discovery.launcher.last().unwrap();
    assert_eq!(recorded.app_id, "org.jellyfin.webos");
    assert_eq!(recorded.request.app_id, "org.jellyfin.webos");
    assert_eq!(recorded.request.params, serde_json::json!({}));
    assert_eq!(
        state
            .preferences
            .discovery_preferred_apps
            .get("jellyfin:jellyfin-movie"),
        Some(&"org.jellyfin.webos".to_string())
    );
    assert!(
        state
            .notice
            .as_ref()
            .unwrap()
            .0
            .contains("Mock launch recorded")
    );

    // Reopening details focuses the remembered preferred app.
    state.activate();
    assert_eq!(
        state.focus,
        Target::DiscoverApp("org.jellyfin.webos".into())
    );
    state.back();
    assert_eq!(state.focus, Target::DiscoverItem("jellyfin-movie".into()));
    state.back();
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, state.first_content());

    // D-pad navigation reaches another provider and records its adapter request.
    state.open_discovery();
    state.direction(Direction::Right, &controls(&state));
    state.direction(Direction::Down, &controls(&state));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::DiscoverItem("youtube-launcher".into()));
    state.activate();
    assert_eq!(
        state.focus,
        Target::DiscoverApp("youtube.leanback.v4".into())
    );
    state.activate();
    let recorded = state.discovery.launcher.last().unwrap();
    assert_eq!(recorded.app_id, "youtube.leanback.v4");
    assert_eq!(
        recorded.request.params,
        serde_json::json!({ "contentTarget": "v=dQw4w9WgXcQ" })
    );
}

#[test]
fn discovery_horizontal_row_reveals_focused_card() {
    let mut state = ready_state();
    state.open_discovery();
    for _ in 0..5 {
        state.direction(Direction::Right, &controls(&state));
    }
    assert_eq!(state.focus, Target::DiscoverItem("jellyfin-extra-3".into()));
    let scene = test_scene(&state);
    let focused = scene
        .controls
        .iter()
        .find(|control| control.target == state.focus)
        .unwrap();
    assert!(focused.rect.x >= 84. && focused.rect.x + focused.rect.w <= 1836.);
    assert!(
        !scene
            .controls
            .iter()
            .any(|control| control.target == Target::DiscoverItem("jellyfin-movie".into()))
    );
}

#[test]
fn discovery_scenarios_render_explicit_states() {
    let mut state = ready_state();
    state.set_discovery_scenario(Scenario::Loading);
    state.open_discovery();
    assert_eq!(state.focus, Target::DiscoverBack);
    let scene = test_scene(&state);
    assert!(
        text(&scene.draw)
            .iter()
            .any(|line| line.contains("Loading content"))
    );

    state.set_discovery_scenario(Scenario::Empty);
    state.open_discovery();
    assert_eq!(state.focus, Target::DiscoverRetry);
    let scene = test_scene(&state);
    assert!(
        text(&scene.draw)
            .iter()
            .any(|line| line.contains("Nothing to discover yet"))
    );

    state.set_discovery_scenario(Scenario::ProviderError);
    state.open_discovery();
    let scene = test_scene(&state);
    let labels = text(&scene.draw);
    assert!(
        labels
            .iter()
            .any(|line| line.contains("Provider unavailable"))
    );
    assert!(
        scene
            .controls
            .iter()
            .any(|control| control.target == Target::DiscoverRetry)
    );

    state.set_discovery_scenario(Scenario::MissingArtwork);
    state.open_discovery();
    let scene = test_scene(&state);
    assert!(
        text(&scene.draw)
            .iter()
            .any(|line| line.contains("Artwork unavailable"))
    );

    state.set_discovery_scenario(Scenario::NoCompatibleApp);
    state.open_discovery();
    state.activate();
    assert_eq!(state.focus, Target::DiscoverClose);
    let scene = test_scene(&state);
    assert!(
        text(&scene.draw)
            .iter()
            .any(|line| line.contains("No compatible app installed"))
    );
    assert!(
        scene
            .controls
            .iter()
            .all(|control| control.target == Target::DiscoverClose)
    );
}

#[test]
fn home_removes_discover_pill_and_settings_down_reaches_feed_content() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.open(0);
    assert_eq!(state.focus, Target::App("netflix".into()));
    let scene = test_scene(&state);
    assert!(!text(&scene.draw).iter().any(|line| line == "Discover"));
    assert!(
        scene.controls.iter().all(|control| control.rect.y >= 108.
            || matches!(control.target, Target::SettingsMenu | Target::Input(_))),
        "controls above y=120 remain only header inputs and the clock/Settings menu"
    );
    state.focus = Target::SettingsMenu;
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::App("netflix".into()));
    state.direction(Direction::Up, &controls(&state));
    assert!(
        matches!(state.focus, Target::Input(_) | Target::SettingsMenu),
        "Up from the feed returns to the header controls"
    );

    // Header Down keeps reaching weather setup when it is still unconfigured.
    state.preferences.show_weather = true;
    state.preferences.weather_location = None;
    state.open(0);
    state.focus = Target::SettingsMenu;
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::WeatherConfigure);
}

#[test]
fn legacy_discovery_preferences_migrate_unanimous_jellyfin_default_and_clear_map() {
    let mut preferences = crate::model::Preferences::default();
    preferences
        .discovery_preferred_apps
        .insert("jellyfin:jellyfin-movie".into(), "org.litefin.app".into());
    preferences
        .discovery_preferred_apps
        .insert("jellyfin:jellyfin-extra-0".into(), "org.litefin.app".into());
    preferences.discovery_preferred_apps.insert(
        "immich:jellyfin-movie".into(),
        "com.seeky91.immichtv".into(),
    );
    preferences
        .discovery_preferred_apps
        .insert("youtube:abc/def:123".into(), "youtube.leanback.v4".into());
    preferences
        .discovery_preferred_apps
        .insert("bad key".into(), "org.litefin.app".into());
    preferences
        .discovery_preferred_apps
        .insert("youtube:youtube-rust-tv".into(), "bad app".into());
    preferences.sanitize();
    assert!(preferences.discovery_preferred_apps.is_empty());
    assert_eq!(preferences.jellyfin_playback_app, "org.litefin.app");

    let mut conflicting = crate::model::Preferences::default();
    conflicting
        .discovery_preferred_apps
        .insert("jellyfin:a".into(), "org.litefin.app".into());
    conflicting
        .discovery_preferred_apps
        .insert("jellyfin:b".into(), "org.jellyfin.webos".into());
    conflicting.sanitize();
    assert!(conflicting.discovery_preferred_apps.is_empty());
    assert!(conflicting.jellyfin_playback_app.is_empty());

    let mut legacy: crate::model::Preferences =
        serde_json::from_value(serde_json::json!({ "hour_24": true })).unwrap();
    legacy.sanitize();
    assert!(legacy.discovery_preferred_apps.is_empty());
    assert!(legacy.jellyfin_playback_app.is_empty());
    assert_eq!(
        legacy.jellyfin_home_rows,
        crate::model::JellyfinHomeRows::default()
    );
    assert_eq!(legacy.clock_hour_24, Some(true));
}

#[test]
fn pointer_focus_does_not_shift_a_scrolled_row_under_the_cursor() {
    let mut state = ready_state();
    state.open_discovery();
    for _ in 0..5 {
        state.direction(Direction::Right, &controls(&state));
    }
    assert_eq!(state.focus, Target::DiscoverItem("jellyfin-extra-3".into()));
    let before = test_scene(&state);
    let target = Target::DiscoverItem("jellyfin-extra-0".into());
    let before_rect = before
        .controls
        .iter()
        .find(|control| control.target == target)
        .unwrap()
        .rect;
    state.pointer_focus(target.clone());
    assert_eq!(state.focus, target);
    let after = test_scene(&state);
    let after_rect = after
        .controls
        .iter()
        .find(|control| control.target == target)
        .unwrap()
        .rect;
    assert_eq!(
        (before_rect.x, before_rect.y, before_rect.w, before_rect.h),
        (after_rect.x, after_rect.y, after_rect.w, after_rect.h)
    );
    assert!(
        !after
            .controls
            .iter()
            .any(|control| control.target == Target::DiscoverItem("jellyfin-movie".into())),
        "hovering a visible card must not pull the row back to column zero"
    );
    let (x, y) = after_rect.center();
    assert_eq!(state.hit_test(&after.controls, x, y), Some(target));
}

#[test]
fn back_and_retry_follow_their_visual_left_right_order() {
    let mut state = ready_state();
    state.set_discovery_scenario(Scenario::Empty);
    state.open_discovery();
    assert_eq!(state.focus, Target::DiscoverRetry);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::DiscoverBack);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::DiscoverRetry);

    state.set_discovery_scenario(Scenario::ProviderError);
    state.open_discovery();
    assert_eq!(state.focus, Target::DiscoverItem("immich-photo".into()));
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::DiscoverBack);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::DiscoverRetry);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::DiscoverBack);
}

#[test]
fn details_disable_topbar_controls_and_use_panel_modal_bounds() {
    let mut state = ready_state();
    state.open_discovery();
    state.activate();
    assert_eq!(
        state.discovery.selected_item.as_deref(),
        Some("jellyfin-movie")
    );
    let scene = test_scene(&state);
    assert!(
        !scene
            .controls
            .iter()
            .any(|control| matches!(control.target, Target::DiscoverBack | Target::DiscoverRetry)),
        "inert topbar buttons must not be pointer controls while details are open"
    );
    assert!(scene.controls.iter().all(|control| matches!(
        control.target,
        Target::DiscoverApp(_) | Target::DiscoverClose
    )));
    assert_eq!(
        scene.modal.map(|r| (r.x, r.y, r.w, r.h)),
        Some((260., 132., 1400., 574.))
    );
    assert!(
        text(&scene.draw).iter().any(|line| line == "Default"),
        "first compatible app is clearly marked as the fallback default"
    );
}

#[test]
fn discovery_preferences_migrate_and_clear_even_large_legacy_maps() {
    let mut preferences = crate::model::Preferences::default();
    for index in 0..300 {
        preferences
            .discovery_preferred_apps
            .insert(format!("jellyfin:item-{index}"), "org.litefin.app".into());
    }
    preferences.sanitize();
    assert!(preferences.discovery_preferred_apps.is_empty());
    assert_eq!(preferences.jellyfin_playback_app, "org.litefin.app");
}

#[test]
fn jellyfin_home_rows_are_fixed_ordered_and_omit_disabled_empty_or_disconnected() {
    let rows = home::mock_rows();
    assert_eq!(
        rows.iter().map(|row| row.kind).collect::<Vec<_>>(),
        home::JellyfinHomeRow::ALL
    );
    let continue_row = &rows[0];
    assert!(
        continue_row
            .items
            .iter()
            .all(|item| item.progress.is_some())
    );
    assert_eq!(continue_row.items[0].id, "jellyfin-episode");
    assert!(continue_row.items[0].title.contains("The Bear"));
    assert_eq!(continue_row.items.len(), 3);
    assert!(rows[1].items.iter().all(|item| item.kind
        == crate::discovery::model::ContentKind::Episode
        && item.progress.is_none()));
    assert_eq!(
        rows[1]
            .items
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        [
            "jellyfin-next-bear",
            "jellyfin-next-severance",
            "jellyfin-next-tlou"
        ]
    );
    assert_eq!(rows[1].items[0].title, "The Bear");
    assert_eq!(rows[1].items[0].subtitle, "S2 E8 · 26m");
    assert!(
        rows[1]
            .items
            .iter()
            .all(|item| !item.subtitle.to_lowercase().contains("jellyfin"))
    );
    assert!(
        rows[1]
            .items
            .iter()
            .all(|item| item.metadata != item.subtitle)
    );
    assert_eq!(
        rows[2].items.len(),
        providers::all_items(Scenario::Ready)
            .iter()
            .filter(|item| item.provider == Provider::Jellyfin)
            .count()
    );

    let flags = crate::model::JellyfinHomeRows::default();
    assert_eq!(home::visible_rows(&flags, true).len(), 3);
    assert!(home::visible_rows(&flags, false).is_empty());
    let mut disabled = flags;
    disabled.next_up = false;
    assert_eq!(
        home::visible_rows(&disabled, true)
            .iter()
            .map(|row| row.kind)
            .collect::<Vec<_>>(),
        vec![
            home::JellyfinHomeRow::ContinueWatching,
            home::JellyfinHomeRow::RecentlyAdded
        ]
    );
    let mut all_off = crate::model::JellyfinHomeRows::default();
    for kind in home::JellyfinHomeRow::ALL {
        kind.set_enabled(&mut all_off, false);
    }
    assert!(home::visible_rows(&all_off, true).is_empty());

    let mut empty = rows;
    empty[1].items.clear();
    let selected = home::select_rows(empty, &flags, true);
    assert_eq!(
        selected.iter().map(|row| row.kind).collect::<Vec<_>>(),
        vec![
            home::JellyfinHomeRow::ContinueWatching,
            home::JellyfinHomeRow::RecentlyAdded
        ],
        "empty rows are omitted with no dead headers"
    );
}

#[test]
fn apps_drawer_shows_rows_before_app_grid_and_navigation_round_trips() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    state.open(0);
    let favorite = state.focus.clone();
    assert!(matches!(favorite, Target::App(_)));
    assert!(!state.home_rows().is_empty());

    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.page, Page::Apps);
    assert_eq!(state.drawer_visibility, 1.);
    assert_eq!(
        state.focus,
        Target::HomeRowItem(0, "jellyfin-episode".into())
    );
    let scene = test_scene(&state);
    let viewport = state.apps_viewport();
    let focused = scene
        .controls
        .iter()
        .find(|control| control.target == state.focus)
        .unwrap();
    assert!(focused.rect.y >= viewport.y);
    assert!(focused.rect.y + focused.rect.h <= viewport.y + viewport.h);
    let first_row = scene
        .controls
        .iter()
        .find(|control| control.target == Target::HomeRowItem(0, "jellyfin-episode".into()))
        .unwrap()
        .rect;
    let first_app = scene
        .controls
        .iter()
        .find(|control| matches!(control.target, Target::App(_)))
        .expect("apps grid follows the Jellyfin rows");
    assert!(first_app.rect.y > first_row.y);
    assert!(
        scene
            .controls
            .iter()
            .any(|control| matches!(control.target, Target::DockApp(_)))
    );

    // Down through every row lands on the first app-grid row.
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(
        state.focus,
        Target::HomeRowItem(1, "jellyfin-next-bear".into())
    );
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::HomeRowItem(2, "jellyfin-movie".into()));
    state.direction(Direction::Down, &controls(&state));
    let first_drawer_app = state.apps()[0].id.clone();
    assert_eq!(state.focus, Target::App(first_drawer_app));

    // Up returns to the last Jellyfin row, then Home Favourites from the first row.
    state.direction(Direction::Up, &controls(&state));
    assert!(matches!(state.focus, Target::HomeRowItem(2, _)));
    state.focus = Target::HomeRowItem(0, "jellyfin-episode".into());
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.page, Page::Home);
    assert_eq!(state.focus, favorite);
    state.back();
    assert_eq!(state.page, Page::Home);

    // Back from the opened drawer returns Home and restores Favourites focus.
    state.open(0);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.page, Page::Apps);
    state.scroll = 300.;
    state.back();
    assert_eq!(state.page, Page::Home);
    assert_eq!(state.focus, state.first_content());
    assert_eq!(state.scroll, 0.);
}
#[test]
fn apps_rows_precede_grid_and_scroll_clipped_under_pinned_dock() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    state.open(1);
    state.drawer_visibility = 1.;
    let initial = test_scene(&state);
    let first_row = initial
        .controls
        .iter()
        .find(|control| control.target == Target::HomeRowItem(0, "jellyfin-episode".into()))
        .expect("first Jellyfin row card")
        .rect;
    let first_app = initial
        .controls
        .iter()
        .find(|control| matches!(control.target, Target::App(_)))
        .expect("app grid follows Jellyfin rows")
        .rect;
    assert!(first_row.y < first_app.y);
    assert!(
        initial
            .controls
            .iter()
            .any(|control| matches!(control.target, Target::DockApp(_))),
        "Favourites dock is pinned while rows and grid scroll"
    );
    assert!(state.apps_grid_top() > state.drawer_grid_top());
    let viewport = state.apps_viewport();
    let clip_index = initial
        .draw
        .iter()
        .position(
            |draw| matches!(draw, crate::renderer::Draw::Clip(Some(rect)) if *rect == viewport),
        )
        .expect("rows and grid share the apps viewport clip");
    let dock_index = initial
        .draw
        .iter()
        .position(|draw| matches!(draw, crate::renderer::Draw::Glass(rect, ..) if rect.x < 100.))
        .expect("pinned dock glass");
    assert!(clip_index < dock_index);

    let app_target = initial
        .controls
        .iter()
        .find(|control| matches!(control.target, Target::App(_)))
        .unwrap()
        .target
        .clone();
    state.focus(app_target.clone(), &initial.controls);
    assert!(state.scroll > 0.);
    let scrolled = test_scene(&state);
    let app = scrolled
        .controls
        .iter()
        .find(|control| control.target == app_target)
        .unwrap();
    assert!(app.rect.y >= state.drawer_grid_top() - 8.);
    assert!(
        app.rect.y + app.rect.h
            <= state.content_viewport().y + state.content_viewport().h - 24. + 0.01
    );
    let row_control = scrolled
        .controls
        .iter()
        .find(|control| control.target == Target::HomeRowItem(0, "jellyfin-episode".into()))
        .unwrap();
    let (x, _) = row_control.rect.center();
    assert!(
        state
            .hit_test(&scrolled.controls, x, viewport.y - 1.)
            .is_none(),
        "controls clipped above the apps viewport are not hit targets"
    );
    let before = state.scroll;
    state.wheel_scroll(&scrolled.controls, Some((900., 700.)), 0., -1.);
    assert!(
        state.scroll > before,
        "vertical wheel scrolls rows and grid"
    );
}

#[test]
fn apps_row_navigation_keeps_anchors_and_pointer_focus_stable() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.open(0);
    run_row_anchor_stability(&mut state);
}

fn run_row_anchor_stability(state: &mut State) {
    expand_home(state);
    state.focus = Target::HomeRowItem(2, "jellyfin-movie".into());
    state.focus = state.focus.clone();
    state.focus(
        Target::HomeRowItem(2, "jellyfin-movie".into()),
        &controls(state),
    );
    for _ in 0..5 {
        state.direction(Direction::Right, &controls(state));
    }
    assert_eq!(
        state.focus,
        Target::HomeRowItem(2, "jellyfin-extra-3".into())
    );
    assert_eq!(state.home_row_starts[2], 1);
    let scene = test_scene(state);
    assert!(
        !scene
            .controls
            .iter()
            .any(|control| control.target == Target::HomeRowItem(2, "jellyfin-movie".into())),
        "the horizontal window follows remote navigation"
    );
    let focused = scene
        .controls
        .iter()
        .find(|control| control.target == state.focus)
        .unwrap();
    assert!(focused.rect.x >= 84. && focused.rect.x + focused.rect.w <= 1836.);

    let target = Target::HomeRowItem(2, "jellyfin-episode".into());
    let before_scene = test_scene(state);
    let before_rect = before_scene
        .controls
        .iter()
        .find(|control| control.target == target)
        .unwrap()
        .rect;
    let before_start = state.home_row_starts;
    let before_scroll = state.scroll;
    state.pointer_focus(target.clone());
    assert_eq!(state.focus, target);
    assert_eq!(state.home_row_starts, before_start);
    assert_eq!(state.scroll, before_scroll);
    let after_scene = test_scene(state);
    let after_rect = after_scene
        .controls
        .iter()
        .find(|control| control.target == target)
        .unwrap()
        .rect;
    assert_eq!(
        (before_rect.x, before_rect.y, before_rect.w, before_rect.h),
        (after_rect.x, after_rect.y, after_rect.w, after_rect.h)
    );
    let (x, y) = after_rect.center();
    assert_eq!(state.hit_test(&after_scene.controls, x, y), Some(target));
}
#[test]
fn apps_drawer_launches_existing_apps_and_back_returns_home() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.open(1);
    state.drawer_visibility = 1.;
    let id = state.drawer_apps()[0].id.clone();
    state.focus = Target::App(id.clone());
    assert_eq!(state.activate(), vec![crate::state::Effect::Launch(id)]);
    assert!(state.back().is_empty());
    assert_eq!(state.page, Page::Home);
    assert!(matches!(state.focus, Target::App(_)));
}
#[test]
fn disabling_jellyfin_rows_removes_dead_headers_and_preserves_a_live_focus() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(1, "jellyfin-next-bear".into());
    state.preferences.jellyfin_home_rows.next_up = false;
    state.reconcile_focus();
    assert_eq!(state.home_rows().len(), 2);
    assert!(
        state
            .home_rows()
            .iter()
            .all(|row| row.kind != home::JellyfinHomeRow::NextUp)
    );
    let scene = test_scene(&state);
    assert!(
        !text(&scene.draw)
            .iter()
            .any(|line| line.contains("Next Up"))
    );
    assert!(
        scene
            .controls
            .iter()
            .any(|control| control.target == state.focus)
    );
    assert!(state.back().is_empty());
    assert_eq!(state.page, Page::Home);
    assert!(matches!(state.focus, Target::App(_)));

    for kind in home::JellyfinHomeRow::ALL {
        kind.set_enabled(&mut state.preferences.jellyfin_home_rows, false);
    }
    state.reconcile_focus();
    assert!(state.home_rows().is_empty());
    state.open(0);
    state.preferences.show_weather = false;
    state.focus = Target::App("netflix".into());
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.page, Page::Apps);
    assert!(
        matches!(state.focus, Target::App(_)),
        "with no rows Down from Favourites enters the Apps grid"
    );
}
#[test]
fn discovered_jellyfin_servers_render_and_activate_quick_connect() {
    use crate::jellyfin::ServerInfo;
    let mut state = State::new(crate::model::Preferences {
        jellyfin_signed_out: true,
        ..crate::model::Preferences::default()
    });
    state.set_inventory(crate::model::demo_inventory(), None);
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.subpage = Some(crate::state::Subpage::Jellyfin);
    state.jellyfin_stage = crate::state::JellyfinAuthStage::Server;
    state.focus = Target::ContentJellyfin;
    let effects = state.activate();
    let generation = match effects.first() {
        Some(crate::state::Effect::Jellyfin(crate::jellyfin::Command::DiscoverServers {
            generation,
            ..
        })) => *generation,
        other => panic!("expected discovery command, got {other:?}"),
    };
    assert!(state.jellyfin_discovering);
    assert_eq!(
        state.jellyfin_event(crate::jellyfin::Event::ServersDiscovered {
            generation,
            result: Ok(vec![ServerInfo {
                server_url: "https://jellyfin.example.com".into(),
                server_id: "srv".into(),
                server_name: "Living Room".into(),
                version: "10.9.11".into(),
                product_name: "Jellyfin Server".into(),
                used_http_default: false,
                needs_http_consent: false,
            }]),
        }),
        vec![]
    );
    assert!(!state.jellyfin_discovering);
    let labels = text(&test_scene(&state).draw);
    assert!(labels.iter().any(|line| line == "Found on your network"));
    assert!(labels.iter().any(|line| line == "Living Room"));
    assert!(
        labels
            .iter()
            .any(|line| line.contains("https://jellyfin.example.com"))
    );
    state.focus = Target::JellyfinConnect;
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::JellyfinUsePassword);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::JellyfinDiscovered(0));
    let effects = state.activate();
    assert_eq!(state.jellyfin_server_input, "https://jellyfin.example.com");
    assert!(matches!(
        effects.as_slice(),
        [crate::state::Effect::Jellyfin(
            crate::jellyfin::Command::BeginQuickConnect { url, .. }
        )] if url == "https://jellyfin.example.com"
    ));
    assert_eq!(
        state.jellyfin_stage,
        crate::state::JellyfinAuthStage::QuickConnectStarting
    );

    // Back keeps the discovered list instead of showing an empty network state.
    let effects = state.back();
    assert!(matches!(
        effects.as_slice(),
        [crate::state::Effect::Jellyfin(
            crate::jellyfin::Command::CancelAuth { .. }
        )]
    ));
    assert_eq!(
        state.jellyfin_stage,
        crate::state::JellyfinAuthStage::Server
    );
    assert!(!state.jellyfin_discovering);
    assert_eq!(state.jellyfin_discovered.len(), 1);
    let labels = text(&test_scene(&state).draw);
    assert!(labels.iter().any(|line| line == "Living Room"));

    // Starting another worker command supersedes discovery without leaving busy.
    state.jellyfin_discovering = true;
    state.focus = Target::JellyfinConnect;
    state.jellyfin_server_input = "https://jellyfin.example.com".into();
    let effects = state.activate();
    assert!(!state.jellyfin_discovering);
    assert!(matches!(
        effects.as_slice(),
        [crate::state::Effect::Jellyfin(
            crate::jellyfin::Command::ValidateServer { .. }
        )]
    ));
}

#[test]
fn discovering_hides_fixture_rows_blocks_duplicates_and_preserves_errors() {
    use crate::jellyfin::{Command, ErrorKind, Event, ServerInfo};
    let mut state = State::new(crate::model::Preferences {
        jellyfin_signed_out: true,
        ..crate::model::Preferences::default()
    });
    state.set_inventory(crate::model::demo_inventory(), None);
    state.open(2);
    state.subpage = Some(crate::state::Subpage::Jellyfin);
    state.jellyfin_stage = crate::state::JellyfinAuthStage::Server;
    state.jellyfin_server_input = "http://jellyfin.local".into();
    state.focus = Target::ContentJellyfin;
    let effects = state.activate();
    let generation = match effects.as_slice() {
        [crate::state::Effect::Jellyfin(Command::DiscoverServers { generation, .. })] => {
            *generation
        }
        other => panic!("expected discovery command, got {other:?}"),
    };
    assert!(state.jellyfin_discovering);
    assert_eq!(
        state.jellyfin_setting_targets(),
        vec![
            Target::JellyfinServer,
            Target::JellyfinConnect,
            Target::JellyfinUsePassword
        ]
    );
    let labels = text(&test_scene(&state).draw);
    assert!(
        labels
            .iter()
            .any(|line| line == "Searching your network for Jellyfin servers…")
    );
    assert!(!labels.iter().any(|line| line == "Refresh servers"));
    // Repeat discovery while busy is ignored rather than spawning another task.
    assert!(state.jellyfin_start_discovery().is_empty());

    // Success with an out-of-range focused discovered row restores visible focus.
    state.focus = Target::JellyfinDiscovered(4);
    state.jellyfin_event(Event::ServersDiscovered {
        generation,
        result: Ok(vec![ServerInfo {
            server_url: "https://jellyfin.example.com".into(),
            server_id: "srv".into(),
            server_name: "Living Room".into(),
            version: "10.9.11".into(),
            product_name: "Jellyfin Server".into(),
            used_http_default: false,
            needs_http_consent: false,
        }]),
    });
    assert_eq!(state.focus, Target::JellyfinConnect);
    assert_eq!(state.jellyfin_setting_targets().len(), 5);

    // An error result is rendered and drops stale discovered rows.
    state.focus = Target::JellyfinDiscovered(0);
    state.jellyfin_event(Event::ServersDiscovered {
        generation,
        result: Err(crate::jellyfin::err(ErrorKind::Unreachable)),
    });
    assert!(state.jellyfin_discovery_failed);
    assert!(state.jellyfin_discovered.is_empty());
    assert_eq!(state.focus, Target::JellyfinConnect);
    let labels = text(&test_scene(&state).draw);
    assert!(
        labels
            .iter()
            .any(|line| line == "Could not search the network. Try again or enter the address.")
    );

    // Refresh activates a fresh discovery and focuses a visible control first.
    state.focus = Target::JellyfinRefreshServers;
    let effects = state.activate();
    let next_generation = match effects.as_slice() {
        [crate::state::Effect::Jellyfin(Command::DiscoverServers { generation, .. })] => {
            *generation
        }
        other => panic!("expected refreshed discovery command, got {other:?}"),
    };
    assert!(next_generation > generation);
    assert_eq!(state.focus, Target::JellyfinConnect);
    assert!(matches!(
        state.jellyfin_event(Event::ServersDiscovered {
            generation,
            result: Ok(vec![]),
        }),
        effects if effects.is_empty()
    ));

    // Entering the page keeps a credential-delete failure visible while discovering.
    state.jellyfin_discovering = false;
    state.jellyfin_event(Event::SessionExpired {
        generation: next_generation,
        credential_delete_failed: true,
        cache_stale: false,
    });
    assert_eq!(state.jellyfin_error_key(), Some("jellyfinErrorCredential"));
    state.preferences.jellyfin_signed_out = true;
    state.jellyfin_stage = crate::state::JellyfinAuthStage::Closed;
    state.subpage = None;
    state.open(2);
    state.subpage = Some(crate::state::Subpage::Jellyfin);
    state.focus = Target::ContentJellyfin;
    let _ = state.activate();
    assert_eq!(state.jellyfin_error_key(), Some("jellyfinErrorCredential"));
}

#[test]
fn settings_content_and_jellyfin_pages_toggle_rows_playback_and_sign_out() {
    use crate::jellyfin::{Command, Event, SessionInfo};
    let mut state = ready_state();
    state
        .inventory
        .apps
        .push(crate::model::App::new("org.litefin.app", "Litefin"));
    state.open(2);
    assert_eq!(
        crate::state::SETTINGS_ORDER,
        [
            0,
            crate::state::CONTROL_CENTER_SECTION,
            crate::state::APPS_SECTION,
            crate::state::INPUTS_SECTION,
            crate::state::CONTENT_SECTION,
            1,
            crate::state::WIDGETS_SECTION,
            crate::state::REMOTE_SECTION,
            crate::state::SYSTEM_SECTION,
        ]
    );
    for _ in 0..4 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::Sidebar(crate::state::CONTENT_SECTION));
    state.activate();
    assert_eq!(state.section, crate::state::CONTENT_SECTION);
    assert_eq!(state.focus, Target::ContentJellyfin);
    let scene = test_scene(&state);
    let labels = text(&scene.draw);
    assert!(labels.iter().any(|line| line == "Content"));
    assert!(labels.iter().any(|line| line == "Jellyfin"));
    assert!(labels.iter().any(|line| line == "Connected"));
    state.activate();
    assert_eq!(state.subpage, Some(crate::state::Subpage::Jellyfin));
    assert_eq!(state.focus, Target::JellyfinPlayback);
    let scene = test_scene(&state);
    let labels = text(&scene.draw);
    for expected in [
        "Playback app",
        "Opens selected item",
        "Home rows",
        "Continue Watching",
        "Next Up",
        "Recently Added",
        "Sign out",
        "Change server",
    ] {
        assert!(
            labels.iter().any(|line| line.contains(expected)),
            "missing {expected}"
        );
    }
    assert!(labels.iter().any(|line| line.contains("Home Jellyfin")));
    assert!(
        labels
            .iter()
            .any(|line| line.contains("http://jellyfin.local")),
        "TV connected page keeps the server address"
    );
    assert!(labels.iter().any(|line| line.contains("Alex")));

    assert_eq!(state.activate(), vec![crate::state::Effect::Save]);
    assert_eq!(state.preferences.jellyfin_playback_app, "org.litefin.app");
    assert_eq!(state.activate(), vec![crate::state::Effect::Save]);
    assert_eq!(
        state.preferences.jellyfin_playback_app,
        "org.jellyfin.webos"
    );
    let labels = text(&test_scene(&state).draw);
    assert!(
        labels
            .iter()
            .any(|line| line == "Opens app only (no item handoff)")
    );

    // Navigation reaches the Home row toggles and persists them for Home.
    state.focus = Target::JellyfinPlayback;
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(
        state.focus,
        Target::JellyfinHomeRow(home::JellyfinHomeRow::ContinueWatching)
    );
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(
        state.focus,
        Target::JellyfinHomeRow(home::JellyfinHomeRow::NextUp)
    );
    assert_eq!(state.activate(), vec![crate::state::Effect::Save]);
    assert!(!state.preferences.jellyfin_home_rows.next_up);
    state.home_row_starts = [0; 3];
    state.preferences.show_weather = false;
    state.open(0);
    assert_eq!(
        state
            .home_rows()
            .iter()
            .map(|row| row.kind)
            .collect::<Vec<_>>(),
        vec![
            home::JellyfinHomeRow::ContinueWatching,
            home::JellyfinHomeRow::RecentlyAdded
        ]
    );
    let labels = text(&test_scene(&state).draw);
    assert!(!labels.iter().any(|line| line.contains("Next Up")));

    // Privacy: Jellyfin setup and auth are TV-only, not remote-web selectable.
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    let before = state.subpage.clone();
    state.web_key("ok", &controls(&state));
    assert_eq!(state.subpage, before);
    state.activate();
    assert_eq!(state.subpage, Some(crate::state::Subpage::Jellyfin));
    assert!(state.web_private());
    for target in [
        Target::JellyfinPlayback,
        Target::JellyfinHomeRow(home::JellyfinHomeRow::NextUp),
        Target::JellyfinSignOut,
        Target::JellyfinChangeServer,
        Target::JellyfinServer,
        Target::JellyfinUsePassword,
    ] {
        state.focus = target;
        let before = serde_json::to_string(&state.preferences).unwrap();
        state.web_key("ok", &controls(&state));
        assert_eq!(serde_json::to_string(&state.preferences).unwrap(), before);
    }

    // Sign out asks for confirmation and waits for the worker's local delete
    // before clearing account metadata while keeping server preferences.
    state.focus = Target::JellyfinSignOut;
    let playback = state.preferences.jellyfin_playback_app.clone();
    let rows = state.preferences.jellyfin_home_rows;
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::JellyfinSignOut)));
    assert_eq!(state.focus, Target::CancelDelete);
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::Connected
    );
    let labels = text(&test_scene(&state).draw);
    assert!(labels.iter().any(|line| line == "Sign out of Jellyfin?"));
    assert!(labels.iter().any(|line| line == "Sign out"));
    // Cancel/Back restores the Connected page focus without signing out.
    assert!(state.back().is_empty());
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::JellyfinSignOut);
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::Connected
    );
    state.activate();
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::ConfirmDelete);
    let effects = state.activate();
    let [crate::state::Effect::Jellyfin(Command::SignOut { generation })] = effects.as_slice()
    else {
        panic!("sign-out confirmation must dispatch a worker sign-out");
    };
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::Connected,
        "no optimistic sign-out before local delete succeeds"
    );
    assert_eq!(
        state.jellyfin_event(Event::SignedOut {
            generation: *generation,
            cache_stale: false,
        }),
        vec![crate::state::Effect::Save]
    );
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::NotConnected
    );
    assert!(state.preferences.jellyfin_signed_out);
    assert_eq!(
        state.preferences.jellyfin_server_url,
        "http://jellyfin.local"
    );
    assert_eq!(state.preferences.jellyfin_server_name, "Home Jellyfin");
    assert!(state.preferences.jellyfin_account_name.is_empty());
    assert!(state.preferences.jellyfin_account_id.is_empty());
    assert_eq!(state.preferences.jellyfin_playback_app, playback);
    assert_eq!(state.preferences.jellyfin_home_rows, rows);
    assert_eq!(state.focus, Target::JellyfinConnect);
    assert_eq!(
        state.jellyfin_stage,
        crate::state::JellyfinAuthStage::Server
    );
    assert_eq!(state.jellyfin_server_input, "http://jellyfin.local");
    assert!(state.home_rows().is_empty());
    let scene = test_scene(&state);
    let labels = text(&scene.draw);
    assert!(labels.iter().any(|line| line == "Not connected"));
    assert!(labels.iter().any(|line| line == "Connect Jellyfin"));
    assert!(labels.iter().any(|line| line == "Server address"));
    assert!(labels.iter().any(|line| line == "Use password instead"));

    // Back leaves the auth subpage; the signed-out state and retained URL persist independently.
    assert!(state.back().len() <= 1);
    assert_eq!(state.subpage, None);
    assert_eq!(state.focus, Target::ContentJellyfin);
    assert_eq!(state.section, crate::state::CONTENT_SECTION);
    assert_eq!(
        state.preferences.jellyfin_server_url,
        "http://jellyfin.local"
    );
    state.back();
    assert_eq!(state.focus, Target::Sidebar(crate::state::CONTENT_SECTION));

    // Change server signs out first, then opens the server entry prefilled with retained URL.
    let mut state = ready_state();
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    state.focus = Target::JellyfinChangeServer;
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::JellyfinChangeServer)));
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::Connected
    );
    assert!(state.back().is_empty());
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::JellyfinChangeServer);
    state.activate();
    state.direction(Direction::Right, &controls(&state));
    let effects = state.activate();
    let [crate::state::Effect::Jellyfin(Command::SignOut { generation })] = effects.as_slice()
    else {
        panic!("change-server confirmation must dispatch a worker sign-out");
    };
    assert_eq!(
        state.jellyfin_event(Event::SignedOut {
            generation: *generation,
            cache_stale: false,
        }),
        vec![crate::state::Effect::Save]
    );
    assert!(state.preferences.jellyfin_signed_out);
    assert_eq!(state.focus, Target::JellyfinServer);
    assert_eq!(state.jellyfin_server_input, "http://jellyfin.local");
    assert_eq!(
        state.preferences.jellyfin_server_url,
        "http://jellyfin.local"
    );
    assert!(state.back().len() <= 1);
    assert_eq!(state.subpage, None);
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::NotConnected
    );

    // Session-expired status keeps preferences and offers Sign in again with retained URL.
    let mut state = ready_state();
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.focus = Target::ContentJellyfin;
    state.activate();
    let effects = state.jellyfin_token_rejected();
    let [crate::state::Effect::Jellyfin(Command::TokenRejected { generation })] =
        effects.as_slice()
    else {
        panic!("token rejection must dispatch a worker command");
    };
    assert_eq!(
        state.jellyfin_event(Event::SessionExpired {
            generation: *generation,
            credential_delete_failed: false,
            cache_stale: true,
        }),
        vec![crate::state::Effect::Save]
    );
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::SessionExpired
    );
    assert!(state.home_rows().is_empty());
    assert_eq!(state.focus, Target::JellyfinConnect);
    assert_eq!(state.jellyfin_server_input, "http://jellyfin.local");
    let labels = text(&test_scene(&state).draw);
    assert!(labels.iter().any(|line| line == "Session expired"));
    assert!(labels.iter().any(|line| line == "Sign in again"));
    // Successful re-authentication updates account metadata and preserves playback/rows.
    let playback = state.preferences.jellyfin_playback_app.clone();
    let rows = state.preferences.jellyfin_home_rows;
    // Restore through server validation and Quick Connect.
    state.jellyfin_server_input = "http://jellyfin.local".into();
    let effects = state.activate();
    let [crate::state::Effect::Jellyfin(Command::ValidateServer { generation, .. })] =
        effects.as_slice()
    else {
        panic!("connect must validate the server");
    };
    let validated = state.jellyfin_event(Event::ServerValidated {
        generation: *generation,
        result: Ok(crate::jellyfin::ServerInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            server_name: "Home Jellyfin".into(),
            version: "10".into(),
            product_name: "Jellyfin Server".into(),
            used_http_default: true,
            needs_http_consent: true,
        }),
    });
    assert!(validated.is_empty());
    assert!(matches!(state.overlay, Some(Overlay::JellyfinHttpConsent)));
    state.focus = Target::ConfirmDelete;
    let effects = state.activate();
    let [
        crate::state::Effect::Jellyfin(Command::BeginQuickConnect {
            generation,
            allow_http: true,
            ..
        }),
    ] = effects.as_slice()
    else {
        panic!("consent must start Quick Connect");
    };
    let _ = state.jellyfin_event(Event::QuickConnectStarted {
        generation: *generation,
        server_url: "http://jellyfin.local".into(),
        code: "123456".into(),
    });
    let effects = state.jellyfin_event(Event::Connected {
        generation: *generation,
        session: SessionInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: "srv".into(),
            account_id: "new-account".into(),
            account_name: "Sam".into(),
        },
    });
    assert!(matches!(
        effects.as_slice(),
        [
            crate::state::Effect::Save,
            crate::state::Effect::Jellyfin(crate::jellyfin::Command::FetchLibrary { .. })
        ]
    ));
    assert!(!state.preferences.jellyfin_session_expired);
    assert_eq!(state.preferences.jellyfin_account_name, "Sam");
    assert_eq!(state.preferences.jellyfin_account_id, "new-account");
    assert_eq!(state.preferences.jellyfin_playback_app, playback);
    assert_eq!(state.preferences.jellyfin_home_rows, rows);

    // Paired-web helpers validate and apply the same Content changes.
    let mut state = ready_state();
    state
        .inventory
        .apps
        .push(crate::model::App::new("org.litefin.app", "Litefin"));
    let mut rows = state.preferences.jellyfin_home_rows;
    rows.recently_added = false;
    assert_eq!(
        state.apply_web_jellyfin_home_rows(rows),
        vec![crate::state::Effect::Save]
    );
    assert!(!state.preferences.jellyfin_home_rows.recently_added);
    assert!(state.apply_web_jellyfin_home_rows(rows).is_empty());
    assert_eq!(
        state.apply_web_jellyfin_playback("org.litefin.app"),
        vec![crate::state::Effect::Save]
    );
    assert_eq!(state.preferences.jellyfin_playback_app, "org.litefin.app");
    assert!(
        state
            .apply_web_jellyfin_playback("not.installed")
            .is_empty()
    );
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.subpage = Some(crate::state::Subpage::Jellyfin);
    state.focus = Target::JellyfinChangeServer;
    state.overlay = Some(Overlay::JellyfinChangeServer);
    let effects = state.apply_web_jellyfin_sign_out();
    let [crate::state::Effect::Jellyfin(Command::SignOut { generation })] = effects.as_slice()
    else {
        panic!("web sign-out must dispatch a worker command");
    };
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::Connected,
        "web sign-out waits for local delete"
    );
    assert_eq!(
        state.jellyfin_event(Event::SignedOut {
            generation: *generation,
            cache_stale: false,
        }),
        vec![crate::state::Effect::Save]
    );
    assert!(state.overlay.is_none());
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::NotConnected
    );
    assert_eq!(state.focus, Target::JellyfinConnect);
    assert_eq!(
        state.preferences.jellyfin_server_url,
        "http://jellyfin.local"
    );
    assert!(state.preferences.jellyfin_account_id.is_empty());
    // Disconnected sessions cannot mutate playback or rows from the paired page.
    let mut rows = state.preferences.jellyfin_home_rows;
    rows.next_up = !rows.next_up;
    assert!(state.apply_web_jellyfin_home_rows(rows).is_empty());
    assert!(
        state
            .apply_web_jellyfin_playback("org.litefin.app")
            .is_empty()
    );

    // Web-triggered sign-out closes the legacy Discover overlay and restores a valid Home target.
    let mut state = ready_state();
    state.open_discovery();
    assert!(matches!(state.overlay, Some(Overlay::Discover)));
    assert!(matches!(state.focus, Target::DiscoverItem(_)));
    let effects = state.apply_web_jellyfin_sign_out();
    let [crate::state::Effect::Jellyfin(Command::SignOut { generation })] = effects.as_slice()
    else {
        panic!("web sign-out must dispatch a worker command");
    };
    assert_eq!(
        state.jellyfin_event(Event::SignedOut {
            generation: *generation,
            cache_stale: false,
        }),
        vec![crate::state::Effect::Save]
    );
    assert!(state.overlay.is_none());
    assert!(
        state.focus != Target::JellyfinConnect
            && matches!(
                state.focus,
                Target::App(_) | Target::SettingsMenu | Target::WeatherConfigure
            )
    );
    let scene = test_scene(&state);
    assert!(
        scene
            .controls
            .iter()
            .any(|control| control.target == state.focus)
    );
}

#[test]
fn home_rows_gate_mock_connectivity_and_skip_disabled_row_fetches() {
    let flags = crate::model::JellyfinHomeRows::default();
    assert!(
        home::visible_rows_for(&flags, false, true, |_| panic!("disconnected row fetch"))
            .is_empty()
    );
    assert!(
        home::visible_rows_for(&flags, true, false, |_| panic!("mock-disabled row fetch"))
            .is_empty()
    );
    assert!(home::visible_rows_with_mock(&flags, true, false).is_empty());
    assert!(!home::discovery_allowed(false));
    let mut off = flags;
    for kind in home::JellyfinHomeRow::ALL {
        kind.set_enabled(&mut off, false);
    }
    assert!(home::visible_rows_for(&off, true, true, |_| panic!("disabled row fetch")).is_empty());

    let mut partial = flags;
    partial.next_up = false;
    let mut fetched = Vec::new();
    let movie = providers::find_item(Scenario::Ready, "jellyfin-movie").unwrap();
    let rows = home::visible_rows_for(&partial, true, true, |kind| {
        fetched.push(kind);
        if kind == home::JellyfinHomeRow::RecentlyAdded {
            vec![movie.clone()]
        } else if kind == home::JellyfinHomeRow::ContinueWatching {
            Vec::new()
        } else {
            panic!("disabled Next Up row must not fetch")
        }
    });
    assert_eq!(
        fetched,
        vec![
            home::JellyfinHomeRow::ContinueWatching,
            home::JellyfinHomeRow::RecentlyAdded
        ]
    );
    assert_eq!(
        rows.iter().map(|row| row.kind).collect::<Vec<_>>(),
        vec![home::JellyfinHomeRow::RecentlyAdded],
        "empty enabled rows are omitted without dead headers"
    );
}

#[test]
fn release_mock_false_seams_hide_status_rows_playback_and_web_mutations() {
    use crate::state::JellyfinStatus;
    // A real unconfigured state stays NotConnected regardless of the review flag.
    let mut state = State::new(crate::model::Preferences::default());
    state.set_inventory(crate::model::demo_inventory(), None);
    assert_eq!(
        state.jellyfin_status_with(false),
        JellyfinStatus::NotConnected
    );
    assert_eq!(
        state.jellyfin_status_with(true),
        JellyfinStatus::NotConnected
    );
    assert!(state.jellyfin_playback_apps_with(false).is_empty());
    assert!(!state.jellyfin_playback_missing_with(false));
    assert!(state.home_rows_with(false).is_empty());
    let before = serde_json::to_string(&state.preferences).unwrap();
    let mut rows = state.preferences.jellyfin_home_rows;
    rows.next_up = false;
    assert!(
        state
            .apply_web_jellyfin_home_rows_with(false, rows)
            .is_empty()
    );
    assert!(
        state
            .apply_web_jellyfin_playback_with(false, "org.litefin.app")
            .is_empty()
    );
    assert!(state.apply_web_jellyfin_sign_out().is_empty());
    assert_eq!(serde_json::to_string(&state.preferences).unwrap(), before);
    let content = crate::web_content_with(&state, false);
    assert_eq!(
        content.status,
        crate::web_settings::ContentStatus::NotConnected
    );
    assert!(content.playback_apps.is_empty());
    assert!(!content.playback_missing);
    assert!(content.account_name.is_empty());
    let focus = state.focus.clone();
    state.open_discovery_with(false);
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, focus);

    // Real persisted session metadata is Connected without review mocks, but
    // mock Home rows disappear and playback uses real installed inventory only.
    let mut state = ready_state();
    state.preferences.jellyfin_playback_app = "org.litefin.app".into();
    assert_eq!(state.jellyfin_status_with(false), JellyfinStatus::Connected);
    assert!(state.home_rows_with(false).is_empty());
    assert_eq!(
        state
            .jellyfin_playback_apps_with(false)
            .iter()
            .map(|app| app.app_id)
            .collect::<Vec<_>>(),
        vec!["org.jellyfin.webos"]
    );
    assert!(state.jellyfin_playback_missing_with(false));
    let content = crate::web_content_with(&state, false);
    assert_eq!(
        content.status,
        crate::web_settings::ContentStatus::Connected
    );
    assert_eq!(
        content
            .playback_apps
            .iter()
            .map(|app| app.id.as_str())
            .collect::<Vec<_>>(),
        vec!["org.jellyfin.webos"]
    );

    let installed = vec![
        "org.jellyfin.webos".to_string(),
        "netflix".to_string(),
        "org.litefin.app".to_string(),
    ];
    let apps = playback::compatible_jellyfin_apps(&installed, false);
    assert_eq!(
        apps.iter().map(|app| app.app_id).collect::<Vec<_>>(),
        vec!["org.litefin.app", "org.jellyfin.webos"]
    );
    assert!(playback::compatible_jellyfin_apps(&["netflix".to_string()], false).is_empty());
    // Review builds still resolve playback from real inventory, never a fixture.
    assert!(playback::compatible_jellyfin_apps(&["netflix".to_string()], true).is_empty());
    assert_eq!(
        playback::compatible_jellyfin_apps(&installed, true)
            .iter()
            .map(|app| app.app_id)
            .collect::<Vec<_>>(),
        vec!["org.litefin.app", "org.jellyfin.webos"]
    );
}

#[test]
fn jellyfin_home_rows_tolerates_missing_null_wrong_and_partial_json() {
    for value in [
        serde_json::json!({}),
        serde_json::json!({ "jellyfin_home_rows": null }),
        serde_json::json!({ "jellyfin_home_rows": "broken" }),
        serde_json::json!({ "jellyfin_home_rows": [] }),
        serde_json::json!({ "jellyfin_home_rows": { "continue_watching": 1, "next_up": "no" } }),
    ] {
        let preferences: crate::model::Preferences = serde_json::from_value(value).unwrap();
        assert_eq!(
            preferences.jellyfin_home_rows,
            crate::model::JellyfinHomeRows::default()
        );
    }
    let partial: crate::model::Preferences = serde_json::from_value(serde_json::json!({
        "jellyfin_home_rows": { "continue_watching": true, "next_up": false }
    }))
    .unwrap();
    assert_eq!(
        partial.jellyfin_home_rows,
        crate::model::JellyfinHomeRows {
            continue_watching: true,
            next_up: false,
            recently_added: true,
        }
    );
    for content in [
        r#"{"jellyfin_home_rows":null}"#,
        r#"{"jellyfin_home_rows":"wrong"}"#,
        r#"{"jellyfin_home_rows":{"next_up":false,"recently_added":"wrong"}}"#,
        r#"{"hour_24":true}"#,
    ] {
        let path = std::env::temp_dir().join(format!(
            "luma-rows-test-{}-{}.json",
            std::process::id(),
            content.len()
        ));
        std::fs::write(&path, content).unwrap();
        let loaded = crate::storage::load(&path).unwrap();
        assert!(loaded.jellyfin_home_rows.recently_added);
        assert!(loaded.jellyfin_home_rows.continue_watching);
        if content.contains("\"next_up\":false") {
            assert!(!loaded.jellyfin_home_rows.next_up);
        }
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn legacy_migration_rejects_non_playback_mixed_and_repairs_invalid_default() {
    for entries in [
        vec![("jellyfin:movie", "netflix")],
        vec![("jellyfin:a", "org.litefin.app"), ("jellyfin:b", "netflix")],
        vec![
            ("jellyfin:a", "org.litefin.app"),
            ("jellyfin:b", "org.jellyfin.webos"),
        ],
        vec![("jellyfin:a", "com.seeky91.immichtv")],
    ] {
        let mut preferences = crate::model::Preferences::default();
        for (key, app) in entries {
            preferences
                .discovery_preferred_apps
                .insert(key.into(), app.into());
        }
        preferences.sanitize();
        assert!(preferences.discovery_preferred_apps.is_empty());
        assert!(
            preferences.jellyfin_playback_app.is_empty(),
            "invalid or conflicting legacy apps must not migrate"
        );
    }
    let mut preferences = crate::model::Preferences {
        jellyfin_playback_app: "netflix".into(),
        ..Default::default()
    };
    preferences
        .discovery_preferred_apps
        .insert("jellyfin:movie".into(), "org.litefin.app".into());
    preferences.sanitize();
    assert_eq!(preferences.jellyfin_playback_app, "org.litefin.app");
    assert!(preferences.discovery_preferred_apps.is_empty());

    let mut preferences = crate::model::Preferences {
        jellyfin_playback_app: "netflix".into(),
        ..Default::default()
    };
    preferences.sanitize();
    assert!(preferences.jellyfin_playback_app.is_empty());
}

#[test]
fn preference_dump_redacts_account_id_and_passwords_but_keeps_other_fields() {
    let preferences = crate::model::Preferences {
        jellyfin_account_id: "private-id".into(),
        jellyfin_server_name: "Living Room".into(),
        guest_wifi_password: "private-password".into(),
        clock_hour_24: Some(true),
        ..Default::default()
    };
    let dump = preferences.redacted_dump();
    assert!(dump.get("jellyfin_account_id").is_none());
    assert!(dump.get("guest_wifi_password").is_none());
    assert_eq!(dump["jellyfin_server_name"], "Living Room");
    assert_eq!(dump["clock_hour_24"], true);
    assert!(!dump.to_string().contains("private-id"));
    assert!(!dump.to_string().contains("private-password"));
    for key in [
        "jellyfin_account_id",
        "quick_connect_code",
        "code",
        "code_secret",
        "pairing_code",
        "guest_wifi_password",
        "refresh_token",
        "oauth_secret",
        "device_credentials",
    ] {
        assert!(crate::model::sensitive_preference_key(key), "{key}");
    }
    for key in [
        "keyboard_keycode_text",
        "background",
        "jellyfin_server_name",
        "show_weather",
    ] {
        assert!(!crate::model::sensitive_preference_key(key), "{key}");
    }
}

#[test]
fn apps_row_peeks_the_next_card_without_shifting_row_anchor_or_hits() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "jellyfin-movie".into());
    state.focus(
        Target::HomeRowItem(2, "jellyfin-movie".into()),
        &controls(&state),
    );
    let scene = test_scene(&state);
    let peek_id = "jellyfin-extra-3";
    let peek = scene
        .controls
        .iter()
        .find(|control| control.target == Target::HomeRowItem(2, peek_id.into()))
        .expect("sixth card is drawn as the partial next-card peek");
    let viewport = state.apps_viewport();
    assert!(peek.rect.x < viewport.x + viewport.w);
    assert!(peek.rect.x + peek.rect.w > viewport.x + viewport.w);
    for draw in &scene.draw {
        if let crate::renderer::Draw::Text(label, rect, ..) = draw
            && rect.x >= peek.rect.x
            && rect.y >= peek.rect.y + 180.
        {
            panic!("partial peek card must not draw captions: {label} at {rect:?}");
        }
    }
    assert_eq!(
        state.hit_test(
            &scene.controls,
            viewport.x + viewport.w - 10.,
            peek.rect.center().1
        ),
        Some(Target::HomeRowItem(2, peek_id.into()))
    );
    assert_eq!(
        state.hit_test(
            &scene.controls,
            viewport.x + viewport.w - 10.,
            peek.rect.y + 180. + 40.
        ),
        None,
        "the art-only partial peek must not expose an invisible caption hitbox"
    );
    assert_eq!(
        state.hit_test(
            &scene.controls,
            viewport.x + viewport.w + 10.,
            peek.rect.center().1
        ),
        None
    );
    let before_start = state.home_row_starts;
    let before_scroll = state.scroll;
    state.pointer_focus(Target::HomeRowItem(2, peek_id.into()));
    assert_eq!(state.home_row_starts, before_start);
    assert_eq!(state.scroll, before_scroll);
    assert_eq!(
        state.hit_test(
            &test_scene(&state).controls,
            viewport.x + viewport.w - 10.,
            peek.rect.center().1
        ),
        Some(Target::HomeRowItem(2, peek_id.into()))
    );
}
#[test]
fn activating_home_jellyfin_card_shows_visible_mock_notice() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.open(0);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(0, "jellyfin-episode".into());
    assert!(state.activate().is_empty());
    let notice = &state.notice.as_ref().unwrap().0;
    assert!(notice.contains("Mock launch recorded"));
    assert!(notice.contains("The Bear"));
    let labels = text(&test_scene(&state).draw);
    assert!(
        labels
            .iter()
            .any(|line| line.contains("Mock launch recorded: The Bear"))
    );
}

#[test]
fn missing_saved_default_uses_choose_another_copy() {
    let mut state = ready_state();
    state.preferences.jellyfin_playback_app = "org.example.missing".into();
    assert!(state.jellyfin_playback_missing());
    state.open(2);
    state.section = crate::state::CONTENT_SECTION;
    state.subpage = Some(crate::state::Subpage::Jellyfin);
    state.focus = Target::JellyfinPlayback;
    let labels = text(&test_scene(&state).draw);
    assert!(labels.iter().any(|line| line == "Not installed"));
    assert!(
        labels
            .iter()
            .any(|line| line == "Not installed — choose another compatible app")
    );
    assert!(
        !labels
            .iter()
            .any(|line| line == "No compatible app installed")
    );
}

#[test]
fn localized_jellyfin_dialog_copy_has_every_language() {
    for language in crate::i18n::Language::ALL {
        for key in [
            "jellyfinSignOutTitle",
            "jellyfinSignOutBody",
            "jellyfinChangeServerBody",
            "jellyfinUnavailable",
            "jellyfinChooseAnother",
            "jellyfinServerDetail",
            "jellyfinMockCardNotice",
        ] {
            let value = language.t(key);
            assert!(
                !value.is_empty() && value != key,
                "missing {key} for {}",
                language.code()
            );
        }
    }
}

#[test]
fn web_row_toggle_and_signout_keep_visible_apps_drawer_focus() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(1, "jellyfin-next-bear".into());
    let mut rows = state.preferences.jellyfin_home_rows;
    rows.next_up = false;
    assert_eq!(
        state.apply_web_jellyfin_home_rows(rows),
        vec![crate::state::Effect::Save]
    );
    assert_eq!(state.page, Page::Apps);
    assert!(
        test_scene(&state)
            .controls
            .iter()
            .any(|control| control.target == state.focus)
    );

    let mut state = ready_state();
    state.preferences.show_weather = false;
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(0, "jellyfin-episode".into());
    let effects = state.apply_web_jellyfin_sign_out();
    let [crate::state::Effect::Jellyfin(crate::jellyfin::Command::SignOut { generation })] =
        effects.as_slice()
    else {
        panic!("web sign-out must dispatch a worker command");
    };
    assert_eq!(
        state.jellyfin_status(),
        crate::state::JellyfinStatus::Connected,
        "sign-out waits for the worker before clearing the session"
    );
    assert_eq!(
        state.jellyfin_event(crate::jellyfin::Event::SignedOut {
            generation: *generation,
            cache_stale: false,
        }),
        vec![crate::state::Effect::Save]
    );
    assert_eq!(state.page, Page::Apps);
    assert!(matches!(state.focus, Target::App(_)));
    assert!(
        test_scene(&state)
            .controls
            .iter()
            .any(|control| control.target == state.focus)
    );
}
#[test]
fn header_down_reaches_jellyfin_rows_with_empty_inventory() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.favorites = Some(vec![]);
    state.inventory.apps.clear();
    state.open(0);
    assert_eq!(state.focus, Target::SettingsMenu);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(
        state.focus,
        Target::HomeRowItem(0, "jellyfin-episode".into())
    );
}

fn real_library_item(
    id: &str,
    title: &str,
    kind: ContentKind,
    progress: Option<f32>,
) -> ContentItem {
    ContentItem {
        id: id.into(),
        provider: Provider::Jellyfin,
        kind,
        title: title.into(),
        subtitle: "Jellyfin · Movies".into(),
        metadata: "2024 · 1h 50m".into(),
        description: "A saved Jellyfin movie used to verify native discovery.".into(),
        progress,
        missing_artwork: false,
        has_thumb: false,
        has_backdrop: true,
        has_primary: true,
        backdrop_id: None,
        thumb_id: None,
        card_backdrop_id: None,
        reference: ContentRef::Jellyfin(id.into()),
    }
}

fn start_real_library(state: &mut State) -> u64 {
    let effects = state.content_library_refresh(true);
    match effects.as_slice() {
        [
            Effect::Jellyfin(crate::jellyfin::Command::FetchLibrary {
                generation,
                rows,
                refresh: true,
            }),
        ] if rows == &[true, true, true] => *generation,
        other => panic!("expected library fetch, got {other:?}"),
    }
}

fn load_real_row(
    state: &mut State,
    generation: u64,
    row: JellyfinHomeRow,
    items: Vec<ContentItem>,
) {
    state.jellyfin_event(crate::jellyfin::Event::RowLoaded {
        generation,
        row,
        items,
        total: None,
        next_offset: None,
        append: false,
    });
}

fn set_installed_apps(state: &mut State, ids: &[(&str, &str)]) {
    let mut inventory = crate::model::demo_inventory();
    inventory.apps = ids
        .iter()
        .map(|(id, title)| crate::model::App::new(id, title))
        .collect();
    state.set_inventory(inventory, None);
}

fn finish_library_loading(state: &mut State, generation: u64, keep: JellyfinHomeRow) {
    for row in JellyfinHomeRow::ALL {
        if row != keep {
            state.jellyfin_event(Event::RowLoaded {
                generation,
                row,
                items: Vec::new(),
                total: Some(0),
                next_offset: None,
                append: false,
            });
        }
    }
}

#[test]
fn real_library_rows_drive_home_and_ignore_stale_or_disabled_events() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    assert!(state.content_library_active);
    assert!(
        state.home_rows().is_empty(),
        "mock rows must not appear when real library is active"
    );
    let movie = real_library_item("real-movie", "Real Movie", ContentKind::Movie, None);
    let episode = real_library_item("real-ep", "Real Show", ContentKind::Episode, Some(0.42));
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        vec![episode.clone()],
    );
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::NextUp,
        vec![movie.clone()],
    );
    expand_home(&mut state);
    let rows = state.home_rows();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].kind, JellyfinHomeRow::ContinueWatching);
    assert_eq!(rows[0].items[0].id, "real-ep");
    assert_eq!(rows[1].items[0].title, "Real Movie");
    let scene = test_scene(&state);
    let labels = text(&scene.draw);
    assert!(labels.iter().any(|line| line == "Real Show"));
    assert!(
        scene
            .controls
            .iter()
            .any(|control| { control.target == Target::HomeRowItem(0, "real-ep".into()) })
    );
    assert!(
        !labels
            .iter()
            .any(|line| line.contains("The Bear") || line.contains("The Matrix")),
        "mock library content leaked into real Home rows: {labels:?}"
    );

    // Disabled rows clear and their late/paged responses are ignored.
    state.preferences.jellyfin_home_rows.next_up = false;
    state.preferences.jellyfin_home_rows.recently_added = true;
    let refreshed = state.content_library_refresh(false);
    let generation = match refreshed.as_slice() {
        [
            Effect::Jellyfin(crate::jellyfin::Command::FetchLibrary {
                generation,
                rows,
                refresh: false,
            }),
        ] => {
            assert_eq!(*rows, [true, false, true]);
            *generation
        }
        other => panic!("expected refresh, got {other:?}"),
    };
    assert!(state.content_row_items[1].is_empty());
    state.jellyfin_event(crate::jellyfin::Event::RowLoaded {
        generation: generation - 1,
        row: JellyfinHomeRow::ContinueWatching,
        items: vec![real_library_item(
            "stale",
            "Stale",
            ContentKind::Movie,
            None,
        )],
        total: None,
        next_offset: None,
        append: false,
    });
    state.jellyfin_event(crate::jellyfin::Event::RowLoaded {
        generation,
        row: JellyfinHomeRow::NextUp,
        items: vec![real_library_item(
            "disabled",
            "Disabled",
            ContentKind::Episode,
            None,
        )],
        total: None,
        next_offset: None,
        append: false,
    });
    assert!(state.home_rows().iter().all(|row| {
        row.items
            .iter()
            .all(|item| item.id != "stale" && item.id != "disabled")
    }));
}

#[test]
fn real_home_rows_page_append_and_show_compact_error_retry_preserving_row_state() {
    let mut state = ready_state();
    state.open(1);
    state.drawer_visibility = 1.;
    let generation = start_real_library(&mut state);
    let items: Vec<_> = (0..12)
        .map(|index| {
            real_library_item(
                &format!("movie-{index}"),
                &format!("Movie {index}"),
                ContentKind::Movie,
                None,
            )
        })
        .collect();
    state.jellyfin_event(crate::jellyfin::Event::RowLoaded {
        generation,
        row: JellyfinHomeRow::RecentlyAdded,
        items,
        total: Some(20),
        next_offset: Some(12),
        append: false,
    });
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(2, "movie-10".into()), &controls_now);
    let effects = state.take_deferred_effects();
    let [
        Effect::Jellyfin(crate::jellyfin::Command::LoadRowPage {
            generation: page_generation,
            row: JellyfinHomeRow::RecentlyAdded,
            offset: 12,
        }),
    ] = effects.as_slice()
    else {
        panic!("expected paging fetch at end of row: {effects:?}");
    };
    assert_eq!(*page_generation, generation);
    assert!(matches!(
        state.take_deferred_effects().as_slice(),
        [] | [Effect::Save]
    ));
    assert!(state.content_row_loading(2));
    let more: Vec<_> = (12..20)
        .map(|index| {
            real_library_item(
                &format!("movie-{index}"),
                &format!("Movie {index}"),
                ContentKind::Movie,
                None,
            )
        })
        .collect();
    state.jellyfin_event(crate::jellyfin::Event::RowLoaded {
        generation,
        row: JellyfinHomeRow::RecentlyAdded,
        items: more,
        total: Some(20),
        next_offset: None,
        append: true,
    });
    assert_eq!(state.content_row_items_len(2), 20);
    assert_eq!(state.content_row_total(2), Some(20));
    assert!(!state.content_row_loading(2));
    state.jellyfin_event(crate::jellyfin::Event::RowFailed {
        generation,
        row: JellyfinHomeRow::RecentlyAdded,
        error: crate::jellyfin::JellyfinError::new(crate::jellyfin::ErrorKind::Timeout),
        append: true,
    });
    assert!(
        state.content_row_error(2).is_none(),
        "append failures keep loaded cards"
    );
    assert_eq!(state.content_row_items_len(2), 20);
    assert!(state.take_deferred_effects().is_empty());

    // Empty row failures become a compact error row with Retry, not a dead empty shelf.
    state.jellyfin_event(crate::jellyfin::Event::RowFailed {
        generation,
        row: JellyfinHomeRow::NextUp,
        error: crate::jellyfin::JellyfinError::new(crate::jellyfin::ErrorKind::ServerError),
        append: false,
    });
    let next_up = state
        .home_rows()
        .into_iter()
        .find(|row| row.kind == JellyfinHomeRow::NextUp)
        .expect("failed enabled row must remain as compact error");
    assert!(next_up.items.is_empty());
    assert!(state.content_row_error(1).is_some());
    let scene = test_scene(&state);
    let retry_label = state.preferences.language.t("retry").to_owned();
    assert!(
        scene.draw.iter().any(|draw| matches!(
            draw,
            crate::renderer::Draw::Text(value, ..) if value == &retry_label
        )),
        "compact row error must show the localized Retry action"
    );
    assert!(
        scene
            .controls
            .iter()
            .any(|control| control.target == Target::HomeRowRetry(1))
    );
    let retry_controls = controls(&state);
    state.focus(Target::HomeRowRetry(1), &retry_controls);
    let effects = state.activate();
    assert!(matches!(
        effects.as_slice(),
        [Effect::Jellyfin(crate::jellyfin::Command::FetchLibrary { rows, .. })] if rows == &[true, true, true]
    ));
}

#[test]
fn content_details_show_backdrop_and_handle_zero_and_one_app_paths() {
    // No compatible app: full details with metadata, no launch.
    let mut state = ready_state();
    set_installed_apps(&mut state, &[("netflix", "Netflix")]);
    let generation = start_real_library(&mut state);
    let movie = real_library_item("solo-movie", "Solo Movie", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        vec![movie],
    );
    state.jellyfin_event(crate::jellyfin::Event::ArtworkReady {
        generation,
        item_id: "solo-movie".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/backdrop.jpg".into(),
    });
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(0, "solo-movie".into()), &controls_now);
    let effects = state.activate();
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::LaunchContent { .. }))
    );
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert_eq!(state.focus, Target::ContentClose);
    let scene = test_scene(&state);
    assert!(scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, rect, ..)
            if path == "/tmp/backdrop.jpg" && rect.w == 1920. && rect.h == 1080.
    )));
    let labels = text(&scene.draw);
    assert!(labels.iter().any(|line| line == "Solo Movie"));
    assert!(
        labels
            .iter()
            .any(|line| line.contains("No compatible app") || line.contains("compatible app"))
    );
    let back = state.back();
    assert!(back.is_empty());
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::HomeRowItem(0, "solo-movie".into()));

    // One Item-handoff app: direct launch with validated adapter params and saved default.
    let mut state = ready_state();
    set_installed_apps(
        &mut state,
        &[("netflix", "Netflix"), ("org.litefin.app", "Litefin")],
    );
    let generation = start_real_library(&mut state);
    let movie = real_library_item("direct-movie", "Direct Movie", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        vec![movie],
    );
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(0, "direct-movie".into()), &controls_now);
    let effects = state.activate();
    assert!(effects.iter().any(|effect| matches!(effect, Effect::Save)));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchContent { app_id, params }
            if app_id == "org.litefin.app"
                && params == &serde_json::json!({"itemId": "direct-movie", "play": true})
    )));
    assert_eq!(state.preferences.jellyfin_playback_app, "org.litefin.app");
    assert!(state.overlay.is_none());

    // One AppOnly app without a matching preferred default opens the chooser; selecting it
    // launches immediately (no app-only confirmation) and saves the default.
    let mut state = ready_state();
    state.preferences.jellyfin_playback_app = "org.litefin.app".into();
    set_installed_apps(
        &mut state,
        &[("netflix", "Netflix"), ("org.jellyfin.webos", "Jellyfin")],
    );
    let generation = start_real_library(&mut state);
    let movie = real_library_item("webos-movie", "WebOS Movie", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        vec![movie],
    );
    assert!(state.jellyfin_playback_missing());
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(0, "webos-movie".into()), &controls_now);
    let effects = state.activate();
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(crate::jellyfin::Command::FetchArtwork {
            kind: crate::jellyfin::ArtworkKind::Backdrop,
            ..
        })
    )));
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::LaunchContent { .. }))
    );
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert_eq!(state.focus, Target::ContentApp("org.jellyfin.webos".into()));
    assert_eq!(state.preferences.jellyfin_playback_app, "org.litefin.app");
    state.back();
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::HomeRowItem(0, "webos-movie".into()));
    assert_eq!(state.preferences.jellyfin_playback_app, "org.litefin.app");

    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(0, "webos-movie".into()), &controls_now);
    state.activate();
    assert_eq!(state.focus, Target::ContentApp("org.jellyfin.webos".into()));
    let chooser = test_scene(&state);
    assert_eq!(
        chooser
            .controls
            .iter()
            .filter(|control| matches!(control.target, Target::ContentApp(_)))
            .count(),
        1
    );
    let effects = state.activate();
    assert_eq!(
        state.preferences.jellyfin_playback_app,
        "org.jellyfin.webos"
    );
    assert!(effects.iter().any(|effect| matches!(effect, Effect::Save)));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchContent { app_id, params }
            if app_id == "org.jellyfin.webos" && params == &serde_json::json!({})
    )));
    assert!(state.overlay.is_none());
}

#[test]
fn content_chooser_launches_selected_app_and_preferred_launches_directly() {
    let mut state = ready_state();
    set_installed_apps(
        &mut state,
        &[
            ("netflix", "Netflix"),
            ("org.jellyfin.webos", "Jellyfin"),
            ("org.litefin.app", "Litefin"),
        ],
    );
    let generation = start_real_library(&mut state);
    let episode = real_library_item(
        "choice-ep",
        "Choice Episode",
        ContentKind::Episode,
        Some(0.2),
    );
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        vec![episode],
    );
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(0, "choice-ep".into()), &controls_now);
    let effects = state.activate();
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(crate::jellyfin::Command::FetchArtwork { .. })
    )));
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert_eq!(state.focus, Target::ContentApp("org.litefin.app".into()));
    let choices = state.content_detail_choices();
    assert_eq!(
        choices.len(),
        2,
        "real inventory only, never mock fixture apps"
    );
    assert_eq!(choices[0].app_id, "org.litefin.app");
    assert_eq!(choices[1].app_id, "org.jellyfin.webos");

    // Choosing an AppOnly app launches immediately and saves it as the one default,
    // with no confirmation modal.
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::ContentApp("org.jellyfin.webos".into()));
    let effects = state.activate();
    assert!(effects.contains(&Effect::Save));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchContent { app_id, params }
            if app_id == "org.jellyfin.webos" && params == &serde_json::json!({})
    )));
    assert_eq!(
        state.preferences.jellyfin_playback_app,
        "org.jellyfin.webos"
    );
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::HomeRowItem(0, "choice-ep".into()));

    // With the saved preferred AppOnly app installed, selecting the card launches it
    // directly without the details/chooser screen or another save.
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(0, "choice-ep".into()), &controls_now);
    let effects = state.activate();
    assert!(!effects.contains(&Effect::Save));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchContent { app_id, params }
            if app_id == "org.jellyfin.webos" && params == &serde_json::json!({})
    )));
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::HomeRowItem(0, "choice-ep".into()));

    // Saved preferred Item-handoff app launches directly too.
    let mut item_state = ready_state();
    item_state.preferences.jellyfin_playback_app = "org.litefin.app".into();
    set_installed_apps(
        &mut item_state,
        &[
            ("netflix", "Netflix"),
            ("org.jellyfin.webos", "Jellyfin"),
            ("org.litefin.app", "Litefin"),
        ],
    );
    let generation = start_real_library(&mut item_state);
    load_real_row(
        &mut item_state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![real_library_item(
            "preferred-movie",
            "Preferred Movie",
            ContentKind::Movie,
            None,
        )],
    );
    let controls_now = controls(&item_state);
    item_state.focus(
        Target::HomeRowItem(2, "preferred-movie".into()),
        &controls_now,
    );
    let effects = item_state.activate();
    assert!(!effects.contains(&Effect::Save));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchContent { app_id, params }
            if app_id == "org.litefin.app"
                && params == &serde_json::json!({"itemId": "preferred-movie", "play": true})
    )));
    assert!(item_state.overlay.is_none());
    assert_eq!(
        item_state.focus,
        Target::HomeRowItem(2, "preferred-movie".into())
    );

    // A stored preferred app that is missing/unsupported falls back to the chooser
    // focused on the first compatible app (not the stale preference).
    let mut missing = ready_state();
    missing.preferences.jellyfin_playback_app = "org.litefin.app".into();
    set_installed_apps(
        &mut missing,
        &[("netflix", "Netflix"), ("org.jellyfin.webos", "Jellyfin")],
    );
    let generation = start_real_library(&mut missing);
    load_real_row(
        &mut missing,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![real_library_item(
            "missing-pref-movie",
            "Missing Pref Movie",
            ContentKind::Movie,
            None,
        )],
    );
    let controls_now = controls(&missing);
    missing.focus(
        Target::HomeRowItem(2, "missing-pref-movie".into()),
        &controls_now,
    );
    let effects = missing.activate();
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::LaunchContent { .. }))
    );
    assert!(matches!(missing.overlay, Some(Overlay::ContentDetails)));
    assert_eq!(
        missing.focus,
        Target::ContentApp("org.jellyfin.webos".into())
    );
    assert!(
        missing
            .content_detail_choices()
            .iter()
            .all(|app| !app.preferred)
    );
}

#[test]
fn content_details_close_cleanly_on_session_expiry_and_web_sign_out() {
    let mut state = ready_state();
    set_installed_apps(&mut state, &[("org.jellyfin.webos", "Jellyfin")]);
    let generation = start_real_library(&mut state);
    let episode = real_library_item(
        "modal-episode",
        "Modal Episode",
        ContentKind::Episode,
        Some(0.25),
    );
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        vec![episode],
    );
    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(0, "modal-episode".into()),
        &controls_now,
    );
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert_eq!(state.focus, Target::ContentApp("org.jellyfin.webos".into()));

    let effects = state.apply_web_jellyfin_sign_out();
    let [Effect::Jellyfin(Command::SignOut { generation })] = effects.as_slice() else {
        panic!("expected SignOut command: {effects:?}");
    };
    state.jellyfin_event(Event::SignedOut {
        generation: *generation,
        cache_stale: false,
    });
    assert!(state.overlay.is_none());
    assert!(state.content_detail_item().is_none());
    assert!(!matches!(
        state.focus,
        Target::ContentApp(_) | Target::ContentClose
    ));

    let mut state = ready_state();
    set_installed_apps(&mut state, &[("org.jellyfin.webos", "Jellyfin")]);
    let generation = start_real_library(&mut state);
    let episode = real_library_item(
        "expired-episode",
        "Expired Episode",
        ContentKind::Episode,
        None,
    );
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        vec![episode],
    );
    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(0, "expired-episode".into()),
        &controls_now,
    );
    state.activate();
    state.jellyfin_event(Event::SessionExpired {
        generation,
        credential_delete_failed: false,
        cache_stale: false,
    });
    assert!(state.overlay.is_none());
    assert!(state.content_detail_item().is_none());
    assert!(matches!(
        state.focus,
        Target::App(_) | Target::SettingsMenu | Target::WeatherConfigure
    ));
}

#[test]
fn home_row_retry_restores_card_focus_and_back_returns_to_favourites() {
    let mut state = ready_state();
    state.open(1);
    state.drawer_visibility = 1.;
    let generation = start_real_library(&mut state);
    state.jellyfin_event(Event::RowFailed {
        generation,
        row: JellyfinHomeRow::ContinueWatching,
        error: crate::jellyfin::JellyfinError::new(crate::jellyfin::ErrorKind::ServerError),
        append: false,
    });
    let controls_now = controls(&state);
    state.focus(Target::HomeRowRetry(0), &controls_now);
    let effects = state.activate();
    let [Effect::Jellyfin(Command::FetchLibrary { generation, .. })] = effects.as_slice() else {
        panic!("retry must refresh library: {effects:?}");
    };
    let retry_generation = *generation;
    assert_eq!(state.focus, Target::HomeRowRetry(0));
    state.jellyfin_event(Event::RowLoaded {
        generation: retry_generation,
        row: JellyfinHomeRow::ContinueWatching,
        items: vec![real_library_item(
            "retry-episode",
            "Retry Episode",
            ContentKind::Episode,
            Some(0.5),
        )],
        total: Some(1),
        next_offset: None,
        append: false,
    });
    assert_eq!(state.focus, Target::HomeRowItem(0, "retry-episode".into()));
    state.back();
    assert!(matches!(state.focus, Target::App(_)));

    state.jellyfin_event(Event::RowFailed {
        generation: retry_generation,
        row: JellyfinHomeRow::NextUp,
        error: crate::jellyfin::JellyfinError::new(crate::jellyfin::ErrorKind::ServerError),
        append: false,
    });
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.page, Page::Apps);
    let controls_now = controls(&state);
    state.focus(Target::HomeRowRetry(1), &controls_now);
    state.back();
    assert!(matches!(state.focus, Target::App(_)));
}

#[test]
fn home_row_retry_focus_recovers_when_rows_empty_or_load_cached_items() {
    let mut state = ready_state();
    state.open(1);
    state.drawer_visibility = 1.;
    let generation = start_real_library(&mut state);
    state.jellyfin_event(Event::RowFailed {
        generation,
        row: JellyfinHomeRow::ContinueWatching,
        error: crate::jellyfin::JellyfinError::new(crate::jellyfin::ErrorKind::ServerError),
        append: false,
    });
    let controls_now = controls(&state);
    state.focus(Target::HomeRowRetry(0), &controls_now);
    state.jellyfin_event(Event::RowLoaded {
        generation,
        row: JellyfinHomeRow::ContinueWatching,
        items: Vec::new(),
        total: Some(0),
        next_offset: None,
        append: false,
    });
    assert!(matches!(state.focus, Target::App(_)));
    state.jellyfin_event(Event::RowFailed {
        generation,
        row: JellyfinHomeRow::ContinueWatching,
        error: crate::jellyfin::JellyfinError::new(crate::jellyfin::ErrorKind::ServerError),
        append: false,
    });
    state.focus(Target::HomeRowRetry(0), &controls_now);
    state.jellyfin_event(Event::LibraryLoaded {
        generation,
        rows: vec![crate::jellyfin::LibraryRow {
            row: JellyfinHomeRow::ContinueWatching,
            items: vec![real_library_item(
                "cached-episode",
                "Cached Episode",
                ContentKind::Episode,
                Some(0.4),
            )],
        }],
    });
    assert_eq!(state.focus, Target::HomeRowItem(0, "cached-episode".into()));
}

#[test]
fn populated_row_refresh_failure_keeps_cached_cards_and_paging_can_retry() {
    let mut state = ready_state();
    state.open(1);
    state.drawer_visibility = 1.;
    let generation = start_real_library(&mut state);
    let first: Vec<_> = (0..12)
        .map(|index| {
            real_library_item(
                &format!("cached-{index}"),
                &format!("Cached {index}"),
                ContentKind::Movie,
                None,
            )
        })
        .collect();
    state.jellyfin_event(Event::RowLoaded {
        generation,
        row: JellyfinHomeRow::RecentlyAdded,
        items: first,
        total: Some(20),
        next_offset: Some(12),
        append: false,
    });
    // A cached row failing its network refresh stays visible without a hidden error gate.
    state.jellyfin_event(Event::RowFailed {
        generation,
        row: JellyfinHomeRow::RecentlyAdded,
        error: crate::jellyfin::JellyfinError::new(crate::jellyfin::ErrorKind::ServerError),
        append: false,
    });
    assert_eq!(state.content_row_items_len(2), 12);
    assert!(state.content_row_error(2).is_none());
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(2, "cached-10".into()), &controls_now);
    assert!(matches!(
        state.take_deferred_effects().as_slice(),
        [Effect::Jellyfin(Command::LoadRowPage {
            offset: 12,
            row: JellyfinHomeRow::RecentlyAdded,
            ..
        })]
    ));
    assert!(state.content_row_loading(2));
    state.jellyfin_event(Event::RowFailed {
        generation,
        row: JellyfinHomeRow::RecentlyAdded,
        error: crate::jellyfin::JellyfinError::new(crate::jellyfin::ErrorKind::Timeout),
        append: true,
    });
    assert!(!state.content_row_loading(2));
    assert!(state.content_row_error(2).is_none());
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(2, "cached-10".into()), &controls_now);
    assert!(matches!(
        state.take_deferred_effects().as_slice(),
        [Effect::Jellyfin(Command::LoadRowPage {
            offset: 12,
            row: JellyfinHomeRow::RecentlyAdded,
            ..
        })]
    ));
}

#[test]
fn open_details_survive_row_refresh_and_removed_items_restore_focus() {
    let mut state = ready_state();
    state.open(1);
    state.drawer_visibility = 1.;
    set_installed_apps(
        &mut state,
        &[
            ("org.jellyfin.webos", "Jellyfin"),
            ("org.litefin.app", "Litefin"),
        ],
    );
    let generation = start_real_library(&mut state);
    let movie = real_library_item("snapshot-movie", "Snapshot Movie", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(2, "snapshot-movie".into()),
        &controls_now,
    );
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert!(state.content_detail_item().is_some());
    state.jellyfin_event(Event::RowLoaded {
        generation,
        row: JellyfinHomeRow::RecentlyAdded,
        items: Vec::new(),
        total: Some(0),
        next_offset: None,
        append: false,
    });
    assert!(state.content_detail_item().is_some());
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    state.back();
    assert!(state.overlay.is_none());
    assert_eq!(state.page, Page::Apps);
    assert!(matches!(state.focus, Target::App(_) | Target::DockApp(_)));
    assert!(
        test_scene(&state)
            .controls
            .iter()
            .any(|control| control.target == state.focus)
    );
}

#[test]
fn home_row_headers_prefix_only_the_first_visible_jellyfin_row() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.open(0);
    expand_home(&mut state);
    let labels = text(&test_scene(&state).draw);
    assert!(
        labels
            .iter()
            .any(|label| label == "Jellyfin · Continue Watching")
    );
    assert!(labels.iter().any(|label| label == "Next Up"));
    assert!(labels.iter().any(|label| label == "Recently Added"));
    assert!(!labels.iter().any(|label| label == "Jellyfin · Next Up"));
    assert!(
        !labels
            .iter()
            .any(|label| label == "Jellyfin · Recently Added")
    );

    state.preferences.jellyfin_home_rows.continue_watching = false;
    state.dirty = true;
    let labels = text(&test_scene(&state).draw);
    assert!(labels.iter().any(|label| label == "Jellyfin · Next Up"));
    assert!(labels.iter().any(|label| label == "Recently Added"));
    assert!(
        !labels
            .iter()
            .any(|label| label == "Jellyfin · Recently Added")
    );
}

#[test]
fn home_scrolled_widgets_do_not_hit_test_in_the_fixed_header_strip() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.open(0);
    let widget = crate::state::Control {
        target: Target::WeatherConfigure,
        rect: crate::state::Rect::new(100., 110., 200., 80.),
        scrollable: true,
    };
    assert_eq!(
        state.hit_test(std::slice::from_ref(&widget), 150., 105.),
        None
    );
    assert_eq!(
        state.hit_test(&[widget], 150., 140.),
        Some(Target::WeatherConfigure)
    );
}

#[test]
fn home_backdrop_preview_debounces_highlight_changes_and_supports_pointer_hover() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let first = real_library_item("preview-a", "Preview A", ContentKind::Movie, None);
    let second = real_library_item("preview-b", "Preview B", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![first, second],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let start = Instant::now();
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "preview-a".into());
    assert!(state.home_backdrop_preview_tick(start).is_none());
    assert!(state.home_backdrop_preview_wait().is_some());
    assert!(
        !state.animating(),
        "preview debounce wakes the idle wait without forcing full VSync animation"
    );
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(90))
            .is_none()
    );
    // Moving before the debounce must not fetch the old card.
    state.pointer_focus(Target::HomeRowItem(2, "preview-b".into()));
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(100))
            .is_none()
    );
    assert!(state.take_deferred_effects().is_empty());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(200))
            .is_none(),
        "debounce restarts when the highlighted card changes"
    );
    let effect = state
        .home_backdrop_preview_tick(start + Duration::from_millis(620))
        .expect("stable highlighted card requests its backdrop");
    assert!(matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtworkPreview {
            generation: effect_generation,
            ref item_id,
        }) if effect_generation == generation && item_id == "preview-b"
    ));
    assert!(
        !state.jellyfin_busy(),
        "speculative preview fetch must not report busy"
    );
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(700))
            .is_none(),
        "the in-flight preview request is not repeated"
    );
    assert!(!state.jellyfin_busy());

    // Pointer hover works even when focus is not on a Home card.
    state.focus = Target::App("netflix".into());
    state.pointer = true;
    state.hover = Some(Target::HomeRowItem(2, "preview-a".into()));
    let hover_start = start + Duration::from_millis(800);
    assert!(state.home_backdrop_preview_tick(hover_start).is_none());
    assert!(
        state
            .home_backdrop_preview_tick(hover_start + Duration::from_millis(200))
            .is_none(),
        "pointer hover uses a longer dwell"
    );
    let hover = state
        .home_backdrop_preview_tick(hover_start + Duration::from_millis(550))
        .expect("hovered card requests its backdrop after the dwell");
    assert!(matches!(
        hover,
        Effect::Jellyfin(Command::FetchArtworkPreview {
            ref item_id,
            ..
        }) if item_id == "preview-a"
    ));
    assert!(!state.jellyfin_busy());
}

#[test]
fn home_backdrop_preview_renders_ready_backdrop_and_restores_wallpaper() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let movie = real_library_item("bg-movie", "Backdrop Movie", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "bg-movie".into());
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "bg-movie".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/bg-movie.jpg".into(),
    });
    let appeared = Instant::now();
    state.sync_home_background_at(appeared);
    let fading = test_scene(&state);
    assert!(
        full_screen_tinted(&fading.draw, "/tmp/bg-movie.jpg").is_some(),
        "a newly ready backdrop fades in over the wallpaper"
    );
    assert!(
        fading.draw.iter().any(|draw| matches!(
            draw,
            crate::renderer::Draw::Image(path, rect, 0., false)
                if path != "/tmp/bg-movie.jpg" && rect.w == 1920. && rect.h == 1080.
        )),
        "the wallpaper is held underneath during the fade"
    );
    state.sync_home_background_at(appeared + Duration::from_millis(400));
    let scene = test_scene(&state);
    let image = scene
        .draw
        .iter()
        .position(|draw| {
            matches!(
                draw,
                crate::renderer::Draw::Image(path, rect, 0., false)
                    if path == "/tmp/bg-movie.jpg" && rect.w == 1920. && rect.h == 1080.
            )
        })
        .expect("highlighted card backdrop fills Home once settled");
    assert!(
        scene.draw[image + 1..].iter().any(|draw| matches!(
            draw,
            crate::renderer::Draw::RoundedGradient(rect, 0., _, _)
                if rect.w == 1920. && rect.h == 1080.
        )),
        "a readable full-screen scrim follows the preview backdrop"
    );
    assert!(
        !state.animating(),
        "settled backdrop fade stops requesting animation frames"
    );

    // Leaving the Home card crossfades back to the normal wallpaper.
    state.focus = Target::App("netflix".into());
    let leaving = Instant::now();
    state.sync_home_background_at(leaving);
    let fading = test_scene(&state);
    assert!(
        full_screen_image(&fading.draw, "/tmp/bg-movie.jpg"),
        "the previous backdrop stays visible while fading out"
    );
    assert!(
        fading.draw.iter().any(|draw| matches!(
            draw,
            crate::renderer::Draw::TintedImage(path, rect, 0., false, tint)
                if path != "/tmp/bg-movie.jpg"
                    && rect.w == 1920.
                    && rect.h == 1080.
                    && tint[3] < 1.
        )),
        "the wallpaper fades in over the outgoing backdrop"
    );
    state.sync_home_background_at(leaving + Duration::from_millis(400));
    let scene = test_scene(&state);
    assert!(!full_screen_image(&scene.draw, "/tmp/bg-movie.jpg"));
    assert!(state.home_background_transition.is_none());
    assert!(!state.animating());

    // Other pages and overlays fade the Home preview out and never keep it settled.
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "bg-movie".into());
    let restored = Instant::now();
    state.sync_home_background_at(restored);
    state.sync_home_background_at(restored + Duration::from_millis(400));
    assert!(full_screen_image(
        &test_scene(&state).draw,
        "/tmp/bg-movie.jpg"
    ));
    state.open(2);
    let page_leave = Instant::now();
    state.sync_home_background_at(page_leave);
    assert!(full_screen_image(
        &test_scene(&state).draw,
        "/tmp/bg-movie.jpg"
    ));
    state.sync_home_background_at(page_leave + Duration::from_millis(400));
    assert!(!full_screen_image(
        &test_scene(&state).draw,
        "/tmp/bg-movie.jpg"
    ));
    state.open(0);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "bg-movie".into());
    state.overlay = Some(Overlay::Inputs);
    state.sync_home_background_at(Instant::now());
    assert!(!full_screen_image(
        &test_scene(&state).draw,
        "/tmp/bg-movie.jpg"
    ));
    state.sync_home_background_at(Instant::now());
    assert!(!full_screen_image(
        &test_scene(&state).draw,
        "/tmp/bg-movie.jpg"
    ));
}

#[test]
fn episode_home_backdrop_preview_uses_series_id_for_home_and_details() {
    let mut state = ready_state();
    set_installed_apps(&mut state, &[("netflix", "Netflix")]);
    let generation = start_real_library(&mut state);
    let mut episode = real_library_item("series-episode", "Show", ContentKind::Episode, Some(0.4));
    episode.backdrop_id = Some("series-show".into());
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        vec![episode],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::ContinueWatching);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(0, "series-episode".into());
    let start = Instant::now();
    assert!(state.home_backdrop_preview_tick(start).is_none());
    let effect = state
        .home_backdrop_preview_tick(start + Duration::from_millis(350))
        .expect("episode preview requests the series backdrop");
    assert!(matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtworkPreview {
            ref item_id,
            ..
        }) if item_id == "series-show"
    ));
    assert!(!state.jellyfin_busy());
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "series-show".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/series-show.jpg".into(),
    });
    let scene = test_scene(&state);
    assert!(scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, rect, 0., false)
            if path == "/tmp/series-show.jpg" && rect.w == 1920. && rect.h == 1080.
    )));
    assert!(!scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, ..) if path.contains("series-episode")
    )));

    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(0, "series-episode".into()),
        &controls_now,
    );
    let effects = state.activate();
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert!(!effects.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(
            Command::FetchArtwork {
                kind: crate::jellyfin::ArtworkKind::Backdrop,
                ..
            } | Command::FetchArtworkPreview { .. }
        )
    )));
    let scene = test_scene(&state);
    assert!(scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, rect, 0., false)
            if path == "/tmp/series-show.jpg" && rect.w == 1920. && rect.h == 1080.
    )));
}

#[test]
fn home_backdrop_preview_failure_eviction_disconnect_and_mock_keep_wallpaper_and_clear_busy() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let movie = real_library_item("fail-movie", "Fail Movie", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "fail-movie".into());
    let start = Instant::now();
    assert!(state.home_backdrop_preview_tick(start).is_none());
    let effect = state
        .home_backdrop_preview_tick(start + Duration::from_millis(350))
        .expect("preview request");
    assert!(matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtworkPreview { .. })
    ));
    assert!(!state.jellyfin_busy());
    state.jellyfin_event(Event::ArtworkFailed {
        generation,
        item_id: "fail-movie".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
    });
    assert!(!state.jellyfin_busy());
    let scene = test_scene(&state);
    assert!(!scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, ..) if path.contains("fail-movie")
    )));
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(400))
            .is_none(),
        "a failed preview is not retried every frame while still highlighted"
    );

    // A ready path that is later evicted drops back to wallpaper and refetches cleanly.
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "fail-movie".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/fail-movie.jpg".into(),
    });
    assert!(test_scene(&state).draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, ..) if path == "/tmp/fail-movie.jpg"
    )));
    state.jellyfin_event(Event::ArtworkEvicted {
        generation,
        paths: vec!["/tmp/fail-movie.jpg".into()],
    });
    assert!(!test_scene(&state).draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, ..) if path == "/tmp/fail-movie.jpg"
    )));
    let stolen = Instant::now();
    assert!(state.home_backdrop_preview_tick(stolen).is_none());
    let refetch = state
        .home_backdrop_preview_tick(stolen + Duration::from_millis(350))
        .expect("evicted highlighted backdrop is requested again");
    assert!(matches!(
        refetch,
        Effect::Jellyfin(Command::FetchArtworkPreview {
            ref item_id,
            ..
        }) if item_id == "fail-movie"
    ));
    assert!(!state.jellyfin_busy());

    // Disconnected sessions never request preview artwork.
    state.preferences.jellyfin_account_id.clear();
    assert!(!state.jellyfin_connected());
    assert!(
        state
            .home_backdrop_preview_tick(stolen + Duration::from_millis(500))
            .is_none()
    );
    assert!(!state.jellyfin_busy());

    // Mock rows are not real artwork and never issue preview requests.
    let mut mock = ready_state();
    mock.open(0);
    mock.focus = Target::HomeRowItem(0, "jellyfin-episode".into());
    assert!(
        mock.home_backdrop_preview_tick(Instant::now() + Duration::from_millis(300))
            .is_none()
    );
    assert!(!mock.jellyfin_busy());
}

#[test]
fn home_backdrop_preview_generation_bump_clears_tracking_after_signout_failure() {
    use crate::jellyfin::{Command, ErrorKind, Event, JellyfinError};
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let movie = real_library_item(
        "signout-preview",
        "Signout Preview",
        ContentKind::Movie,
        None,
    );
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "signout-preview".into());
    let start = Instant::now();
    assert!(state.home_backdrop_preview_tick(start).is_none());
    let preview = state
        .home_backdrop_preview_tick(start + Duration::from_millis(350))
        .expect("preview request");
    assert!(matches!(
        preview,
        Effect::Jellyfin(Command::FetchArtworkPreview {
            generation: effect_generation,
            ref item_id,
        }) if effect_generation == generation && item_id == "signout-preview"
    ));
    assert!(!state.jellyfin_busy());

    // Web sign-out bumps the generation, cancelling the in-flight worker job without
    // an ArtworkFinished event; the failed sign-out must not leave preview tracking stuck.
    let effects = state.apply_web_jellyfin_sign_out();
    let [
        Effect::Jellyfin(Command::SignOut {
            generation: signout_generation,
        }),
    ] = effects.as_slice()
    else {
        panic!("expected SignOut command: {effects:?}");
    };
    assert!(*signout_generation > generation);
    assert!(
        state
            .jellyfin_event(Event::SignOutFailed {
                generation: *signout_generation,
                error: JellyfinError::new(ErrorKind::SignoutDeleteFailed),
            })
            .is_empty()
    );
    assert!(state.jellyfin_connected());
    assert!(!state.jellyfin_busy());

    // A later highlight can request the backdrop again under the new generation.
    state.focus = Target::App("netflix".into());
    let away = Instant::now();
    assert!(state.home_backdrop_preview_tick(away).is_none());
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "signout-preview".into());
    let back = away + Duration::from_millis(50);
    assert!(state.home_backdrop_preview_tick(back).is_none());
    let retried = state
        .home_backdrop_preview_tick(back + Duration::from_millis(350))
        .expect("later highlight re-requests the cancelled preview");
    assert!(matches!(
        retried,
        Effect::Jellyfin(Command::FetchArtworkPreview {
            generation: effect_generation,
            ref item_id,
        }) if effect_generation == *signout_generation && item_id == "signout-preview"
    ));
    assert!(!state.jellyfin_busy());
}

#[test]
fn opening_details_while_preview_in_flight_reuses_pending_backdrop_request() {
    use crate::jellyfin::{Command, Event};
    let mut state = ready_state();
    set_installed_apps(&mut state, &[("netflix", "Netflix")]);
    let generation = start_real_library(&mut state);
    let movie = real_library_item(
        "inflight-detail",
        "Inflight Detail",
        ContentKind::Movie,
        None,
    );
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "inflight-detail".into());
    let start = Instant::now();
    assert!(state.home_backdrop_preview_tick(start).is_none());
    let preview = state
        .home_backdrop_preview_tick(start + Duration::from_millis(350))
        .expect("preview request");
    assert!(matches!(
        preview,
        Effect::Jellyfin(Command::FetchArtworkPreview {
            ref item_id,
            ..
        }) if item_id == "inflight-detail"
    ));

    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(2, "inflight-detail".into()),
        &controls_now,
    );
    let effects = state.activate();
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert!(!effects.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(
            Command::FetchArtwork {
                kind: crate::jellyfin::ArtworkKind::Backdrop,
                ..
            } | Command::FetchArtworkPreview { .. }
        )
    )));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtwork {
            item_id,
            kind: crate::jellyfin::ArtworkKind::Primary,
            ..
        }) if item_id == "inflight-detail"
    )));
    assert!(state.jellyfin_busy());

    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "inflight-detail".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/inflight-detail.jpg".into(),
    });
    state.jellyfin_event(Event::ArtworkFailed {
        generation,
        item_id: "inflight-detail".into(),
        kind: crate::jellyfin::ArtworkKind::Primary,
    });
    assert!(!state.jellyfin_busy());
    let scene = test_scene(&state);
    assert!(scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, rect, 0., false)
            if path == "/tmp/inflight-detail.jpg" && rect.w == 1920. && rect.h == 1080.
    )));
}

#[test]
fn missing_artwork_home_card_skips_backdrop_preview_request() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let mut movie = real_library_item("no-preview-art", "No Preview Art", ContentKind::Movie, None);
    movie.missing_artwork = true;
    movie.has_thumb = false;
    movie.has_backdrop = false;
    movie.has_primary = false;
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "no-preview-art".into());
    let start = Instant::now();
    assert!(state.home_backdrop_preview_tick(start).is_none());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(300))
            .is_none(),
        "missing-artwork cards must not queue doomed backdrop jobs"
    );
    assert!(!state.jellyfin_busy());
    assert!(state.take_deferred_effects().is_empty());
}

#[test]
fn missing_artwork_episode_with_series_backdrop_still_requests_trimmed_preview() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let mut episode = real_library_item(
        "missing-own-tags-episode",
        "Show",
        ContentKind::Episode,
        Some(0.2),
    );
    episode.missing_artwork = true;
    episode.backdrop_id = Some("  series-valid  ".into());
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        vec![episode],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::ContinueWatching);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(0, "missing-own-tags-episode".into());
    let start = Instant::now();
    assert!(state.home_backdrop_preview_tick(start).is_none());
    let effect = state
        .home_backdrop_preview_tick(start + Duration::from_millis(350))
        .expect("parent-series backdrop is still requested for a missing-tag episode");
    assert!(matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtworkPreview {
            ref item_id,
            ..
        }) if item_id == "series-valid"
    ));
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "series-valid".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/series-valid.jpg".into(),
    });
    let scene = test_scene(&state);
    assert!(scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, rect, 0., false)
            if path == "/tmp/series-valid.jpg" && rect.w == 1920. && rect.h == 1080.
    )));
    assert!(!state.jellyfin_busy());
}

#[test]
fn home_backdrop_preview_focus_return_coalesces_and_renders_late_ready() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let first = real_library_item("focus-a", "Focus A", ContentKind::Movie, None);
    let second = real_library_item("focus-b", "Focus B", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![first, second],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let start = Instant::now();
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "focus-a".into());
    assert!(state.home_backdrop_preview_tick(start).is_none());
    let first_request = state
        .home_backdrop_preview_tick(start + Duration::from_millis(350))
        .expect("preview A request");
    assert!(matches!(
        first_request,
        Effect::Jellyfin(Command::FetchArtworkPreview { ref item_id, .. }) if item_id == "focus-a"
    ));
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "focus-b".into());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(400))
            .is_none()
    );
    let second_request = state
        .home_backdrop_preview_tick(start + Duration::from_millis(750))
        .expect("preview B request");
    assert!(matches!(
        second_request,
        Effect::Jellyfin(Command::FetchArtworkPreview { ref item_id, .. }) if item_id == "focus-b"
    ));
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "focus-a".into());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(800))
            .is_none()
    );
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(1200))
            .is_none(),
        "focus returning to an in-flight preview coalesces in State"
    );
    // Worker target moved to B, but A's late success must still satisfy State.
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "focus-a".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/focus-a.jpg".into(),
    });
    let scene = test_scene(&state);
    assert!(scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, rect, 0., false)
            if path == "/tmp/focus-a.jpg" && rect.w == 1920. && rect.h == 1080.
    )));
    assert!(!state.jellyfin_busy());
}

#[test]
fn home_backdrop_preview_details_coalesce_when_worker_target_moved() {
    let mut state = ready_state();
    set_installed_apps(&mut state, &[("netflix", "Netflix")]);
    let generation = start_real_library(&mut state);
    let first = real_library_item("detail-a", "Detail A", ContentKind::Movie, None);
    let second = real_library_item("detail-b", "Detail B", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![first, second],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let start = Instant::now();
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "detail-a".into());
    assert!(state.home_backdrop_preview_tick(start).is_none());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(350))
            .is_some()
    );
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "detail-b".into());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(400))
            .is_none()
    );
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(750))
            .is_some()
    );
    // Open details for A while its preview request is still active and worker target is B.
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "detail-a".into());
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(2, "detail-a".into()), &controls_now);
    let effects = state.activate();
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert!(!effects.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(
            Command::FetchArtwork {
                kind: crate::jellyfin::ArtworkKind::Backdrop,
                ..
            } | Command::FetchArtworkPreview { .. }
        )
    )));
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "detail-a".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/detail-a.jpg".into(),
    });
    state.jellyfin_event(Event::ArtworkFailed {
        generation,
        item_id: "detail-a".into(),
        kind: crate::jellyfin::ArtworkKind::Primary,
    });
    assert!(!state.jellyfin_busy());
    let scene = test_scene(&state);
    assert!(scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, rect, 0., false)
            if path == "/tmp/detail-a.jpg" && rect.w == 1920. && rect.h == 1080.
    )));
}

#[test]
fn home_backdrop_preview_failure_after_target_moved_clears_and_retries_on_refocus() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let first = real_library_item("fail-focus-a", "Fail Focus A", ContentKind::Movie, None);
    let second = real_library_item("fail-focus-b", "Fail Focus B", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![first, second],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let start = Instant::now();
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "fail-focus-a".into());
    assert!(state.home_backdrop_preview_tick(start).is_none());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(350))
            .is_some()
    );
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "fail-focus-b".into());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(400))
            .is_none()
    );
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(750))
            .is_some()
    );
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "fail-focus-a".into());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(800))
            .is_none()
    );
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(1200))
            .is_none(),
        "State coalesces focus returning to the in-flight preview"
    );
    state.jellyfin_event(Event::ArtworkFailed {
        generation,
        item_id: "fail-focus-a".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
    });
    assert!(!state.jellyfin_busy());
    let scene = test_scene(&state);
    assert!(!scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, ..) if path.contains("fail-focus-a")
    )));
    // Refocusing A after leaving clears the failed state and requests again.
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "fail-focus-b".into());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(1300))
            .is_none()
    );
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "fail-focus-a".into());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(1400))
            .is_none()
    );
    let retried = state
        .home_backdrop_preview_tick(start + Duration::from_millis(1800))
        .expect("refocused card retries its failed preview");
    assert!(matches!(
        retried,
        Effect::Jellyfin(Command::FetchArtworkPreview { ref item_id, .. })
            if item_id == "fail-focus-a"
    ));
    assert!(!state.jellyfin_busy());
}

#[test]
fn home_backdrop_preview_details_failure_after_target_moved_clears_busy() {
    let mut state = ready_state();
    set_installed_apps(&mut state, &[("netflix", "Netflix")]);
    let generation = start_real_library(&mut state);
    let first = real_library_item("fail-detail-a", "Fail Detail A", ContentKind::Movie, None);
    let second = real_library_item("fail-detail-b", "Fail Detail B", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![first, second],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let start = Instant::now();
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "fail-detail-a".into());
    assert!(state.home_backdrop_preview_tick(start).is_none());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(350))
            .is_some()
    );
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "fail-detail-b".into());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(400))
            .is_none()
    );
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(750))
            .is_some()
    );
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "fail-detail-a".into());
    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(2, "fail-detail-a".into()),
        &controls_now,
    );
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert!(state.jellyfin_busy());
    state.jellyfin_event(Event::ArtworkFailed {
        generation,
        item_id: "fail-detail-a".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
    });
    state.jellyfin_event(Event::ArtworkFailed {
        generation,
        item_id: "fail-detail-a".into(),
        kind: crate::jellyfin::ArtworkKind::Primary,
    });
    assert!(
        !state.jellyfin_busy(),
        "coalesced preview/details failure must clear busy tracking"
    );
}

#[test]
fn season_card_details_use_season_card_id_for_artwork_and_reference_for_litefin_launch() {
    let mut state = ready_state();
    set_installed_apps(
        &mut state,
        &[
            ("org.litefin.app", "Litefin"),
            ("org.jellyfin.webos", "Jellyfin for webOS"),
        ],
    );
    let generation = start_real_library(&mut state);
    let mut season = real_library_item("season-body-1", "The Body Show", ContentKind::Season, None);
    season.subtitle = "S1".into();
    season.metadata = "Drama · TV-MA".into();
    season.description = String::new();
    season.backdrop_id = Some("series-body".into());
    season.reference = ContentRef::Jellyfin("ep-newest".into());
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![season],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(2, "season-body-1".into()),
        &controls_now,
    );
    let effects = state.activate();
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtwork {
            item_id,
            kind: crate::jellyfin::ArtworkKind::Backdrop,
            ..
        }) if item_id == "series-body"
    )));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtwork {
            item_id,
            kind: crate::jellyfin::ArtworkKind::Primary,
            ..
        }) if item_id == "season-body-1"
    )));
    assert!(
        !effects.iter().any(|effect| matches!(
            effect,
            Effect::Jellyfin(Command::FetchArtwork { item_id, .. })
                if item_id == "ep-newest"
        )),
        "artwork stays keyed by the stable season card ID"
    );
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    let detail = state.content_detail.as_ref().expect("details open");
    assert_eq!(detail.item_id, "season-body-1");
    let item = state.content_detail_item().expect("detail item");
    assert_eq!(item.id, "season-body-1");
    assert_eq!(item.kind, ContentKind::Season);
    assert_eq!(item.reference, ContentRef::Jellyfin("ep-newest".into()));
    assert_eq!(state.focus, Target::ContentApp("org.litefin.app".into()));
    let effects = state.activate();
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchContent { app_id, params }
            if app_id == "org.litefin.app"
                && params == &serde_json::json!({"itemId": "ep-newest", "play": true})
    )));
    assert_eq!(state.focus, Target::HomeRowItem(2, "season-body-1".into()));
    assert!(state.overlay.is_none());
}

#[test]
fn season_card_single_litefin_app_launches_latest_episode_reference_directly() {
    let mut state = ready_state();
    set_installed_apps(&mut state, &[("org.litefin.app", "Litefin")]);
    let generation = start_real_library(&mut state);
    let mut season = real_library_item(
        "season-direct-1",
        "Direct Season Show",
        ContentKind::Season,
        None,
    );
    season.subtitle = "S3".into();
    season.backdrop_id = Some("series-direct".into());
    season.reference = ContentRef::Jellyfin("ep-direct-newest".into());
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![season],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(2, "season-direct-1".into()),
        &controls_now,
    );
    let effects = state.activate();
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchContent { app_id, params }
            if app_id == "org.litefin.app"
                && params == &serde_json::json!({"itemId": "ep-direct-newest", "play": true})
    )));
    assert!(state.overlay.is_none());
    assert_eq!(
        state.focus,
        Target::HomeRowItem(2, "season-direct-1".into())
    );
}

#[test]
fn home_card_prefers_thumb_then_backdrop_then_primary_and_falls_back() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let mut season = real_library_item("season-home-1", "Season Home", ContentKind::Season, None);
    season.subtitle = "S1".into();
    season.backdrop_id = Some("series-home".into());
    season.thumb_id = Some("ep-home-1".into());
    season.card_backdrop_id = Some("ep-home-1".into());
    season.reference = ContentRef::Jellyfin("ep-home-1".into());
    season.has_thumb = true;
    season.has_backdrop = true;
    season.has_primary = true;
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![season.clone()],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "season-home-1".into());
    for (item_id, kind, path) in [
        (
            "series-home",
            crate::jellyfin::ArtworkKind::Backdrop,
            "/tmp/season-details-backdrop.jpg",
        ),
        (
            "ep-home-1",
            crate::jellyfin::ArtworkKind::Backdrop,
            "/tmp/season-ep-backdrop.jpg",
        ),
        (
            "ep-home-1",
            crate::jellyfin::ArtworkKind::Thumb,
            "/tmp/season-thumb.jpg",
        ),
        (
            "season-home-1",
            crate::jellyfin::ArtworkKind::Primary,
            "/tmp/season-poster.jpg",
        ),
    ] {
        state.jellyfin_event(Event::ArtworkReady {
            generation,
            item_id: item_id.into(),
            kind,
            path: path.into(),
        });
    }
    assert_eq!(
        state.content_item_home_art_path(&season),
        Some("/tmp/season-thumb.jpg")
    );
    assert_eq!(
        state.content_item_backdrop_path(&season),
        Some("/tmp/season-details-backdrop.jpg"),
        "details/background keep the season backdrop semantics"
    );
    let scene = test_scene(&state);
    assert!(
        full_screen_image(&scene.draw, "/tmp/season-details-backdrop.jpg"),
        "Home background preview still uses Backdrop, never Thumb"
    );
    assert!(scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, rect, 18., true)
            if path == "/tmp/season-thumb.jpg" && rect.w == 320. && rect.h == 180.
    )));

    // Evicting/failing landscape art falls back in preference order without a blank card.
    state.jellyfin_event(Event::ArtworkEvicted {
        generation,
        paths: vec!["/tmp/season-thumb.jpg".into()],
    });
    assert_eq!(
        state.content_item_home_art_path(&season),
        Some("/tmp/season-ep-backdrop.jpg")
    );
    state.jellyfin_event(Event::ArtworkFailed {
        generation,
        item_id: "ep-home-1".into(),
        kind: crate::jellyfin::ArtworkKind::Thumb,
    });
    assert_eq!(
        state.content_item_home_art_path(&season),
        Some("/tmp/season-ep-backdrop.jpg")
    );
    state.jellyfin_event(Event::ArtworkEvicted {
        generation,
        paths: vec!["/tmp/season-ep-backdrop.jpg".into()],
    });
    assert_eq!(
        state.content_item_home_art_path(&season),
        Some("/tmp/season-poster.jpg")
    );
    state.jellyfin_event(Event::ArtworkEvicted {
        generation,
        paths: vec!["/tmp/season-poster.jpg".into()],
    });
    assert_eq!(state.content_item_home_art_path(&season), None);
    let scene = test_scene(&state);
    assert!(!scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, rect, ..)
            if path == "/tmp/season-poster.jpg" && rect.w == 320.
    )));
}

#[test]
fn home_backdrop_fade_transitions_between_cards_and_back_to_wallpaper() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let first = real_library_item("fade-a", "Fade A", ContentKind::Movie, None);
    let second = real_library_item("fade-b", "Fade B", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![first, second],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "fade-a".into());
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "fade-a".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/fade-a.jpg".into(),
    });
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "fade-b".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/fade-b.jpg".into(),
    });
    let appeared = Instant::now();
    state.sync_home_background_at(appeared);
    assert!(state.home_background_transition.is_some());
    assert!(state.animating());
    state.sync_home_background_at(appeared + Duration::from_millis(400));
    assert!(state.home_background_transition.is_none());
    assert!(!state.animating());
    assert!(full_screen_image(
        &test_scene(&state).draw,
        "/tmp/fade-a.jpg"
    ));

    // Focusing B crossfades A -> B with both scrim layers and settles opaque.
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "fade-b".into());
    let switched = Instant::now();
    state.sync_home_background_at(switched);
    let transition = state
        .home_background_transition
        .as_mut()
        .expect("A -> B transition starts");
    assert_eq!(
        transition.from,
        crate::state::HomeBackgroundLayer::Backdrop("/tmp/fade-a.jpg".into())
    );
    assert_eq!(
        transition.to,
        crate::state::HomeBackgroundLayer::Backdrop("/tmp/fade-b.jpg".into())
    );
    transition.started = Instant::now() - Duration::from_millis(175);
    let fading = test_scene(&state);
    assert!(full_screen_image(&fading.draw, "/tmp/fade-a.jpg"));
    let alpha = full_screen_tinted(&fading.draw, "/tmp/fade-b.jpg").expect("B fades in over A");
    assert!(alpha > 0.2 && alpha < 0.8, "mid-fade alpha was {alpha}");
    assert!(fading.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::RoundedGradient(rect, 0., top, _)
            if rect.w == 1920. && top[3] > 0.05 && top[3] < 0.46
    )));
    state.sync_home_background_at(Instant::now() + Duration::from_millis(400));
    assert!(state.home_background_transition.is_none());
    assert!(!state.animating());
    let settled = test_scene(&state);
    assert!(full_screen_image(&settled.draw, "/tmp/fade-b.jpg"));
    assert!(!full_screen_image(&settled.draw, "/tmp/fade-a.jpg"));

    // Leaving Home rows crossfades B -> wallpaper and settles to the opaque wallpaper.
    state.focus = Target::App("netflix".into());
    let leaving = Instant::now();
    state.sync_home_background_at(leaving);
    let transition = state
        .home_background_transition
        .as_mut()
        .expect("backdrop -> wallpaper transition starts");
    assert!(matches!(
        transition.to,
        crate::state::HomeBackgroundLayer::Wallpaper(_)
    ));
    transition.started = Instant::now() - Duration::from_millis(175);
    let fading = test_scene(&state);
    assert!(full_screen_image(&fading.draw, "/tmp/fade-b.jpg"));
    assert!(fading.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::TintedImage(path, rect, 0., false, tint)
            if path != "/tmp/fade-b.jpg"
                && rect.w == 1920.
                && rect.h == 1080.
                && tint[3] > 0.2
                && tint[3] < 0.8
    )));
    state.sync_home_background_at(Instant::now() + Duration::from_millis(400));
    assert!(state.home_background_transition.is_none());
    assert!(!state.animating());
    let settled = test_scene(&state);
    assert!(!full_screen_image(&settled.draw, "/tmp/fade-b.jpg"));
    assert!(settled.draw.first().is_some_and(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(_, rect, 0., false) if rect.w == 1920.
    )));
}

#[test]
fn home_backdrop_ready_mid_transition_retargets_to_new_backdrop() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let first = real_library_item("mid-a", "Mid A", ContentKind::Movie, None);
    let second = real_library_item("mid-b", "Mid B", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![first, second],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "mid-a".into());
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "mid-a".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/mid-a.jpg".into(),
    });
    let started = Instant::now();
    state.sync_home_background_at(started);
    state.sync_home_background_at(started + Duration::from_millis(400));
    assert!(full_screen_image(
        &test_scene(&state).draw,
        "/tmp/mid-a.jpg"
    ));

    // Start fading away to wallpaper, then B becomes ready mid-transition.
    state.focus = Target::App("netflix".into());
    let leaving = Instant::now();
    state.sync_home_background_at(leaving);
    state.home_background_transition.as_mut().unwrap().started =
        Instant::now() - Duration::from_millis(100);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "mid-b".into());
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "mid-b".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/mid-b.jpg".into(),
    });
    state.sync_home_background_at(Instant::now());
    let transition = state
        .home_background_transition
        .as_ref()
        .expect("mid-transition retarget");
    assert!(matches!(
        transition.to,
        crate::state::HomeBackgroundLayer::Backdrop(ref path) if path == "/tmp/mid-b.jpg"
    ));
    state.sync_home_background_at(Instant::now() + Duration::from_millis(400));
    assert!(state.home_background_transition.is_none());
    assert!(!state.animating());
    assert!(full_screen_image(
        &test_scene(&state).draw,
        "/tmp/mid-b.jpg"
    ));
}

#[test]
fn home_backdrop_fade_respects_reduced_motion_and_avoids_extra_frames() {
    let mut state = ready_state();
    state.preferences.reduced_motion = true;
    let generation = start_real_library(&mut state);
    let movie = real_library_item("reduced-movie", "Reduced Movie", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "reduced-movie".into());
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "reduced-movie".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/reduced-movie.jpg".into(),
    });
    state.sync_home_background_at(Instant::now());
    assert!(state.home_background_transition.is_none());
    assert!(!state.animating());
    assert!(full_screen_image(
        &test_scene(&state).draw,
        "/tmp/reduced-movie.jpg"
    ));
    state.dirty = false;
    state.sync_home_background_at(Instant::now());
    assert!(
        !state.dirty,
        "reduced motion must not schedule extra frames"
    );

    state.focus = Target::App("netflix".into());
    state.sync_home_background_at(Instant::now());
    assert!(state.home_background_transition.is_none());
    assert!(!state.animating());
    let scene = test_scene(&state);
    assert!(!full_screen_image(&scene.draw, "/tmp/reduced-movie.jpg"));
    assert!(scene.draw.first().is_some_and(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(_, rect, 0., false) if rect.w == 1920.
    )));
    state.dirty = false;
    state.sync_home_background_at(Instant::now());
    assert!(!state.dirty);
}

#[test]
fn home_backdrop_eviction_cancels_active_transition_without_stale_path() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let movie = real_library_item("evict-fade", "Evict Fade", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "evict-fade".into());
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "evict-fade".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: "/tmp/evict-fade.jpg".into(),
    });
    state.sync_home_background_at(Instant::now());
    assert!(state.home_background_transition.is_some());
    state.jellyfin_event(Event::ArtworkEvicted {
        generation,
        paths: vec!["/tmp/evict-fade.jpg".into()],
    });
    assert!(state.home_background_transition.is_none());
    assert!(!state.animating());
    let scene = test_scene(&state);
    assert!(!full_screen_image(&scene.draw, "/tmp/evict-fade.jpg"));
    assert!(full_screen_tinted(&scene.draw, "/tmp/evict-fade.jpg").is_none());
}

#[test]
fn real_dto_artwork_hints_enable_valid_preview_details_and_parent_sources() {
    let mut state = ready_state();
    let generation = start_real_library(&mut state);
    let mut movie = real_library_item("real-movie-art", "Real Movie", ContentKind::Movie, None);
    movie.has_thumb = false;
    movie.has_backdrop = true;
    movie.has_primary = false;
    movie.card_backdrop_id = Some("real-movie-art".into());
    let mut episode = real_library_item("real-ep-art", "Real Show", ContentKind::Episode, None);
    episode.has_thumb = true;
    episode.has_backdrop = true;
    episode.has_primary = false;
    episode.backdrop_id = Some("series-parent".into());
    episode.thumb_id = Some("series-thumb-parent".into());
    episode.card_backdrop_id = Some("series-parent".into());
    let mut absent = real_library_item("real-absent", "No Art", ContentKind::Episode, None);
    absent.has_thumb = false;
    absent.has_backdrop = false;
    absent.has_primary = false;
    absent.missing_artwork = true;
    absent.backdrop_id = Some("series-absent".into());
    absent.card_backdrop_id = None;
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        vec![movie, episode, absent],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::ContinueWatching);

    let start = Instant::now();
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(0, "real-movie-art".into());
    assert!(state.home_backdrop_preview_tick(start).is_none());
    let movie_preview = state
        .home_backdrop_preview_tick(start + Duration::from_millis(300))
        .expect("real movie BackdropImageTags hint enables preview");
    assert!(matches!(
        movie_preview,
        Effect::Jellyfin(Command::FetchArtworkPreview { ref item_id, .. })
            if item_id == "real-movie-art"
    ));
    state.jellyfin_event(Event::ArtworkFailed {
        generation,
        item_id: "real-movie-art".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
    });
    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(0, "real-movie-art".into()),
        &controls_now,
    );
    let effects = state.activate();
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtwork {
            item_id,
            kind: crate::jellyfin::ArtworkKind::Backdrop,
            ..
        }) if item_id == "real-movie-art"
    )));
    assert!(state.overlay.is_some());
    state.back();

    expand_home(&mut state);
    state.focus = Target::HomeRowItem(0, "real-ep-art".into());
    let episode_start = Instant::now();
    assert!(state.home_backdrop_preview_tick(episode_start).is_none());
    let episode_preview = state
        .home_backdrop_preview_tick(episode_start + Duration::from_millis(300))
        .expect("inherited parent backdrop enables episode preview");
    assert!(matches!(
        episode_preview,
        Effect::Jellyfin(Command::FetchArtworkPreview { ref item_id, .. })
            if item_id == "series-parent"
    ));
    state.jellyfin_event(Event::ArtworkFailed {
        generation,
        item_id: "series-parent".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
    });
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(0, "real-ep-art".into()), &controls_now);
    let effects = state.activate();
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtwork {
            item_id,
            kind: crate::jellyfin::ArtworkKind::Backdrop,
            ..
        }) if item_id == "series-parent"
    )));
    assert!(!effects.iter().any(|effect| matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtwork {
            kind: crate::jellyfin::ArtworkKind::Primary,
            ..
        })
    )));
    state.back();

    expand_home(&mut state);
    state.focus = Target::HomeRowItem(0, "real-absent".into());
    let absent_start = Instant::now();
    assert!(state.home_backdrop_preview_tick(absent_start).is_none());
    assert!(
        state
            .home_backdrop_preview_tick(absent_start + Duration::from_millis(400))
            .is_none(),
        "absent DTO tags must not queue preview requests even with parent IDs"
    );
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(0, "real-absent".into()), &controls_now);
    let effects = state.activate();
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Jellyfin(Command::FetchArtwork { .. })))
    );
}

#[test]
fn home_backdrop_waits_for_renderer_ready_then_fades_without_blanking() {
    use crate::state::{HomeBackdropReadiness, HomeBackgroundLayer};
    let mut state = ready_state();
    state.preferences.show_weather = false;
    let generation = start_real_library(&mut state);
    let movie = real_library_item("wait-movie", "Wait Movie", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "wait-movie".into());
    let path = "/tmp/jellyfin-artwork/wait-movie.jpg";
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "wait-movie".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: path.into(),
    });
    let started = Instant::now();
    state.sync_home_background_with(started, HomeBackdropReadiness::Pending);
    assert!(
        state.home_background_transition.is_none(),
        "an undecoded/undecoded-atlas backdrop must not start a fade"
    );
    assert!(!state.animating());
    assert!(matches!(
        state.home_background,
        Some(HomeBackgroundLayer::Wallpaper(_))
    ));
    let waiting = test_scene(&state);
    assert!(full_screen_tinted(&waiting.draw, path).is_none());
    assert!(
        waiting
            .draw
            .iter()
            .any(|draw| matches!(draw, crate::renderer::Draw::Image(_, rect, 0., false) if rect.w == 1920. && rect.h == 1080.)),
        "the committed wallpaper is rendered while waiting"
    );
    state.dirty = false;
    state.sync_home_background_with(
        started + Duration::from_millis(150),
        HomeBackdropReadiness::Pending,
    );
    assert!(
        !state.dirty,
        "repeated pending readiness must not schedule frames"
    );

    state.sync_home_background_with(
        started + Duration::from_millis(200),
        HomeBackdropReadiness::Ready,
    );
    let transition = state
        .home_background_transition
        .as_ref()
        .expect("ready backdrop starts its fade");
    assert_eq!(
        transition.from,
        HomeBackgroundLayer::Wallpaper(state.preferences.background.clone())
    );
    assert_eq!(transition.to, HomeBackgroundLayer::Backdrop(path.into()));
    assert!(state.animating());
    let fading = test_scene(&state);
    assert!(full_screen_tinted(&fading.draw, path).is_some());
    assert!(fading.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(_, rect, 0., false) if rect.w == 1920. && rect.h == 1080.
    )));

    state.sync_home_background_with(
        started + Duration::from_millis(700),
        HomeBackdropReadiness::Ready,
    );
    assert!(state.home_background_transition.is_none());
    assert!(!state.animating());
    assert!(full_screen_image(&test_scene(&state).draw, path));
}

#[test]
fn home_backdrop_failure_and_latest_selection_keep_the_committed_layer() {
    use crate::state::{HomeBackdropReadiness, HomeBackgroundLayer};
    let mut state = ready_state();
    state.preferences.show_weather = false;
    let generation = start_real_library(&mut state);
    let first = real_library_item("keep-a", "Keep A", ContentKind::Movie, None);
    let second = real_library_item("keep-b", "Keep B", ContentKind::Movie, None);
    let third = real_library_item("keep-c", "Keep C", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![first, second, third],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    for (id, path) in [
        ("keep-a", "/tmp/jellyfin-artwork/keep-a.jpg"),
        ("keep-b", "/tmp/jellyfin-artwork/keep-b.jpg"),
        ("keep-c", "/tmp/jellyfin-artwork/keep-c.jpg"),
    ] {
        state.jellyfin_event(Event::ArtworkReady {
            generation,
            item_id: id.into(),
            kind: crate::jellyfin::ArtworkKind::Backdrop,
            path: path.into(),
        });
    }
    state.focus = Target::HomeRowItem(2, "keep-a".into());
    let start = Instant::now();
    state.sync_home_background_with(start, HomeBackdropReadiness::Ready);
    state.sync_home_background_with(
        start + Duration::from_millis(400),
        HomeBackdropReadiness::Ready,
    );
    let a = "/tmp/jellyfin-artwork/keep-a.jpg";
    assert!(full_screen_image(&test_scene(&state).draw, a));

    // A failed request keeps A opaque and never retries on its own.
    state.focus = Target::HomeRowItem(2, "keep-b".into());
    let failed_at = start + Duration::from_millis(500);
    state.sync_home_background_with(failed_at, HomeBackdropReadiness::Failed);
    assert!(state.home_background_transition.is_none());
    assert_eq!(
        state.home_background,
        Some(HomeBackgroundLayer::Backdrop(a.into()))
    );
    assert!(!state.animating());
    state.dirty = false;
    for step in 1..=3 {
        state.sync_home_background_with(
            failed_at + Duration::from_millis(step * 100),
            HomeBackdropReadiness::Failed,
        );
        assert!(state.home_background_transition.is_none());
        assert!(!state.dirty, "failed decode must not wedge the frame loop");
        assert!(!state.animating());
    }
    let failed_scene = test_scene(&state);
    assert!(full_screen_image(&failed_scene.draw, a));
    assert!(!failed_scene.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, rect, ..)
            | crate::renderer::Draw::TintedImage(path, rect, ..)
            if path.contains("keep-b") && rect.w == 1920. && rect.h == 1080.
    )));

    // A pending selection stays on A; the latest ready selection wins from A.
    state.focus = Target::HomeRowItem(2, "keep-b".into());
    state.sync_home_background_with(
        failed_at + Duration::from_millis(500),
        HomeBackdropReadiness::Pending,
    );
    assert!(state.home_background_transition.is_none());
    state.focus = Target::HomeRowItem(2, "keep-c".into());
    let c = "/tmp/jellyfin-artwork/keep-c.jpg";
    state.sync_home_background_with(
        failed_at + Duration::from_millis(550),
        HomeBackdropReadiness::Ready,
    );
    let transition = state
        .home_background_transition
        .as_ref()
        .expect("latest ready backdrop fades from the committed layer");
    assert_eq!(transition.from, HomeBackgroundLayer::Backdrop(a.into()));
    assert_eq!(transition.to, HomeBackgroundLayer::Backdrop(c.into()));
    state.sync_home_background_with(
        failed_at + Duration::from_millis(1000),
        HomeBackdropReadiness::Ready,
    );
    let settled = test_scene(&state);
    assert!(full_screen_image(&settled.draw, c));
    assert!(!settled.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Image(path, rect, ..)
            | crate::renderer::Draw::TintedImage(path, rect, ..)
            if (path.contains("keep-a") || path.contains("keep-b"))
                && rect.w == 1920.
                && rect.h == 1080.
    )));
}

#[test]
fn home_backdrop_reduced_motion_waits_for_readiness_but_never_animates() {
    use crate::state::{HomeBackdropReadiness, HomeBackgroundLayer};
    let mut state = ready_state();
    state.preferences.reduced_motion = true;
    state.preferences.show_weather = false;
    let generation = start_real_library(&mut state);
    let movie = real_library_item("reduced-wait", "Reduced Wait", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "reduced-wait".into());
    let path = "/tmp/jellyfin-artwork/reduced-wait.jpg";
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "reduced-wait".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: path.into(),
    });
    let waiting = Instant::now();
    state.sync_home_background_with(waiting, HomeBackdropReadiness::Pending);
    assert!(matches!(
        state.home_background,
        Some(HomeBackgroundLayer::Wallpaper(_))
    ));
    assert!(state.home_background_transition.is_none());
    assert!(!state.animating());
    state.sync_home_background_with(
        waiting + Duration::from_millis(50),
        HomeBackdropReadiness::Ready,
    );
    assert!(state.home_background_transition.is_none());
    assert_eq!(
        state.home_background,
        Some(HomeBackgroundLayer::Backdrop(path.into()))
    );
    assert!(!state.animating());
    assert!(full_screen_image(&test_scene(&state).draw, path));
    state.dirty = false;
    state.sync_home_background_with(
        waiting + Duration::from_millis(100),
        HomeBackdropReadiness::Ready,
    );
    assert!(!state.dirty);
}

#[test]
fn home_backdrop_evicting_only_the_old_transition_layer_keeps_the_fade() {
    use crate::state::HomeBackgroundLayer;
    let mut state = ready_state();
    state.preferences.show_weather = false;
    let generation = start_real_library(&mut state);
    let first = real_library_item("evict-old-a", "Evict Old A", ContentKind::Movie, None);
    let second = real_library_item("evict-old-b", "Evict Old B", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![first, second],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    let a = "/tmp/jellyfin-artwork/evict-old-a.jpg";
    let b = "/tmp/jellyfin-artwork/evict-old-b.jpg";
    for (id, path) in [("evict-old-a", a), ("evict-old-b", b)] {
        state.jellyfin_event(Event::ArtworkReady {
            generation,
            item_id: id.into(),
            kind: crate::jellyfin::ArtworkKind::Backdrop,
            path: path.into(),
        });
    }
    state.focus = Target::HomeRowItem(2, "evict-old-a".into());
    let start = Instant::now();
    state.sync_home_background_at(start);
    state.sync_home_background_at(start + Duration::from_millis(400));
    state.focus = Target::HomeRowItem(2, "evict-old-b".into());
    state.sync_home_background_at(start + Duration::from_millis(500));
    assert!(state.home_background_transition.is_some());
    state.jellyfin_event(Event::ArtworkEvicted {
        generation,
        paths: vec![a.into()],
    });
    let transition = state
        .home_background_transition
        .as_ref()
        .expect("evicting only the stale layer keeps the fade to the new backdrop");
    assert_eq!(transition.to, HomeBackgroundLayer::Backdrop(b.into()));
    assert!(
        !transition
            .base
            .iter()
            .any(|(layer, _)| matches!(layer, HomeBackgroundLayer::Backdrop(path) if path == a))
    );
    let scene = test_scene(&state);
    assert!(!scene
        .draw
        .iter()
        .any(|draw| matches!(draw, crate::renderer::Draw::Image(path, ..) | crate::renderer::Draw::TintedImage(path, ..) if path == a)));
    state.sync_home_background_at(start + Duration::from_millis(900));
    assert!(state.home_background_transition.is_none());
    assert!(full_screen_image(&test_scene(&state).draw, b));
}

#[test]
fn apps_row_pointer_focus_keeps_the_anchor_until_remote_focus_reveals_it() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    let generation = start_real_library(&mut state);
    let items = (0..8)
        .map(|index| {
            real_library_item(
                &format!("anchor-{index}"),
                &format!("Anchor {index}"),
                ContentKind::Movie,
                None,
            )
        })
        .collect();
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        items,
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::ContinueWatching);
    expand_home(&mut state);

    state.pointer_focus(Target::HomeRowItem(0, "anchor-6".into()));
    assert_eq!(state.focus, Target::HomeRowItem(0, "anchor-6".into()));
    assert_eq!(state.home_row_starts[0], 0);

    state.focus(Target::HomeRowItem(0, "anchor-6".into()), &controls(&state));
    assert_eq!(state.home_row_starts[0], 2);
    let scene = test_scene(&state);
    let focused = scene
        .controls
        .iter()
        .find(|control| control.target == state.focus)
        .unwrap();
    assert!(focused.rect.x >= 84. && focused.rect.x + focused.rect.w <= 1836.);
}
#[test]
fn home_without_any_content_stays_on_settings_menu() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.jellyfin_signed_out = true;
    state.preferences.favorites = Some(vec![]);
    state.inventory.apps.clear();
    state.open(0);
    assert_eq!(state.focus, Target::SettingsMenu);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::SettingsMenu);
}
#[test]
fn closing_details_keeps_apps_drawer_and_back_returns_to_visible_home() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    set_installed_apps(
        &mut state,
        &[
            ("netflix", "Netflix"),
            ("org.jellyfin.webos", "Jellyfin"),
            ("org.litefin.app", "Litefin"),
        ],
    );
    let generation = start_real_library(&mut state);
    let movie = real_library_item("detail-keep", "Detail Keep", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus(
        Target::HomeRowItem(2, "detail-keep".into()),
        &controls(&state),
    );
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    state.back();
    assert!(state.overlay.is_none());
    assert_eq!(state.page, Page::Apps);
    assert_eq!(state.focus, Target::HomeRowItem(2, "detail-keep".into()));
    state.back();
    assert_eq!(state.page, Page::Home);
    assert!(matches!(state.focus, Target::App(_)));
    assert!(
        test_scene(&state)
            .controls
            .iter()
            .any(|control| control.target == state.focus)
    );

    state.open(2);
    state.back();
    assert_eq!(state.page, Page::Home);
    assert!(matches!(state.focus, Target::App(_)));
    assert!(!matches!(state.focus, Target::Input(_)));
    assert!(
        test_scene(&state)
            .controls
            .iter()
            .any(|control| control.target == state.focus)
    );
}
#[test]
fn paired_web_arrangement_changes_keep_home_focus_visible() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    state.open(0);
    let focused_id = match &state.focus {
        Target::App(id) => id.clone(),
        other => panic!("expected favourite focus, got {other:?}"),
    };
    let pending = state.apply_web_arrangement(vec![], vec![focused_id.clone()]);
    assert!(pending.contains(&Effect::Save));
    assert_eq!(state.page, Page::Home);
    assert!(matches!(state.focus, Target::App(_)));
    assert_ne!(state.focus, Target::App(focused_id));
    assert!(
        test_scene(&state)
            .controls
            .iter()
            .any(|control| control.target == state.focus)
    );
}
#[test]
fn pending_preview_target_keeps_committed_backdrop_until_ready_or_failed() {
    use crate::state::HomeBackgroundLayer;
    const HOME_BACKDROP_PREVIEW_DELAY: Duration = Duration::from_millis(280);
    let mut state = ready_state();
    state.preferences.show_weather = false;
    let generation = start_real_library(&mut state);
    let first = real_library_item("pending-a", "Pending A", ContentKind::Movie, None);
    let second = real_library_item("pending-b", "Pending B", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![first, second],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let a = "/tmp/jellyfin-artwork/pending-a.jpg";
    let b = "/tmp/jellyfin-artwork/pending-b.jpg";
    for (id, path) in [("pending-a", a), ("pending-b", b)] {
        state.jellyfin_event(Event::ArtworkReady {
            generation,
            item_id: id.into(),
            kind: crate::jellyfin::ArtworkKind::Backdrop,
            path: path.into(),
        });
    }
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "pending-a".into());
    // Remove B's ready map entry so its preview must be fetched by the debounced path.
    state.content_backdrop_art.remove("pending-b");
    let start = Instant::now();
    state.sync_home_background_at(start);
    state.sync_home_background_at(start + Duration::from_millis(400));
    assert!(full_screen_image(&test_scene(&state).draw, a));

    state.focus = Target::HomeRowItem(2, "pending-b".into());
    // Before preview tick, while Waiting, while Requested and while renderer-pending,
    // the committed A backdrop and its scrims remain instead of fading to wallpaper.
    let waiting_at = start + Duration::from_millis(500);
    state.sync_home_background_with(waiting_at, crate::state::HomeBackdropReadiness::Ready);
    assert!(state.home_background_transition.is_none());
    assert_eq!(
        state.home_background,
        Some(HomeBackgroundLayer::Backdrop(a.into()))
    );
    assert!(state.home_backdrop_preview_tick(waiting_at).is_none());
    state.sync_home_background_with(
        waiting_at + Duration::from_millis(100),
        crate::state::HomeBackdropReadiness::Ready,
    );
    assert!(state.home_background_transition.is_none());
    let effect = state
        .home_backdrop_preview_tick(
            waiting_at + HOME_BACKDROP_PREVIEW_DELAY + Duration::from_millis(1),
        )
        .expect("stable card requests its backdrop");
    assert!(matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtworkPreview { ref item_id, .. }) if item_id == "pending-b"
    ));
    state.sync_home_background_with(
        waiting_at + HOME_BACKDROP_PREVIEW_DELAY + Duration::from_millis(20),
        crate::state::HomeBackdropReadiness::Ready,
    );
    assert!(state.home_background_transition.is_none());
    assert!(full_screen_image(&test_scene(&state).draw, a));

    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "pending-b".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: b.into(),
    });
    let decode_pending = waiting_at + HOME_BACKDROP_PREVIEW_DELAY + Duration::from_millis(50);
    state.sync_home_background_with(decode_pending, crate::state::HomeBackdropReadiness::Pending);
    assert!(state.home_background_transition.is_none());
    assert!(full_screen_image(&test_scene(&state).draw, a));
    state.sync_home_background_with(
        decode_pending + Duration::from_millis(10),
        crate::state::HomeBackdropReadiness::Ready,
    );
    let transition = state
        .home_background_transition
        .as_ref()
        .expect("ready B fades from A, not from wallpaper");
    assert_eq!(transition.from, HomeBackgroundLayer::Backdrop(a.into()));
    assert_eq!(transition.to, HomeBackgroundLayer::Backdrop(b.into()));
    state.sync_home_background_with(
        decode_pending + Duration::from_millis(500),
        crate::state::HomeBackdropReadiness::Ready,
    );
    assert!(full_screen_image(&test_scene(&state).draw, b));

    // Explicit preview failure fades A out to wallpaper instead of wedging on A.
    let third = real_library_item("pending-c", "Pending C", ContentKind::Movie, None);
    state.content_row_items[2].push(third);
    state.focus = Target::HomeRowItem(2, "pending-c".into());
    let failed_at = decode_pending + Duration::from_millis(600);
    state.sync_home_background_with(failed_at, crate::state::HomeBackdropReadiness::Ready);
    assert!(state.home_background_transition.is_none());
    assert!(full_screen_image(&test_scene(&state).draw, b));
    assert!(state.home_backdrop_preview_tick(failed_at).is_none());
    let effect = state
        .home_backdrop_preview_tick(
            failed_at + HOME_BACKDROP_PREVIEW_DELAY + Duration::from_millis(1),
        )
        .expect("C preview requested");
    assert!(matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtworkPreview { ref item_id, .. }) if item_id == "pending-c"
    ));
    state.jellyfin_event(Event::ArtworkFailed {
        generation,
        item_id: "pending-c".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
    });
    state.sync_home_background_with(
        failed_at + HOME_BACKDROP_PREVIEW_DELAY + Duration::from_millis(2),
        crate::state::HomeBackdropReadiness::Ready,
    );
    let transition = state
        .home_background_transition
        .as_ref()
        .expect("failed target fades back to wallpaper");
    assert!(matches!(transition.to, HomeBackgroundLayer::Wallpaper(_)));
    state.sync_home_background_at(
        failed_at + HOME_BACKDROP_PREVIEW_DELAY + Duration::from_millis(500),
    );
    assert!(!full_screen_image(&test_scene(&state).draw, b));
    assert!(!full_screen_image(&test_scene(&state).draw, a));
}

#[test]
fn empty_favourite_navigation_reaches_drawer_rows_and_retry_safely() {
    let mut state = ready_state();
    state.preferences.show_weather = true;
    state.preferences.weather_location = None;
    state.preferences.favorites = Some(vec![]);
    state.preferences.reduced_motion = true;
    state.inventory.apps.clear();
    state.open(0);
    assert_eq!(state.focus, Target::WeatherConfigure);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.page, Page::Apps);
    assert_eq!(
        state.focus,
        Target::HomeRowItem(0, "jellyfin-episode".into())
    );
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.page, Page::Home);
    assert_eq!(state.focus, state.first_input_target());
    assert!(
        test_scene(&state)
            .controls
            .iter()
            .any(|control| control.target == state.focus)
    );

    let mut state = ready_state();
    state.preferences.reduced_motion = true;
    expand_home(&mut state);
    state.focus = Target::HomeRowRetry(0);
    state.content_row_items = [Vec::new(), Vec::new(), Vec::new()];
    state.content_row_errors = [None; 3];
    state.preferences.jellyfin_signed_out = true;
    state.reconcile_focus();
    assert!(
        test_scene(&state)
            .controls
            .iter()
            .any(|control| control.target == state.focus)
    );
    state.back();
    assert_eq!(state.page, Page::Home);
}
#[test]
fn eviction_of_opaque_stack_layer_resets_to_opaque_wallpaper_not_translucent() {
    use crate::state::HomeBackgroundLayer;
    let mut state = ready_state();
    state.preferences.show_weather = false;
    let generation = start_real_library(&mut state);
    let first = real_library_item("opaque-a", "Opaque A", ContentKind::Movie, None);
    let second = real_library_item("opaque-b", "Opaque B", ContentKind::Movie, None);
    let third = real_library_item("opaque-c", "Opaque C", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![first, second, third],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let a = "/tmp/jellyfin-artwork/opaque-a.jpg";
    let b = "/tmp/jellyfin-artwork/opaque-b.jpg";
    let c = "/tmp/jellyfin-artwork/opaque-c.jpg";
    for (id, path) in [("opaque-a", a), ("opaque-b", b), ("opaque-c", c)] {
        state.jellyfin_event(Event::ArtworkReady {
            generation,
            item_id: id.into(),
            kind: crate::jellyfin::ArtworkKind::Backdrop,
            path: path.into(),
        });
    }
    state.jellyfin_event(Event::ArtworkEvicted {
        generation,
        paths: vec![a.into()],
    });
    state.home_background = Some(HomeBackgroundLayer::Backdrop(a.into()));
    state.home_background_transition = Some(crate::state::HomeBackgroundTransition {
        from: HomeBackgroundLayer::Backdrop(a.into()),
        to: HomeBackgroundLayer::Backdrop(c.into()),
        started: Instant::now(),
        base: vec![
            (HomeBackgroundLayer::Backdrop(a.into()), 1.),
            (HomeBackgroundLayer::Backdrop(b.into()), 0.4),
        ],
    });
    state.jellyfin_event(Event::ArtworkEvicted {
        generation,
        paths: vec![a.into()],
    });
    let transition = state
        .home_background_transition
        .as_ref()
        .expect("target remains while the opaque base is replaced");
    assert!(matches!(
        transition.base.as_slice(),
        [(HomeBackgroundLayer::Wallpaper(_), alpha)] if *alpha >= 1.
    ));
    assert!(matches!(
        transition.to,
        HomeBackgroundLayer::Backdrop(ref path) if path == c
    ));
    assert!(matches!(transition.from, HomeBackgroundLayer::Wallpaper(_)));
}

#[test]
fn content_overlay_refresh_and_header_focus_keep_the_apps_drawer() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    set_installed_apps(
        &mut state,
        &[("netflix", "Netflix"), ("org.jellyfin.webos", "Jellyfin")],
    );
    let generation = start_real_library(&mut state);
    let items: Vec<ContentItem> = (0..8)
        .map(|index| {
            real_library_item(
                &format!("detail-{index}"),
                &format!("Detail {index}"),
                ContentKind::Movie,
                None,
            )
        })
        .collect();
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        items.clone(),
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::ContinueWatching);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(0, "detail-6".into());
    state.home_row_starts[0] = 2;
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    let overlay_focus = state.focus.clone();
    assert!(matches!(overlay_focus, Target::ContentApp(_)));

    state.jellyfin_event(Event::RowLoaded {
        generation,
        row: JellyfinHomeRow::NextUp,
        items: vec![real_library_item(
            "row-refresh",
            "Row Refresh",
            ContentKind::Episode,
            None,
        )],
        total: Some(1),
        next_offset: None,
        append: false,
    });
    assert_eq!(state.page, Page::Apps);
    assert_eq!(state.focus, overlay_focus);

    state.jellyfin_event(Event::LibraryLoaded {
        generation,
        rows: vec![crate::jellyfin::LibraryRow {
            row: JellyfinHomeRow::ContinueWatching,
            items: items.clone(),
        }],
    });
    assert_eq!(state.page, Page::Apps);
    assert_eq!(state.focus, overlay_focus);

    let mut inputs = state.inventory.inputs.clone();
    inputs.push(crate::model::Input {
        id: "com.webos.app.hdmi9".into(),
        title: "HDMI 9".into(),
        port: "HDMI 9".into(),
        connected: None,
        signal: None,
    });
    state.set_inputs(inputs);
    assert_eq!(state.page, Page::Apps);
    assert_eq!(state.focus, overlay_focus);
    state.set_inventory(crate::model::demo_inventory(), None);
    assert_eq!(state.page, Page::Apps);
    assert_eq!(state.focus, overlay_focus);

    state.back();
    assert!(state.overlay.is_none());
    assert_eq!(state.page, Page::Apps);
    assert_eq!(state.focus, Target::HomeRowItem(0, "detail-6".into()));
    assert_eq!(state.home_row_starts[0], 2);

    state.pointer_focus(Target::SettingsMenu);
    assert_eq!(state.page, Page::Apps);
    assert_eq!(state.focus, Target::SettingsMenu);
    state.jellyfin_event(Event::RowLoaded {
        generation,
        row: JellyfinHomeRow::NextUp,
        items: vec![real_library_item(
            "row-refresh-2",
            "Row Refresh 2",
            ContentKind::Episode,
            None,
        )],
        total: Some(1),
        next_offset: None,
        append: true,
    });
    let mut inputs = state.inventory.inputs.clone();
    inputs.truncate(2);
    state.set_inputs(inputs);
    assert_eq!(state.page, Page::Apps);
    assert_eq!(state.focus, Target::SettingsMenu);
    assert!(
        test_scene(&state)
            .controls
            .iter()
            .any(|control| control.target == state.focus)
    );
}
#[test]
fn pending_hold_uses_current_wallpaper_after_preference_change() {
    use crate::state::HomeBackgroundLayer;
    let mut state = ready_state();
    state.preferences.show_weather = false;
    let generation = start_real_library(&mut state);
    let movie = real_library_item(
        "wallpaper-pending",
        "Wallpaper Pending",
        ContentKind::Movie,
        None,
    );
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "wallpaper-pending".into());
    state.preferences.background = "midnight".into();
    state.home_background = Some(HomeBackgroundLayer::Wallpaper("midnight".into()));
    let now = Instant::now();
    state.home_background_transition = Some(crate::state::HomeBackgroundTransition {
        from: HomeBackgroundLayer::Wallpaper("midnight".into()),
        to: HomeBackgroundLayer::Wallpaper("midnight".into()),
        started: now - Duration::from_millis(50),
        base: vec![(HomeBackgroundLayer::Wallpaper("midnight".into()), 1.)],
    });
    state.preferences.background = "dunes".into();
    state.sync_home_background_with(now, crate::state::HomeBackdropReadiness::Ready);
    assert_eq!(
        state.home_background,
        Some(HomeBackgroundLayer::Wallpaper("dunes".into()))
    );
    let transition = state.home_background_transition.as_ref().unwrap();
    assert!(matches!(
        &transition.to,
        HomeBackgroundLayer::Wallpaper(id) if id == "dunes"
    ));
    assert!(transition.base.iter().all(|(layer, _)| matches!(
        layer,
        HomeBackgroundLayer::Wallpaper(id) if id == "dunes"
    )));
}

#[test]
fn content_library_refresh_clears_preview_tracking_and_ignores_old_generation() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    let generation = start_real_library(&mut state);
    let movie = real_library_item(
        "refresh-preview",
        "Refresh Preview",
        ContentKind::Movie,
        None,
    );
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "refresh-preview".into());
    let start = Instant::now();
    assert!(state.home_backdrop_preview_tick(start).is_none());
    let preview = state
        .home_backdrop_preview_tick(start + Duration::from_millis(350))
        .expect("preview requested");
    assert!(matches!(
        preview,
        Effect::Jellyfin(Command::FetchArtworkPreview { ref item_id, .. })
            if item_id == "refresh-preview"
    ));
    assert!(state.preview_tracked("refresh-preview"));

    let refreshed = state.content_library_refresh(false);
    let new_generation = match refreshed.as_slice() {
        [Effect::Jellyfin(Command::FetchLibrary { generation, .. })] => *generation,
        other => panic!("expected refresh, got {other:?}"),
    };
    assert!(new_generation > generation);
    assert!(state.preview_tracking_empty());
    assert!(
        state
            .jellyfin_event(Event::ArtworkReady {
                generation,
                item_id: "refresh-preview".into(),
                kind: crate::jellyfin::ArtworkKind::Backdrop,
                path: "/tmp/jellyfin-artwork/stale-preview.jpg".into(),
            })
            .is_empty()
    );
    assert!(state.content_backdrop_art.is_empty());
    assert!(
        state
            .home_backdrop_preview_tick(start + Duration::from_millis(1200))
            .is_none()
    );
    let again = state
        .home_backdrop_preview_tick(start + Duration::from_millis(1600))
        .expect("refreshed library re-requests the highlighted preview");
    assert!(matches!(
        again,
        Effect::Jellyfin(Command::FetchArtworkPreview { generation, ref item_id })
            if generation == new_generation && item_id == "refresh-preview"
    ));
}

#[test]
fn pending_target_reentry_reverses_leave_fade_back_to_committed_backdrop() {
    use crate::state::HomeBackgroundLayer;
    let mut state = ready_state();
    state.preferences.show_weather = false;
    let generation = start_real_library(&mut state);
    let first = real_library_item("hold-a", "Hold A", ContentKind::Movie, None);
    let second = real_library_item("hold-b", "Hold B", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![first, second],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let a = "/tmp/jellyfin-artwork/hold-a.jpg";
    state.jellyfin_event(Event::ArtworkReady {
        generation,
        item_id: "hold-a".into(),
        kind: crate::jellyfin::ArtworkKind::Backdrop,
        path: a.into(),
    });
    expand_home(&mut state);
    state.focus = Target::HomeRowItem(2, "hold-a".into());
    let start = Instant::now();
    state.sync_home_background_at(start);
    state.sync_home_background_at(start + Duration::from_millis(400));
    assert!(full_screen_image(&test_scene(&state).draw, a));

    // Leave the card: A starts fading to wallpaper.
    state.focus = Target::DockApp("netflix".into());
    state.sync_home_background_at(start + Duration::from_millis(500));
    let leaving = state.home_background_transition.as_mut().unwrap();
    assert!(matches!(leaving.to, HomeBackgroundLayer::Wallpaper(_)));
    leaving.started = Instant::now() - Duration::from_millis(120);

    // Re-enter a pending card while the leave fade is active: hold committed A.
    state.focus = Target::HomeRowItem(2, "hold-b".into());
    state.sync_home_background_with(Instant::now(), crate::state::HomeBackdropReadiness::Ready);
    let held = state
        .home_background_transition
        .as_ref()
        .expect("leave fade retargets to the committed backdrop");
    assert_eq!(held.to, HomeBackgroundLayer::Backdrop(a.into()));
    assert!(full_screen_image(&test_scene(&state).draw, a));
    state.sync_home_background_at(Instant::now() + Duration::from_millis(500));
    assert!(state.home_background_transition.is_none());
    assert_eq!(
        state.home_background,
        Some(HomeBackgroundLayer::Backdrop(a.into()))
    );
}

#[test]
fn ocenfin_is_installed_only_app_only_and_orders_after_item_handoff() {
    let movie = providers::find_item(Scenario::Ready, "jellyfin-movie").unwrap();
    assert!(playback::valid_jellyfin_playback_app("com.ocenfin.app"));
    let solo = resolver::resolve(&movie, &["com.ocenfin.app".to_string()], &BTreeMap::new());
    assert_eq!(solo.len(), 1);
    assert_eq!(solo[0].app_id, "com.ocenfin.app");
    assert_eq!(solo[0].app_name, "OcenFin");
    assert_eq!(solo[0].icon, "tv");
    assert_eq!(solo[0].handoff, playback::Handoff::AppOnly);
    assert_eq!(solo[0].request.app_id, "com.ocenfin.app");
    assert_eq!(solo[0].request.params, serde_json::json!({}));
    assert!(!solo[0].preferred);

    let adapter = adapters::adapter_for("com.ocenfin.app").expect("OcenFin adapter");
    let request = adapter
        .request(&movie, &playback::LaunchContext::default())
        .expect("app-root launch request");
    assert_eq!(request.app_id, "com.ocenfin.app");
    assert_eq!(request.params, serde_json::json!({}));

    let not_installed = resolver::resolve(&movie, &["netflix".to_string()], &BTreeMap::new());
    assert!(
        not_installed
            .iter()
            .all(|app| app.app_id != "com.ocenfin.app"),
        "OcenFin must only appear when installed"
    );

    let installed = vec![
        "com.ocenfin.app".to_string(),
        "org.jellyfin.webos".to_string(),
        "org.litefin.app".to_string(),
        "com.seeky91.immichtv".to_string(),
        "netflix".to_string(),
    ];
    let choices = resolver::resolve(&movie, &installed, &BTreeMap::new());
    assert_eq!(
        choices
            .iter()
            .map(|app| app.app_id.as_str())
            .collect::<Vec<_>>(),
        vec!["org.litefin.app", "org.jellyfin.webos", "com.ocenfin.app"],
        "Litefin Item handoff stays first; app-only ties sort by name"
    );
    assert_eq!(choices[0].handoff, playback::Handoff::Item);
    assert_eq!(choices[1].handoff, playback::Handoff::AppOnly);
    assert_eq!(choices[2].handoff, playback::Handoff::AppOnly);

    for mock in [false, true] {
        assert_eq!(
            playback::compatible_jellyfin_apps(&installed, mock)
                .iter()
                .map(|app| app.app_id)
                .collect::<Vec<_>>(),
            vec!["org.litefin.app", "org.jellyfin.webos", "com.ocenfin.app"]
        );
        assert_eq!(
            playback::compatible_jellyfin_apps(&["com.ocenfin.app".to_string()], mock)
                .iter()
                .map(|app| app.app_id)
                .collect::<Vec<_>>(),
            vec!["com.ocenfin.app"]
        );
        assert!(
            playback::compatible_jellyfin_apps(&["netflix".to_string()], mock).is_empty(),
            "mock review builds still resolve playback from real installed inventory"
        );
    }

    let mut preferences = crate::model::Preferences {
        jellyfin_playback_app: "com.ocenfin.app".into(),
        ..Default::default()
    };
    preferences.sanitize();
    assert_eq!(preferences.jellyfin_playback_app, "com.ocenfin.app");
}

#[test]
fn ocenfin_works_as_single_app_only_chooser_direct_launch_and_multi_app_chooser_choice() {
    // Single installed OcenFin app: chooser selection launches immediately, no confirmation.
    let mut state = ready_state();
    set_installed_apps(
        &mut state,
        &[("netflix", "Netflix"), ("com.ocenfin.app", "OcenFin")],
    );
    assert_eq!(
        state
            .jellyfin_playback_apps_with(false)
            .iter()
            .map(|app| app.app_id)
            .collect::<Vec<_>>(),
        vec!["com.ocenfin.app"]
    );
    assert_eq!(
        state.apply_web_jellyfin_playback("com.ocenfin.app"),
        vec![Effect::Save]
    );
    assert_eq!(state.preferences.jellyfin_playback_app, "com.ocenfin.app");
    assert!(
        state
            .apply_web_jellyfin_playback("org.jellyfin.webos")
            .is_empty()
    );
    assert!(
        crate::web_content_with(&state, false)
            .playback_apps
            .iter()
            .any(|app| app.id == "com.ocenfin.app" && app.name == "OcenFin")
    );
    state.preferences.jellyfin_playback_app.clear();

    let generation = start_real_library(&mut state);
    let movie = real_library_item("ocenfin-movie", "OcenFin Movie", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(2, "ocenfin-movie".into()),
        &controls_now,
    );
    let effects = state.activate();
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::LaunchContent { .. }))
    );
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert_eq!(state.focus, Target::ContentApp("com.ocenfin.app".into()));
    let effects = state.activate();
    assert_eq!(state.preferences.jellyfin_playback_app, "com.ocenfin.app");
    assert!(effects.iter().any(|effect| matches!(effect, Effect::Save)));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchContent { app_id, params }
            if app_id == "com.ocenfin.app" && params == &serde_json::json!({})
    )));
    assert!(state.overlay.is_none());

    // Saved OcenFin preference launches directly without showing details.
    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(2, "ocenfin-movie".into()),
        &controls_now,
    );
    let effects = state.activate();
    assert!(!effects.contains(&Effect::Save));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchContent { app_id, params }
            if app_id == "com.ocenfin.app" && params == &serde_json::json!({})
    )));
    assert!(state.overlay.is_none());

    // With Litefin/Jellyfin for webOS/OcenFin installed, chooser keeps honest order and
    // selecting OcenFin launches immediately without confirmation.
    let mut state = ready_state();
    set_installed_apps(
        &mut state,
        &[
            ("netflix", "Netflix"),
            ("org.litefin.app", "Litefin"),
            ("org.jellyfin.webos", "Jellyfin"),
            ("com.ocenfin.app", "OcenFin"),
        ],
    );
    let generation = start_real_library(&mut state);
    let episode = real_library_item("ocenfin-choice", "OcenFin Choice", ContentKind::Movie, None);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![episode],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(2, "ocenfin-choice".into()),
        &controls_now,
    );
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert_eq!(
        state
            .content_detail_choices()
            .iter()
            .map(|app| app.app_id.as_str())
            .collect::<Vec<_>>(),
        vec!["org.litefin.app", "org.jellyfin.webos", "com.ocenfin.app"]
    );
    assert_eq!(state.focus, Target::ContentApp("org.litefin.app".into()));
    state.direction(Direction::Down, &controls(&state));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::ContentApp("com.ocenfin.app".into()));
    let effects = state.activate();
    assert_eq!(state.preferences.jellyfin_playback_app, "com.ocenfin.app");
    assert!(effects.iter().any(|effect| matches!(effect, Effect::Save)));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchContent { app_id, params }
            if app_id == "com.ocenfin.app" && params == &serde_json::json!({})
    )));
    assert!(state.overlay.is_none());
}

#[test]
fn additional_webos_jellyfin_apps_resolve_as_installed_only_app_only() {
    let specs = [
        ("org.moonfin.webos", "Moonfin"),
        ("nl.timsas.jellyfin.multiuser", "Jellyfin-Multiuser"),
        ("com.sostk.nativejelly", "Native Jelly"),
        ("app.pelagica.pelagica", "Pelagica"),
    ];
    let movie = providers::find_item(Scenario::Ready, "jellyfin-movie").unwrap();
    for (app_id, app_name) in specs {
        assert!(playback::valid_jellyfin_playback_app(app_id));
        let solo = resolver::resolve(&movie, &[app_id.to_string()], &BTreeMap::new());
        assert_eq!(solo.len(), 1, "{app_name}");
        assert_eq!(solo[0].app_id, app_id);
        assert_eq!(solo[0].app_name, app_name);
        assert_eq!(solo[0].icon, "tv");
        assert_eq!(solo[0].handoff, playback::Handoff::AppOnly);
        assert_eq!(solo[0].request.app_id, app_id);
        assert_eq!(solo[0].request.params, serde_json::json!({}));
        let adapter = adapters::adapter_for(app_id).expect("adapter registered");
        let request = adapter
            .request(&movie, &playback::LaunchContext::default())
            .expect("app-root request");
        assert_eq!(request.app_id, app_id);
        assert_eq!(request.params, serde_json::json!({}));

        let absent = resolver::resolve(&movie, &["netflix".to_string()], &BTreeMap::new());
        assert!(
            absent.iter().all(|app| app.app_id != app_id),
            "{app_name} must only appear when installed"
        );
        for mock in [false, true] {
            assert_eq!(
                playback::compatible_jellyfin_apps(&[app_id.to_string()], mock)
                    .iter()
                    .map(|app| app.app_id)
                    .collect::<Vec<_>>(),
                vec![app_id]
            );
        }
        let mut preferences = crate::model::Preferences {
            jellyfin_playback_app: app_id.into(),
            ..Default::default()
        };
        preferences.sanitize();
        assert_eq!(preferences.jellyfin_playback_app, app_id);
    }

    let installed = vec![
        "netflix".to_string(),
        "app.pelagica.pelagica".to_string(),
        "com.sostk.nativejelly".to_string(),
        "org.moonfin.webos".to_string(),
        "nl.timsas.jellyfin.multiuser".to_string(),
        "com.ocenfin.app".to_string(),
        "org.jellyfin.webos".to_string(),
        "org.litefin.app".to_string(),
    ];
    let expected_ids = [
        "org.litefin.app",
        "org.jellyfin.webos",
        "nl.timsas.jellyfin.multiuser",
        "org.moonfin.webos",
        "com.sostk.nativejelly",
        "com.ocenfin.app",
        "app.pelagica.pelagica",
    ];
    let expected_names = [
        "Litefin",
        "Jellyfin for webOS",
        "Jellyfin-Multiuser",
        "Moonfin",
        "Native Jelly",
        "OcenFin",
        "Pelagica",
    ];
    let choices = resolver::resolve(&movie, &installed, &BTreeMap::new());
    assert_eq!(
        choices
            .iter()
            .map(|app| app.app_id.as_str())
            .collect::<Vec<_>>(),
        expected_ids
    );
    assert_eq!(
        choices
            .iter()
            .map(|app| app.app_name.as_str())
            .collect::<Vec<_>>(),
        expected_names
    );
    assert_eq!(choices[0].handoff, playback::Handoff::Item);
    assert!(
        choices[1..]
            .iter()
            .all(|app| app.handoff == playback::Handoff::AppOnly)
    );
    for mock in [false, true] {
        assert_eq!(
            playback::compatible_jellyfin_apps(&installed, mock)
                .iter()
                .map(|app| app.app_id)
                .collect::<Vec<_>>(),
            expected_ids
        );
    }
}

#[test]
fn additional_webos_jellyfin_apps_work_in_chooser_and_web_listing() {
    let mut state = ready_state();
    set_installed_apps(
        &mut state,
        &[
            ("netflix", "Netflix"),
            ("org.litefin.app", "Litefin"),
            ("org.jellyfin.webos", "Jellyfin"),
            ("nl.timsas.jellyfin.multiuser", "Jellyfin-Multiuser"),
            ("org.moonfin.webos", "Moonfin"),
            ("com.sostk.nativejelly", "Native Jelly"),
            ("app.pelagica.pelagica", "Pelagica"),
        ],
    );
    assert_eq!(
        state
            .jellyfin_playback_apps_with(false)
            .iter()
            .map(|app| app.app_id)
            .collect::<Vec<_>>(),
        vec![
            "org.litefin.app",
            "org.jellyfin.webos",
            "nl.timsas.jellyfin.multiuser",
            "org.moonfin.webos",
            "com.sostk.nativejelly",
            "app.pelagica.pelagica",
        ]
    );
    assert_eq!(
        state.apply_web_jellyfin_playback("com.sostk.nativejelly"),
        vec![Effect::Save]
    );
    assert_eq!(
        state.preferences.jellyfin_playback_app,
        "com.sostk.nativejelly"
    );
    let content = crate::web_content_with(&state, false);
    assert_eq!(content.playback_app, "com.sostk.nativejelly");
    for (app_id, app_name) in [
        ("nl.timsas.jellyfin.multiuser", "Jellyfin-Multiuser"),
        ("org.moonfin.webos", "Moonfin"),
        ("com.sostk.nativejelly", "Native Jelly"),
        ("app.pelagica.pelagica", "Pelagica"),
    ] {
        assert!(
            content
                .playback_apps
                .iter()
                .any(|app| app.id == app_id && app.name == app_name),
            "web Content listing must include {app_name}"
        );
    }
    state.preferences.jellyfin_playback_app.clear();

    let generation = start_real_library(&mut state);
    let movie = real_library_item(
        "webos-extra-movie",
        "WebOS Extra Movie",
        ContentKind::Movie,
        None,
    );
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![movie],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let controls_now = controls(&state);
    state.focus(
        Target::HomeRowItem(2, "webos-extra-movie".into()),
        &controls_now,
    );
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert_eq!(
        state
            .content_detail_choices()
            .iter()
            .map(|app| app.app_id.as_str())
            .collect::<Vec<_>>(),
        vec![
            "org.litefin.app",
            "org.jellyfin.webos",
            "nl.timsas.jellyfin.multiuser",
            "org.moonfin.webos",
            "com.sostk.nativejelly",
            "app.pelagica.pelagica",
        ]
    );
    assert_eq!(state.focus, Target::ContentApp("org.litefin.app".into()));
    for _ in 0..4 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(
        state.focus,
        Target::ContentApp("com.sostk.nativejelly".into())
    );
    let effects = state.activate();
    assert_eq!(
        state.preferences.jellyfin_playback_app,
        "com.sostk.nativejelly"
    );
    assert!(effects.iter().any(|effect| matches!(effect, Effect::Save)));
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchContent { app_id, params }
            if app_id == "com.sostk.nativejelly" && params == &serde_json::json!({})
    )));
    assert!(state.overlay.is_none());
}

const BREEZYFIN_APP: &str = "com.breezyfin.app";
const BREEZYFIN_ITEM_GUID: &str = "12345678-1234-1234-1234-123456789ABC";
const BREEZYFIN_SERVER_GUID: &str = "ABCDEF01-2345-6789-ABCD-EF0123456789";
const BREEZYFIN_USER_GUID: &str = "11112222-3333-4444-5555-666677778888";

fn valid_breezyfin_context() -> playback::LaunchContext {
    playback::LaunchContext {
        breezyfin_launch_version: Some(1),
        jellyfin_server_id: BREEZYFIN_SERVER_GUID.into(),
        jellyfin_server_url: "https://Jellyfin.Example.COM:8920/jellyfin/".into(),
        jellyfin_user_id: BREEZYFIN_USER_GUID.into(),
        request_id: "luma-Test_REQUEST-1".into(),
    }
}

fn breezyfin_item(id: &str, kind: ContentKind, reference: &str) -> ContentItem {
    let mut item = real_library_item(id, "Breezyfin Item", kind, None);
    item.reference = ContentRef::Jellyfin(reference.into());
    item
}

fn breezyfin_state(
    marker: Option<u32>,
    account_id: &str,
    server_id: &str,
    server_url: &str,
) -> State {
    let preferences = crate::model::Preferences {
        jellyfin_server_url: server_url.into(),
        jellyfin_server_name: "Home Jellyfin".into(),
        jellyfin_server_id: server_id.into(),
        jellyfin_account_name: "Alex".into(),
        jellyfin_account_id: account_id.into(),
        ..Default::default()
    };
    let mut state = State::new(preferences);
    let mut apps = vec![
        crate::model::App::new("netflix", "Netflix"),
        crate::model::App::new(BREEZYFIN_APP, "Breezyfin"),
        crate::model::App::new("org.litefin.app", "Litefin"),
        crate::model::App::new("org.jellyfin.webos", "Jellyfin for webOS"),
    ];
    if let Some(app) = apps.iter_mut().find(|app| app.id == BREEZYFIN_APP) {
        app.breezyfin_launch_version = marker;
    }
    state.set_inventory(
        crate::model::Inventory {
            apps,
            inputs: vec![],
        },
        None,
    );
    state
}

fn breezyfin_request_id(params: &serde_json::Value) -> &str {
    params["breezyfinHome"]["requestId"]
        .as_str()
        .expect("Breezyfin requestId")
}

#[test]
fn breezyfin_valid_context_builds_exact_item_payload_and_orders_by_effective_handoff() {
    let movie = breezyfin_item("card-movie", ContentKind::Movie, BREEZYFIN_ITEM_GUID);
    let context = valid_breezyfin_context();
    let expected = serde_json::json!({
        "breezyfinHome": {
            "version": 1,
            "action": "play",
            "requestId": "luma-Test_REQUEST-1",
            "itemId": "12345678123412341234123456789abc",
            "serverId": "abcdef0123456789abcdef0123456789",
            "serverUrl": "https://jellyfin.example.com:8920/jellyfin",
            "userId": "11112222333344445555666677778888",
        }
    });
    let request = adapters::adapter_for(BREEZYFIN_APP)
        .expect("Breezyfin adapter")
        .request(&movie, &context)
        .expect("Breezyfin request");
    assert_eq!(request.app_id, BREEZYFIN_APP);
    assert_eq!(request.params, expected);
    let home = request.params["breezyfinHome"].as_object().unwrap();
    assert_eq!(home.len(), 7);
    assert_eq!(home["version"].as_u64(), Some(1));
    assert_eq!(home["action"], "play");
    assert!(home["requestId"].is_string());
    assert!(home.get("token").is_none());
    assert!(home.get("credentials").is_none());

    let installed = vec![
        "org.litefin.app".to_string(),
        BREEZYFIN_APP.to_string(),
        "org.jellyfin.webos".to_string(),
    ];
    let choices = resolver::resolve_with_context(&movie, &installed, &BTreeMap::new(), &context);
    assert_eq!(
        choices
            .iter()
            .map(|app| app.app_id.as_str())
            .collect::<Vec<_>>(),
        vec![BREEZYFIN_APP, "org.litefin.app", "org.jellyfin.webos"],
        "effective Item apps sort by name and AppOnly apps follow"
    );
    assert_eq!(choices[0].handoff, playback::Handoff::Item);
    assert_eq!(choices[0].request.params, expected);
    assert_eq!(choices[1].handoff, playback::Handoff::Item);
    assert_eq!(
        choices[1].request.params,
        serde_json::json!({"itemId": BREEZYFIN_ITEM_GUID, "play": true})
    );
    assert_eq!(choices[2].handoff, playback::Handoff::AppOnly);

    // Existing users' saved Litefin default stays preferred.
    let mut preferred = BTreeMap::new();
    preferred.insert(
        crate::discovery::model::preference_key(&movie),
        "org.litefin.app".to_string(),
    );
    let choices = resolver::resolve_with_context(&movie, &installed, &preferred, &context);
    assert!(!choices[0].preferred);
    assert!(choices[1].preferred);

    // Grouped season cards use the newest-episode reference, not the card ID.
    let season = breezyfin_item("season-card", ContentKind::Season, BREEZYFIN_ITEM_GUID);
    let season_choices = resolver::resolve_with_context(
        &season,
        &[BREEZYFIN_APP.to_string()],
        &BTreeMap::new(),
        &context,
    );
    assert_eq!(season_choices[0].handoff, playback::Handoff::Item);
    assert_eq!(
        season_choices[0].request.params["breezyfinHome"]["itemId"],
        "12345678123412341234123456789abc"
    );
    assert_ne!(
        season_choices[0].request.params["breezyfinHome"]["itemId"],
        "season-card"
    );

    let episode = breezyfin_item("episode-card", ContentKind::Episode, BREEZYFIN_ITEM_GUID);
    let episode_choices = resolver::resolve_with_context(
        &episode,
        &[BREEZYFIN_APP.to_string()],
        &BTreeMap::new(),
        &context,
    );
    assert_eq!(episode_choices[0].handoff, playback::Handoff::Item);
    assert_eq!(
        episode_choices[0].request.params["breezyfinHome"]["itemId"],
        "12345678123412341234123456789abc"
    );
}

#[test]
fn breezyfin_invalid_marker_context_or_reference_falls_back_to_app_only_empty_params() {
    let valid_item = breezyfin_item("card-valid", ContentKind::Movie, BREEZYFIN_ITEM_GUID);
    let invalid_items = [
        breezyfin_item("card-bad", ContentKind::Movie, "not-a-guid"),
        breezyfin_item("card-short", ContentKind::Movie, "1234"),
        breezyfin_item(
            "card-nonhex",
            ContentKind::Movie,
            "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
        ),
        breezyfin_item(
            "card-too-long",
            ContentKind::Movie,
            "123456789012345678901234567890123",
        ),
    ];
    let mut bad_contexts = vec![];
    for marker in [None, Some(0), Some(2)] {
        let mut context = valid_breezyfin_context();
        context.breezyfin_launch_version = marker;
        bad_contexts.push(context);
    }
    for (key, value) in [
        ("jellyfin_server_id", ""),
        ("jellyfin_server_id", "not-a-guid"),
        ("jellyfin_user_id", ""),
        ("jellyfin_user_id", "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"),
        ("jellyfin_server_url", ""),
        ("jellyfin_server_url", "ftp://jellyfin.example.com"),
        (
            "jellyfin_server_url",
            "http://user:pass@jellyfin.example.com",
        ),
        ("jellyfin_server_url", "http://jellyfin.example.com?x=1"),
        ("jellyfin_server_url", "http://jellyfin.example.com#frag"),
    ] {
        let mut context = valid_breezyfin_context();
        match key {
            "jellyfin_server_id" => context.jellyfin_server_id = value.into(),
            "jellyfin_user_id" => context.jellyfin_user_id = value.into(),
            "jellyfin_server_url" => context.jellyfin_server_url = value.into(),
            _ => unreachable!(),
        }
        bad_contexts.push(context);
    }
    for request_id in ["", "bad id", &"a".repeat(101)] {
        let mut context = valid_breezyfin_context();
        context.request_id = request_id.into();
        bad_contexts.push(context);
    }

    let adapter = adapters::adapter_for(BREEZYFIN_APP).expect("Breezyfin adapter");
    let check_fallback = |item: &ContentItem, context: &playback::LaunchContext| {
        let request = adapter
            .request(item, context)
            .expect("Breezyfin app-only fallback");
        assert_eq!(request.app_id, BREEZYFIN_APP);
        assert_eq!(request.params, serde_json::json!({}));
        let choices = resolver::resolve_with_context(
            item,
            &[BREEZYFIN_APP.to_string(), "org.litefin.app".to_string()],
            &BTreeMap::new(),
            context,
        );
        let breezyfin = choices
            .iter()
            .find(|app| app.app_id == BREEZYFIN_APP)
            .expect("installed Breezyfin remains available");
        assert_eq!(breezyfin.handoff, playback::Handoff::AppOnly);
        assert_eq!(breezyfin.request.params, serde_json::json!({}));
        assert!(
            !breezyfin
                .request
                .params
                .to_string()
                .contains("breezyfinHome")
        );
        if let Some(litefin) = choices.iter().find(|app| app.app_id == "org.litefin.app") {
            assert_eq!(litefin.handoff, playback::Handoff::Item);
            assert_eq!(choices[0].app_id, "org.litefin.app");
        } else {
            assert_eq!(choices.len(), 1);
        }
    };
    for context in &bad_contexts {
        check_fallback(&valid_item, context);
    }
    for item in &invalid_items {
        check_fallback(item, &valid_breezyfin_context());
    }
    let mut wrong_provider_ref = valid_item.clone();
    wrong_provider_ref.reference = ContentRef::YouTube("video".into());
    check_fallback(&wrong_provider_ref, &valid_breezyfin_context());
}

#[test]
fn breezyfin_photo_album_and_video_kinds_fall_back_to_app_only_empty_params() {
    let context = valid_breezyfin_context();
    let adapter = adapters::adapter_for(BREEZYFIN_APP).expect("Breezyfin adapter");
    for kind in [ContentKind::Photo, ContentKind::Album, ContentKind::Video] {
        let item = breezyfin_item("unsupported-kind-card", kind, BREEZYFIN_ITEM_GUID);
        let request = adapter
            .request(&item, &context)
            .expect("unsupported Jellyfin kind keeps app-only fallback");
        assert_eq!(request.app_id, BREEZYFIN_APP);
        assert_eq!(request.params, serde_json::json!({}));
        assert!(!request.params.to_string().contains("breezyfinHome"));

        let choices = resolver::resolve_with_context(
            &item,
            &[BREEZYFIN_APP.to_string(), "org.litefin.app".to_string()],
            &BTreeMap::new(),
            &context,
        );
        let breezyfin = choices
            .iter()
            .find(|app| app.app_id == BREEZYFIN_APP)
            .expect("installed Breezyfin remains available");
        assert_eq!(breezyfin.handoff, playback::Handoff::AppOnly, "{kind:?}");
        assert_eq!(breezyfin.request.params, serde_json::json!({}));
        assert_ne!(
            breezyfin.handoff,
            playback::Handoff::Item,
            "{kind:?} must not claim Item handoff"
        );
        assert_eq!(choices[0].app_id, "org.litefin.app");
        assert_eq!(choices[0].handoff, playback::Handoff::Item);

        let solo = resolver::resolve_with_context(
            &item,
            &[BREEZYFIN_APP.to_string()],
            &BTreeMap::new(),
            &context,
        );
        assert_eq!(solo.len(), 1);
        assert_eq!(solo[0].app_id, BREEZYFIN_APP);
        assert_eq!(solo[0].handoff, playback::Handoff::AppOnly);
        assert_eq!(solo[0].request.params, serde_json::json!({}));
    }
}

#[test]
fn breezyfin_request_ids_are_fresh_valid_and_unique_per_resolve_and_launch() {
    let ids: Vec<_> = (0..64).map(|_| playback::fresh_request_id()).collect();
    let unique: std::collections::BTreeSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "every fresh request ID is unique");
    for id in &ids {
        assert!(playback::valid_request_id(id), "{id}");
        assert!(id.starts_with("luma-"));
        assert!(id.len() <= 100);
    }
    assert!(!playback::valid_request_id(""));
    assert!(!playback::valid_request_id("bad id"));
    assert!(!playback::valid_request_id(&"a".repeat(101)));

    let item = breezyfin_item("fresh-card", ContentKind::Movie, BREEZYFIN_ITEM_GUID);
    let mut state = breezyfin_state(
        Some(1),
        BREEZYFIN_USER_GUID,
        BREEZYFIN_SERVER_GUID,
        "https://Jellyfin.Example.COM:8920/jellyfin/",
    );
    let first = state.content_choices(&item);
    let second = state.content_choices(&item);
    let first_id = breezyfin_request_id(&first[0].request.params);
    let second_id = breezyfin_request_id(&second[0].request.params);
    assert!(playback::valid_request_id(first_id));
    assert!(playback::valid_request_id(second_id));
    assert_ne!(first_id, second_id, "each resolve gets a fresh requestId");
    assert_eq!(
        first[0].request.params["breezyfinHome"]["itemId"],
        "12345678123412341234123456789abc"
    );
    assert_eq!(
        first[0].request.params["breezyfinHome"]["serverUrl"],
        "https://jellyfin.example.com:8920/jellyfin"
    );

    // Actual activation and retry use fresh request IDs and the exact payload.
    let generation = start_real_library(&mut state);
    let mut card = real_library_item("fresh-card", "Fresh Movie", ContentKind::Movie, None);
    card.reference = ContentRef::Jellyfin(BREEZYFIN_ITEM_GUID.into());
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![card],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::RecentlyAdded);
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(2, "fresh-card".into()), &controls_now);
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
    assert_eq!(
        state.focus,
        Target::ContentApp(BREEZYFIN_APP.into()),
        "Breezyfin Item sorts before Litefin and is the default"
    );
    let labels = text(&test_scene(&state).draw);
    assert!(labels.iter().any(|line| line == "Breezyfin"));
    assert!(labels.iter().any(|line| line == "Opens selected item"));
    assert!(labels.iter().any(|line| line == "Jellyfin for webOS"));
    assert!(
        labels
            .iter()
            .any(|line| line == "Opens app only (no item handoff)")
    );
    let effects = state.activate();
    let first_launch = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::LaunchContent { app_id, params } if app_id == BREEZYFIN_APP => {
                Some(params.clone())
            }
            _ => None,
        })
        .expect("Breezyfin item launch");
    let first_launch_id = breezyfin_request_id(&first_launch);
    assert!(playback::valid_request_id(first_launch_id));
    assert_eq!(
        first_launch["breezyfinHome"]["serverId"],
        "abcdef0123456789abcdef0123456789"
    );
    assert_eq!(
        first_launch["breezyfinHome"]["userId"],
        "11112222333344445555666677778888"
    );

    // Retrying the same item launches the now-preferred Breezyfin directly with
    // another fresh request ID.
    let controls_now = controls(&state);
    state.focus(Target::HomeRowItem(2, "fresh-card".into()), &controls_now);
    let effects = state.activate();
    assert!(state.overlay.is_none());
    let second_launch = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::LaunchContent { app_id, params } if app_id == BREEZYFIN_APP => {
                Some(params.clone())
            }
            _ => None,
        })
        .expect("Breezyfin retry launch");
    let second_launch_id = breezyfin_request_id(&second_launch);
    assert!(playback::valid_request_id(second_launch_id));
    assert_ne!(first_launch_id, second_launch_id);
    assert_ne!(second_launch_id, second_id);
}

#[test]
fn breezyfin_listing_chooser_and_paired_web_reflect_effective_handoff() {
    let valid_state = breezyfin_state(
        Some(1),
        BREEZYFIN_USER_GUID,
        BREEZYFIN_SERVER_GUID,
        "https://Jellyfin.Example.COM:8920/jellyfin/",
    );
    let apps = valid_state.jellyfin_playback_apps_with(false);
    assert_eq!(
        apps.iter().map(|app| app.app_id).collect::<Vec<_>>(),
        vec![BREEZYFIN_APP, "org.litefin.app", "org.jellyfin.webos"],
        "Breezyfin Item sorts before Litefin by name; AppOnly follows"
    );
    assert_eq!(apps[0].handoff, playback::Handoff::Item);
    assert_eq!(apps[1].handoff, playback::Handoff::Item);
    assert_eq!(apps[2].handoff, playback::Handoff::AppOnly);
    assert_eq!(
        valid_state.jellyfin_playback_app().unwrap().app_id,
        BREEZYFIN_APP,
        "intentional default change: valid Breezyfin sorts before Litefin"
    );
    let web = crate::web_content_with(&valid_state, false);
    assert_eq!(
        web.playback_apps
            .iter()
            .map(|app| (app.id.as_str(), app.handoff))
            .collect::<Vec<_>>(),
        vec![
            (BREEZYFIN_APP, playback::Handoff::Item),
            ("org.litefin.app", playback::Handoff::Item),
            ("org.jellyfin.webos", playback::Handoff::AppOnly),
        ]
    );
    {
        use crate::web_settings::{Catalog, Settings, listing};
        let settings = Settings::of(&valid_state.preferences);
        let page = listing(
            &settings,
            &Catalog {
                content: crate::web_content_with(&valid_state, false),
                ..Catalog::default()
            },
            5,
        );
        let apps = page["content"]["playbackApps"].as_array().unwrap();
        let breezyfin = apps.iter().find(|app| app["id"] == BREEZYFIN_APP).unwrap();
        assert_eq!(breezyfin["handoff"], "item");
        assert_eq!(breezyfin["handoffLabel"], "Opens selected item");
        assert_eq!(breezyfin["label"], "Breezyfin — Opens selected item");
    }
    let mut settings_state = breezyfin_state(
        Some(1),
        BREEZYFIN_USER_GUID,
        BREEZYFIN_SERVER_GUID,
        "https://Jellyfin.Example.COM:8920/jellyfin/",
    );
    settings_state.open(2);
    settings_state.section = crate::state::CONTENT_SECTION;
    settings_state.focus = Target::ContentJellyfin;
    settings_state.activate();
    let labels = text(&test_scene(&settings_state).draw);
    assert!(labels.iter().any(|line| line == "Breezyfin"));
    assert!(labels.iter().any(|line| line == "Opens selected item"));
    let mut saved = valid_state;
    assert_eq!(
        saved.apply_web_jellyfin_playback("org.litefin.app"),
        vec![Effect::Save]
    );
    assert_eq!(
        saved.jellyfin_playback_app().unwrap().app_id,
        "org.litefin.app"
    );
    assert_eq!(
        crate::web_content_with(&saved, false).playback_app,
        "org.litefin.app"
    );
    assert_eq!(
        saved.apply_web_jellyfin_playback(BREEZYFIN_APP),
        vec![Effect::Save]
    );
    assert_eq!(saved.jellyfin_playback_app().unwrap().app_id, BREEZYFIN_APP);
    let web = crate::web_content_with(&saved, false);
    assert_eq!(web.playback_app, BREEZYFIN_APP);
    assert_eq!(
        web.playback_apps[0].handoff,
        playback::Handoff::Item,
        "paired-web listing reflects dynamic Item handoff"
    );

    // Fallback marker or invalid context remains available as AppOnly in listings and web.
    for (marker, server_id) in [(None, BREEZYFIN_SERVER_GUID), (Some(1), "not-a-guid")] {
        let fallback = breezyfin_state(
            marker,
            BREEZYFIN_USER_GUID,
            server_id,
            "https://Jellyfin.Example.COM:8920/jellyfin/",
        );
        let apps = fallback.jellyfin_playback_apps_with(false);
        assert_eq!(
            apps.iter().map(|app| app.app_id).collect::<Vec<_>>(),
            vec!["org.litefin.app", BREEZYFIN_APP, "org.jellyfin.webos"],
            "AppOnly Breezyfin sorts by name after Litefin Item"
        );
        let breezyfin = apps.iter().find(|app| app.app_id == BREEZYFIN_APP).unwrap();
        assert_eq!(breezyfin.handoff, playback::Handoff::AppOnly);
        assert_eq!(
            fallback.jellyfin_playback_app().unwrap().app_id,
            "org.litefin.app",
            "saved preference is still honored separately"
        );
        let web = crate::web_content_with(&fallback, false);
        assert_eq!(
            web.playback_apps
                .iter()
                .find(|app| app.id == BREEZYFIN_APP)
                .unwrap()
                .handoff,
            playback::Handoff::AppOnly
        );
        {
            use crate::web_settings::{Catalog, Settings, listing};
            let settings = Settings::of(&fallback.preferences);
            let page = listing(
                &settings,
                &Catalog {
                    content: crate::web_content_with(&fallback, false),
                    ..Catalog::default()
                },
                5,
            );
            let apps = page["content"]["playbackApps"].as_array().unwrap();
            let breezyfin = apps.iter().find(|app| app["id"] == BREEZYFIN_APP).unwrap();
            assert_eq!(breezyfin["handoff"], "app_only");
            assert_eq!(
                breezyfin["handoffLabel"],
                "Opens app only (no item handoff)"
            );
            assert_eq!(
                breezyfin["label"],
                "Breezyfin — Opens app only (no item handoff)"
            );
        }
        let mut settings_state = breezyfin_state(
            marker,
            BREEZYFIN_USER_GUID,
            server_id,
            "https://Jellyfin.Example.COM:8920/jellyfin/",
        );
        settings_state.preferences.jellyfin_playback_app = BREEZYFIN_APP.into();
        settings_state.open(2);
        settings_state.section = crate::state::CONTENT_SECTION;
        settings_state.subpage = Some(crate::state::Subpage::Jellyfin);
        let labels = text(&test_scene(&settings_state).draw);
        assert!(labels.iter().any(|line| line == "Breezyfin"));
        assert!(
            labels
                .iter()
                .any(|line| line == "Opens app only (no item handoff)")
        );
    }

    // Single installed Breezyfin with invalid marker stays app-only and sends {}.
    let mut app_only = breezyfin_state(
        None,
        BREEZYFIN_USER_GUID,
        BREEZYFIN_SERVER_GUID,
        "https://Jellyfin.Example.COM:8920/jellyfin/",
    );
    app_only
        .inventory
        .apps
        .retain(|app| app.id == BREEZYFIN_APP || app.id == "netflix");
    assert_eq!(
        app_only
            .jellyfin_playback_apps_with(false)
            .iter()
            .map(|app| (app.app_id, app.handoff))
            .collect::<Vec<_>>(),
        vec![(BREEZYFIN_APP, playback::Handoff::AppOnly)]
    );
    let generation = start_real_library(&mut app_only);
    let card = breezyfin_item("app-only-card", ContentKind::Movie, BREEZYFIN_ITEM_GUID);
    load_real_row(
        &mut app_only,
        generation,
        JellyfinHomeRow::RecentlyAdded,
        vec![card],
    );
    finish_library_loading(&mut app_only, generation, JellyfinHomeRow::RecentlyAdded);
    let controls_now = controls(&app_only);
    app_only.focus(
        Target::HomeRowItem(2, "app-only-card".into()),
        &controls_now,
    );
    app_only.activate();
    assert!(matches!(app_only.overlay, Some(Overlay::ContentDetails)));
    assert_eq!(app_only.focus, Target::ContentApp(BREEZYFIN_APP.into()));
    let effects = app_only.activate();
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::LaunchContent { app_id, params }
            if app_id == BREEZYFIN_APP && params == &serde_json::json!({})
    )));
    assert_eq!(app_only.preferences.jellyfin_playback_app, BREEZYFIN_APP);

    // Saved Breezyfin preference sanitizes and stays; invalid runtime context launches app-only.
    let mut preferences = crate::model::Preferences {
        jellyfin_playback_app: BREEZYFIN_APP.into(),
        ..Default::default()
    };
    preferences.sanitize();
    assert_eq!(preferences.jellyfin_playback_app, BREEZYFIN_APP);
    assert!(playback::valid_jellyfin_playback_app(BREEZYFIN_APP));
}

#[test]
fn jellyfin_server_id_persists_clears_and_redacts() {
    use crate::jellyfin::{RestoredSession, SessionInfo};
    use crate::state::JellyfinStatus;
    let guid = "11112222-3333-4444-5555-666677778888";
    let mut state = State::new(crate::model::Preferences::default());
    state.set_inventory(crate::model::demo_inventory(), None);
    let effects = state.jellyfin_event(Event::Connected {
        generation: 0,
        session: SessionInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: format!(" {guid} "),
            account_id: "account-1".into(),
            account_name: "Alex".into(),
        },
    });
    assert!(effects.contains(&Effect::Save));
    assert_eq!(state.preferences.jellyfin_server_id, guid);
    assert_eq!(state.jellyfin_status(), JellyfinStatus::Connected);
    let dump = state.preferences.redacted_dump();
    assert!(dump.get("jellyfin_server_id").is_none());
    assert!(
        !dump.to_string().contains(guid),
        "state dumps must not expose the Jellyfin server ID"
    );
    assert!(!format!("{:?}", crate::web_content_with(&state, false)).contains(guid));
    assert!(crate::model::sensitive_preference_key("jellyfin_server_id"));

    // Paired-web sign-out clears server metadata with the account fields.
    let effects = state.apply_web_jellyfin_sign_out();
    let [Effect::Jellyfin(Command::SignOut { generation })] = effects.as_slice() else {
        panic!("web sign-out dispatches worker command");
    };
    assert_eq!(
        state.jellyfin_event(Event::SignedOut {
            generation: *generation,
            cache_stale: false,
        }),
        vec![Effect::Save]
    );
    assert!(state.preferences.jellyfin_server_id.is_empty());
    assert!(state.preferences.jellyfin_account_id.is_empty());
    assert_eq!(state.jellyfin_status(), JellyfinStatus::NotConnected);

    // Startup restore persists server_id from RestoredSession and expiry clears it.
    let mut restored = State::new(crate::model::Preferences::default());
    restored.set_inventory(crate::model::demo_inventory(), None);
    let effects = restored.jellyfin_startup_restore();
    let [Effect::Jellyfin(Command::RestoreSession { generation })] = effects.as_slice() else {
        panic!("startup restore command");
    };
    let effects = restored.jellyfin_event(Event::SessionRestored {
        generation: *generation,
        result: Ok(Some(RestoredSession {
            server_url: "http://jellyfin.local".into(),
            server_id: guid.into(),
            account_id: "account-2".into(),
        })),
    });
    assert!(effects.contains(&Effect::Save));
    assert_eq!(restored.preferences.jellyfin_server_id, guid);
    let dump = restored.preferences.redacted_dump();
    assert!(dump.get("jellyfin_server_id").is_none());
    assert!(!dump.to_string().contains(guid));

    let effects = restored.jellyfin_token_rejected();
    let [Effect::Jellyfin(Command::TokenRejected { generation })] = effects.as_slice() else {
        panic!("token rejection command");
    };
    assert!(
        restored
            .jellyfin_event(Event::SessionExpired {
                generation: *generation,
                credential_delete_failed: false,
                cache_stale: false,
            })
            .contains(&Effect::Save)
    );
    assert!(restored.preferences.jellyfin_server_id.is_empty());
    assert!(restored.preferences.jellyfin_account_id.is_empty());

    // Account changes replace the server ID, and legacy/signed-out/expired preferences clear it.
    let mut changed = State::new(crate::model::Preferences::default());
    changed.set_inventory(crate::model::demo_inventory(), None);
    let new_guid = "ABCDEF01-2345-6789-ABCD-EF0123456789";
    let effects = changed.jellyfin_event(Event::Connected {
        generation: 0,
        session: SessionInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: guid.into(),
            account_id: "account-a".into(),
            account_name: "Alex".into(),
        },
    });
    assert!(effects.contains(&Effect::Save));
    let generation = changed.jellyfin_generation();
    let effects = changed.jellyfin_event(Event::Connected {
        generation,
        session: SessionInfo {
            server_url: "http://jellyfin.local".into(),
            server_id: new_guid.into(),
            account_id: "account-b".into(),
            account_name: "Sam".into(),
        },
    });
    assert!(effects.contains(&Effect::Save));
    assert_eq!(changed.preferences.jellyfin_server_id, new_guid);
    for json in [
        serde_json::json!({"jellyfin_account_id": guid, "jellyfin_server_id": guid, "jellyfin_signed_out": true}),
        serde_json::json!({"jellyfin_account_id": guid, "jellyfin_server_id": guid, "jellyfin_session_expired": true}),
        serde_json::json!({"jellyfin_account_id": "demo-account", "jellyfin_server_id": guid}),
        serde_json::json!({"jellyfin_server_id": guid}),
    ] {
        let mut preferences: crate::model::Preferences = serde_json::from_value(json).unwrap();
        preferences.sanitize();
        assert!(
            preferences.jellyfin_server_id.is_empty(),
            "disconnected/demo/expired preferences must not keep a stale server ID"
        );
    }
    let mut trimmed: crate::model::Preferences = serde_json::from_value(serde_json::json!({
        "jellyfin_account_id": guid,
        "jellyfin_server_id": format!(" {guid} "),
    }))
    .unwrap();
    trimmed.sanitize();
    assert_eq!(trimmed.jellyfin_server_id, guid);
}

#[test]
fn session_expiry_on_page_apps_repairs_stale_row_focus_for_input() {
    for focus_retry in [false, true] {
        let mut state = ready_state();
        state.preferences.show_weather = false;
        state.preferences.reduced_motion = true;
        let generation = start_real_library(&mut state);
        if focus_retry {
            state.jellyfin_event(Event::RowFailed {
                generation,
                row: JellyfinHomeRow::ContinueWatching,
                error: crate::jellyfin::JellyfinError::new(crate::jellyfin::ErrorKind::ServerError),
                append: false,
            });
            expand_home(&mut state);
            state.focus = Target::HomeRowRetry(0);
        } else {
            load_real_row(
                &mut state,
                generation,
                JellyfinHomeRow::ContinueWatching,
                vec![real_library_item(
                    "expiring-card",
                    "Expiring Card",
                    ContentKind::Movie,
                    None,
                )],
            );
            finish_library_loading(&mut state, generation, JellyfinHomeRow::ContinueWatching);
            expand_home(&mut state);
            assert_eq!(state.focus, Target::HomeRowItem(0, "expiring-card".into()));
        }
        let effects = state.jellyfin_event(Event::SessionExpired {
            generation,
            credential_delete_failed: false,
            cache_stale: false,
        });
        assert!(effects.contains(&Effect::Save));
        assert_eq!(state.page, Page::Apps);
        assert!(state.home_rows().is_empty());
        assert!(
            matches!(
                state.focus,
                Target::App(_) | Target::DockApp(_) | Target::SettingsMenu
            ),
            "expiry left a dead Apps focus: {:?}",
            state.focus
        );
        let scene = test_scene(&state);
        let focused = scene
            .controls
            .iter()
            .find(|control| control.target == state.focus)
            .expect("repaired focus must be a visible Apps control");
        assert!(focused.rect.y >= state.apps_viewport().y);
        let previous = state.focus.clone();
        state.direction(Direction::Right, &scene.controls);
        assert_ne!(state.focus, previous, "D-pad must work after expiry");
        let scene = test_scene(&state);
        assert!(
            scene
                .controls
                .iter()
                .any(|control| control.target == state.focus),
            "D-pad focus must stay valid and visible"
        );
        let effects = state.activate();
        assert!(
            effects
                .iter()
                .any(|effect| matches!(effect, Effect::Launch(_))),
            "activation must work after expiry: {effects:?}"
        );
    }
}

#[test]
fn home_down_and_wheel_open_apps_with_rows_when_all_apps_are_favourites() {
    for wheel in [false, true] {
        let mut state = ready_state();
        state.preferences.show_weather = false;
        state.preferences.reduced_motion = true;
        set_installed_apps(
            &mut state,
            &[("org.jellyfin.webos", "Jellyfin"), ("netflix", "Netflix")],
        );
        state.preferences.favorites = Some(vec!["org.jellyfin.webos".into(), "netflix".into()]);
        let generation = start_real_library(&mut state);
        load_real_row(
            &mut state,
            generation,
            JellyfinHomeRow::ContinueWatching,
            vec![real_library_item(
                "dock-only-row",
                "Dock Only Row",
                ContentKind::Movie,
                None,
            )],
        );
        finish_library_loading(&mut state, generation, JellyfinHomeRow::ContinueWatching);
        state.open(0);
        assert!(state.drawer_apps().is_empty());
        assert!(!state.home_rows().is_empty());
        assert!(matches!(state.focus, Target::App(_)));
        if wheel {
            let rendered = test_scene(&state);
            assert!(state.wheel_scroll(&rendered.controls, Some((960., 600.)), 0., -1.));
        } else {
            let rendered = controls(&state);
            state.direction(Direction::Down, &rendered);
        }
        assert_eq!(state.page, Page::Apps);
        assert_eq!(state.drawer_visibility, 1.);
        assert_eq!(state.focus, Target::HomeRowItem(0, "dock-only-row".into()));
    }
}

#[test]
fn pinned_favourites_dock_blocks_pointer_hits_to_content_behind_it() {
    // A scrolled Jellyfin row card sits behind the gap between dock cards.
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    let generation = start_real_library(&mut state);
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        vec![real_library_item(
            "behind-dock-row",
            "Behind Dock Row",
            ContentKind::Movie,
            None,
        )],
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::ContinueWatching);
    expand_home(&mut state);
    state.scroll = 300.;
    let scene = test_scene(&state);
    let row = scene
        .controls
        .iter()
        .find(|control| control.target == Target::HomeRowItem(0, "behind-dock-row".into()))
        .expect("scrolled row control");
    let dock = state.favorites_dock_rect();
    let (x, y) = (367., 200.);
    assert!(dock.contains(x, y));
    assert!(
        row.rect.contains(x, y),
        "row card must lie under the dock gap"
    );
    assert!(
        !scene
            .controls
            .iter()
            .any(|control| matches!(control.target, Target::DockApp(_))
                && control.rect.contains(x, y))
    );
    assert_eq!(state.hit_test(&scene.controls, x, y), None);
    let dock_card = scene
        .controls
        .iter()
        .find(|control| matches!(control.target, Target::DockApp(_)))
        .expect("dock card control");
    let (dx, dy) = dock_card.rect.center();
    assert_eq!(
        state.hit_test(&scene.controls, dx, dy),
        Some(dock_card.target.clone())
    );

    // An app-grid card behind the dock's lower glass padding is blocked too.
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    state.preferences.jellyfin_signed_out = true;
    state.open(1);
    state.scroll = 80.;
    let scene = test_scene(&state);
    let app = scene
        .controls
        .iter()
        .find(|control| matches!(control.target, Target::App(_)))
        .expect("app grid control");
    let (x, y) = (100., 330.);
    assert!(app.rect.contains(x, y));
    assert!(state.favorites_dock_rect().contains(x, y));
    assert!(
        !scene
            .controls
            .iter()
            .any(|control| matches!(control.target, Target::DockApp(_))
                && control.rect.contains(x, y))
    );
    assert_eq!(state.hit_test(&scene.controls, x, y), None);
}

#[test]
fn reveal_focus_rebuilds_when_row_anchor_shifts_for_partial_sixth_card() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    let generation = start_real_library(&mut state);
    let items = (0..8)
        .map(|index| {
            real_library_item(
                &format!("anchor-{index}"),
                &format!("Anchor {index}"),
                ContentKind::Movie,
                None,
            )
        })
        .collect();
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        items,
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::ContinueWatching);
    expand_home(&mut state);
    state.home_row_starts[0] = 0;
    state.focus = Target::HomeRowItem(0, "anchor-5".into());
    let before = test_scene(&state);
    assert!(state.reveal_focus(&before.controls));
    assert_eq!(state.home_row_starts[0], 1);
    let after = test_scene(&state);
    let focused = after
        .controls
        .iter()
        .find(|control| control.target == state.focus)
        .expect("focused card after anchor reveal");
    assert!(focused.rect.x >= 84.);
    assert!(focused.rect.x + focused.rect.w <= 1836.);
}

#[test]
fn reveal_focus_leaves_focused_row_header_visible_below_pinned_dock() {
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    let generation = start_real_library(&mut state);
    let items = (0..8)
        .map(|index| {
            real_library_item(
                &format!("header-{index}"),
                &format!("Header {index}"),
                ContentKind::Movie,
                None,
            )
        })
        .collect();
    load_real_row(
        &mut state,
        generation,
        JellyfinHomeRow::ContinueWatching,
        items,
    );
    finish_library_loading(&mut state, generation, JellyfinHomeRow::ContinueWatching);
    expand_home(&mut state);
    state.scroll = 300.;
    state.focus = Target::HomeRowItem(0, "header-0".into());
    let rendered = test_scene(&state);
    assert!(state.reveal_focus(&rendered.controls));
    let revealed = test_scene(&state);
    let focused = revealed
        .controls
        .iter()
        .find(|control| control.target == state.focus)
        .expect("focused row card");
    let dock = state.favorites_dock_rect();
    let dock_bottom = dock.y + dock.h;
    assert!(
        focused.rect.y - crate::state::HOME_FEED_ROW_HEADER >= dock_bottom - 0.01,
        "row header {} is behind dock bottom {dock_bottom}",
        focused.rect.y - crate::state::HOME_FEED_ROW_HEADER
    );
    assert!(
        focused.rect.y >= state.drawer_grid_top() - 8. - 0.01,
        "card must stay below the dock-safe reveal line"
    );

    // Error/Retry rows carry the same header above their panel.
    let mut state = ready_state();
    state.preferences.show_weather = false;
    state.preferences.reduced_motion = true;
    let generation = start_real_library(&mut state);
    state.jellyfin_event(Event::RowFailed {
        generation,
        row: JellyfinHomeRow::ContinueWatching,
        error: crate::jellyfin::JellyfinError::new(crate::jellyfin::ErrorKind::ServerError),
        append: false,
    });
    expand_home(&mut state);
    state.scroll = 300.;
    state.focus = Target::HomeRowRetry(0);
    let rendered = test_scene(&state);
    assert!(state.reveal_focus(&rendered.controls));
    let revealed = test_scene(&state);
    let retry = revealed
        .controls
        .iter()
        .find(|control| control.target == Target::HomeRowRetry(0))
        .expect("focused retry row");
    let dock = state.favorites_dock_rect();
    assert!(
        retry.rect.y - crate::state::HOME_FEED_ROW_HEADER >= dock.y + dock.h - 0.01,
        "retry row header must clear the pinned dock"
    );
}

#[test]
fn wheel_scroll_refreshes_pointer_focus_preview_and_hover() {
    fn wheel_state() -> (State, u64) {
        let mut state = ready_state();
        state.preferences.show_weather = false;
        state.preferences.reduced_motion = true;
        let generation = start_real_library(&mut state);
        load_real_row(
            &mut state,
            generation,
            JellyfinHomeRow::ContinueWatching,
            vec![real_library_item(
                "wheel-a",
                "Wheel A",
                ContentKind::Movie,
                None,
            )],
        );
        load_real_row(
            &mut state,
            generation,
            JellyfinHomeRow::NextUp,
            vec![real_library_item(
                "wheel-b",
                "Wheel B",
                ContentKind::Movie,
                None,
            )],
        );
        expand_home(&mut state);
        state
            .content_backdrop_art
            .insert("wheel-a".into(), "/tmp/wheel-a.jpg".into());
        state
            .content_backdrop_art
            .insert("wheel-b".into(), "/tmp/wheel-b.jpg".into());
        (state, generation)
    }

    // Scrolling moves the next row card under the stationary pointer: focus,
    // hover and the highlighted backdrop follow the new card.
    let (mut state, _) = wheel_state();
    let card_a = Target::HomeRowItem(0, "wheel-a".into());
    let card_b = Target::HomeRowItem(1, "wheel-b".into());
    state.pointer_focus(card_a.clone());
    state.hover = Some(card_a.clone());
    assert_eq!(state.home_backdrop_path(), Some("/tmp/wheel-a.jpg"));
    let rendered = test_scene(&state);
    assert_eq!(
        state.hit_test(&rendered.controls, 244., 560.),
        Some(card_a.clone())
    );
    state.wheel_scroll(&rendered.controls, Some((244., 560.)), 0., -3.);
    assert_eq!(state.scroll, 270.);
    assert_eq!(state.focus, card_b);
    assert_eq!(state.hover, Some(card_b.clone()));
    assert_eq!(state.home_backdrop_path(), Some("/tmp/wheel-b.jpg"));

    // Uncached backdrops restart the debounced preview request for the new card.
    let (mut state, _) = wheel_state();
    state.content_backdrop_art.clear();
    state.pointer_focus(card_a.clone());
    state.hover = Some(card_a.clone());
    let rendered = test_scene(&state);
    let start = Instant::now();
    assert!(state.home_backdrop_preview_tick(start).is_none());
    assert!(state.home_backdrop_preview_wait().is_some());
    state.wheel_scroll(&rendered.controls, Some((244., 560.)), 0., -3.);
    let after = start + Duration::from_millis(10);
    assert!(state.home_backdrop_preview_tick(after).is_none());
    let effect = state
        .home_backdrop_preview_tick(after + Duration::from_millis(520))
        .expect("new hovered row requests its backdrop after the hover dwell");
    assert!(matches!(
        effect,
        Effect::Jellyfin(Command::FetchArtworkPreview { ref item_id, .. })
            if item_id == "wheel-b"
    ));

    // Scrolling the card away into a gap clears hover and the highlighted preview.
    let (mut state, _) = wheel_state();
    state.pointer_focus(card_a.clone());
    state.hover = Some(card_a.clone());
    assert_eq!(state.home_backdrop_path(), Some("/tmp/wheel-a.jpg"));
    let rendered = test_scene(&state);
    assert_eq!(state.hit_test(&rendered.controls, 244., 420.), Some(card_a));
    state.wheel_scroll(&rendered.controls, Some((244., 420.)), 0., -3.);
    assert_eq!(state.scroll, 270.);
    assert_eq!(state.hover, None);
    assert_eq!(state.home_backdrop_path(), None);
    assert!(state.home_backdrop_preview_tick(Instant::now()).is_none());
    assert!(state.home_backdrop_preview_wait().is_none());
}
