//! One private SOLARMAN Smart connection per installation. The native worker owns
//! OpenAPI and disk I/O; Lua receives only a normalized snapshot. No credentials
//! in preferences, widget settings, diagnostic dumps, pairing events or logs.
mod api;
#[cfg(test)]
mod tests;

use crate::{
    state::{Page, State, Subpage, Target},
    storage, widgets,
};
use api::{Cache, Client, Credentials, Error, Session};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    path::Path,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use time::OffsetDateTime;

const LIMIT: usize = 128 * 1024;
const REFRESH: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Field {
    Email,
    Password,
    AppId,
    AppSecret,
}

impl Field {
    pub const ALL: [Self; 4] = [Self::Email, Self::Password, Self::AppId, Self::AppSecret];

    pub fn label(self) -> &'static str {
        match self {
            Self::Email => "solarEmail",
            Self::Password => "guestWifiPassword",
            Self::AppId => "App ID",
            Self::AppSecret => "App Secret",
        }
    }

    pub fn secret(self) -> bool {
        matches!(self, Self::Password | Self::AppSecret)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    // An expired marker survives restart, without retaining a rejected token or
    // silently switching an account back to synthetic production.
    session: Option<Session>,
    cache: Cache,
}

impl Saved {
    fn load(path: &Path) -> Result<Option<Self>, ()> {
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

    fn store(&self, path: &Path) -> Result<(), ()> {
        let bytes = serde_json::to_vec(self).map_err(|_| ())?;
        if bytes.len() > LIMIT {
            return Err(());
        }
        storage::write_atomic(path, &bytes).map_err(|_| ())
    }
}

// A single outstanding operation serializes writes with disconnect. Login alone
// cannot write a token: the TV must still be on the authorizing screen when the
// worker returns, and multiple stations require an explicit choice.
enum Job {
    Template,
    Restore,
    Login(Credentials),
    Save(Session),
    Refresh,
    Forget,
}

enum Reply {
    Template(Option<Box<widgets::Installed>>),
    Disconnected,
    Login(Result<(Session, Vec<String>), Error>),
    Connected,
    Data(Result<Value, Error>),
    Storage,
}

impl Job {
    fn run(self, path: &Path, now: OffsetDateTime) -> Result<Reply, ()> {
        match self {
            Self::Template => Ok(Reply::Template(widgets::solar_template().map(Box::new))),
            Self::Restore | Self::Refresh => {
                let Some(mut account) = Saved::load(path)? else {
                    return Ok(Reply::Disconnected);
                };
                let Some(session) = &account.session else {
                    return Ok(Reply::Data(Err(Error::Auth)));
                };
                let data = if !session.valid(now) {
                    Err(Error::Auth)
                } else if matches!(self, Self::Restore) {
                    return Ok(Reply::Connected);
                } else {
                    let previous = account.cache.clone();
                    let result = Client::new().read(session, &mut account.cache, now);
                    // Avoid rewriting TV flash overnight when daily totals don't change.
                    if result.is_ok() && account.cache != previous {
                        account.store(path)?;
                    }
                    result
                };
                if matches!(data, Err(Error::Auth)) {
                    Saved {
                        session: None,
                        cache: Cache::default(),
                    }
                    .store(path)?;
                }
                Ok(Reply::Data(data))
            }
            Self::Login(input) => Ok(Reply::Login(Client::new().login(input, now))),
            Self::Save(session) => {
                if !session.valid(now) {
                    return Ok(Reply::Data(Err(Error::Auth)));
                }
                Saved {
                    session: Some(session),
                    cache: Cache::default(),
                }
                .store(path)?;
                Ok(Reply::Connected)
            }
            Self::Forget => {
                if let Err(e) = fs::remove_file(path)
                    && e.kind() != std::io::ErrorKind::NotFound
                {
                    return Err(());
                }
                Ok(Reply::Disconnected)
            }
        }
    }
}

#[derive(Default, Clone, PartialEq)]
pub enum Snapshot {
    #[default]
    Demo,
    Message(&'static str),
    Plant(Arc<Value>),
}

#[derive(Default)]
struct Form {
    fields: [String; 4],
    selection: Option<(Session, Vec<String>)>,
    submitted: bool,
    keyboard: usize,
}

#[derive(Default)]
pub struct Account {
    form: Option<Box<Form>>,
    pub snapshot: Snapshot,
    pub connected: bool,
    pub error: Option<&'static str>,
    initialized: bool,
    queued: Option<Job>,
    pending: Option<mpsc::Receiver<Reply>>,
    next: Option<Instant>,
}

impl Account {
    pub fn field(&self, field: Field) -> &str {
        self.form
            .as_ref()
            .map_or("", |form| &form.fields[field as usize])
    }

    pub fn set(&mut self, field: Field, value: String) {
        if let Some(form) = self.form.as_mut()
            && !form.submitted
        {
            form.fields[field as usize] = value;
            self.error = None;
        }
    }

    pub fn plants(&self) -> &[String] {
        self.form
            .as_ref()
            .and_then(|form| form.selection.as_ref())
            .map_or(&[], |(_, names)| names)
    }

    pub fn busy(&self) -> bool {
        self.queued.is_some() || self.pending.is_some()
    }

    pub fn open(&mut self) -> Target {
        self.form = Some(Box::default());
        if self.connected {
            Target::SolarDisconnect
        } else {
            Target::SolarField(Field::Email)
        }
    }

    pub fn close(&mut self) {
        self.form = None;
        if matches!(self.queued, Some(Job::Login(_))) {
            self.queued = None;
        }
    }

    pub fn install(&mut self) {
        if !self.busy() {
            self.queued = Some(Job::Template);
        }
    }

    // Fallback panel: use the existing 40 fixed key targets, with a case/symbol
    // switch in place of Clear. Preserve mixed-case passwords and punctuation.
    pub fn key(&self, index: usize) -> &'static str {
        let layer = self.form.as_ref().map_or(0, |form| form.keyboard);
        if index == 38 {
            return ["ABC", "#+=", "abc"][layer];
        }
        let keys = match layer {
            0 => "abcdefghijklmnopqrstuvwxyz0123456789",
            1 => "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
            _ => r##"@._-+!#$%&*()[]{}<>?/\:;,=^~`'"|0123"##,
        };
        keys.get(index..=index).unwrap_or(crate::state::KEYS[index])
    }

    pub fn switch_keys(&mut self) {
        if let Some(form) = self.form.as_mut() {
            form.keyboard = (form.keyboard + 1) % 3;
        }
    }

    pub fn sign_in(&mut self) {
        if self.busy() || self.connected {
            return;
        }
        let Some(form) = self.form.as_mut() else {
            return;
        };
        if form.selection.is_some() || form.fields.iter().any(|v| v.is_empty()) {
            self.error = Some("solarInvalid");
            return;
        }
        let [email, password, app_id, app_secret] = std::mem::take(&mut form.fields);
        self.queued = Some(Job::Login(Credentials {
            email,
            password,
            app_id,
            app_secret,
        }));
        form.submitted = true;
        self.error = None;
    }

    pub fn select(&mut self, index: usize) {
        if let Some(form) = self.form.as_mut()
            && let Some((session, names)) = form.selection.as_mut()
            && index < names.len()
            && session.select(index)
        {
            self.queued = form.selection.take().map(|(session, _)| Job::Save(session));
        }
    }

    pub fn disconnect(&mut self) {
        if self.connected && self.form.is_some() {
            self.queued = Some(Job::Forget);
        }
    }

    fn spawn(&mut self, job: Job, preferences: &Path, now: OffsetDateTime) {
        let path = preferences.with_extension("solarman.json");
        let (send, recv) = mpsc::sync_channel(1);
        self.pending = Some(recv);
        let _ = std::thread::Builder::new()
            .name("solar".into())
            .spawn(move || {
                let _ = send.send(job.run(&path, now).unwrap_or(Reply::Storage));
            });
    }
}

impl State {
    pub fn solar_editable(&self) -> bool {
        matches!(self.subpage, Some(Subpage::Solarman(_)))
            && !self.solar.connected
            && !self.solar.busy()
            && self.solar.plants().is_empty()
    }

    pub fn leave_solar(&mut self) {
        if self.solar.form.is_some() {
            self.solar.close();
            if matches!(self.keyboard_field, crate::state::TextField::Solar(_)) {
                self.input_name = String::new();
            }
        }
    }

    fn solar_reply(&mut self, reply: Reply) {
        let form_open = matches!(self.subpage, Some(Subpage::Solarman(_)));
        let account = &mut self.solar;
        self.dirty = true;
        match reply {
            Reply::Template(template) => {
                if self.focus == Target::NewSolar
                    && matches!(
                        self.overlay,
                        Some(crate::state::Overlay::WidgetCatalog {
                            shortcuts: false,
                            ..
                        })
                    )
                {
                    if let Some(widget) =
                        template.and_then(|w| widgets::prepare_solar(&mut self.preferences, *w))
                    {
                        self.focus = Target::AddWidget(widget);
                        self.activate();
                    } else {
                        self.notify(self.preferences.language.t("luaSettingError"));
                    }
                }
            }
            Reply::Login(result) => {
                let Some(form) = account.form.as_mut().filter(|f| f.submitted) else {
                    return; // The owner closed the form while signing in.
                };
                match result {
                    Ok((session, names)) if names.len() == 1 => {
                        account.queued = Some(Job::Save(session))
                    }
                    Ok(choice) if !choice.1.is_empty() => {
                        form.selection = Some(choice);
                        self.focus = Target::SolarPlant(0);
                        self.pressed = None;
                        self.hover = None;
                        self.scroll = 0.;
                    }
                    error => {
                        form.submitted = false;
                        self.focus = Target::SolarField(Field::Email);
                        account.error = Some(match error {
                            Err(Error::Invalid | Error::Auth) => "solarInvalid",
                            Err(Error::NoPlants) | Ok(_) => "solarNoPlants",
                            _ => "solarUnavailable",
                        });
                    }
                }
            }
            Reply::Connected | Reply::Disconnected => {
                account.connected = matches!(reply, Reply::Connected);
                account.snapshot = if account.connected {
                    Snapshot::Message("solarChecking")
                } else {
                    Snapshot::Demo
                };
                account.next = None;
                account.error = None;
                if form_open {
                    self.back();
                }
            }
            Reply::Data(Ok(data)) => {
                account.snapshot = Snapshot::Plant(Arc::new(data));
                account.error = None;
            }
            Reply::Data(Err(error)) => {
                let key = if error == Error::Auth {
                    account.connected = false;
                    "solarExpired"
                } else {
                    "solarUnavailable"
                };
                account.error = Some(key);
                account.snapshot = Snapshot::Message(key);
                if form_open && !account.connected {
                    self.focus = account.open();
                }
            }
            Reply::Storage => {
                account.error = Some("solarStorage");
                account.snapshot = Snapshot::Message("solarStorage");
                if form_open {
                    self.focus = account.open();
                }
            }
        }
    }

    pub fn tick_solar(&mut self, path: &Path, now: OffsetDateTime, visible: bool, network: bool) {
        if !matches!(self.subpage, Some(Subpage::Solarman(_))) {
            self.leave_solar();
        }
        if let Some(receiver) = &self.solar.pending {
            let reply = match receiver.try_recv() {
                Ok(reply) => reply,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Reply::Storage,
            };
            self.solar.pending = None;
            self.solar_reply(reply);
        }
        if matches!(self.solar.queued, Some(Job::Template)) {
            self.solar.queued = None;
            self.solar.spawn(Job::Template, path, now);
            return;
        }
        // Scripted captures, test servers and desktop demo runs never read the
        // private file, submit credentials or start a production request.
        if !network {
            if self.solar.queued.take().is_some() {
                self.solar_reply(Reply::Login(Err(Error::Network)));
            }
            return;
        }
        let widgets = &self.preferences.lua_widgets;
        let account = &mut self.solar;
        if !widgets.values().any(widgets::Installed::solar) {
            if account.initialized {
                account.initialized = false;
                account.queued = None;
                account.spawn(Job::Forget, path, now);
            }
            return;
        }
        if !account.initialized {
            account.initialized = true;
            account.snapshot = Snapshot::Message("solarChecking");
            account.spawn(Job::Restore, path, now);
        } else if let Some(job) = account.queued.take() {
            account.spawn(job, path, now);
        } else if account.connected
            && visible
            && self.page == Page::Home
            && widgets.values().any(|w| w.enabled && w.solar())
            && account.next.is_none_or(|at| Instant::now() >= at)
        {
            let at = Instant::now();
            if account
                .next
                .is_some_and(|next| at.duration_since(next) >= REFRESH * 2)
            {
                account.snapshot = Snapshot::Message("solarChecking");
            }
            account.next = Some(at + REFRESH);
            account.spawn(Job::Refresh, path, now);
        }
    }
}
