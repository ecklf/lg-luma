//! Widget connections: one server and token per installed script, entered on this TV.
//! Neither appears in preferences, exports, the paired editor, previews or logs.
#[cfg(test)]
mod tests;

use crate::{
    state::{State, Subpage, Target},
    storage,
    widgets::{self, Installed},
};
use luma_widget_runtime::{Access, Connection, Scheme, Server, origin, valid_token};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

const LIMIT: usize = 128 * 1024;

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
    Token,
}

impl Field {
    pub fn label(self) -> &'static str {
        match self {
            Self::Server => "connectionServer",
            Self::Token => "connectionToken",
        }
    }
}

/// Intentionally has no Debug, so the token cannot reach a log.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    server: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    header: Option<String>,
    token: String,
    // SHA-256 of the script the owner allowed to use this token.
    script: String,
}

impl Record {
    pub fn access(&self, connection: &Connection) -> Access<'_> {
        Access {
            server: &self.server,
            lan: connection.lan(),
            scheme: self
                .header
                .as_deref()
                .map_or(Scheme::Bearer, Scheme::Header),
            token: &self.token,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Missing,
    /// A token exists, but the script changed since the owner allowed it.
    Changed,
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
    server: String,
    token: String,
    keyboard: Layers,
}

#[derive(Default)]
pub struct Connections {
    // Without a path, e.g. in captures and demos, connections last for the session only.
    path: Option<PathBuf>,
    entries: BTreeMap<u32, Entry>,
    generation: u64,
    form: Option<Form>,
    pub error: Option<&'static str>,
}

fn digest(script: &str) -> String {
    use ring::digest::{SHA256, digest};
    digest(&SHA256, script.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Connections {
    pub fn open(&mut self, preferences: &Path) {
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
            // A token belongs to one server and header. A script asking for another starts over.
            let fits = |r: &Record| connection.accepts(&r.server) && r.header == connection.header;
            if record.as_deref().is_some_and(|r| !fits(r)) {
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
            self.error = Some("solarStorage");
            return false;
        }
        self.error = None;
        self.set(id, widget, Some(Arc::new(record)));
        true
    }

    fn erase(&mut self, id: u32) -> bool {
        let erased = self.file(id).is_none_or(|path| remove(&path).is_ok());
        self.entries.remove(&id);
        erased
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
            Field::Token => &form.token,
        })
    }

    pub fn set_field(&mut self, field: Field, value: &str) {
        if let Some(form) = &mut self.form {
            let value = value.trim().to_owned();
            match field {
                Field::Server => form.server = value,
                Field::Token => form.token = value,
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

    fn connect(&mut self, id: u32, widget: &Installed) -> bool {
        let (Some(form), Some(connection)) = (&self.form, &widget.manifest.connection) else {
            return false;
        };
        let server = match &connection.server {
            Server::Lan => origin(&form.server, true),
            Server::Fixed(server) => Some(server.clone()),
        };
        let Some(server) = server.filter(|_| valid_token(&form.token)) else {
            self.error = Some("connectionInvalid");
            return false;
        };
        let record = Record {
            server,
            header: connection.header.clone(),
            token: form.token.clone(),
            script: digest(&widget.source.code),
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
        self.error = (!self.erase(id)).then_some("solarStorage");
        self.set(id, widget, None);
    }
}

impl State {
    pub fn sync_connections(&mut self) {
        if !matches!(self.subpage, Some(Subpage::Connection(_))) {
            self.leave_connection();
        }
        self.connections.sync(&self.preferences.lua_widgets);
    }

    pub fn connection_focus(&self, id: u32) -> Target {
        match self.connections.status(id) {
            Status::Ready => Target::ConnectionDisconnect,
            Status::Changed => Target::ConnectionAllow,
            Status::Missing => Target::ConnectionField(self.connection_fields(id)[0]),
        }
    }

    /// The owner types an address only if the script asks for a server on their network.
    pub fn connection_fields(&self, id: u32) -> &'static [Field] {
        let widget = self.preferences.lua_widgets.get(&id);
        if widget
            .and_then(|w| w.manifest.connection.as_ref())
            .is_some_and(Connection::lan)
        {
            &[Field::Server, Field::Token]
        } else {
            &[Field::Token]
        }
    }

    pub fn open_connection(&mut self, id: u32) {
        self.connections.sync(&self.preferences.lua_widgets);
        self.connections.form = Some(Form::default());
        self.connections.error = None;
        self.subpage = Some(Subpage::Connection(id));
        self.focus = self.connection_focus(id);
        self.scroll = 0.;
    }

    pub fn leave_connection(&mut self) {
        if self.connections.form.take().is_some() {
            self.connections.error = None;
            if matches!(self.keyboard_field, crate::state::TextField::Connection(_)) {
                self.input_name = String::new();
            }
        }
    }

    pub fn connection_editable(&self) -> bool {
        matches!(self.subpage, Some(Subpage::Connection(id))
            if self.connections.status(id) == Status::Missing)
    }

    /// Connect, allow or disconnect. Each needs OK on the TV's own remote.
    pub fn change_connection(&mut self) {
        let Some(Subpage::Connection(id)) = self.subpage else {
            return;
        };
        let Some(widget) = self.preferences.lua_widgets.get(&id) else {
            return;
        };
        let done = match self.focus {
            Target::ConnectionConnect if self.connection_editable() => {
                self.connections.connect(id, widget)
            }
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
