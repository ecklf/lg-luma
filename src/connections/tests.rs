use super::*;
use crate::{
    model::Preferences,
    widgets::{Edit, Scheduler, edit},
};
use luma_widget_runtime::Source;
use std::time::{Duration, Instant};
use time::OffsetDateTime;

const TOKEN: &str = "Test-only.token_1";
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
    restarted.sync_connections();
    let record = restarted.connections.ready(0).unwrap();
    assert_eq!(record.token, TOKEN);
    assert_eq!(record.server, "http://192.168.1.10:8989");
    assert_eq!(record.header.as_deref(), Some("X-Api-Key"));

    // Without private storage, as in captures, nothing is read from the TV.
    let mut capture = State::new(state.preferences.clone());
    capture.sync_connections();
    assert_eq!(capture.connections.status(0), Status::Missing);

    fs::set_permissions(fixture.secret(), fs::Permissions::from_mode(0o644)).unwrap();
    let mut exposed = fixture.state();
    exposed.preferences = state.preferences.clone();
    exposed.sync_connections();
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
    assert!(connected.contains("No reading yet") && !connected.contains(&setup));
    open(&mut state);
    state.activate();
    state.return_home();
    assert!(card(&mut state).contains(&setup));
}
