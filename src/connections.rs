//! Widget connections: one server and token per installed script, entered on this TV or a
//! paired page. No token appears in preferences, exports, replies to a page, previews or logs.
#[cfg(test)]
mod tests;
mod web;

pub use web::WebConnection;

use crate::{
    state::{State, Subpage, Target},
    storage,
    widgets::{self, Installed},
};
use luma_widget_runtime::{
    Access, Choice, Connection, LoginKind, Session, SignInError, Values, valid_token,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

const LIMIT: usize = 128 * 1024;
/// A page that went away must not leave a session waiting for its account forever.
const WEB_FORM: Duration = Duration::from_secs(5 * 60);

/// Read an owner-only file beside the preferences. `None` if there is none.
pub(crate) fn load<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, ()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(()),
        Ok(_) => {}
    }
    #[cfg(unix)]
    let owner = {
        use std::os::unix::fs::MetadataExt;
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::symlink_metadata(dir).map_err(|_| ())?.uid()
    };
    #[cfg(not(unix))]
    let owner = 0; // read_private fails closed without file permission checks.
    let bytes = widgets::read_private(path, LIMIT, Some(owner)).ok_or(())?;
    serde_json::from_slice(&bytes).map(Some).map_err(|_| ())
}

pub(crate) fn store(path: &Path, value: &impl Serialize) -> Result<(), ()> {
    let bytes = serde_json::to_vec(value).map_err(|_| ())?;
    if bytes.len() > LIMIT {
        return Err(());
    }
    storage::write_atomic(path, &bytes).map_err(|_| ())
}

pub(crate) fn remove(path: &Path) -> Result<(), ()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(()),
        _ => Ok(()),
    }
}

/// Fallback panel: use the existing 40 fixed key targets, with a case/symbol
/// switch in place of Clear. Preserve mixed-case secrets and punctuation.
#[derive(Default)]
pub(crate) struct Layers(usize);

impl Layers {
    pub fn key(&self, index: usize) -> &'static str {
        if index == 38 {
            return ["ABC", "#+=", "abc"][self.0];
        }
        let keys = match self.0 {
            0 => "abcdefghijklmnopqrstuvwxyz0123456789",
            1 => "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
            _ => r##"@._-+!#$%&*()[]{}<>?/\:;,=^~`'"|0123"##,
        };
        keys.get(index..=index).unwrap_or(crate::state::KEYS[index])
    }

    pub fn switch(&mut self) {
        self.0 = (self.0 + 1) % 3;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Field {
    Server,
    /// Only for an MQTT broker, whose password is the token.
    Username,
    Token,
    /// One of the details the script's login asks for.
    Login(usize),
}

/// Intentionally has no Debug, so the token cannot reach a log.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    server: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    header: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scheme: Option<String>,
    // Empty once a session is over. The rest survives a restart, so the card keeps
    // saying so instead of looking like it was never connected.
    token: String,
    // MQTT has no session to keep instead. Both are empty for a broker without a login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    username: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    login: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expires: Option<i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    values: Values,
    // SHA-256 of the script the owner allowed to use this token.
    script: String,
}

impl Record {
    fn new(connection: &Connection, server: String, token: String, script: String) -> Self {
        Self {
            server,
            header: connection.header.clone(),
            scheme: connection.scheme.clone(),
            token,
            username: connection.mqtt().then(String::new),
            login: connection.login.is_some(),
            expires: None,
            values: Values::new(),
            script,
        }
    }

    /// A token belongs to one server and is sent one way.
    fn fits(&self, connection: &Connection) -> bool {
        connection.accepts(&self.server)
            && self.header == connection.header
            && self.scheme == connection.scheme
            && self.login == connection.login.is_some()
            && self.username.is_some() == connection.mqtt()
    }

    pub fn access<'a>(&'a self, connection: &'a Connection) -> Access<'a> {
        Access {
            connection,
            server: &self.server,
            token: &self.token,
            username: self.username.as_deref(),
            values: &self.values,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Missing,
    /// A token exists, but the script changed since the owner allowed it.
    Changed,
    /// The session ended. The owner has to sign in again.
    Expired,
    Ready,
}

struct Entry {
    revision: String,
    record: Option<Arc<Record>>,
    status: Status,
    generation: u64,
}

#[derive(Default)]
struct Form {
    id: u32,
    // The script it was opened for. Nothing typed may end up with another one.
    revision: String,
    // When a paired page last asked about it. The TV's own form has none.
    web: Option<Instant>,
    server: String,
    username: String,
    token: String,
    login: BTreeMap<usize, String>,
    keyboard: Layers,
    queued: bool,
    pending: Option<mpsc::Receiver<SignedIn>>,
    // Signed in, but the owner still has to pick one of several accounts.
    choices: Option<(Session, Vec<Choice>)>,
}

type SignedIn = Result<(Session, Vec<Choice>), SignInError>;

enum Progress {
    Connected,
    Choose,
    Failed,
}

#[derive(Default)]
pub struct Connections {
    // Without a path, e.g. in captures and demos, connections last for the session only.
    path: Option<PathBuf>,
    entries: BTreeMap<u32, Entry>,
    generation: u64,
    form: Option<Form>,
    pub error: Option<&'static str>,
    /// The server's own words about a failed sign-in.
    pub reason: Option<String>,
}

pub(crate) fn digest(script: &str) -> String {
    use ring::digest::{SHA256, digest};
    digest(&SHA256, script.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Connections {
    pub fn open(&mut self, preferences: &Path) {
        // Test builds kept a SOLARMAN session here. Nothing reads it any more.
        for name in ["solarman.json", "solarman.cache.json"] {
            let _ = remove(&preferences.with_extension(name));
        }
        self.path = Some(preferences.into());
    }

    fn file(&self, id: u32) -> Option<PathBuf> {
        Some(
            self.path
                .as_ref()?
                .with_extension(format!("connection-{id}.json")),
        )
    }

    /// Follow installs, edits and removals. Cheap unless a widget's revision changed.
    pub fn sync(&mut self, widgets: &BTreeMap<u32, Installed>) {
        let gone: Vec<u32> = self
            .entries
            .keys()
            .copied()
            .filter(|id| {
                widgets
                    .get(id)
                    .is_none_or(|w| w.manifest.connection.is_none())
            })
            .collect();
        for id in gone {
            self.erase(id);
        }
        for (&id, widget) in widgets {
            let Some(connection) = &widget.manifest.connection else {
                continue;
            };
            let record = match self.entries.get(&id) {
                Some(entry) if entry.revision == widget.revision => continue,
                Some(entry) => entry.record.clone(),
                None => self
                    .file(id)
                    .and_then(|path| load(&path).ok().flatten())
                    .map(Arc::new),
            };
            // A script asking for another server or header starts over.
            if record.as_deref().is_some_and(|r| !r.fits(connection)) {
                self.erase(id);
                self.set(id, widget, None);
            } else {
                self.set(id, widget, record);
            }
        }
    }

    fn set(&mut self, id: u32, widget: &Installed, record: Option<Arc<Record>>) {
        self.generation += 1;
        let status = match &record {
            None => Status::Missing,
            Some(r) if r.token.is_empty() && r.username.is_none() => Status::Expired,
            Some(r) if r.script == digest(&widget.source.code) => Status::Ready,
            Some(_) => Status::Changed,
        };
        self.entries.insert(
            id,
            Entry {
                revision: widget.revision.clone(),
                record,
                status,
                generation: self.generation,
            },
        );
    }

    fn save(&mut self, id: u32, widget: &Installed, record: Record) -> bool {
        if self
            .file(id)
            .is_some_and(|path| store(&path, &record).is_err())
        {
            self.error = Some("connectionStorage");
            return false;
        }
        self.error = None;
        self.set(id, widget, Some(Arc::new(record)));
        true
    }

    pub(crate) fn erase(&mut self, id: u32) -> bool {
        let erased = self.file(id).is_none_or(|path| remove(&path).is_ok());
        self.entries.remove(&id);
        erased
    }

    /// Forget a session the server or the clock ended. Typed tokens have no end to know.
    pub fn expire(&mut self, id: u32) {
        let path = self.file(id);
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        let Some(record) = entry.record.as_deref().filter(|r| r.login) else {
            return;
        };
        let record = Record {
            token: String::new(),
            expires: None,
            values: Values::new(),
            ..record.clone()
        };
        // Never leave the old token behind because the marker could not be written.
        if let Some(path) = path
            && store(&path, &record).is_err()
        {
            let _ = remove(&path);
        }
        self.generation += 1;
        entry.record = Some(Arc::new(record));
        entry.status = Status::Expired;
        entry.generation = self.generation;
    }

    /// Leave enough time for a whole refresh before a session ends.
    fn expire_due(&mut self, now: i64) {
        let due: Vec<u32> = self
            .entries
            .iter()
            .filter(|(_, e)| e.status != Status::Expired)
            .filter(|(_, e)| {
                e.record
                    .as_ref()
                    .and_then(|r| r.expires)
                    .is_some_and(|end| end <= now + 60)
            })
            .map(|(&id, _)| id)
            .collect();
        for id in due {
            self.expire(id);
        }
    }

    pub fn status(&self, id: u32) -> Status {
        self.entries.get(&id).map_or(Status::Missing, |e| e.status)
    }

    pub fn server(&self, id: u32) -> Option<&str> {
        Some(&self.entries.get(&id)?.record.as_ref()?.server)
    }

    /// Only for the exact script the owner allowed.
    pub fn ready(&self, id: u32) -> Option<Arc<Record>> {
        let entry = self.entries.get(&id)?;
        (entry.status == Status::Ready)
            .then(|| entry.record.clone())
            .flatten()
    }

    /// Changes whenever readings fetched so far may no longer be shown.
    pub fn generation(&self, id: u32) -> u64 {
        self.entries.get(&id).map_or(0, |e| e.generation)
    }

    pub fn field(&self, field: Field) -> &str {
        self.form.as_ref().map_or("", |form| match field {
            Field::Server => &form.server,
            Field::Username => &form.username,
            Field::Token => &form.token,
            Field::Login(i) => form.login.get(&i).map_or("", String::as_str),
        })
    }

    pub fn set_field(&mut self, field: Field, value: &str) {
        if let Some(form) = &mut self.form {
            match field {
                Field::Server => form.server = value.trim().to_owned(),
                Field::Username => form.username = value.to_owned(),
                // Spaces can be part of a password. What must not have them trims them later.
                Field::Token => form.token = value.to_owned(),
                Field::Login(i) => drop(form.login.insert(i, value.to_owned())),
            }
            self.error = None;
        }
    }

    pub fn key(&self, index: usize) -> &'static str {
        self.form
            .as_ref()
            .map_or_else(|| Layers::default().key(index), |f| f.keyboard.key(index))
    }

    pub fn switch_keys(&mut self) {
        if let Some(form) = &mut self.form {
            form.keyboard.switch();
        }
    }

    pub fn busy(&self) -> bool {
        self.form
            .as_ref()
            .is_some_and(|form| form.queued || form.pending.is_some())
    }

    pub fn choices(&self) -> &[Choice] {
        self.form
            .as_ref()
            .and_then(|form| form.choices.as_ref())
            .map_or(&[], |(_, choices)| choices)
    }

    fn forget_typed(&mut self) {
        if let Some(form) = &mut self.form {
            form.username.clear();
            form.token.clear();
            form.login.clear();
        }
    }

    fn submit(&mut self) {
        if let Some(form) = self.form.as_mut().filter(|form| form.choices.is_none()) {
            form.queued = true;
            self.error = None;
            self.reason = None;
        }
    }

    // Closing the form drops the receiver, so a late reply can neither save nor connect.
    fn poll(&mut self, id: u32, widget: &Installed, now: i64, network: bool) -> Option<Progress> {
        let connection = widget.manifest.connection.as_ref()?;
        let form = self.form.as_mut()?;
        if std::mem::take(&mut form.queued) {
            let server = connection.address(&form.server);
            let login = connection.login.as_ref()?;
            // Scripted captures and demo runs never submit what was typed.
            let (Some(server), true) = (server, network) else {
                self.error = Some(if network {
                    "connectionInvalid"
                } else {
                    "connectionUnavailable"
                });
                return Some(Progress::Failed);
            };
            let typed = login
                .fields
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    (
                        f.key.clone(),
                        form.login.get(&i).cloned().unwrap_or_default(),
                    )
                })
                .collect();
            let connection = connection.clone();
            let (send, receive) = mpsc::sync_channel(1);
            form.pending = Some(receive);
            let _ = std::thread::Builder::new()
                .name("luma-sign-in".into())
                .spawn(move || {
                    let _ = send.send(connection.sign_in(&server, &typed, now));
                });
            return None;
        }
        let result = match form.pending.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(SignInError::Unavailable(None)),
        };
        form.pending = None;
        match result {
            Ok((session, choices)) if choices.len() > 1 => {
                form.choices = Some((session, choices));
                Some(Progress::Choose)
            }
            Ok((session, choices)) => {
                form.choices = Some((session, choices));
                Some(if self.choose(id, widget, 0) {
                    Progress::Connected
                } else {
                    Progress::Failed
                })
            }
            Err(error) => {
                let (key, reason) = match error {
                    SignInError::Invalid => ("connectionRejected", None),
                    SignInError::Rejected(reason) => ("connectionRejected", reason),
                    SignInError::Empty => ("connectionNoAccounts", None),
                    SignInError::Unavailable(reason) => ("connectionUnavailable", reason),
                };
                self.error = Some(key);
                self.reason = reason;
                Some(Progress::Failed)
            }
        }
    }

    fn choose(&mut self, id: u32, widget: &Installed, index: usize) -> bool {
        let (Some(form), Some(connection)) = (&mut self.form, &widget.manifest.connection) else {
            return false;
        };
        let Some(server) = connection.address(&form.server) else {
            return false;
        };
        let Some((mut session, choices)) = form.choices.take() else {
            return false;
        };
        match choices.get(index) {
            Some(choice) => session.choose(choice),
            None if choices.is_empty() => {}
            None => {
                form.choices = Some((session, choices));
                return false;
            }
        }
        let script = digest(&widget.source.code);
        let record = Record {
            expires: session.expires,
            values: session.values,
            ..Record::new(connection, server, session.token, script)
        };
        self.save(id, widget, record)
    }

    fn connect(&mut self, id: u32, widget: &Installed) -> bool {
        let (Some(form), Some(connection)) = (&self.form, &widget.manifest.connection) else {
            return false;
        };
        let plain = |text: &str| text.len() <= 256 && !text.contains(char::is_control);
        let (token, valid) = if connection.mqtt() {
            // Some brokers need no login, but none takes a password without a name.
            let named = !form.username.is_empty() || form.token.is_empty();
            let valid = named && plain(&form.username) && plain(&form.token);
            (form.token.as_str(), valid)
        } else {
            (form.token.trim(), valid_token(form.token.trim()))
        };
        let Some(server) = connection.address(&form.server).filter(|_| valid) else {
            self.error = Some(if connection.mqtt() {
                "connectionRejected"
            } else {
                "connectionInvalid"
            });
            return false;
        };
        let script = digest(&widget.source.code);
        let record = Record {
            username: connection.mqtt().then(|| form.username.clone()),
            ..Record::new(connection, server, token.to_owned(), script)
        };
        self.save(id, widget, record)
    }

    fn allow(&mut self, id: u32, widget: &Installed) -> bool {
        let Some(record) = self
            .entries
            .get(&id)
            .filter(|e| e.status == Status::Changed && e.revision == widget.revision)
            .and_then(|e| e.record.as_deref())
        else {
            return false;
        };
        let script = digest(&widget.source.code);
        let record = Record {
            script,
            ..record.clone()
        };
        self.save(id, widget, record)
    }

    fn disconnect(&mut self, id: u32, widget: &Installed) {
        // Stop using the token now, even if its file cannot be removed yet.
        self.error = (!self.erase(id)).then_some("connectionStorage");
        self.set(id, widget, None);
    }
}

impl State {
    pub fn sync_connections(&mut self, now: i64, network: bool) {
        if !matches!(self.subpage, Some(Subpage::Connection(_))) {
            self.leave_connection();
        }
        self.connections.sync(&self.preferences.lua_widgets);
        self.connections.expire_due(now);
        let Some(form) = &self.connections.form else {
            return;
        };
        let (id, web) = (form.id, form.web);
        let Some(widget) = self
            .preferences
            .lua_widgets
            .get(&id)
            .filter(|w| w.revision == form.revision)
            .filter(|_| web.is_none_or(|asked| asked.elapsed() < WEB_FORM))
        else {
            self.connections.form = None;
            return;
        };
        match self.connections.poll(id, widget, now, network) {
            None => return,
            // The page asks for the outcome. The TV may be showing anything meanwhile.
            Some(Progress::Connected) if web.is_some() => self.connections.form = None,
            Some(_) if web.is_some() => self.connections.forget_typed(),
            Some(Progress::Connected) => drop(self.back()),
            Some(Progress::Choose) => {
                self.focus = Target::ConnectionAccount(0);
                self.pressed = None;
                self.hover = None;
                self.scroll = 0.;
            }
            Some(Progress::Failed) => self.focus = self.connection_focus(id),
        }
        self.dirty = true;
    }

    fn connection_of(&self, id: u32) -> Option<&Connection> {
        self.preferences
            .lua_widgets
            .get(&id)?
            .manifest
            .connection
            .as_ref()
    }

    pub fn connection_focus(&self, id: u32) -> Target {
        match self.connections.status(id) {
            Status::Ready => Target::ConnectionDisconnect,
            Status::Changed => Target::ConnectionAllow,
            Status::Missing | Status::Expired => {
                Target::ConnectionField(self.connection_fields(id)[0])
            }
        }
    }

    /// The owner types an address only if the script asks for a server on their network.
    pub fn connection_fields(&self, id: u32) -> Vec<Field> {
        let connection = self.connection_of(id);
        let mut fields = Vec::new();
        if connection.is_some_and(Connection::lan) {
            fields.push(Field::Server);
        }
        match connection.and_then(|c| c.login.as_ref()) {
            Some(login) => fields.extend((0..login.fields.len()).map(Field::Login)),
            None if connection.is_some_and(Connection::mqtt) => {
                fields.extend([Field::Username, Field::Token]);
            }
            None => fields.push(Field::Token),
        }
        fields
    }

    pub fn connection_label(&self, id: u32, field: Field) -> &str {
        let language = self.preferences.language;
        match field {
            Field::Server => language.t("connectionServer"),
            Field::Username => language.t("connectionUsername"),
            Field::Token if self.connection_of(id).is_some_and(Connection::mqtt) => {
                language.t("guestWifiPassword")
            }
            Field::Token => language.t("connectionToken"),
            Field::Login(i) => self
                .connection_of(id)
                .and_then(|c| c.login.as_ref()?.fields.get(i))
                .map_or("", |field| match (&field.label, field.kind) {
                    (Some(label), _) => label,
                    (None, LoginKind::Email) => language.t("connectionEmail"),
                    (None, _) => language.t("guestWifiPassword"),
                }),
        }
    }

    pub fn connection_secret(&self, field: Field) -> bool {
        match (field, &self.subpage) {
            (Field::Server | Field::Username, _) => false,
            (Field::Login(i), Some(Subpage::Connection(id))) => self
                .connection_of(*id)
                .and_then(|c| c.login.as_ref()?.fields.get(i))
                .is_none_or(|field| field.kind == LoginKind::Password),
            _ => true,
        }
    }

    pub fn open_connection(&mut self, id: u32) {
        self.connections.sync(&self.preferences.lua_widgets);
        // Signing in again rarely means the server moved.
        let server = self
            .connection_of(id)
            .filter(|c| c.lan())
            .and_then(|_| self.connections.server(id))
            .unwrap_or_default()
            .to_owned();
        let revision = self
            .preferences
            .lua_widgets
            .get(&id)
            .map(|w| w.revision.clone())
            .unwrap_or_default();
        self.connections.form = Some(Form {
            id,
            revision,
            server,
            ..Default::default()
        });
        self.connections.error = None;
        self.connections.reason = None;
        self.subpage = Some(Subpage::Connection(id));
        self.focus = self.connection_focus(id);
        self.scroll = 0.;
    }

    pub fn leave_connection(&mut self) {
        let form = &mut self.connections.form;
        if form.take_if(|form| form.web.is_none()).is_some() {
            self.connections.error = None;
            if matches!(self.keyboard_field, crate::state::TextField::Connection(_)) {
                self.input_name = String::new();
            }
        }
    }

    pub fn connection_editable(&self) -> bool {
        matches!(self.subpage, Some(Subpage::Connection(id))
            if matches!(self.connections.status(id), Status::Missing | Status::Expired)
                && !self.connections.busy()
                && self.connections.choices().is_empty())
    }

    /// Connect, choose, allow or disconnect with the TV's own remote.
    pub fn change_connection(&mut self) {
        let Some(Subpage::Connection(id)) = self.subpage else {
            return;
        };
        let Some(widget) = self.preferences.lua_widgets.get(&id) else {
            return;
        };
        let done = match self.focus {
            Target::ConnectionConnect if self.connection_editable() => {
                let login = self.connection_of(id).is_some_and(|c| c.login.is_some());
                if login {
                    self.connections.submit();
                    false
                } else {
                    self.connections.connect(id, widget)
                }
            }
            Target::ConnectionAccount(index) => self.connections.choose(id, widget, index),
            Target::ConnectionAllow => self.connections.allow(id, widget),
            Target::ConnectionDisconnect => {
                self.connections.disconnect(id, widget);
                self.focus = self.connection_focus(id);
                false
            }
            _ => return,
        };
        self.dirty = true;
        if done {
            self.back();
        }
    }
}
