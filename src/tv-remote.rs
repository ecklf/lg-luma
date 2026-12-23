//! Whole-TV remote control for the companion page, through the TV's own remote-app interface
//! (SSAP on wss://127.0.0.1:3001, with ws://127.0.0.1:3000 for older firmware).
//!
//! The first connection asks the TV to show its "Allow?" prompt, which someone has to accept with
//! the TV remote; the TV then hands out a client key that is kept next to Luma's preferences. With
//! it, buttons reach whatever app is in front, and volume, power and text input work too. Nothing
//! here runs unless the owner turns "Full Control" on.
use crate::web_access::{Grant, TvAnswer, TvChange};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
#[path = "tv-remote-transport.rs"]
mod transport;
use transport::Transport;

#[derive(Clone, Copy)]
struct Endpoint {
    address: &'static str,
    secure: bool,
}

const ENDPOINTS: &[Endpoint] = &[
    Endpoint {
        address: "127.0.0.1:3001",
        secure: true,
    },
    Endpoint {
        address: "127.0.0.1:3000",
        secure: false,
    },
];
const TIMEOUT: Duration = Duration::from_secs(5);
/// How often an unreachable remote interface is tried again while the switch is on.
const RETRY: Duration = Duration::from_secs(15);
/// How long the TV's Allow prompt may wait for someone at the TV.
const PROMPT_TIME: Duration = Duration::from_secs(60);
/// Commands waiting beyond this many are dropped; the page's next press works again.
const QUEUE: usize = 16;
/// A press that waited this long (the TV's interface stalled) is dropped instead of acting late.
const STALE: Duration = Duration::from_secs(3);
/// Only what the companion page uses. Changing the list makes the TV ask "Allow?" once more.
const PERMISSIONS: [&str; 8] = [
    "CONTROL_AUDIO",
    "CONTROL_INPUT_MEDIA_PLAYBACK",
    "CONTROL_INPUT_TEXT",
    "CONTROL_MOUSE_AND_KEYBOARD",
    "CONTROL_POWER",
    // Screen off with the sound still playing, and back on.
    "CONTROL_TV_SCREEN",
    "LAUNCH",
    "READ_RUNNING_APPS",
];
/// The page's buttons and the TV remote button names they press.
pub const BUTTONS: [(&str, &str); 17] = [
    ("up", "UP"),
    ("down", "DOWN"),
    ("left", "LEFT"),
    ("right", "RIGHT"),
    ("ok", "ENTER"),
    ("back", "BACK"),
    ("home", "HOME"),
    ("menu", "MENU"),
    ("exit", "EXIT"),
    ("volume_up", "VOLUMEUP"),
    ("volume_down", "VOLUMEDOWN"),
    ("mute", "MUTE"),
    ("play", "PLAY"),
    ("pause", "PAUSE"),
    ("rewind", "REWIND"),
    ("forward", "FASTFORWARD"),
    ("info", "INFO"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Off, or not tried yet.
    #[default]
    Off,
    /// The TV shows its Allow prompt.
    Confirm,
    Ready,
    Denied,
    /// The remote-app interface is currently unreachable, not necessarily unsupported.
    Unavailable,
}

pub enum Command {
    /// Wakes the worker to read the switch (see `Service::set_enabled`).
    Wake,
    Button(&'static str),
    Text(String),
    Enter,
    PowerOff,
    /// Sets the volume, within the TV's own range.
    Volume(u8),
    /// Turns only the picture off (`false`) or back on; sound keeps playing.
    Screen(bool),
    /// Reads volume and screen state for the page.
    Read(mpsc::Sender<Reading>),
}

/// What the page shows next to the volume slider and the screen button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Reading {
    pub volume: u8,
    pub max_volume: u8,
    pub muted: bool,
    pub screen_off: bool,
}

struct Queued {
    at: Instant,
    command: Command,
    owner: Option<crate::web_access::Grant>,
}

impl Queued {
    fn current(&self) -> bool {
        self.at.elapsed() <= STALE
            && self
                .owner
                .as_ref()
                .is_none_or(crate::web_access::Grant::valid)
    }
}

pub struct Service {
    sender: mpsc::SyncSender<Queued>,
    receiver: mpsc::Receiver<Status>,
    status: Status,
    sleep_at: Option<(Instant, Grant)>,
    enabled: bool,
    /// What the switch says now; the worker checks it before every command, so turning control
    /// off takes effect ahead of anything still queued.
    wanted: Arc<AtomicBool>,
    diagnostic: Arc<Mutex<Option<String>>>,
}

impl Service {
    pub fn new(preferences: &Path, available: bool) -> Self {
        Self::with_endpoints(
            ENDPOINTS,
            preferences.with_file_name("tv-remote-key"),
            available,
        )
    }

    #[cfg(test)]
    fn at(address: &'static str, key_path: PathBuf, available: bool) -> Self {
        Self::with_endpoints(
            Box::leak(Box::new([Endpoint {
                address,
                secure: false,
            }])),
            key_path,
            available,
        )
    }

    fn with_endpoints(endpoints: &'static [Endpoint], key_path: PathBuf, available: bool) -> Self {
        let (sender, commands) = mpsc::sync_channel(QUEUE);
        let (status, receiver) = mpsc::channel();
        let wanted = Arc::new(AtomicBool::new(false));
        let worker_wanted = wanted.clone();
        let diagnostic = Arc::new(Mutex::new(None));
        let worker_diagnostic = diagnostic.clone();
        let _ = thread::Builder::new()
            .name("luma-tv-remote".into())
            .spawn(move || {
                Worker {
                    endpoints,
                    key_path: &key_path,
                    available,
                    status: &status,
                    wanted: &worker_wanted,
                    enabled: false,
                    current: Status::Off,
                    session: None,
                    diagnostic: worker_diagnostic,
                }
                .run(&commands);
            });
        Self {
            sender,
            receiver,
            status: Status::Off,
            sleep_at: None,
            enabled: false,
            wanted,
            diagnostic,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.enabled = enabled;
            self.wanted.store(enabled, Ordering::Release);
            // Only wakes the worker; with a full queue it sees the switch at the next command.
            self.send(Command::Wake, None);
        }
    }

    /// Both the launcher and its modal switcher service the same handset.
    pub fn tick(&mut self, web: &crate::web_access::Service) -> Status {
        for status in self.receiver.try_iter() {
            self.status = status;
            web.remote_status(status, self.diagnostic());
        }
        if let Some((at, owner)) = &self.sleep_at {
            if !self.enabled || !owner.valid() {
                self.sleep_at = None;
            } else if Instant::now() >= *at {
                self.send(Command::PowerOff, Some(owner.clone()));
                self.sleep_at = None;
            }
        }
        self.status
    }

    pub fn press(&self, key: &str, owner: Grant) {
        match button(key) {
            Some(button) => self.send(Command::Button(button), Some(owner)),
            None if key == "power" => self.send(Command::PowerOff, Some(owner)),
            None => {}
        }
    }

    pub fn change(&mut self, change: TvChange, owner: Option<Grant>) -> TvAnswer {
        let (reading, answer) = mpsc::channel();
        if let Some(owner) = owner {
            if let Some(level) = change.volume {
                self.send(Command::Volume(level), Some(owner.clone()));
            }
            if let Some(on) = change.screen {
                self.send(Command::Screen(on), Some(owner.clone()));
            }
            if let Some(minutes) = change.sleep {
                self.sleep_at = (minutes != 0).then(|| {
                    (
                        Instant::now() + Duration::from_secs(u64::from(minutes) * 60),
                        owner.clone(),
                    )
                });
            }
            self.send(Command::Read(reading), Some(owner));
        }
        TvAnswer {
            sleep_left: self
                .sleep_at
                .as_ref()
                .map(|(at, _)| at.saturating_duration_since(Instant::now())),
            reading: answer,
        }
    }

    pub fn diagnostic(&self) -> Option<String> {
        self.diagnostic.lock().unwrap().clone()
    }

    /// Queues a command; dropped when the TV's interface is too far behind.
    pub fn send(&self, command: Command, owner: Option<crate::web_access::Grant>) {
        let _ = self.sender.try_send(Queued {
            at: Instant::now(),
            command,
            owner,
        });
    }
}

pub fn button(name: &str) -> Option<&'static str> {
    BUTTONS
        .iter()
        .find(|(page, _)| *page == name)
        .map(|(_, tv)| *tv)
}

struct Worker<'a> {
    endpoints: &'static [Endpoint],
    key_path: &'a Path,
    available: bool,
    status: &'a mpsc::Sender<Status>,
    wanted: &'a AtomicBool,
    enabled: bool,
    /// The status the page shows, including an Allow prompt reported while connecting.
    current: Status,
    session: Option<Session>,
    diagnostic: Arc<Mutex<Option<String>>>,
}

impl Worker<'_> {
    fn run(mut self, commands: &mpsc::Receiver<Queued>) {
        loop {
            // An interface that was not reachable (the TV still starting, a restart of its
            // service) is tried again now and then, so the switch does not stay unavailable.
            let retry = self.enabled && self.available && self.current == Status::Unavailable;
            let received = if retry {
                commands.recv_timeout(RETRY)
            } else {
                commands
                    .recv()
                    .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            };
            let wanted = self.wanted.load(Ordering::Acquire);
            if wanted != self.enabled && !self.switch(wanted) {
                break;
            }
            let queued = match received {
                Ok(received) => received,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if self.enabled && !self.connect() {
                        break;
                    }
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            if matches!(queued.command, Command::Wake)
                || !self.enabled
                || !self.available
                || !queued.current()
                || self.current == Status::Denied
            {
                continue;
            }
            if !self.execute(&queued) {
                break;
            }
        }
    }

    /// Reports a status the page should show; false once the launcher is gone.
    fn report(&mut self, next: Status) -> bool {
        if matches!(next, Status::Off | Status::Ready) {
            *self.diagnostic.lock().unwrap() = None;
        }
        if next == self.current {
            return true;
        }
        self.current = next;
        self.status.send(next).is_ok()
    }

    fn failed(&self, error: &str) {
        let message = diagnostic(error, self.key_path);
        eprintln!("Luma TV remote: {message}");
        *self.diagnostic.lock().unwrap() = Some(message);
    }

    /// Opens a session with the saved key. A prompt shown on the TV meanwhile is reported, and
    /// so is how it ended. A refusal by the owner is final until the switch is turned on again.
    fn open(&mut self) -> Result<(), Failure> {
        let mut errors = Vec::new();
        for endpoint in self.endpoints {
            let mut prompted = false;
            let status = self.status;
            let opened = Session::open(*endpoint, self.key_path, &mut || {
                prompted = true;
                let _ = status.send(Status::Confirm);
            });
            if prompted {
                self.current = Status::Confirm;
            }
            match opened {
                Ok(session) => {
                    self.session = Some(session);
                    return Ok(());
                }
                // Never bypass an owner's refusal, or open another Allow prompt.
                Err(error @ Failure::Denied) => return Err(error),
                Err(error) if prompted => return Err(error),
                Err(Failure::Other(error)) => errors.push(format!(
                    "{}://{}: {error}",
                    if endpoint.secure { "wss" } else { "ws" },
                    endpoint.address,
                )),
            }
        }
        Err(Failure::Other(errors.join("\n")))
    }

    fn connect(&mut self) -> bool {
        let next = match self.open() {
            Ok(()) => Status::Ready,
            Err(Failure::Denied) => {
                self.failed("TV denied remote registration");
                Status::Denied
            }
            Err(Failure::Other(error)) => {
                self.failed(&error);
                Status::Unavailable
            }
        };
        self.report(next)
    }

    fn switch(&mut self, on: bool) -> bool {
        self.enabled = on;
        self.session = None;
        if !on {
            return self.report(Status::Off);
        }
        if !self.available {
            self.failed("Whole-TV remote control requires a native webOS build");
            return self.report(Status::Unavailable);
        }
        // Pairing happens now, so the Allow prompt appears while the owner is looking at the
        // switch they just turned on.
        self.connect()
    }

    fn execute(&mut self, queued: &Queued) -> bool {
        let command = &queued.command;
        // A dropped connection (TV standby, interface restart, a quiet connection the TV closed)
        // reconnects with the saved key. A command that may already have reached the TV is sent
        // again only if repeating it changes nothing (a volume level, not typed text).
        for attempt in 0..2 {
            if self.session.is_none()
                && let Err(error) = self.open()
            {
                self.failed(&error.text());
                let next = match error {
                    Failure::Denied => Status::Denied,
                    Failure::Other(_) => Status::Unavailable,
                };
                return self.report(next);
            }
            let Some(open) = self.session.as_mut() else {
                break;
            };
            if !self.wanted.load(Ordering::Acquire) || !queued.current() {
                break;
            }
            match open.run(command) {
                Ok(()) => break,
                Err(Run::Unsent(error)) => {
                    self.session = None;
                    if attempt == 1 {
                        self.failed(&error);
                    }
                }
                Err(Run::Failed(error)) => {
                    self.session = None;
                    if attempt == 1 || !command.repeatable() {
                        self.failed(&error);
                        break;
                    }
                }
            }
        }
        if self.session.is_none() {
            self.report(Status::Unavailable)
        } else {
            self.report(Status::Ready)
        }
    }
}

/// Never put the saved client key, terminal escapes or unbounded server text on the page.
fn diagnostic(error: &str, key_path: &Path) -> String {
    let key = std::fs::read_to_string(key_path).unwrap_or_default();
    let key = key.trim();
    let safe = if key.is_empty() {
        error.to_owned()
    } else {
        error.replace(key, "[redacted]")
    };
    safe.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(1024)
        .collect()
}

impl Command {
    /// Whether sending the command twice has the same effect as once.
    fn repeatable(&self) -> bool {
        matches!(
            self,
            Self::Volume(_) | Self::Screen(_) | Self::Read(_) | Self::PowerOff | Self::Wake
        )
    }
}

/// Why a command did not complete.
enum Run {
    /// Found out before anything was sent.
    Unsent(String),
    /// After sending: the TV may have acted on it.
    Failed(String),
}

enum Failure {
    Denied,
    Other(String),
}

impl Failure {
    fn text(&self) -> String {
        match self {
            Self::Denied => "denied on the TV".into(),
            Self::Other(error) => error.clone(),
        }
    }
}

impl From<String> for Failure {
    fn from(error: String) -> Self {
        Self::Other(error)
    }
}

struct Session {
    control: Socket,
    /// Where button presses go; opened right after registration.
    pointer: Option<Socket>,
    next_id: u64,
}

#[derive(Clone, Copy)]
enum LocalOrigin {
    Localhost,
    File,
    Native,
    Null,
}

impl LocalOrigin {
    fn header(self) -> &'static str {
        match self {
            Self::Localhost => "Origin: http://localhost\r\n",
            Self::File => "Origin: file://\r\n",
            // Native WebSocket clients have no browser origin. An absent
            // header is distinct from an empty header or `Origin: null`.
            Self::Native => "",
            // LG's on-TV browser clients can use an opaque origin, serialized
            // literally as null. This is distinct from an omitted header.
            Self::Null => "Origin: null\r\n",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Localhost => "http://localhost",
            Self::File => "file://",
            Self::Native => "omitted",
            Self::Null => "null",
        }
    }
}

impl Session {
    /// Registers with the saved key; `prompted` runs when the TV shows its Allow prompt.
    fn open(
        endpoint: Endpoint,
        key_path: &Path,
        prompted: &mut dyn FnMut(),
    ) -> Result<Self, Failure> {
        let mut trace = String::new();
        match Self::register(endpoint, key_path, prompted, &mut trace) {
            Err(Failure::Other(error)) => Err(Failure::Other(format!("{trace}{error}"))),
            result => result,
        }
    }

    fn register(
        endpoint: Endpoint,
        key_path: &Path,
        prompted: &mut dyn FnMut(),
        trace: &mut String,
    ) -> Result<Self, Failure> {
        let saved = std::fs::read_to_string(key_path).ok();
        let mut payload = serde_json::json!({
            "forcePairing": false,
            "pairingType": "PROMPT",
            "manifest": {
                "manifestVersion": 1,
                "appVersion": "1.1",
                "permissions": PERMISSIONS,
            },
        });
        if let Some(key) = saved
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty())
        {
            payload["client-key"] = serde_json::json!(key);
        }
        let registration =
            serde_json::json!({ "type": "register", "id": "register", "payload": payload })
                .to_string();
        let start = |origin| -> Result<Socket, Failure> {
            let mut socket = Socket::connect_to(endpoint, "/", origin)
                .map_err(|error| format!("connect/upgrade: {error}"))?;
            socket
                .send_text(&registration)
                .map_err(|error| format!("registration send: {error}"))?;
            socket
                .reader
                .get_mut()
                .tcp()
                .set_read_timeout(Some(PROMPT_TIME))
                .map_err(|e| e.to_string())?;
            Ok(socket)
        };
        // webOS 26 can require localhost. Other gateways reject browser
        // origins. Only retry an exact origin close before any SSAP reply.
        let mut origin = LocalOrigin::Localhost;
        let mut fallbacks = [LocalOrigin::File, LocalOrigin::Native, LocalOrigin::Null].into_iter();
        trace.push_str(&format!("Origin {}: ", origin.label()));
        let mut control = start(origin)?;
        let mut first_reply = true;
        loop {
            let text = match control.read_text() {
                Ok(text) => text,
                Err(error) => {
                    if first_reply
                        && matches!(error, ReadError::InvalidOrigin)
                        && let Some(next) = fallbacks.next()
                    {
                        drop(control);
                        origin = next;
                        trace.push_str(&format!(
                            "registration read: {error}\nOrigin {}: ",
                            origin.label()
                        ));
                        control = start(origin)?;
                        continue;
                    }
                    return Err(format!("registration read: {error}").into());
                }
            };
            first_reply = false;
            let message: serde_json::Value = serde_json::from_str(&text)
                .map_err(|error| format!("registration response: {error}"))?;
            match message["type"].as_str() {
                Some("registered") => {
                    if let Some(key) = message["payload"]["client-key"].as_str()
                        && saved.as_deref().map(str::trim) != Some(key)
                    {
                        save_key(key_path, key)
                            .map_err(|error| format!("save client key: {error}"))?;
                    }
                    break;
                }
                // The TV is showing its Allow prompt.
                Some("response") if message["payload"]["pairingType"] == "PROMPT" => prompted(),
                Some("error") => {
                    let error = message["error"].as_str().unwrap_or_default();
                    return Err(if error.contains("denied") || error.contains("403") {
                        Failure::Denied
                    } else {
                        Failure::Other(format!("registration rejected: {error}"))
                    });
                }
                _ => {}
            }
        }
        control
            .reader
            .get_mut()
            .tcp()
            .set_read_timeout(Some(TIMEOUT))
            .map_err(|e| e.to_string())?;
        let mut session = Self {
            control,
            pointer: None,
            next_id: 0,
        };
        let reply = session
            .request(
                "ssap://com.webos.service.networkinput/getPointerInputSocket",
                None,
            )
            .map_err(|error| format!("pointer socket request: {error}"))?;
        let socket = reply["payload"]["socketPath"]
            .as_str()
            .ok_or_else(|| Failure::Other("No pointer input socket".into()))?;
        // Keep the pointer connection on the selected local transport. Never follow
        // a TV-supplied hostname onto the LAN, or downgrade a secure session.
        session.pointer = Some(
            Socket::connect_to(endpoint, &socket_path(socket), origin)
                .map_err(|error| format!("pointer connect/upgrade: {error}"))?,
        );
        Ok(session)
    }

    fn request(
        &mut self,
        uri: &str,
        payload: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        self.next_id += 1;
        let id = format!("luma-{}", self.next_id);
        let mut message = serde_json::json!({ "type": "request", "id": id, "uri": uri });
        if let Some(payload) = payload {
            message["payload"] = payload;
        }
        self.control.send_text(&message.to_string())?;
        loop {
            let reply: serde_json::Value =
                serde_json::from_str(&self.control.read_text().map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            if reply["id"] == id.as_str() {
                if reply["type"] == "error" {
                    return Err(reply["error"].as_str().unwrap_or("Request failed").into());
                }
                return Ok(reply);
            }
        }
    }

    fn run(&mut self, command: &Command) -> Result<(), Run> {
        let pointer_open = self.pointer.as_mut().is_some_and(Socket::idle_and_open);
        if !self.control.idle_and_open() || !pointer_open {
            return Err(Run::Unsent("Remote interface connection went stale".into()));
        }
        self.send(command).map_err(Run::Failed)
    }

    fn send(&mut self, command: &Command) -> Result<(), String> {
        match command {
            Command::Button(name) => self
                .pointer
                .as_mut()
                .ok_or("No pointer input socket")?
                .send_text(&format!("type:button\nname:{name}\n\n")),
            Command::Text(text) => self
                .request(
                    "ssap://com.webos.service.ime/insertText",
                    Some(serde_json::json!({ "text": text, "replace": 0 })),
                )
                .map(drop),
            Command::Enter => self
                .request("ssap://com.webos.service.ime/sendEnterKey", None)
                .map(drop),
            Command::PowerOff => self.request("ssap://system/turnOff", None).map(drop),
            Command::Volume(level) => self
                .request(
                    "ssap://audio/setVolume",
                    Some(serde_json::json!({ "volume": level })),
                )
                .map(drop),
            Command::Screen(on) => self
                .request(
                    if *on {
                        "ssap://com.webos.service.tvpower/power/turnOnScreen"
                    } else {
                        "ssap://com.webos.service.tvpower/power/turnOffScreen"
                    },
                    None,
                )
                .map(drop),
            Command::Read(reply) => {
                let audio = self.request("ssap://audio/getVolume", None)?;
                let power =
                    self.request("ssap://com.webos.service.tvpower/power/getPowerState", None)?;
                let _ = reply.send(reading(&audio["payload"], &power["payload"]));
                Ok(())
            }
            Command::Wake => Ok(()),
        }
    }
}

/// Volume and screen state from the TV's answers; webOS 5 nests the volume in `volumeStatus`,
/// older systems answer flat.
fn reading(audio: &serde_json::Value, power: &serde_json::Value) -> Reading {
    let status = if audio["volumeStatus"].is_object() {
        &audio["volumeStatus"]
    } else {
        audio
    };
    let number = |value: &serde_json::Value, default: u64| {
        u8::try_from(value.as_u64().unwrap_or(default).min(255)).unwrap_or(u8::MAX)
    };
    Reading {
        volume: number(&status["volume"], 0),
        max_volume: number(&status["maxVolume"], 100).max(1),
        muted: status["muteStatus"]
            .as_bool()
            .or_else(|| status["mute"].as_bool())
            .unwrap_or(false),
        screen_off: power["state"] == "Screen Off",
    }
}

/// The pointer socket's path on the local interface; the TV may name its network address or
/// the TLS port; retain only the path and use the selected loopback transport.
fn socket_path(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    match rest.find('/') {
        Some(index) => rest[index..].to_owned(),
        None => "/".into(),
    }
}

fn save_key(path: &Path, key: &str) -> Result<(), String> {
    crate::storage::write_atomic(path, key.as_bytes())
}

#[derive(Debug)]
enum ReadError {
    InvalidOrigin,
    Other(String),
}

impl From<String> for ReadError {
    fn from(error: String) -> Self {
        Self::Other(error)
    }
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidOrigin => {
                f.write_str("Remote interface closed (code 1008: invalid origin)")
            }
            Self::Other(message) => f.write_str(message),
        }
    }
}

/// A minimal WebSocket client: text frames, masked as clients must, with ping replies.
struct Socket {
    reader: BufReader<Transport>,
}

impl Socket {
    #[cfg(test)]
    fn connect(address: &str, path: &str) -> Result<Self, String> {
        Self::connect_at(address, false, path, LocalOrigin::Localhost)
    }

    fn connect_to(endpoint: Endpoint, path: &str, origin: LocalOrigin) -> Result<Self, String> {
        Self::connect_at(endpoint.address, endpoint.secure, path, origin)
    }

    fn connect_at(
        address: &str,
        secure: bool,
        path: &str,
        origin: LocalOrigin,
    ) -> Result<Self, String> {
        let stream = Transport::connect(
            address.parse().map_err(|_| "Invalid address".to_owned())?,
            secure,
            TIMEOUT,
        )?;
        let mut key = [0; 16];
        getrandom::getrandom(&mut key).map_err(|e| e.to_string())?;
        let mut socket = Self {
            reader: BufReader::new(stream),
        };
        write!(
            socket.reader.get_mut(),
            "GET {path} HTTP/1.1\r\nHost: {address}\r\n{}Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 13\r\n\r\n",
            origin.header(),
            base64(&key)
        )
        .map_err(|e| e.to_string())?;
        let mut status = String::new();
        socket
            .reader
            .read_line(&mut status)
            .map_err(|e| e.to_string())?;
        if !status.starts_with("HTTP/1.1 101") {
            return Err(format!("Remote interface refused: {}", status.trim()));
        }
        loop {
            let mut line = String::new();
            if socket
                .reader
                .read_line(&mut line)
                .map_err(|e| e.to_string())?
                == 0
            {
                return Err("Remote interface closed".into());
            }
            if line == "\r\n" {
                break;
            }
        }
        Ok(socket)
    }

    fn send_text(&mut self, text: &str) -> Result<(), String> {
        self.send_frame(0x1, text.as_bytes())
    }

    /// Whether the idle connection is still open with nothing unread. The TV closes a quiet
    /// connection after a while (it pings, and nobody reads to answer between presses), and a
    /// write to a closed socket still succeeds once, so the press would vanish. Anything waiting
    /// (a ping, a close, a late reply) also means starting over is simpler than catching up.
    fn idle_and_open(&mut self) -> bool {
        self.reader.buffer().is_empty() && self.reader.get_mut().idle_and_open()
    }

    fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let frame = frame(opcode, payload, random_mask()?);
        self.reader
            .get_mut()
            .write_all(&frame)
            .map_err(|e| e.to_string())
    }

    fn read_text(&mut self) -> Result<String, ReadError> {
        let mut message = Vec::new();
        loop {
            let mut head = [0; 2];
            self.reader
                .read_exact(&mut head)
                .map_err(|e| e.to_string())?;
            let fin = head[0] & 0x80 != 0;
            let opcode = head[0] & 0x0f;
            let masked = head[1] & 0x80 != 0;
            let length = match head[1] & 0x7f {
                126 => {
                    let mut bytes = [0; 2];
                    self.reader
                        .read_exact(&mut bytes)
                        .map_err(|e| e.to_string())?;
                    u64::from(u16::from_be_bytes(bytes))
                }
                127 => {
                    let mut bytes = [0; 8];
                    self.reader
                        .read_exact(&mut bytes)
                        .map_err(|e| e.to_string())?;
                    u64::from_be_bytes(bytes)
                }
                length => u64::from(length),
            };
            if length > 1 << 20 {
                return Err(ReadError::Other(
                    "Remote interface message too large".into(),
                ));
            }
            let mut mask = [0; 4];
            if masked {
                self.reader
                    .read_exact(&mut mask)
                    .map_err(|e| e.to_string())?;
            }
            let mut payload = vec![0; length as usize];
            self.reader
                .read_exact(&mut payload)
                .map_err(|e| e.to_string())?;
            if masked {
                for (index, byte) in payload.iter_mut().enumerate() {
                    *byte ^= mask[index % 4];
                }
            }
            match opcode {
                0x8 => {
                    let detail = match payload.as_slice() {
                        [] => "no close code".to_owned(),
                        [_] => "invalid close payload".to_owned(),
                        [high, low, reason @ ..] => {
                            let code = u16::from_be_bytes([*high, *low]);
                            if code == 1008 && reason == b"invalid origin" {
                                return Err(ReadError::InvalidOrigin);
                            }
                            let reason = String::from_utf8_lossy(reason);
                            if reason.is_empty() {
                                format!("code {code}")
                            } else {
                                format!("code {code}: {reason}")
                            }
                        }
                    };
                    return Err(format!("Remote interface closed ({detail})").into());
                }
                0x9 => self.send_frame(0xA, &payload)?,
                0xA => {}
                0x0 | 0x1 => {
                    message.extend_from_slice(&payload);
                    if fin {
                        return String::from_utf8(message)
                            .map_err(|e| ReadError::Other(e.to_string()));
                    }
                }
                _ => {}
            }
        }
    }
}

fn random_mask() -> Result<[u8; 4], String> {
    let mut mask = [0; 4];
    getrandom::getrandom(&mut mask).map_err(|e| e.to_string())?;
    Ok(mask)
}

/// One final, masked client frame.
fn frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut frame = vec![0x80 | opcode];
    match payload.len() {
        length @ 0..=125 => frame.push(0x80 | length as u8),
        length @ 126..=0xffff => {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(length as u16).to_be_bytes());
        }
        length => {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(length as u64).to_be_bytes());
        }
    }
    frame.extend_from_slice(&mask);
    frame.extend(
        payload
            .iter()
            .enumerate()
            .map(|(index, byte)| byte ^ mask[index % 4]),
    );
    frame
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let value = chunk.iter().enumerate().fold(0u32, |value, (index, byte)| {
            value | (u32::from(*byte) << (16 - 8 * index))
        });
        for index in 0..4 {
            if index <= chunk.len() {
                out.push(ALPHABET[(value >> (18 - 6 * index)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "tv-remote-tests.rs"]
mod tests;
