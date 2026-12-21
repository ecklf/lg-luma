use super::*;
use crate::{
    model::{App, Input, Preferences},
    widgets::{Edit, action, edit},
};

fn script(code: &str) -> Installed {
    let source = Source {
        code: code.into(),
        ..Default::default()
    };
    Installed {
        manifest: source.inspect().unwrap(),
        source,
        revision: "abcdefgh".into(),
        enabled: true,
        position: Default::default(),
    }
}

#[test]
fn separate_deadlines_stale_metadata_and_post_action_refresh() {
    let start = Instant::now();
    let mut cache = FeedCache::default();
    let source: Source = serde_json::from_value(json!({
        "url":"https://example.invalid/primary",
        "feeds":{
            "quick":{"url":"https://example.invalid/quick","refresh":60},
            "slow":{"url":"https://example.invalid/slow","refresh":600}
        },
        "images":{"logo":{"url":"https://example.invalid/logo","refresh":3600}}
    }))
    .unwrap();
    let at = |s| start + Duration::from_secs(s);
    let mut calls = vec![];
    cache.refresh(&source, 300, start, 10, |feed, _| {
        calls.push(feed.url.clone());
        Some(Response::Json(json!(42)))
    });
    assert_eq!(calls.len(), 4);
    assert_eq!(cache.next(at(300)), at(60));
    assert_eq!(cache.status()["images"]["logo"], json!({"stale":true}));
    cache.refresh(&source, 300, at(59), 69, |_, _| panic!("early request"));
    cache.refresh(&source, 300, at(60), 70, |feed, _| {
        assert!(feed.url.ends_with("quick"));
        None
    });
    assert_eq!(cache.primary, Some(json!(42)));
    assert_eq!(cache.named["quick"], 42);
    assert_eq!(
        cache.status()["feeds"]["quick"],
        json!({"updated":10,"stale":true})
    );
    assert_eq!(
        cache.status()["feeds"]["slow"],
        json!({"updated":10,"stale":false})
    );
    assert_eq!(cache.status()["data"]["updated"], 10);
    cache.refresh(&source, 300, at(120), 130, |_, _| {
        Some(Response::Json(json!(88)))
    });
    assert_eq!(
        cache.status()["feeds"]["quick"],
        json!({"updated":130,"stale":false})
    );
    assert_eq!(cache.named["quick"], 88);
    let path = std::env::temp_dir().join("luma-job-test.json");
    let mut job = Job::new(&path, 1, "abcdefgh", at(300));
    let mut card = Card {
        pending: true,
        rows: vec![Line::Text("Last good".into())],
        ..Default::default()
    };
    job.cache = cache;
    job.finish(Outcome::Action(false), &mut card, at(125));
    assert!(card.action_failed && !card.pending);
    assert_eq!(job.cache.next(job.next), at(180));
    assert_eq!(card.rows[0], Line::Text("Last good".into()));
    job.finish(Outcome::Action(true), &mut card, at(130));
    assert!(!card.action_failed && !card.action_ready());
    assert_eq!(job.next, at(130));
    calls.clear();
    job.cache.refresh(&source, 300, at(130), 140, |feed, _| {
        calls.push(feed.url.clone());
        None
    });
    assert_eq!(calls.len(), 4);
    assert_eq!(job.cache.named["quick"], 88);
    memory::deactivate(&path, 1);
}

#[test]
fn inventory_requires_consent_and_excludes_hidden_or_private_entries() {
    let mut state = State::new(Preferences::default());
    state.inventory.apps = vec![
        App::new("com.visible", "App"),
        App::new("com.hidden", "Secret"),
    ];
    state.preferences.hidden.push("com.hidden".into());
    let mut widget = script("return {name='Apps',provider='apps',size={1,1},render=function()end}");
    assert!(inventory(&state, &widget).is_none());
    widget.source.inventory = true;
    assert_eq!(
        inventory(&state, &widget).unwrap(),
        json!({"apps":[{"id":"com.visible","title":"App"}]})
    );
    widget.manifest.provider = Some(Provider::Inputs);
    state.inventory.inputs = ["hdmi.1", "luma.usb.1"]
        .into_iter()
        .map(|id| Input {
            id: id.into(),
            port: "HDMI 1".into(),
            title: "Device".into(),
            connected: Some(true),
            signal: None,
        })
        .collect();
    assert_eq!(
        inventory(&state, &widget).unwrap(),
        json!({"inputs":[{"id":"hdmi.1","title":"HDMI 1","port":"HDMI 1","connected":true}]})
    );
}

#[test]
fn no_automatic_or_deferred_actions_and_reset_invalidates_old_results() {
    let path = std::env::temp_dir().join(format!("luma-schedule-{}.json", std::process::id()));
    let mut state = State::new(Preferences::default());
    let mut widget = script(
        "return {name='Lamp',size={1,1},render=function(ctx) return ui.card{ui.item('Light',{id='light',action='on'})} end}",
    );
    widget.source.actions =
        serde_json::from_value(json!({"on":{"method":"POST","url":"https://example.invalid/on"}}))
            .unwrap();
    edit(
        &mut state,
        Edit::Save {
            previous: None,
            widget: Box::new(widget),
        },
        &path,
    )
    .unwrap();
    let mut scheduler = Scheduler::new(&path);
    let now = OffsetDateTime::UNIX_EPOCH;
    scheduler.tick(&mut state, now, false, false);
    assert!(state.lua_cards.is_empty());
    for _ in 0..200 {
        scheduler.tick(&mut state, now, true, false);
        if state.lua_cards.get(&0).is_some_and(|c| !c.rows.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(state.lua_cards[&0].action_ready());
    assert!(state.lua_cards[&0].request.is_none());
    action(&mut state, 0, "light");
    assert!(state.lua_cards[&0].pending);
    scheduler.tick(&mut state, now, true, false);
    assert!(state.lua_cards[&0].action_failed);
    assert!(state.lua_cards[&0].request.is_none());
    let generation = scheduler.jobs[&0].generation;
    memory::save(&path, 0, "abcdefgh", &json!({"secret":9}), generation);
    assert_eq!(memory::load(&path, 0, "abcdefgh")["secret"], 9);
    let export = edit(&mut state, Edit::Export("abcdefgh".into()), &path).unwrap();
    assert!(
        !export.to_string().contains("secret") && !export.to_string().contains("example.invalid")
    );
    edit(&mut state, Edit::Reset("abcdefgh".into()), &path).unwrap();
    assert!(state.lua_cards.is_empty());
    assert_ne!(state.preferences.lua_widgets[&0].revision, "abcdefgh");
    assert_eq!(memory::load(&path, 0, "abcdefgh"), json!({}));
    assert!(edit(&mut state, Edit::Reset("abcdefgh".into()), &path).is_err());
    scheduler.tick(&mut state, now, false, false);
    assert!(scheduler.jobs[&0].input.is_none());
    memory::deactivate(&path, 0);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn weather_rename_rerenders_mirror_and_fixed_url_without_refetching_cache() {
    let path = std::env::temp_dir().join(format!("luma-weather-sched-{}.json", std::process::id()));
    let vienna = crate::weather::Location {
        name: "Vienna".into(),
        region: "Vienna".into(),
        country: "Austria".into(),
        latitude: 48.2085,
        longitude: 16.3721,
        id: Some(2761369),
    };
    let wien = crate::weather::Location {
        name: "Wien".into(),
        region: "Wien".into(),
        country: "Österreich".into(),
        ..vienna.clone()
    };
    let berlin = crate::weather::Location {
        name: "Berlin".into(),
        region: "Berlin".into(),
        country: "Germany".into(),
        latitude: 52.52437,
        longitude: 13.41053,
        id: Some(2950159),
    };
    let mut state = State::new(Preferences {
        language: crate::i18n::Language::En,
        show_weather: false,
        weather_location: Some(vienna),
        ..Default::default()
    });
    let code = r#"return {name="Card", provider="weather", size={1,1},
        render=function(ctx)
            return ui.card {ui.text(ctx.data.location .. ", " .. ctx.data.country), ui.text(ctx.data.formatted)}
        end}"#;
    let mut mirror = script(code);
    mirror.source.mirror = true;
    mirror.source.url = "https://weather.example.org/v1/forecast".into();
    let mut fixed = script(code);
    fixed.revision = "hgfedcba".into();
    fixed.source.mirror = false;
    fixed.source.url =
        "https://weather.example.org/v1/forecast?latitude=48.2085&longitude=16.3721".into();
    state.preferences.lua_widgets.insert(0, mirror);
    state.preferences.lua_widgets.insert(1, fixed);

    let mut scheduler = Scheduler::new(&path);
    let now = OffsetDateTime::UNIX_EPOCH;
    let future = Instant::now() + Duration::from_secs(300);
    let cached_feed = json!({"current":{"temperature_2m":14.2,"weather_code":2,"is_day":1}});
    for (id, rev) in [(0, "abcdefgh"), (1, "hgfedcba")] {
        let mut job = Job::new(&path, id, rev, future);
        job.cache.primary = Some(cached_feed.clone());
        job.cache.readings.insert(
            Slot::Primary,
            Reading {
                next: future,
                updated: Some(100),
                stale: false,
            },
        );
        scheduler.jobs.insert(id, job);
    }

    let wait_for = |scheduler: &mut Scheduler, state: &mut State, expected: &str| {
        for _ in 0..200 {
            scheduler.tick(state, now, true, false);
            let done = [0, 1].iter().all(|id| {
                state.lua_cards.get(id).is_some_and(|c| {
                    !c.refreshing && c.rows.first() == Some(&Line::Text(expected.into()))
                })
            });
            if done {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out waiting for cards to render {expected:?}");
    };

    wait_for(&mut scheduler, &mut state, "Vienna, Austria");
    for id in [0, 1] {
        assert_eq!(state.lua_cards[&id].rows[1], Line::Text("14°C".into()));
        assert!(!state.lua_cards[&id].failed);
        assert_eq!(
            scheduler.jobs[&id].cache.readings[&Slot::Primary].updated,
            Some(100)
        );
        assert!(!scheduler.jobs[&id].cache.stale());
    }

    // Rename saved place: both mirror and fixed-URL weather widgets rerender immediately
    // without refetching or invalidating their cached feed.
    assert!(state.rename_location(crate::model::HomeWidget::Weather, wien));
    wait_for(&mut scheduler, &mut state, "Wien, Österreich");
    for id in [0, 1] {
        assert_eq!(state.lua_cards[&id].rows[1], Line::Text("14°C".into()));
        assert!(!state.lua_cards[&id].failed);
        assert_eq!(
            scheduler.jobs[&id].cache.readings[&Slot::Primary].updated,
            Some(100),
            "renaming must not refetch cached feed"
        );
        assert!(!scheduler.jobs[&id].cache.stale());
    }

    // Changing coordinates invalidates the mirror's cache as before.
    state.preferences.weather_location = Some(berlin);
    scheduler.tick(&mut state, now, false, false);
    assert!(scheduler.jobs[&0].cache.primary.is_none());
    memory::deactivate(&path, 0);
    memory::deactivate(&path, 1);
}
