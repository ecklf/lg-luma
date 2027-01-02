use super::*;
use crate::{
    model::Preferences,
    widgets::{Edit, Scheduler, edit},
};
use luma_widget_runtime::{Line, Source};
use serde_json::json;
use std::time::{Duration, Instant};
use time::OffsetDateTime;

const TOKEN: &str = "Test-only.token_1";
const NOW: i64 = 1_800_000_000;
const SONARR: &str = include_str!("../../skills/luma-widget/examples/sonarr.lua");

struct Fixture {
    dir: PathBuf,
    path: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "luma-connection-{}",
            crate::companion::random_token().unwrap()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("preferences.json");
        fs::write(&path, "{}").unwrap();
        Self { dir, path }
    }

    fn secret(&self) -> PathBuf {
        self.dir.join("preferences.connection-0.json")
    }

    fn state(&self) -> State {
        let mut state = State::new(Preferences::default());
        state.connections.open(&self.path);
        state
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn installed(code: &str) -> Installed {
    let source = Source {
        code: code.into(),
        ..Default::default()
    };
    Installed {
        origin: None,
        manifest: source.inspect().unwrap(),
        source,
        revision: crate::companion::random_token().unwrap(),
        enabled: true,
        position: Default::default(),
    }
}

fn save(state: &mut State, path: &Path, code: &str, previous: Option<String>) {
    // The paired editor cannot save while the TV has this widget's settings open.
    state.return_home();
    let widget = Box::new(installed(code));
    edit(state, Edit::Save { previous, widget }, path).unwrap();
}

fn revision(state: &State) -> String {
    state.preferences.lua_widgets[&0].revision.clone()
}

fn open(state: &mut State) {
    state.open(2);
    state.subpage = Some(Subpage::Lua(0));
    state.focus = Target::Connection(0);
    state.activate();
    assert_eq!(state.subpage, Some(Subpage::Connection(0)));
}

fn type_into(state: &mut State, field: Field, text: &str) {
    state.focus = Target::ConnectionField(field);
    state.activate();
    state.text(text);
    state.finish_text_input();
}

fn connect(state: &mut State) {
    open(state);
    type_into(state, Field::Server, "192.168.1.10:8989");
    type_into(state, Field::Token, TOKEN);
    state.focus = Target::ConnectionConnect;
    state.activate();
    assert_eq!(state.connections.error, None);
    assert_eq!(state.subpage, Some(Subpage::Lua(0)));
    assert_eq!(state.focus, Target::Connection(0));
}

#[test]
fn a_session_left_by_a_test_build_is_erased() {
    let fixture = Fixture::new();
    let old = ["solarman.json", "solarman.cache.json"].map(|n| fixture.path.with_extension(n));
    for path in &old {
        fs::write(path, "{}").unwrap();
    }
    State::new(Preferences::default());
    assert!(old.iter().all(|path| path.exists()));
    fixture.state();
    assert!(old.iter().all(|path| !path.exists()) && fixture.path.exists());
}

#[test]
fn the_tv_form_is_private_and_validates_before_saving() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, SONARR, None);
    open(&mut state);
    assert!(state.web_private() && !state.web_key_to_tv("ok", true));
    assert_eq!(state.focus, Target::ConnectionField(Field::Server));
    for (server, token) in [
        ("", TOKEN),
        ("sonarr.local:8989", TOKEN),
        ("8.8.8.8", TOKEN),
        ("192.168.1.10/api", TOKEN),
        ("192.168.1.10", ""),
        ("192.168.1.10", "two words"),
    ] {
        state.connections.set_field(Field::Server, server);
        state.connections.set_field(Field::Token, token);
        state.focus = Target::ConnectionConnect;
        state.activate();
        assert_eq!(state.connections.error, Some("connectionInvalid"));
        assert!(!fixture.secret().exists());
    }
    state.focus = Target::ConnectionField(Field::Token);
    state.activate();
    assert_eq!(state.keyboard_key(0), "a");
    state.focus = Target::Key(38);
    state.activate();
    assert_eq!(state.keyboard_key(0), "A");
    state.text(TOKEN);
    assert!(state.editing_display().starts_with('•'));
    state.finish_text_input();
    // Leaving the screen forgets what was typed.
    state.back();
    assert_eq!(state.focus, Target::Connection(0));
    open(&mut state);
    assert_eq!(state.connections.field(Field::Token), "");
    assert_eq!(state.connections.status(0), Status::Missing);
}

#[cfg(unix)]
#[test]
fn a_token_is_owner_only_survives_restart_and_never_reaches_the_editor() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, SONARR, None);
    connect(&mut state);
    let mode = fs::metadata(fixture.secret()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(
        fs::read_to_string(fixture.secret())
            .unwrap()
            .contains(TOKEN)
    );
    let revision = revision(&state);
    let read = edit(&mut state, Edit::Read(revision.clone()), &fixture.path).unwrap();
    let export = edit(&mut state, Edit::Export(revision), &fixture.path).unwrap();
    let preferences = serde_json::to_string(&state.preferences).unwrap();
    for text in [read.to_string(), export.to_string(), preferences] {
        assert!(!text.contains(TOKEN) && !text.contains("192.168.1.10"));
    }

    let mut restarted = fixture.state();
    restarted.preferences = state.preferences.clone();
    restarted.sync_connections(NOW, false);
    let record = restarted.connections.ready(0).unwrap();
    assert_eq!(record.token, TOKEN);
    assert_eq!(record.server, "http://192.168.1.10:8989");
    assert_eq!(record.header.as_deref(), Some("X-Api-Key"));

    // Without private storage, as in captures, nothing is read from the TV.
    let mut capture = State::new(state.preferences.clone());
    capture.sync_connections(NOW, false);
    assert_eq!(capture.connections.status(0), Status::Missing);

    fs::set_permissions(fixture.secret(), fs::Permissions::from_mode(0o644)).unwrap();
    let mut exposed = fixture.state();
    exposed.preferences = state.preferences.clone();
    exposed.sync_connections(NOW, false);
    assert_eq!(exposed.connections.status(0), Status::Missing);
}

#[test]
fn a_changed_script_waits_for_the_tv_and_another_server_starts_over() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, SONARR, None);
    connect(&mut state);
    let first = state.connections.generation(0);

    // Changing a setting or size leaves the script, and so its approval, alone.
    let previous = Some(revision(&state));
    save(&mut state, &fixture.path, SONARR, previous);
    assert_eq!(state.connections.status(0), Status::Ready);

    let changed = SONARR.replace("pageSize = 2", "pageSize = 20");
    let previous = Some(revision(&state));
    save(&mut state, &fixture.path, &changed, previous);
    assert_eq!(state.connections.status(0), Status::Changed);
    assert!(state.connections.ready(0).is_none());
    assert!(state.connections.generation(0) > first);
    open(&mut state);
    assert_eq!(state.focus, Target::ConnectionAllow);
    assert!(!state.connection_editable());
    state.activate();
    assert_eq!(state.connections.status(0), Status::Ready);
    assert_eq!(state.connections.ready(0).unwrap().token, TOKEN);

    for code in [
        changed.replace("X-Api-Key", "X-Other-Key"),
        changed.replace("server = \"lan\"", "server = \"https://api.example.org\""),
    ] {
        if state.connections.status(0) == Status::Missing {
            let previous = Some(revision(&state));
            save(&mut state, &fixture.path, &changed, previous);
            connect(&mut state);
        }
        assert!(fixture.secret().exists());
        let previous = Some(revision(&state));
        save(&mut state, &fixture.path, &code, previous);
        assert_eq!(state.connections.status(0), Status::Missing);
        assert!(!fixture.secret().exists());
    }
    // This script names its own server, so the owner only types a token.
    assert_eq!(state.connection_fields(0), [Field::Token]);
}

#[test]
fn disconnecting_or_deleting_erases_the_token_before_the_slot_is_reused() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, SONARR, None);
    connect(&mut state);
    open(&mut state);
    assert_eq!(state.focus, Target::ConnectionDisconnect);
    state.activate();
    assert!(!fixture.secret().exists());
    assert_eq!(state.connections.status(0), Status::Missing);
    assert_eq!(state.focus, Target::ConnectionField(Field::Server));
    state.back();
    connect(&mut state);
    state.return_home();
    let revision = revision(&state);
    edit(&mut state, Edit::Delete(revision), &fixture.path).unwrap();
    assert!(!fixture.secret().exists());
    save(&mut state, &fixture.path, SONARR, None);
    assert_eq!(state.connections.status(0), Status::Missing);
}

#[test]
fn disconnecting_erases_saved_state_but_a_capture_never_does() {
    let fixture = Fixture::new();
    let saved = fixture.dir.join("preferences.widget-0.json");
    let mut state = fixture.state();
    save(&mut state, &fixture.path, SONARR, None);
    connect(&mut state);
    let now = OffsetDateTime::now_utc();
    // Hidden, so neither run renders or sends anything.
    Scheduler::new(&fixture.path).tick(&mut state, now, false, true);
    fs::write(&saved, "{}").unwrap();

    let mut capture = State::new(state.preferences.clone());
    Scheduler::new(&fixture.path).tick(&mut capture, now, false, false);
    assert_eq!(capture.connections.status(0), Status::Missing);
    assert!(saved.exists() && fixture.secret().exists());

    let mut scheduler = Scheduler::new(&fixture.path);
    scheduler.tick(&mut state, now, false, true);
    assert!(saved.exists());
    open(&mut state);
    state.activate();
    scheduler.tick(&mut state, now, false, true);
    assert!(!saved.exists() && !fixture.secret().exists());
}

#[test]
fn cards_ask_for_a_connection_and_drop_readings_when_it_changes() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, SONARR, None);
    state.open(0);
    let mut scheduler = Scheduler::new(&fixture.path);
    let mut card = |state: &mut State| {
        let start = Instant::now();
        loop {
            // No network: a connected card can only report missing readings.
            scheduler.tick(state, OffsetDateTime::now_utc(), true, false);
            if state.lua_cards.get(&0).is_some_and(|c| !c.refreshing) {
                return serde_json::to_string(&state.lua_cards[&0].rows).unwrap();
            }
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    let setup = state
        .preferences
        .language
        .t("configureInSettings")
        .to_owned();
    assert!(card(&mut state).contains(&setup));
    connect(&mut state);
    state.open(0);
    let connected = card(&mut state);
    let offline = state.preferences.language.t("connectionUnavailable");
    assert!(connected.contains(offline) && !connected.contains(&setup));
    open(&mut state);
    state.activate();
    state.return_home();
    assert!(card(&mut state).contains(&setup));
}

const PLANT: &str = r#"return {
    name="Plant", size={1,1},
    connection={
        server="https://api.example.org", token="bearer",
        login={
            fields={{key="email",type="email"},{key="pass",type="password"},{key="app",label="App ID"}},
            request={path="/token", body={e="{email}",p="{pass}",a="{app}"}},
            token="token", expires="expires",
            accounts={request={path="/plants"}, list="plants", id="id", name="name"}
        }
    },
    requests={now={path="/now", query={plant="{account}"}}},
    render=function(ctx)
        return ui.card{ui.button{label="Switch", action={path="/switch", body={plant="{account}"}}}}
    end
}"#;

fn session(expires: Option<i64>) -> Session {
    Session {
        token: TOKEN.into(),
        expires,
        values: serde_json::from_value(json!({"user":42})).unwrap(),
    }
}

fn plants(count: u32) -> Vec<Choice> {
    (1..=count)
        .map(|id| Choice {
            id: id.into(),
            name: format!("Plant {id}"),
        })
        .collect()
}

fn fill_in(state: &mut State) {
    for (i, text) in ["owner@example.org", " My pass! ", "app-1"]
        .iter()
        .enumerate()
    {
        type_into(state, Field::Login(i), text);
    }
    state.focus = Target::ConnectionConnect;
    state.activate();
}

/// Stand in for the worker, whose exchange is tested in the widget runtime.
fn answer(state: &mut State, result: SignedIn) {
    let form = state.connections.form.as_mut().unwrap();
    assert!(std::mem::take(&mut form.queued));
    let (send, receive) = mpsc::sync_channel(1);
    form.pending = Some(receive);
    assert!(!state.connection_editable());
    send.send(result).unwrap();
    state.sync_connections(NOW, true);
}

#[test]
fn signing_in_offers_accounts_and_saves_only_the_session() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, PLANT, None);
    open(&mut state);
    assert!(state.web_private());
    let fields = [Field::Login(0), Field::Login(1), Field::Login(2)];
    assert_eq!(state.connection_fields(0), fields);
    let labels = fields.map(|f| state.connection_label(0, f));
    assert_eq!(labels, ["Email", "Password", "App ID"]);
    assert_eq!(
        fields.map(|f| state.connection_secret(f)),
        [false, true, false]
    );

    fill_in(&mut state);
    assert_eq!(state.connections.field(Field::Login(1)), " My pass! ");
    // A failed attempt keeps what was typed, so only the mistake needs fixing.
    answer(
        &mut state,
        Err(SignInError::Rejected(Some("auth invalid".into()))),
    );
    assert_eq!(state.connections.error, Some("connectionRejected"));
    assert_eq!(state.connections.reason.as_deref(), Some("auth invalid"));
    assert_eq!(state.focus, Target::ConnectionField(Field::Login(0)));
    assert_eq!(state.connections.field(Field::Login(2)), "app-1");
    assert!(!fixture.secret().exists());

    state.focus = Target::ConnectionConnect;
    state.activate();
    answer(&mut state, Ok((session(Some(NOW + 86400)), plants(2))));
    assert_eq!(state.focus, Target::ConnectionAccount(0));
    assert!(!fixture.secret().exists());
    state.focus = Target::ConnectionAccount(9);
    state.activate();
    assert_eq!(state.connections.choices().len(), 2);
    state.focus = Target::ConnectionAccount(1);
    state.activate();
    assert_eq!(state.subpage, Some(Subpage::Lua(0)));
    assert_eq!(state.connections.status(0), Status::Ready);
    let saved = fs::read_to_string(fixture.secret()).unwrap();
    for typed in ["owner@example.org", "My pass!", "app-1", "Plant 2"] {
        assert!(!saved.contains(typed), "{typed}");
    }
    let record = state.connections.ready(0).unwrap();
    assert_eq!(json!(record.values), json!({"account":2,"user":42}));
}

#[test]
fn leaving_the_screen_or_a_capture_never_signs_in() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, PLANT, None);
    open(&mut state);
    fill_in(&mut state);
    // Scripted captures have no network and must not send what was typed.
    state.sync_connections(NOW, false);
    assert_eq!(state.connections.error, Some("connectionUnavailable"));
    assert!(!state.connections.busy());
    state.focus = Target::ConnectionConnect;
    state.activate();
    let form = state.connections.form.as_mut().unwrap();
    form.queued = false;
    let (send, receive) = mpsc::sync_channel(1);
    form.pending = Some(receive);
    state.back();
    assert!(send.send(Ok((session(None), plants(1)))).is_err());
    state.sync_connections(NOW, true);
    assert_eq!(state.connections.status(0), Status::Missing);
    open(&mut state);
    assert_eq!(state.connections.field(Field::Login(1)), "");
}

fn sign_in(state: &mut State, expires: Option<i64>) {
    open(state);
    fill_in(state);
    answer(state, Ok((session(expires), plants(1))));
    assert_eq!(state.connections.status(0), Status::Ready);
}

#[test]
fn an_ended_session_is_forgotten_and_still_explained_after_a_restart() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, PLANT, None);
    sign_in(&mut state, Some(NOW + 3600));
    state.return_home();
    state.sync_connections(NOW + 3000, true);
    assert_eq!(state.connections.status(0), Status::Ready);
    state.sync_connections(NOW + 3540, true);
    assert_eq!(state.connections.status(0), Status::Expired);
    assert!(state.connections.ready(0).is_none());
    assert!(
        !fs::read_to_string(fixture.secret())
            .unwrap()
            .contains(TOKEN)
    );

    let mut restarted = fixture.state();
    restarted.preferences = state.preferences.clone();
    restarted.sync_connections(NOW, true);
    assert_eq!(restarted.connections.status(0), Status::Expired);
    open(&mut restarted);
    assert_eq!(restarted.focus, Target::ConnectionField(Field::Login(0)));
    restarted.back();
    sign_in(&mut restarted, None);
    // Without a stated end, only the server can end it.
    restarted.sync_connections(i64::MAX - 60, true);
    assert_eq!(restarted.connections.status(0), Status::Ready);
    restarted.connections.expire(0);
    assert_eq!(restarted.connections.status(0), Status::Expired);
}

/// What a card without readings tells the viewer, line by line.
fn words(rows: &[Line]) -> Vec<String> {
    let text = |line: &Line| match line {
        Line::Row(row) => row.items[0].value.clone(),
        other => panic!("{other:?}"),
    };
    rows.iter().map(text).collect()
}

#[test]
fn cards_say_why_they_have_no_readings_and_actions_need_the_connection() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, PLANT, None);
    state.open(0);
    let mut scheduler = Scheduler::new(&fixture.path);
    let now = OffsetDateTime::from_unix_timestamp(NOW).unwrap();
    let t = |state: &State, key: &str| state.preferences.language.t(key).to_owned();
    let mut card = |state: &mut State| {
        let start = Instant::now();
        loop {
            scheduler.tick(state, now, true, false);
            if state.lua_cards.get(&0).is_some_and(|c| !c.refreshing) {
                return words(&state.lua_cards[&0].rows);
            }
            // Never an empty card while the first request is on its way.
            assert!(state.connections.ready(0).is_none() || !state.lua_cards[&0].rows.is_empty());
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    let name = "Plant".to_owned();
    let setup = [name.clone(), t(&state, "configureInSettings")];
    assert_eq!(card(&mut state), setup);
    assert!(state.lua_cards[&0].actions.is_empty());
    sign_in(&mut state, None);
    state.return_home();
    let offline = [name, t(&state, "connectionUnavailable")];
    assert_eq!(card(&mut state), offline);
    // Nothing was read before, so this is no "last saved reading".
    assert!(!state.lua_cards[&0].failed);
    // Stand in for a card that had a reading.
    assert!(state.lua_cards[&0].actions.is_empty());
    let frame = state.preferences.lua_widgets[&0]
        .source
        .render_frame(&json!({}), &json!({}), &json!({}))
        .unwrap();
    assert!(format!("{:?}", frame.actions).contains("{account}"));
    let shown = state.lua_cards.get_mut(&0).unwrap();
    shown.rows = frame.rows;
    shown.actions = frame.actions;
    shown.failed = true;
    // The last request failed, so the button must not act on what it showed.
    assert!(!state.lua_selection(0, None).unwrap().actionable);
    let card_state = state.lua_cards.get_mut(&0).unwrap();
    card_state.failed = false;
    assert!(state.lua_selection(0, None).unwrap().actionable);
    assert!(widgets::action(&mut state, 0, "Switch").is_empty());
    let card_state = &state.lua_cards[&0];
    assert!(card_state.pending);
    assert!(matches!(
        card_state.request,
        Some(widgets::Invocation::Connected(_))
    ));
    state.connections.expire(0);
    let expired = state.preferences.language.t("connectionExpired").to_owned();
    assert_eq!(card(&mut state)[1], expired);
}

const BROKER: &str = r#"return {
    name="Lamp", size={1,1}, connection={server="lan", protocol="mqtt"},
    live={topics={lamp="home/lamp"}},
    render=function(ctx) return ui.card{ui.text(tostring(ctx.live.lamp))} end
}"#;

fn press_connect(state: &mut State) {
    state.focus = Target::ConnectionConnect;
    state.activate();
}

#[test]
fn a_broker_login_is_asked_for_saved_and_erased_on_the_tv() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, BROKER, None);
    open(&mut state);
    let fields = [Field::Server, Field::Username, Field::Token];
    assert_eq!(state.connection_fields(0), fields);
    let t = |state: &State, key: &str| state.preferences.language.t(key).to_owned();
    assert_eq!(
        state.connection_label(0, Field::Token),
        t(&state, "guestWifiPassword")
    );
    assert!(state.connection_secret(Field::Token) && !state.connection_secret(Field::Username));
    for (server, username, password) in [
        ("", "tv", "secret"),
        ("8.8.8.8", "tv", "secret"),
        // MQTT has no password without a name.
        ("192.168.1.10", "", "secret"),
        ("192.168.1.10", "tv", "a\nb"),
    ] {
        state.connections.set_field(Field::Server, server);
        state.connections.set_field(Field::Username, username);
        state.connections.set_field(Field::Token, password);
        press_connect(&mut state);
        assert_eq!(state.connections.error, Some("connectionRejected"));
        assert!(!fixture.secret().exists());
    }
    state.connections.set_field(Field::Username, "");
    type_into(&mut state, Field::Username, "tv");
    // Spaces belong to a password.
    state.connections.set_field(Field::Token, " my secret ");
    press_connect(&mut state);
    assert_eq!(state.connections.status(0), Status::Ready);
    assert_eq!(
        state.connections.server(0),
        Some("mqtt://192.168.1.10:1883")
    );
    let mut restarted = fixture.state();
    restarted.preferences.lua_widgets = state.preferences.lua_widgets.clone();
    restarted
        .connections
        .sync(&restarted.preferences.lua_widgets);
    let record = restarted.connections.ready(0).unwrap();
    let widget = &restarted.preferences.lua_widgets[&0];
    let access = record.access(widget.manifest.connection.as_ref().unwrap());
    assert_eq!((access.username, access.token), (Some("tv"), " my secret "));
    // Neither the preferences nor the paired editor ever see it.
    let shown = serde_json::to_string(&restarted.preferences).unwrap();
    assert!(!shown.contains("my secret") && !shown.contains("192.168.1.10"));
    // A refused login may be accepted again once the broker is back, so it is kept.
    restarted.connections.expire(0);
    assert_eq!(restarted.connections.status(0), Status::Ready);
    // The same script asking for a token instead starts over.
    let revision = revision(&restarted);
    save(&mut restarted, &fixture.path, SONARR, Some(revision));
    restarted
        .connections
        .sync(&restarted.preferences.lua_widgets);
    assert_eq!(restarted.connections.status(0), Status::Missing);
    assert!(!fixture.secret().exists());
}

#[test]
fn a_broker_without_a_login_is_connected_and_a_capture_never_opens_it() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, BROKER, None);
    open(&mut state);
    state
        .connections
        .set_field(Field::Server, "192.168.1.10:1884");
    press_connect(&mut state);
    // An empty password is not an ended session.
    assert_eq!(state.connections.status(0), Status::Ready);
    state.return_home();
    let mut scheduler = Scheduler::new(&fixture.path);
    let now = OffsetDateTime::from_unix_timestamp(NOW).unwrap();
    let start = Instant::now();
    loop {
        scheduler.tick(&mut state, now, true, false);
        let done = |card: &widgets::Card| !card.refreshing && card.expires.is_some();
        if state.lua_cards.get(&0).is_some_and(done) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(1));
    }
    let unavailable = state.preferences.language.t("connectionUnavailable");
    assert_eq!(words(&state.lua_cards[&0].rows), ["Lamp", unavailable]);
}

fn web(state: &mut State, command: serde_json::Value) -> Result<serde_json::Value, &'static str> {
    let mut command = command;
    if command.get("revision").is_none() {
        command["revision"] = revision(state).into();
    }
    state.web_connection(serde_json::from_value(command).unwrap())
}

#[test]
fn a_paired_page_connects_and_never_gets_the_token_back() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, SONARR, None);
    let first = web(&mut state, json!({"action":"read"})).unwrap();
    assert_eq!(first["status"], "missing");
    let keys: Vec<_> = first["fields"].as_array().unwrap().iter().collect();
    assert_eq!(
        (&keys[0]["key"], &keys[0]["type"]),
        (&json!("server"), &json!("text"))
    );
    assert_eq!(
        (&keys[1]["key"], &keys[1]["type"]),
        (&json!("token"), &json!("password"))
    );
    // The page says that the way to the TV is not encrypted.
    let warning = state.preferences.language.t("connectionWebInfo").to_owned();
    assert!(first["note"].as_str().unwrap().ends_with(&warning));
    for (server, token) in [
        ("8.8.8.8", TOKEN),
        ("192.168.1.10", "two words"),
        ("", TOKEN),
    ] {
        let fields = json!({"server":server,"token":token});
        let reply = web(&mut state, json!({"action":"connect","fields":fields})).unwrap();
        assert_eq!(reply["status"], "missing");
        assert!(reply["error"].is_string() && !reply.to_string().contains(token));
        assert!(!fixture.secret().exists());
    }
    for fields in [json!({"password":"x"}), json!({"token":"x".repeat(2049)})] {
        assert!(web(&mut state, json!({"action":"connect","fields":fields})).is_err());
    }
    let fields = json!({"server":"192.168.1.10:8989","token":TOKEN});
    let reply = web(&mut state, json!({"action":"connect","fields":fields})).unwrap();
    assert_eq!(reply["status"], "ready");
    assert_eq!(reply["server"], "http://192.168.1.10:8989");
    assert!(state.connections.ready(0).is_some() && fixture.secret().exists());
    assert!(!reply.to_string().contains(TOKEN));
    let read = web(&mut state, json!({"action":"read"})).unwrap();
    assert!(!read.to_string().contains(TOKEN) && read["error"].is_null());
    // Connected means connected: nobody replaces the token without disconnecting first.
    assert!(web(&mut state, json!({"action":"connect","fields":fields})).is_err());
    assert!(web(&mut state, json!({"action":"read","revision":"unknown"})).is_err());
    let gone = web(&mut state, json!({"action":"disconnect"})).unwrap();
    assert_eq!(gone["status"], "missing");
    assert!(!fixture.secret().exists() && state.connections.ready(0).is_none());
}

#[test]
fn a_paired_page_cannot_lend_a_saved_token_to_another_script() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, SONARR, None);
    let fields = json!({"server":"192.168.1.10:8989","token":TOKEN});
    web(&mut state, json!({"action":"connect","fields":fields})).unwrap();
    let old = revision(&state);
    let changed = SONARR.replace("refresh = ", "refresh = 1 * ");
    assert_ne!(changed, SONARR);
    save(&mut state, &fixture.path, &changed, Some(old.clone()));
    let reply = web(&mut state, json!({"action":"read"})).unwrap();
    assert_eq!(reply["status"], "changed");
    let note = reply["note"].as_str().unwrap();
    assert!(note.contains("Settings → Widgets → ") && !note.contains("{path}"));
    assert!(state.connections.ready(0).is_none());
    // There is no such action, and what was opened for the old script is refused.
    let allow = json!({"action":"allow","revision":revision(&state)});
    assert!(serde_json::from_value::<WebConnection>(allow).is_err());
    let stale = json!({"action":"connect","fields":fields,"revision":old});
    assert!(web(&mut state, stale).is_err());
    // Whoever knows the token can enter it again. The saved address stays.
    let fields = json!({"token":TOKEN});
    let reply = web(&mut state, json!({"action":"connect","fields":fields})).unwrap();
    assert_eq!(reply["status"], "ready");
    assert_eq!(reply["server"], "http://192.168.1.10:8989");
}

/// Stand in for the worker that asks the service.
fn web_answer(state: &mut State, result: SignedIn) -> serde_json::Value {
    let form = state.connections.form.as_mut().unwrap();
    let (send, receive) = mpsc::sync_channel(1);
    form.queued = false;
    form.pending = Some(receive);
    send.send(result).ok().unwrap();
    assert_eq!(web(state, json!({"action":"read"})).unwrap()["busy"], true);
    state.sync_connections(NOW, true);
    web(state, json!({"action":"read"})).unwrap()
}

#[test]
fn a_paired_page_signs_in_and_picks_an_account() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, PLANT, None);
    let details = json!({"0":"me@example.org","1":"secret pass","2":"app"});
    let sign_in = json!({"action":"connect","fields":details});
    let reply = web(&mut state, sign_in.clone()).unwrap();
    let types: Vec<_> = reply["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field["type"].as_str().unwrap())
        .collect();
    assert_eq!(types, ["email", "password", "text"]);
    assert!(reply["busy"] == true && !reply.to_string().contains("secret pass"));
    assert_eq!(web(&mut state, sign_in.clone()), Err("Busy"));
    let reason = SignInError::Rejected(Some("Wrong password".into()));
    let reply = web_answer(&mut state, Err(reason));
    assert!(
        reply["error"]
            .as_str()
            .unwrap()
            .ends_with("(Wrong password)")
    );
    // What was typed is gone from memory after a failure too.
    let form = state.connections.form.as_ref().unwrap();
    assert!(form.login.is_empty() && form.token.is_empty());
    web(&mut state, sign_in.clone()).unwrap();
    let reply = web_answer(&mut state, Ok((session(None), plants(2))));
    assert_eq!(reply["choices"].as_array().unwrap().len(), 2);
    assert!(!reply.to_string().contains(TOKEN) && !fixture.secret().exists());
    assert!(web(&mut state, json!({"action":"choose","index":9})).is_ok());
    assert!(!fixture.secret().exists());
    let reply = web(&mut state, json!({"action":"choose","index":1})).unwrap();
    assert_eq!(reply["status"], "ready");
    let saved = fs::read_to_string(fixture.secret()).unwrap();
    assert!(saved.contains(TOKEN) && !saved.contains("secret pass"));
}

#[test]
fn a_page_that_left_or_a_new_script_ends_its_sign_in() {
    let fixture = Fixture::new();
    let mut state = fixture.state();
    save(&mut state, &fixture.path, PLANT, None);
    let details = json!({"0":"me@example.org","1":"secret pass","2":"app"});
    let sign_in = json!({"action":"connect","fields":details});
    web(&mut state, sign_in.clone()).unwrap();
    web_answer(&mut state, Ok((session(None), plants(2))));
    let form = state.connections.form.as_mut().unwrap();
    form.web = Instant::now().checked_sub(WEB_FORM);
    assert!(form.web.is_some());
    state.sync_connections(NOW, true);
    assert!(state.connections.form.is_none());
    assert!(web(&mut state, json!({"action":"choose","index":0})).is_err());
    // A session must never end up with a script that arrived in the meantime.
    web(&mut state, sign_in.clone()).unwrap();
    let previous = Some(revision(&state));
    save(
        &mut state,
        &fixture.path,
        &PLANT.replace("Plant", "Other"),
        previous,
    );
    state.sync_connections(NOW, true);
    assert!(state.connections.form.is_none() && !fixture.secret().exists());
    // The TV's own form goes first, and a page cannot look at it.
    open(&mut state);
    assert_eq!(web(&mut state, json!({"action":"read"})), Err("Busy"));
    assert_eq!(web(&mut state, sign_in), Err("Busy"));
    state.return_home();
    state.sync_connections(NOW, true);
    assert!(web(&mut state, json!({"action":"read"})).is_ok());
}
