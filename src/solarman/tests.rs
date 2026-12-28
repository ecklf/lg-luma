use super::*;
use crate::{model::Preferences, storage, widgets::Scheduler};
use serde_json::json;
use std::fs;

fn setup() -> State {
    let mut state = State::new(Preferences::default());
    let mut widget = widgets::solar_template().unwrap();
    widget.enabled = true;
    state.preferences.lua_widgets.insert(0, widget);
    state.open(2);
    state.subpage = Some(Subpage::Lua(0));
    state.focus = Target::SolarAccount(0);
    state.activate();
    state
}

fn submit(state: &mut State) {
    for (field, value) in Field::ALL.into_iter().zip([
        "plant@example.org",
        "My pass! ",
        "example-id",
        "example-secret",
    ]) {
        state.solar.set(field, value.into());
    }
    state.focus = Target::SolarSignIn;
    state.activate();
    let Some(Job::Login(credentials)) = state.solar.queued.take() else {
        panic!()
    };
    assert_eq!(credentials.password, "My pass! ");
    assert_eq!(credentials.email, "plant@example.org");
    assert_eq!(credentials.app_id, "example-id");
    assert_eq!(credentials.app_secret, "example-secret");
    assert!(Field::ALL.iter().all(|&f| state.solar.field(f).is_empty()));
}

#[test]
fn cancellation_and_rejected_login_never_write_or_connect() {
    let mut state = setup();
    state.solar.sign_in();
    assert_eq!(state.solar.error, Some("solarInvalid"));
    assert!(!state.solar.busy());
    submit(&mut state);
    state.solar_reply(Reply::Login(Err(Error::NoPlants)));
    assert_eq!(state.solar.error, Some("solarNoPlants"));
    assert!(state.solar_editable());
    submit(&mut state);
    state.back();
    state.activate(); // A fresh form must not inherit the previous login.
    let now = OffsetDateTime::now_utc();
    state.solar_reply(Reply::Login(Ok((
        api::test_session(now),
        vec!["First".into()],
    ))));
    assert!(state.solar_editable());
    submit(&mut state);
    state.solar_reply(Reply::Login(Ok((
        api::test_session(now),
        vec!["Only".into()],
    ))));
    assert!(matches!(state.solar.queued, Some(Job::Save(_))));
}

#[cfg(unix)]
#[test]
fn plant_choice_saves_a_private_session_and_disconnect_removes_it() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = std::env::temp_dir().join(format!(
        "luma-solar-{}",
        crate::companion::random_token().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("preferences.solarman.json");
    let now = OffsetDateTime::now_utc();
    let mut state = setup();
    submit(&mut state);
    state.solar_reply(Reply::Login(Ok((
        api::test_session(now),
        vec!["My plant".into(), "Cabin".into()],
    ))));
    assert_eq!(state.focus, Target::SolarPlant(0));
    assert!(state.web_private() && !state.solar.busy());
    state.solar.select(99);
    assert!(!state.solar.busy());
    state.focus = Target::SolarPlant(1);
    state.activate();
    let reply = state.solar.queued.take().unwrap().run(&path, now).unwrap();
    state.solar_reply(reply);
    assert_eq!(state.subpage, Some(Subpage::Lua(0)));
    assert_eq!(state.focus, Target::SolarAccount(0));
    assert!(state.solar.connected && state.solar.plants().is_empty());
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let bytes = fs::read_to_string(&path).unwrap();
    let stored: Value = serde_json::from_str(&bytes).unwrap();
    assert_eq!(stored["session"]["station"], 20);
    for secret in [
        "plant@example.org",
        "My pass!",
        "example-secret",
        "example-id",
        "Cabin",
    ] {
        assert!(!bytes.contains(secret));
    }
    assert!(
        !serde_json::to_string(&state.preferences)
            .unwrap()
            .contains("sample-token")
    );
    let link = dir.join("link");
    symlink(&path, &link).unwrap();
    assert!(load::<Saved>(&link).is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(load::<Saved>(&path).is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(matches!(Job::Restore.run(&path, now), Ok(Reply::Connected)));
    assert!(matches!(
        Job::Restore.run(&path, now + time::Duration::days(1)),
        Ok(Reply::Data(Err(Error::Auth)))
    ));
    assert!(!fs::read_to_string(&path).unwrap().contains("sample-token"));
    assert!(matches!(
        Job::Restore.run(&path, now),
        Ok(Reply::Data(Err(Error::Auth)))
    ));
    state.activate();
    assert_eq!(state.focus, Target::SolarDisconnect);
    state.activate();
    let reply = state.solar.queued.take().unwrap().run(&path, now).unwrap();
    state.solar_reply(reply);
    assert!(!path.exists() && !state.solar.connected);
    assert!(matches!(state.solar.snapshot, Snapshot::Demo));
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn readings_are_stored_apart_from_the_session_and_are_disposable() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!(
        "luma-solar-{}",
        crate::companion::random_token().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("preferences.solarman.json");
    let readings = dir.join("preferences.solarman.cache.json");
    let now = OffsetDateTime::now_utc();
    // Test clients have no server, so each poll fails after preparing the cache.
    let poll = || {
        let reply = Job::Refresh.run(&path, now);
        assert!(matches!(reply, Ok(Reply::Data(Err(Error::Network)))));
    };
    let sign_in = || {
        let reply = Job::Save(api::test_session(now)).run(&path, now);
        assert!(matches!(reply, Ok(Reply::Connected)));
        assert!(!readings.exists());
    };

    sign_in();
    let session = fs::read(&path).unwrap();
    poll();
    assert_eq!(fs::read(&path).unwrap(), session);
    let cached = fs::read_to_string(&readings).unwrap();
    assert!(cached.contains("\"station\":10") && !cached.contains("sample-token"));
    let mode = fs::metadata(&readings).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    // Damaged readings are replaced without asking the owner to sign in again.
    fs::write(&readings, "{").unwrap();
    poll();
    assert_eq!(fs::read_to_string(&readings).unwrap(), cached);
    assert_eq!(fs::read(&path).unwrap(), session);

    // A new sign-in, an expired session and disconnecting each erase them.
    sign_in();
    poll();
    let later = now + time::Duration::days(1);
    assert!(matches!(
        Job::Refresh.run(&path, later),
        Ok(Reply::Data(Err(Error::Auth)))
    ));
    assert!(path.exists() && !readings.exists());
    sign_in();
    poll();
    assert!(matches!(
        Job::Forget.run(&path, now),
        Ok(Reply::Disconnected)
    ));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);

    // A readings file that cannot be removed must not keep the token.
    sign_in();
    fs::create_dir(&readings).unwrap();
    assert!(Job::Forget.run(&path, now).is_err());
    assert!(!path.exists());
    fs::remove_dir(&readings).unwrap();

    // Test builds kept both in one file. Keep the sign-in, refetch the readings.
    let mut combined: Value = serde_json::from_slice(&session).unwrap();
    combined["cache"] = serde_json::from_str(&cached).unwrap();
    storage::write_atomic(&path, combined.to_string().as_bytes()).unwrap();
    assert!(matches!(Job::Restore.run(&path, now), Ok(Reply::Connected)));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn provider_delivers_only_live_rows_and_invalidates_them_on_session_changes() {
    let mut state = setup();
    state.open(0);
    let path = std::env::temp_dir().join(format!(
        "solar-{}.json",
        crate::companion::random_token().unwrap()
    ));
    let mut scheduler = Scheduler::new(&path);
    let now = OffsetDateTime::now_utc();
    let mut refresh = |state: &mut State| {
        let start = Instant::now();
        loop {
            scheduler.tick(state, now, true, false);
            if state.lua_cards.get(&0).is_some_and(|c| !c.refreshing) {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    refresh(&mut state);
    assert_eq!(state.history_page(0).unwrap().data.title, "Solar · Demo");
    state.solar_reply(Reply::Connected);
    refresh(&mut state);
    assert!(state.history_page(0).is_none());
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../skills/luma-widget/examples/solar-history.json"
    ))
    .unwrap();
    sample["realTime"]["generationPower"] = json!(735);
    let mut plant = Plant {
        readings: sample,
        ..Default::default()
    };
    state.solar_reply(Reply::Data(Ok(plant.clone())));
    refresh(&mut state);
    let history = state.history_page(0).unwrap();
    assert_eq!(history.data.title, "Solar");
    assert_eq!(history.data.current, "735 W");
    state.focus = Target::LuaHistory(0, crate::state::HistoryControl::Period);
    state.activate();
    plant.readings["realTime"]["generationPower"] = Value::Null;
    state.solar_reply(Reply::Data(Ok(plant)));
    refresh(&mut state);
    assert!(state.history_page(0).unwrap().yearly);
    assert_eq!(state.history_page(0).unwrap().data.current, "–");
    for error in [Error::Network, Error::Auth] {
        state.solar_reply(Reply::Data(Err(error)));
        refresh(&mut state);
        assert!(state.history_page(0).is_none());
        assert!(!state.lua_cards[&0].failed);
        assert!(
            !serde_json::to_string(&state.lua_cards[&0].rows)
                .unwrap()
                .contains("Demo")
        );
    }
    assert_eq!(state.solar.error, Some("connectionExpired"));
    assert!(!state.solar.connected);
}

#[test]
fn browsing_requests_only_missing_periods_and_keeps_the_live_poll_deadline() {
    use crate::state::HistoryControl::{Bar, Period as Toggle, Previous};
    let mut state = setup();
    state.open(0);
    state.solar_reply(Reply::Connected);
    state.solar.initialized = true;
    let deadline = Instant::now() + REFRESH;
    state.solar.next = Some(deadline);
    let mut plant = Plant {
        readings: serde_json::from_str(include_str!(
            "../../skills/luma-widget/examples/solar-history.json"
        ))
        .unwrap(),
        loaded: vec![Period::Year(2026), Period::Month(2026, 12)],
        ..Default::default()
    };
    plant.monthly.insert(2026, [Some(5.); 12]);
    state.solar_reply(Reply::Data(Ok(plant.clone())));
    let widget = &state.preferences.lua_widgets[&0];
    let (_, rows) = widgets::Snapshot::for_script(&state, &widget.manifest)
        .unwrap()
        .render_with_feeds(
            &widget.source,
            OffsetDateTime::now_utc(),
            None,
            &Value::Null,
        )
        .unwrap();
    state.lua_cards.insert(
        0,
        widgets::Card {
            revision: widget.revision.clone(),
            rows,
            ..Default::default()
        },
    );
    let activate = |state: &mut State, control| {
        state.focus = Target::LuaHistory(0, control);
        assert!(state.activate().is_empty());
    };
    assert_eq!(state.history_page(0).unwrap().anchor.total, Some(5.));
    activate(&mut state, Toggle);
    assert!(state.solar_detail(0).is_none());
    activate(&mut state, Previous);
    assert!(matches!(
        state.solar_detail(0),
        Some(Job::Detail(Period::Year(2025), Some(482.)))
    ));
    activate(&mut state, Bar(2));
    assert!(matches!(state.solar.browse, Some((0, _))));
    assert!(matches!(
        state.solar_detail(0),
        Some(Job::Detail(Period::Month(2025, 2), _))
    ));
    state.solar_reply(Reply::DetailFailed);
    assert_eq!(state.history_page(0).unwrap().anchor.month, 2);
    assert!(state.solar_detail(0).is_some());
    let now = OffsetDateTime::now_utc();
    let path = Path::new("unused");
    state.solar.browse = Some((0, Instant::now()));
    state.tick_solar(path, now, false, true);
    state.tick_solar(path, now, true, false);
    assert!(!state.solar.busy());
    state.preferences.lua_widgets.get_mut(&0).unwrap().enabled = false;
    assert!(state.solar_detail(0).is_none());
    state.preferences.lua_widgets.get_mut(&0).unwrap().enabled = true;
    plant.loaded.push(Period::Month(2025, 2));
    state.solar_reply(Reply::Data(Ok(plant)));
    state.tick_solar(path, now, true, true);
    assert!(state.solar.browse.is_none() && !state.solar.busy());
    assert_eq!(state.solar.next, Some(deadline));
}

#[test]
fn hidden_disabled_offline_or_not_due_never_start_a_refresh() {
    let mut state = setup();
    state.solar.initialized = true;
    state.solar_reply(Reply::Connected);
    let path = Path::new("unused");
    let now = OffsetDateTime::now_utc();
    state.tick_solar(path, now, true, true);
    state.open(0);
    state.tick_solar(path, now, false, true);
    state.tick_solar(path, now, true, false);
    state.preferences.lua_widgets.get_mut(&0).unwrap().enabled = false;
    state.tick_solar(path, now, true, true);
    assert!(!state.solar.busy() && state.solar.next.is_none());
    state.preferences.lua_widgets.get_mut(&0).unwrap().enabled = true;
    state.solar.next = Some(Instant::now() + REFRESH);
    state.tick_solar(path, now, true, true);
    assert!(!state.solar.busy());
}
