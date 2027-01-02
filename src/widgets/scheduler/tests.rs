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
        "return {name='Lamp',size={1,1},render=function(ctx) return ui.card{ui.button{label='Light',id='light',action='on'}} end}",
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
fn opted_in_inventory_widgets_refresh_when_inputs_or_apps_arrive() {
    let path = std::env::temp_dir().join(format!(
        "luma-schedule-inventory-{}.json",
        std::process::id()
    ));
    let mut state = State::new(Preferences::default());
    let mut inputs_widget = script(
        "return {name='Inputs',provider='inputs',size={1,1},render=function(ctx) local n = ctx.data and ctx.data.inputs and #ctx.data.inputs or 0 return ui.card{ui.text('inputs:' .. n)} end}",
    );
    inputs_widget.source.inventory = true;
    let mut apps_widget = script(
        "return {name='Apps',provider='apps',size={1,1},render=function(ctx) local n = ctx.data and ctx.data.apps and #ctx.data.apps or 0 return ui.card{ui.text('apps:' .. n)} end}",
    );
    apps_widget.source.inventory = true;
    edit(
        &mut state,
        Edit::Save {
            previous: None,
            widget: Box::new(inputs_widget),
        },
        &path,
    )
    .unwrap();
    edit(
        &mut state,
        Edit::Save {
            previous: None,
            widget: Box::new(apps_widget),
        },
        &path,
    )
    .unwrap();

    let mut scheduler = Scheduler::new(&path);
    let now = OffsetDateTime::UNIX_EPOCH;
    let wait_for = |scheduler: &mut Scheduler, state: &mut State, id: u32, expected: &str| {
        for _ in 0..200 {
            scheduler.tick(state, now, true, false);
            if state.lua_cards.get(&id).is_some_and(|card| {
                card.rows == vec![Line::Text(expected.into())] && !card.refreshing
            }) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!(
            "widget {id} did not reach {expected:?}, got {:?}",
            state.lua_cards.get(&id).map(|c| &c.rows)
        );
    };

    // Initial tick runs before apps/inputs arrive and caches empty results with a 300s timer.
    wait_for(&mut scheduler, &mut state, 0, "inputs:0");
    wait_for(&mut scheduler, &mut state, 1, "apps:0");

    // Apps arrive first: the opted-in Apps widget must refresh immediately without waiting 300s.
    state.set_apps(vec![App::new("youtube.leanback.v4", "YouTube")]);
    wait_for(&mut scheduler, &mut state, 1, "apps:1");
    assert_eq!(
        state.lua_cards[&0].rows,
        vec![Line::Text("inputs:0".into())]
    );

    // Inputs arrive later: the opted-in Inputs widget must refresh immediately without waiting 300s.
    state.set_inputs(vec![Input {
        id: "com.webos.app.hdmi1".into(),
        title: "HDMI 1".into(),
        port: "HDMI 1".into(),
        connected: Some(true),
        signal: Some(true),
    }]);
    wait_for(&mut scheduler, &mut state, 0, "inputs:1");

    // Unchanged inventory on subsequent ticks must not re-spawn workers.
    assert!(!scheduler.tick(&mut state, now, true, false));
    assert!(scheduler.jobs[&0].result.is_none());
    assert!(scheduler.jobs[&1].result.is_none());

    memory::deactivate(&path, 0);
    memory::deactivate(&path, 1);
    let _ = std::fs::remove_file(path);
}

fn plan(fields: &str) -> BTreeMap<String, luma_widget_runtime::Request> {
    let code = format!(
        "return {{name='A',size={{1,1}},connection={{server='lan',token='bearer'}},
        requests={{{fields}}},render=function() end}}"
    );
    let source = Source {
        code,
        ..Default::default()
    };
    source.plan(&Value::Null, &Value::Null).unwrap().requests
}

fn reply(value: i64) -> Result<Response, Failure> {
    Ok(Response::Json(json!(value)))
}

#[test]
fn connected_requests_tell_a_lost_token_from_a_forbidden_or_missing_reply() {
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    let both = plan("list={path='/list'},poster={path='/poster',image=true}");
    let mut cache = FeedCache::default();
    let fresh = cache.refresh_connected(&both, 300, start, 10, |request| {
        if request.image {
            Err(Failure::Denied)
        } else {
            reply(1)
        }
    });
    assert!(fresh && !cache.denied && cache.stale());
    assert_eq!(cache.named["list"], 1);
    // The list worked before, so its refusal counts even while other replies are kept.
    let kept = plan("list={path='/list'},year={path='/year',refresh=86400}");
    cache.refresh_connected(&kept, 300, at(1), 11, |_| reply(2));
    let fresh = cache.refresh_connected(&kept, 300, at(301), 311, |_| Err(Failure::Denied));
    assert!(!fresh && cache.denied);
    cache.refresh_connected(&kept, 300, at(601), 611, |_| reply(3));
    assert!(!cache.denied);

    // One wait for an unreachable server, not one per request.
    let mut calls = 0;
    let mut offline = FeedCache::default();
    offline.refresh_connected(&both, 300, start, 10, |_| {
        calls += 1;
        Err(Failure::Offline)
    });
    assert_eq!(calls, 1);
    assert!(offline.stale() && !offline.denied);
    assert_eq!(offline.failure, Some(Failure::Offline));
    // One reading is enough to show the script's own card.
    let two = plan("a={path='/a'},b={path='/b'}");
    let mut partial = FeedCache::default();
    partial.refresh_connected(&two, 300, start, 10, |request| {
        if request.identity().contains("/a") {
            Err("HTTP 404".into())
        } else {
            reply(1)
        }
    });
    assert!(partial.stale() && partial.failure.is_none());
}

#[test]
fn connected_replies_follow_the_request_not_its_name() {
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    let month = |m: u8| {
        plan(&format!(
            "month={{path='/m',query={{m={m}}},refresh=2592000}}"
        ))
    };
    let mut cache = FeedCache::default();
    cache.refresh_connected(&month(12), 300, start, 10, |_| reply(12));
    // The same name for another month never shows the old month's reading.
    cache.refresh_connected(&month(11), 300, at(1), 11, |_| Err("HTTP 500".into()));
    assert_eq!(cache.named, json!({}));
    assert_eq!(cache.failure, Some("HTTP 500".into()));
    assert_eq!(cache.next(at(9000)), at(301));
    cache.refresh_connected(&month(11), 300, at(301), 311, |_| reply(11));
    assert_eq!(cache.named, json!({"month":11}));
    // Coming back needs no request, and only what is on screen decides the next one.
    let fresh = cache.refresh_connected(&month(12), 300, at(400), 410, |_| panic!("refetched"));
    assert!(!fresh);
    assert_eq!(cache.named, json!({"month":12}));
    assert_eq!(cache.next(at(9_000_000)), at(2_592_000));
    // An activated row makes only the visible readings due.
    for reading in cache.readings.values_mut() {
        reading.next = at(500);
    }
    cache.refresh_connected(&month(12), 300, at(500), 510, |_| reply(13));
    assert_eq!(cache.named, json!({"month":13}));
    cache.refresh_connected(&month(11), 300, at(501), 511, |_| panic!("refetched"));

    // Old months are dropped before memory grows without bound.
    for year in 0..60 {
        let year = plan(&format!("y={{path='/y',query={{y={year}}}}}"));
        cache.refresh_connected(&year, 300, at(600 + 1), 610, |_| reply(1));
    }
    let mut refetched = false;
    cache.refresh_connected(&month(11), 300, at(700), 710, |_| {
        refetched = true;
        reply(11)
    });
    assert!(refetched);
}

#[test]
fn a_live_failure_explains_an_empty_card_but_not_one_with_readings() {
    let start = Instant::now();
    let requests = plan("a={path='/a'}");
    let fail = |failure: Failure| {
        let mut cache = FeedCache::default();
        cache.live.failure = Some(failure);
        cache
    };
    let none = BTreeMap::new();
    let mut cache = fail(Failure::Offline);
    cache.refresh_connected(&none, 300, start, 10, |_| panic!("nothing to fetch"));
    assert_eq!(cache.failure, Some(Failure::Offline));
    assert!(cache.stale() && !cache.denied);
    assert_eq!(cache.status()["live"], json!({"stale":true}));
    // Its own schedule decides about the next attempt.
    assert!(cache.next(start + Duration::from_secs(300)) == start + Duration::from_secs(300));
    let mut cache = fail(Failure::Denied);
    cache.refresh_connected(&none, 300, start, 10, |_| panic!("nothing to fetch"));
    assert!(cache.denied);
    // The same token still works for requests, so the card has something to show.
    let mut cache = fail(Failure::Denied);
    cache.refresh_connected(&requests, 300, start, 10, |_| reply(1));
    assert!(!cache.denied && cache.failure.is_none() && cache.stale());
}

#[test]
fn a_render_started_before_leaving_home_cannot_restore_a_snapshot() {
    let path = std::env::temp_dir().join(format!("luma-snapshot-{}.json", std::process::id()));
    let mut state = State::new(Preferences::default());
    let widget = script(include_str!(
        "../../../skills/luma-widget/examples/home-assistant-plan.lua"
    ));
    state.preferences.lua_widgets.insert(0, widget);
    let mut scheduler = Scheduler::new(&path);
    let now = OffsetDateTime::UNIX_EPOCH;
    scheduler.tick(&mut state, now, false, false);
    let job = scheduler.jobs.get_mut(&0).unwrap();
    let old = || {
        let mut cache = FeedCache::default();
        cache.live.reset = true;
        Outcome::Render(Box::new(cache), Some(vec![Line::Image("plan".into())]))
    };
    job.finish(old(), state.lua_cards.entry(0).or_default(), Instant::now());
    let (send, receive) = mpsc::sync_channel(1);
    job.result = Some(receive);
    scheduler.tick(&mut state, now, false, false);
    assert!(state.lua_cards[&0].rows.is_empty());
    send.send(old()).unwrap();
    scheduler.tick(&mut state, now, true, false);
    assert!(
        state
            .lua_cards
            .get(&0)
            .is_none_or(|card| !card.rows.contains(&Line::Image("plan".into())))
    );
}
