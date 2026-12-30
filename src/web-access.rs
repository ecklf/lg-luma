//! Web access: Luma's settings from a paired phone or computer, without the remote.
//!
//! A device pairs once, by scanning the QR code in the TV's pairing dialog or by typing the shown
//! address and PIN. It then keeps a device key in an HttpOnly cookie and can open the page at any
//! time while web access is on. The TV stores only a SHA-256 hash of each key and lists the paired
//! devices so any of them can be removed.
//!
//! Exposure is kept small: the server is off unless the owner turns web access on, binds only the
//! TV's private network address, answers only private peers, rejects any Host or Origin other than
//! its own address (DNS rebinding, cross-site requests) and needs a custom header on every write.
//! A PIN only exists while the pairing dialog is open and locks after five wrong guesses.
//!
//! The page is served over plain HTTP: a TV has no certificate a browser would trust, and a
//! self-signed one shows a warning on every new device. Anyone who can read the home network's
//! traffic can therefore copy a device cookie. Web access is meant for a trusted home network and
//! is off by default; removing a device on the TV revokes its cookie.
use crate::companion::{
    Request, Session, error_response, local_address, local_peer, qr, read_exact, response,
    response_with,
};
use crate::model::HomeWidget;
use crate::state::unix_now;
use crate::web_settings::{
    Arrangement, Catalog, Content, ContentStatus, HomeRowsChange, InputChange, PlaybackChange,
    Settings, WidgetChange, listing, strings,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::BufReader,
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// Fixed, so a bookmark keeps working; the address changes only if the TV's IP does.
pub const PORT: u16 = 8787;
const PIN_TIME: Duration = Duration::from_secs(300);
const PIN_ATTEMPTS: u32 = 5;
pub const DEVICE_LIMIT: usize = 16;
const MAX_BODY: usize = 4096;
/// A cropped 1920×1080 photo, the same bound as the wallpaper upload.
const PHOTO_BODY: usize = 12 * 1024 * 1024;
const PHOTO_TIME: Duration = Duration::from_secs(60);
/// How long a paired-page Content mutation waits for the launcher's bounded reply.
const CONTENT_ACK_TIME: Duration = Duration::from_secs(5);
const REQUEST_TIME: Duration = Duration::from_secs(10);
/// A browser sends its request line and headers at once; a connection that trickles them
/// gives its slot back quickly.
const HEADER_TIME: Duration = Duration::from_secs(3);
const ADDRESS_CHECK: Duration = Duration::from_secs(30);
const CONNECTION_LIMIT: usize = 12;
/// Browsers open at most six connections to one host; one address cannot take every slot.
const PEER_LIMIT: usize = 6;
/// How often a waiting live preview asks the launcher whether its screen changed.
const PREVIEW_CHECK: Duration = Duration::from_millis(100);
/// A waiting live preview answers "unchanged" after this long, so connections recycle.
const PREVIEW_WAIT: Duration = Duration::from_secs(20);
const COOKIE: &str = "luma_device";
/// The pairing error the TV shows after too many wrong PINs.
pub const LOCKED: &str = "locked";
/// The TV remote's buttons, plus power off and Luma's own switcher.
fn known_key(key: &str) -> Option<&'static str> {
    crate::tv_remote::BUTTONS
        .iter()
        .map(|(page, _)| *page)
        .chain(["power", "switcher", "quick", "advanced"])
        .find(|known| *known == key)
}
const INACTIVITY: u64 = 90 * 24 * 60 * 60;
// This only limits browser storage. The TV enforces inactivity independently.
const COOKIE_AGE: u64 = 400 * 24 * 60 * 60;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Device {
    /// Only a request bearing the cookie proves the browser still has it.
    #[serde(skip)]
    pub verified: bool,
    pub id: String,
    pub name: String,
    /// Hex SHA-256 of the device key; the key itself never touches the TV's storage.
    hash: String,
    /// Unix seconds.
    pub paired: u64,
    #[serde(default)]
    pub last_seen: u64,
    #[serde(default)]
    pub last_ip: Option<IpAddr>,
}

impl Device {
    fn current(&self, now: u64) -> bool {
        now.saturating_sub(self.last_seen.max(self.paired)) < INACTIVITY
    }
}

struct Connection {
    stream: TcpStream,
    device: Option<String>,
}

/// Keep the originating pairing attached through SSAP reconnects and delayed power-off.
#[derive(Clone)]
pub struct Grant {
    shared: Arc<Mutex<Shared>>,
    epoch: u64,
    id: String,
}

impl Grant {
    pub fn valid(&self) -> bool {
        self.shared.lock().unwrap().authorized(self.epoch, &self.id)
    }

    /// Check the live settings too: a paired page can turn Full Control off
    /// while the launcher is suspended in the switcher.
    pub fn full_control(&self) -> bool {
        let shared = self.shared.lock().unwrap();
        shared.full_control() && shared.authorized(self.epoch, &self.id)
    }
}

struct Delivery {
    event: Event,
    authorization: Option<Grant>,
}

impl From<Event> for Delivery {
    fn from(event: Event) -> Self {
        Self {
            event,
            authorization: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pairing {
    /// The QR code opens the page with the PIN already filled in.
    pub session: Session,
    pub pin: String,
}

pub enum Event {
    Pairing(u64, Result<Pairing, String>),
    /// The complete editable settings after an accepted change.
    Settings(u64, Settings),
    Paired(String),
    /// Ask SDL for the current safe preview source. An unchanged Luma scene needs no drawing.
    Preview {
        known: Option<u64>,
        reply: mpsc::Sender<Result<Preview, String>>,
    },
    /// One sheet of app tiles (see `view::app_sheet`), drawn unless `known` is still current.
    AppSheet {
        page: usize,
        known: Option<u64>,
        reply: mpsc::Sender<Result<Frame, String>>,
    },
    /// New favorites, their order and hidden apps.
    Arrange(Arrangement),
    /// One input's name, visibility and icon.
    Input(InputChange),
    /// A cropped photo for the wallpaper gallery; replies with its id.
    Photo {
        bytes: Vec<u8>,
        valid: crate::wallpapers::UploadCheck,
        reply: mpsc::Sender<Result<String, String>>,
    },
    /// Removes one of the owner's own photos from the gallery.
    DeletePhoto(String),
    /// An allowlisted System action from a paired device.
    Action(String),
    /// A remote button pressed on the page (see `known_key`).
    Key(&'static str),
    /// Text for the TV's focused input field, optionally followed by Enter.
    Text(String, bool),
    /// A tap on the live picture, in the TV's 1920×1080 coordinates.
    Tap(f32, f32),
    /// Opens an app or TV input.
    Launch(String),
    /// Moves, adds, removes or resets Home widgets.
    Widgets(WidgetChange),
    LuaSnapshot(
        luma_widget_runtime::Manifest,
        mpsc::Sender<Option<crate::widgets::Snapshot>>,
    ),
    Lua(
        crate::widgets::Edit,
        mpsc::Sender<Result<serde_json::Value, &'static str>>,
    ),
    /// A widget's connection. Never logged: it can carry what the owner typed.
    Connection(
        crate::connections::WebConnection,
        mpsc::Sender<Result<serde_json::Value, &'static str>>,
    ),
    /// The complete shortcut tile list after a change from the page.
    Tiles(Vec<crate::model::CustomTile>),
    /// A place from the page's search, or `None` to remove the weather location.
    WeatherLocation(HomeWidget, Option<crate::weather::Location>),
    /// Volume, screen or sleep timer changes from the page, answered with the TV's state.
    Tv(TvChange, mpsc::Sender<TvAnswer>),
    /// Jellyfin playback default chosen on the page.
    JellyfinPlayback {
        app_id: String,
        expected: Content,
        reply: mpsc::Sender<ContentReply>,
    },
    /// Jellyfin Home row toggles chosen on the page.
    JellyfinHomeRows {
        rows: crate::model::JellyfinHomeRows,
        expected: Content,
        reply: mpsc::Sender<ContentReply>,
    },
    /// Jellyfin sign-out from the page; same transition as the TV's Sign out.
    JellyfinSignOut {
        reply: mpsc::Sender<ContentReply>,
    },
}

/// The launcher's bounded answer to one paired-page Content request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentReply {
    Updated,
    Conflict,
    Unavailable,
    SignOutFailed,
}

/// What the page changes on the TV through its remote interface; all optional, an empty change
/// only reads the state.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TvChange {
    pub volume: Option<u8>,
    /// `false` turns only the picture off.
    pub screen: Option<bool>,
    /// Minutes until the TV turns off; 0 cancels the timer.
    pub sleep: Option<u32>,
}

/// The launcher's answer to a `TvChange`: the sleep timer it keeps, and the TV's reading once the
/// remote interface has it (the sender is dropped when the interface is not ready).
pub struct TvAnswer {
    pub sleep_left: Option<Duration>,
    pub reading: mpsc::Receiver<crate::tv_remote::Reading>,
}

/// The longest sleep timer the page offers, in minutes.
pub const SLEEP_MAX: u32 = 240;

/// A preview answer: the scene's fingerprint and, unless unchanged, its pixels.
pub struct Frame {
    pub key: u64,
    /// Whether Luma is what the TV shows; otherwise the picture is Luma's Home behind an app.
    pub on_screen: bool,
    pub image: Option<image::RgbaImage>,
}

/// SDL decides the source and privacy gate. The HTTP worker performs TV capture.
pub enum Preview {
    Luma(Frame),
    /// Foreground dock pixels are tappable, but require Full Control like the TV display.
    Switcher(Frame),
    Display,
}

#[cfg(test)]
#[path = "web-preview-tests.rs"]
mod preview_tests;

struct Pin {
    code: String,
    attempts: u32,
    expires: Instant,
}

#[derive(Default)]
struct Shared {
    runtime: String,
    stock_search: Option<crate::markets::SearchClient>,
    stop: bool,
    enabled: bool,
    /// Nonzero while the TV shows the pairing dialog; changes for every dialog opened.
    pairing: u64,
    pin: Option<Pin>,
    /// Too many wrong PINs: pairing waits until the dialog is opened again on the TV.
    locked: bool,
    settings: Settings,
    revision: u64,
    acknowledged: u64,
    /// Client-visible Content revision, separate from the settings revision/event dedup.
    content_revision: u64,
    devices: Vec<Device>,
    devices_changed: bool,
    connections: BTreeMap<SocketAddr, Connection>,
    epoch: u64,
    uploading: bool,
    catalog: Catalog,
    /// The last preview, encoded once and served until the scene changes.
    preview: Option<Picture>,
    display_attempt: Option<Instant>,
    display_error: Option<String>,
    /// An arrangement or input change from the page the launcher has not applied yet.
    arranging: bool,
    inputting: bool,
    locating: bool,
    tiling: bool,
    /// The page's last place search; the page chooses among these by position.
    /// Kept per device, so two pages searching at once each choose from their own list.
    places: BTreeMap<String, Vec<crate::weather::Location>>,
    sheets: std::collections::BTreeMap<usize, Picture>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Luma,
    Switcher,
    Display,
}

#[derive(Clone)]
struct Picture {
    key: u64,
    on_screen: bool,
    jpeg: Arc<Vec<u8>>,
    /// When the launcher last confirmed this is still the scene.
    checked: Instant,
    source: Source,
    captured: Instant,
}

pub struct Service {
    shared: Arc<Mutex<Shared>>,
    /// The TV's language for messages, readable while `shared` is locked.
    language: Arc<AtomicUsize>,
    path: PathBuf,
    wake: mpsc::Sender<()>,
    receiver: mpsc::Receiver<Delivery>,
    deferred: Option<Delivery>,
    enabled: bool,
    pairing: bool,
    generation: u64,
    /// The newest settings revision the launcher has applied.
    applied: u64,
}

impl Service {
    /// `weather` looks up places for the page's weather location search.
    pub fn new(
        path: PathBuf,
        tv_preferences: Option<&std::path::Path>,
        loopback_only: bool,
        weather: crate::weather_service::Client,
        stock_search: Option<crate::markets::SearchClient>,
    ) -> Result<Self, String> {
        let weather = Arc::new(weather);
        let language = Arc::new(AtomicUsize::new(0));
        let worker_language = language.clone();
        let devices = load_devices(&path);
        // Capture the running process, not appinfo.json from a possibly newer installation.
        // Desktop and custom preference paths can include personal directory names.
        let mut runtime = format!(
            "Luma {} · {}",
            env!("CARGO_PKG_VERSION"),
            option_env!("LUMA_REVISION").unwrap_or("local")
        );
        if let Some(preferences) = tv_preferences {
            if let Ok(exe) = std::env::current_exe() {
                runtime.push_str(&format!("\nexe: {}", exe.display()));
            }
            runtime.push_str(&format!("\npreferences: {}", preferences.display()));
        }
        let shared = Arc::new(Mutex::new(Shared {
            devices,
            runtime,
            stock_search,
            ..Shared::default()
        }));
        let worker_shared = shared.clone();
        let worker_path = path.clone();
        let (sender, receiver) = mpsc::sync_channel(8);
        let (wake, updates) = mpsc::channel();
        thread::Builder::new()
            .name("luma-web-access".into())
            .spawn(move || {
                worker(
                    worker_shared,
                    worker_path,
                    sender,
                    weather,
                    worker_language,
                    &updates,
                    loopback_only,
                )
            })
            .map_err(|e| format!("Could not start web access worker: {e}"))?;
        Ok(Self {
            shared,
            language,
            path,
            wake,
            receiver,
            deferred: None,
            enabled: false,
            pairing: false,
            generation: 0,
            applied: 0,
        })
    }

    /// Called every frame: whether web access is on, whether the pairing dialog is showing,
    /// and the TV's current settings for pages that load next.
    pub fn sync(&mut self, enabled: bool, pairing: bool, settings: &Settings, catalog: &Catalog) {
        let pairing = enabled && pairing;
        self.language
            .store(settings.language.index(), Ordering::Relaxed);
        let mut shared = self.shared.lock().unwrap();
        if shared.catalog.assets_root != catalog.assets_root {
            shared.catalog.assets_root.clone_from(&catalog.assets_root);
        }
        // A change from the page stays visible until the launcher has applied it.
        if shared.catalog.backgrounds != catalog.backgrounds {
            shared.catalog.backgrounds = catalog.backgrounds.clone();
        }
        if !shared.arranging && shared.catalog.library != catalog.library {
            shared.catalog.library = catalog.library.clone();
        }
        if !shared.inputting && shared.catalog.inputs != catalog.inputs {
            shared.catalog.inputs = catalog.inputs.clone();
        }
        if shared.catalog.inputs_ready != catalog.inputs_ready {
            shared.catalog.inputs_ready = catalog.inputs_ready;
        }
        if !shared.locating && shared.catalog.weather_location != catalog.weather_location {
            shared.catalog.weather_location = catalog.weather_location.clone();
        }
        if !shared.tiling && shared.catalog.tiles != catalog.tiles {
            shared.catalog.tiles = catalog.tiles.clone();
        }
        if shared.catalog.system != catalog.system {
            shared.catalog.system = catalog.system.clone();
        }
        shared.remote_status(catalog.tv_remote, &catalog.tv_remote_error);
        if shared.catalog.widgets != catalog.widgets {
            shared.catalog.widgets = catalog.widgets.clone();
        }
        shared.sync_content(&catalog.content);
        // A change from the phone stays authoritative until the launcher has applied it.
        if shared.revision == shared.acknowledged && shared.settings != *settings {
            if shared.settings.tv_remote != settings.tv_remote {
                shared.preview = None;
            }
            shared.settings = settings.clone();
        }
        if enabled == self.enabled && pairing == self.pairing {
            return;
        }
        self.enabled = enabled;
        shared.enabled = enabled;
        if !enabled {
            shared.epoch += 1;
            shared.preview = None;
            shared.disconnect(None, None);
        }
        if pairing != self.pairing {
            self.pairing = pairing;
            if pairing {
                self.generation += 1;
                shared.pairing = self.generation;
            } else {
                shared.pairing = 0;
                shared.pin = None;
            }
        }
        drop(shared);
        let _ = self.wake.send(());
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether a settings change from the page is newer than every one applied so far. Two
    /// saves can reach the launcher out of order; the older one is then skipped.
    pub fn newer(&mut self, revision: u64) -> bool {
        let newer = revision > self.applied;
        self.applied = self.applied.max(revision);
        newer
    }

    pub fn acknowledge(&self, revision: u64) {
        let mut shared = self.shared.lock().unwrap();
        shared.acknowledged = shared.acknowledged.max(revision.min(shared.revision));
    }

    /// The launcher applied the page's arrangement; its own state is authoritative again.
    pub fn arranged(&self) {
        self.shared.lock().unwrap().arranging = false;
    }

    pub fn inputs_applied(&self) {
        self.shared.lock().unwrap().inputting = false;
    }

    pub fn location_applied(&self) {
        self.shared.lock().unwrap().locating = false;
    }

    pub fn tiles_applied(&self) {
        self.shared.lock().unwrap().tiling = false;
    }

    /// The launcher changed Content state; bump the revision before any waiting reply reads it.
    pub fn content_synced(&self, content: &Content) {
        self.shared.lock().unwrap().sync_content(content);
    }

    pub fn devices(&self) -> Vec<Device> {
        self.shared.lock().unwrap().devices.clone()
    }

    pub fn changed_devices(&self) -> Option<Vec<Device>> {
        let mut shared = self.shared.lock().unwrap();
        std::mem::take(&mut shared.devices_changed).then(|| shared.devices.clone())
    }

    pub fn forget(&self, id: Option<&str>) -> Result<(), String> {
        self.shared.lock().unwrap().revoke(&self.path, id, None)
    }

    /// The switcher keeps the TV connection current without rebuilding the launcher catalog.
    pub fn remote_status(&self, status: crate::tv_remote::Status, error: Option<String>) {
        self.shared.lock().unwrap().remote_status(status, &error);
    }

    /// A launcher-only request ends the modal. Return it first, preserving
    /// its grant for the same authorization check as a newly arrived request.
    pub fn defer(&mut self, event: Event, authorization: Option<Grant>) {
        debug_assert!(self.deferred.is_none());
        self.deferred = Some(Delivery {
            event,
            authorization,
        });
    }

    // Recheck at the SDL boundary too: a request may already be queued when access ends.
    pub fn next_event(&mut self) -> Option<(Event, Option<Grant>)> {
        while let Some(delivery) = self
            .deferred
            .take()
            .or_else(|| self.receiver.try_recv().ok())
        {
            if let Some(event) = self.accept(delivery) {
                return Some(event);
            }
        }
        None
    }

    fn accept(&self, delivery: Delivery) -> Option<(Event, Option<Grant>)> {
        let event = delivery.event;
        if let Some(grant) = &delivery.authorization {
            let mut shared = self.shared.lock().unwrap();
            if !shared.authorized(grant.epoch, &grant.id) {
                // Release optimistic snapshots so the next sync restores the TV's state.
                match event {
                    Event::Settings(revision, _) => {
                        shared.acknowledged = shared.acknowledged.max(revision)
                    }
                    Event::Arrange(_) => shared.arranging = false,
                    Event::Input(_) => shared.inputting = false,
                    Event::WeatherLocation(..) => shared.locating = false,
                    Event::Tiles(_) => shared.tiling = false,
                    _ => {}
                }
                return None;
            }
        }
        Some((event, delivery.authorization))
    }
}

impl Shared {
    /// Keep the paired page's Content snapshot and revision in step with the launcher.
    fn sync_content(&mut self, content: &Content) {
        if self.catalog.content != *content {
            self.catalog.content = content.clone();
            self.content_revision += 1;
        }
    }

    fn remote_status(&mut self, status: crate::tv_remote::Status, error: &Option<String>) {
        if self.catalog.tv_remote != status {
            self.catalog.tv_remote = status;
            self.preview = None;
        }
        if self.catalog.tv_remote_error != *error {
            self.catalog.tv_remote_error.clone_from(error);
        }
    }

    fn full_control(&self) -> bool {
        self.settings.web_access
            && self.settings.tv_remote
            && self.catalog.tv_remote == crate::tv_remote::Status::Ready
    }

    fn listing(&self) -> serde_json::Value {
        let mut body = listing(&self.settings, &self.catalog, self.content_revision);
        body["runtime"] = serde_json::json!(self.runtime);
        body
    }

    fn authorized(&self, epoch: u64, id: &str) -> bool {
        self.enabled
            && !self.stop
            && self.epoch == epoch
            && self
                .devices
                .iter()
                .any(|d| d.id == id && d.current(unix_now()))
    }

    fn disconnect(&self, id: Option<&str>, except: Option<SocketAddr>) {
        for (peer, connection) in &self.connections {
            if Some(*peer) != except && (id.is_none() || connection.device.as_deref() == id) {
                let _ = connection.stream.shutdown(std::net::Shutdown::Both);
            }
        }
    }

    // Commit first. A failed write must never make the UI claim a durable removal.
    fn revoke(
        &mut self,
        path: &Path,
        id: Option<&str>,
        except: Option<SocketAddr>,
    ) -> Result<(), String> {
        let mut next = self.devices.clone();
        next.retain(|d| id.is_some_and(|id| d.id != id));
        save_devices(path, &next)?;
        self.devices = next;
        self.devices_changed = true;
        self.places.retain(|key, _| id.is_some_and(|id| id != key));
        self.disconnect(id, except);
        Ok(())
    }

    fn expire(&mut self, now: u64) {
        for d in &self.devices {
            if !d.current(now) {
                self.disconnect(Some(&d.id), None);
            }
        }
        let before = self.devices.len();
        self.devices.retain(|d| d.current(now));
        self.devices_changed |= before != self.devices.len();
        self.places
            .retain(|id, _| self.devices.iter().any(|d| &d.id == id));
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let mut shared = self.shared.lock().unwrap();
        shared.stop = true;
        shared.disconnect(None, None);
        let _ = self.wake.send(());
    }
}

fn load_devices(path: &Path) -> Vec<Device> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<Device>>(&bytes).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d.current(unix_now()))
        .collect()
}

fn save_devices(path: &Path, devices: &[Device]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(devices).map_err(|e| e.to_string())?;
    crate::storage::write_atomic(path, &bytes)
}

fn random_bytes<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    getrandom::getrandom(&mut bytes)
        .map_err(|e| format!("Secure random source unavailable: {e}"))?;
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Compares secrets without stopping at the first difference; lengths are not secret.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |diff, (x, y)| diff | (x ^ y)) == 0
}

fn key_hash(key: &str) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, key.as_bytes()).as_ref())
}

/// Six digits, uniformly drawn.
fn new_pin() -> Result<String, String> {
    loop {
        let value = u32::from_le_bytes(random_bytes::<4>()?);
        // Reject the top remainder to avoid modulo bias.
        if value < u32::MAX - u32::MAX % 1_000_000 {
            return Ok(format!("{:06}", value % 1_000_000));
        }
    }
}

fn pairing_for(address: SocketAddr, pin: &str) -> Result<Pairing, String> {
    // The fragment never leaves the phone's browser, so the PIN is not sent in the request line.
    let session = qr(format!("http://{address}/#pin={pin}"))?;
    Ok(Pairing {
        session,
        pin: pin.to_owned(),
    })
}

fn issue_pin(shared: &mut Shared) -> Result<String, String> {
    let code = new_pin()?;
    shared.pin = Some(Pin {
        code: code.clone(),
        attempts: 0,
        expires: Instant::now() + PIN_TIME,
    });
    Ok(code)
}

fn bind(ip: std::net::Ipv4Addr) -> Result<(TcpListener, SocketAddr), String> {
    let listener = TcpListener::bind((ip, PORT))
        .map_err(|e| format!("Port {PORT} on the TV is unavailable: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    Ok((listener, address))
}

fn worker(
    shared: Arc<Mutex<Shared>>,
    path: PathBuf,
    sender: mpsc::SyncSender<Delivery>,
    weather: Arc<crate::weather_service::Client>,
    language: Arc<AtomicUsize>,
    wake: &mpsc::Receiver<()>,
    loopback_only: bool,
) {
    let mut listener: Option<(TcpListener, SocketAddr)> = None;
    let mut bind_error: Option<String> = None;
    let mut checked: Option<Instant> = None;
    let mut handled_pairing = 0;
    let mut busy_until = Instant::now();
    let active = Arc::new(AtomicUsize::new(0));
    let peers: Arc<Mutex<BTreeMap<IpAddr, usize>>> = Arc::default();
    let capture = Arc::new(Mutex::new(()));
    loop {
        let (stop, enabled, pairing) = {
            let shared = shared.lock().unwrap();
            (shared.stop, shared.enabled, shared.pairing)
        };
        if stop {
            break;
        }
        if !enabled {
            listener = None;
            checked = None;
            handled_pairing = 0;
            if wake.recv().is_err() {
                break;
            }
            continue;
        }
        // Follow the TV to a new address (DHCP renewal, Wi-Fi to Ethernet).
        if checked.is_none_or(|at| at.elapsed() >= ADDRESS_CHECK) {
            checked = Some(Instant::now());
            shared.lock().unwrap().expire(unix_now());
            match local_address(loopback_only) {
                Ok(ip)
                    if listener
                        .as_ref()
                        .is_none_or(|(_, address)| address.ip() != IpAddr::V4(ip)) =>
                {
                    listener = None;
                    match bind(ip) {
                        Ok(bound) => {
                            listener = Some(bound);
                            bind_error = None;
                        }
                        Err(error) => {
                            eprintln!("Luma web access: {error}");
                            bind_error = Some(error);
                        }
                    }
                    // A dialog that is open shows the new address.
                    handled_pairing = 0;
                }
                Ok(_) => {}
                Err(error) => {
                    listener = None;
                    bind_error = Some(error);
                    handled_pairing = 0;
                }
            }
        }
        if pairing == 0 {
            handled_pairing = 0;
        } else if pairing != handled_pairing {
            handled_pairing = pairing;
            let result = match &listener {
                Some((_, address)) => {
                    let mut current = shared.lock().unwrap();
                    if current.pairing != pairing || !current.enabled {
                        continue;
                    }
                    current.locked = false;
                    issue_pin(&mut current).and_then(|pin| pairing_for(*address, &pin))
                }
                None => Err(bind_error
                    .clone()
                    .unwrap_or_else(|| "Web access is unavailable".into())),
            };
            if sender.send(Event::Pairing(pairing, result).into()).is_err() {
                break;
            }
        }
        let Some((server, address)) = &listener else {
            match wake.recv_timeout(Duration::from_secs(5)) {
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => checked = None,
            }
            continue;
        };
        match server.accept() {
            Ok((mut stream, peer)) => {
                if !local_peer(peer.ip()) {
                    continue;
                }
                crate::companion::blocking(&stream);
                busy_until = Instant::now() + Duration::from_secs(5);
                // A waiting live preview must not hold up saving, so each connection gets its
                // own thread, a few at a time.
                if active.load(Ordering::Acquire) >= CONNECTION_LIMIT
                    || !take_slot(&peers, peer.ip())
                {
                    let _ = error_response(&mut stream, "503 Service Unavailable", "Busy");
                    continue;
                }
                let Ok(socket) = stream.try_clone() else {
                    give_slot(&peers, peer.ip());
                    continue;
                };
                let mut current = shared.lock().unwrap();
                if !current.enabled || current.stop {
                    give_slot(&peers, peer.ip());
                    continue;
                }
                current.connections.insert(
                    peer,
                    Connection {
                        stream: socket,
                        device: None,
                    },
                );
                let epoch = current.epoch;
                drop(current);
                active.fetch_add(1, Ordering::AcqRel);
                let context = Context {
                    shared: shared.clone(),
                    path: path.clone(),
                    sender: sender.clone(),
                    weather: weather.clone(),
                    language: language.clone(),
                    address: *address,
                    capture: capture.clone(),
                    epoch,
                    peer,
                };
                let finished = active.clone();
                let slots = peers.clone();
                let spawned = thread::Builder::new()
                    .name("luma-web-request".into())
                    .spawn(move || {
                        if let Err(error) = serve(&mut stream, &context) {
                            eprintln!("Luma web access: {error}");
                        }
                        context.shared.lock().unwrap().connections.remove(&peer);
                        give_slot(&slots, peer.ip());
                        finished.fetch_sub(1, Ordering::AcqRel);
                    });
                if spawned.is_err() {
                    shared.lock().unwrap().connections.remove(&peer);
                    give_slot(&peers, peer.ip());
                    active.fetch_sub(1, Ordering::AcqRel);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                // Poll quickly while a page is talking to the TV, rarely when idle.
                let pause = if Instant::now() < busy_until {
                    Duration::from_millis(25)
                } else {
                    Duration::from_millis(250)
                };
                if let Err(mpsc::RecvTimeoutError::Disconnected) = wake.recv_timeout(pause) {
                    break;
                }
            }
            Err(error) => {
                eprintln!("Luma web access server: {error}");
                listener = None;
                checked = None;
                thread::sleep(Duration::from_secs(1));
            }
        }
    }
}

/// Counts one more connection from `peer`, unless it already has `PEER_LIMIT`.
fn take_slot(peers: &Mutex<BTreeMap<IpAddr, usize>>, peer: IpAddr) -> bool {
    let mut peers = peers.lock().unwrap();
    let count = peers.entry(peer).or_default();
    if *count >= PEER_LIMIT {
        return false;
    }
    *count += 1;
    true
}

fn give_slot(peers: &Mutex<BTreeMap<IpAddr, usize>>, peer: IpAddr) {
    let mut peers = peers.lock().unwrap();
    if let Some(count) = peers.get_mut(&peer) {
        *count -= 1;
        if *count == 0 {
            peers.remove(&peer);
        }
    }
}

struct Context {
    shared: Arc<Mutex<Shared>>,
    path: PathBuf,
    sender: mpsc::SyncSender<Delivery>,
    weather: Arc<crate::weather_service::Client>,
    language: Arc<AtomicUsize>,
    address: SocketAddr,
    /// Held while asking the launcher for a picture: pages waiting at the same time share one
    /// capture, and an older picture can never replace a newer one.
    capture: Arc<Mutex<()>>,
    peer: SocketAddr,
    epoch: u64,
}

impl Context {
    fn full_control_authorized(&self) -> bool {
        let shared = self.shared.lock().unwrap();
        shared.full_control()
            && shared
                .connections
                .get(&self.peer)
                .and_then(|connection| connection.device.as_deref())
                .is_some_and(|id| shared.authorized(self.epoch, id))
    }

    fn send(&self, event: Event) -> Result<(), String> {
        let shared = self.shared.lock().unwrap();
        let id = shared
            .connections
            .get(&self.peer)
            .and_then(|c| c.device.clone())
            .ok_or("Device disconnected")?;
        let authorization = Some(Grant {
            shared: self.shared.clone(),
            epoch: self.epoch,
            id,
        });
        drop(shared);
        self.sender
            .send(Delivery {
                event,
                authorization,
            })
            .map_err(|_| "Launcher stopped".to_owned())
    }

    // Associate the socket before reading any protected body. Persist activity at most
    // once per hour per device (or when its address changes) to limit flash writes.
    fn authorize(&self, request: &Request) -> bool {
        let mut shared = self.shared.lock().unwrap();
        if self.epoch != shared.epoch {
            return false;
        }
        let Some(id) = device(request, &shared).map(|d| d.id.clone()) else {
            return false;
        };
        let Some(connection) = shared.connections.get_mut(&self.peer) else {
            return false;
        };
        connection.device = Some(id.clone());
        let now = unix_now();
        let d = shared.devices.iter_mut().find(|d| d.id == id).unwrap();
        let address = Some(self.peer.ip());
        if !d.verified || d.last_seen < now || d.last_ip != address {
            d.verified = true;
            let persist = d.last_seen / 3600 != now / 3600 || d.last_ip != address;
            d.last_seen = now;
            d.last_ip = address;
            shared.devices_changed = true;
            if persist && let Err(error) = save_devices(&self.path, &shared.devices) {
                eprintln!("Luma web access: {error}");
            }
        }
        true
    }

    fn language(&self) -> crate::i18n::Language {
        let index = self.language.load(Ordering::Relaxed);
        crate::i18n::Language::ALL[index.min(crate::i18n::Language::ALL.len() - 1)]
    }
}

/// The bundled input icons, by route.
fn input_icon(route: &str) -> Option<&'static [u8]> {
    macro_rules! icons {
        ($($name:literal),*) => {
            match route {
                $(concat!("/icon/input-", $name, ".svg") => {
                    Some(include_bytes!(concat!("../assets/ui-icons/input-", $name, ".svg")))
                })*
                _ => None,
            }
        };
    }
    icons!(
        "hdmi",
        "usb",
        "apple-tv",
        "computer",
        "console",
        "playstation",
        "shield",
        "steam",
        "streamer",
        "switch",
        "switch2",
        "sony",
        "dvd",
        "blu-ray",
        "disk",
        "xbox"
    )
}

fn json(stream: &mut TcpStream, status: &str, body: &serde_json::Value) -> Result<(), String> {
    response(
        stream,
        status,
        "application/json; charset=utf-8",
        body.to_string().as_bytes(),
    )
}

fn credentials(request: &Request) -> Option<(&str, &str)> {
    request
        .headers
        .get("cookie")?
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE)?
        .1
        .split_once('.')
}

fn device_cookie(id: &str, key: &str) -> String {
    format!(
        "Set-Cookie: {COOKIE}={id}.{key}; Path=/; Max-Age={COOKIE_AGE}; HttpOnly; SameSite=Strict\r\n"
    )
}

/// The paired device a request's cookie belongs to, while web access is on: a request that
/// was already being read when the owner turned web access off is refused.
fn device<'a>(request: &Request, shared: &'a Shared) -> Option<&'a Device> {
    if !shared.enabled || shared.stop {
        return None;
    }
    let (id, key) = credentials(request)?;
    let device = shared
        .devices
        .iter()
        .find(|device| device.id == id && device.current(unix_now()))?;
    same(key_hash(key).as_bytes(), device.hash.as_bytes()).then_some(device)
}

fn serve(stream: &mut TcpStream, context: &Context) -> Result<(), String> {
    stream
        .set_read_timeout(Some(Duration::from_millis(100)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + REQUEST_TIME;
    // Turning web access off also ends requests that are still arriving.
    let valid = || {
        let shared = context.shared.lock().unwrap();
        shared.enabled && !shared.stop && shared.epoch == context.epoch
    };
    let mut reader = BufReader::new(&mut *stream);
    let request = match crate::companion::request(
        &mut reader,
        &valid,
        Instant::now() + HEADER_TIME,
        PHOTO_BODY,
        "Image exceeds 12 MiB",
    ) {
        Ok(request) => request,
        Err(error) => {
            drop(reader);
            return refuse(stream, context, "400 Bad Request", &error);
        }
    };
    // Only the TV's own address: a rebinding domain or another site is turned away.
    if request.foreign(&context.address.to_string()) {
        drop(reader);
        return refuse(
            stream,
            context,
            "403 Forbidden",
            "Open the address shown on your TV",
        );
    }
    let route = request
        .target
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_owned();
    if route.starts_with("/api/")
        && !matches!(route.as_str(), "/api/strings" | "/api/pair")
        && !context.authorize(&request)
    {
        drop(reader);
        return unpaired(stream, context);
    }
    if request.method == "GET" && request.length == 0 {
        drop(reader);
        if route == "/api/strings" {
            // The pairing page speaks the TV's language before the device is trusted.
            let language = context.shared.lock().unwrap().settings.language;
            return json(stream, "200 OK", &strings(language));
        }
        if let Some(api) = route.strip_prefix("/api/") {
            let shared = context.shared.lock().unwrap();
            let Some(device) = device(&request, &shared).cloned() else {
                drop(shared);
                return json(
                    stream,
                    "401 Unauthorized",
                    &serde_json::json!({ "error": "Pair this device first.", "pair": true }),
                );
            };
            if api == "tv-status" {
                let status = serde_json::json!({"enabled": shared.settings.tv_remote, "status": shared.catalog.tv_remote, "error": shared.catalog.tv_remote_error, "runtime": shared.runtime});
                drop(shared);
                return json(stream, "200 OK", &status);
            }
            if api == "settings" {
                let mut body = shared.listing();
                body["device"] = serde_json::json!(device.name);
                drop(shared);
                // Refresh the browser's storage lifetime on authenticated page
                // loads. The server still enforces inactivity and revocation.
                let (_, key) = credentials(&request).expect("authenticated cookie");
                return response_with(
                    stream,
                    "200 OK",
                    "application/json; charset=utf-8",
                    &device_cookie(&device.id, key),
                    body.to_string().as_bytes(),
                );
            }
            if api == "whats-new" {
                let language = shared.settings.language;
                drop(shared);
                return json(stream, "200 OK", &crate::whats_new::web_guide(language));
            }
            if let Some(index) = api.strip_prefix("whats-new/") {
                use crate::whats_new::{SLIDES, Visual};
                // Resolve only a slide index, never a filename supplied by the browser.
                let slide = index.parse::<usize>().ok().and_then(|i| SLIDES.get(i));
                let root = shared.catalog.assets_root.clone();
                drop(shared);
                match slide.map(|s| &s.visual) {
                    Some(Visual::Screenshot(path)) => {
                        if let Ok(bytes) = std::fs::read(root.join(path)) {
                            return response(stream, "200 OK", "image/jpeg", &bytes);
                        }
                    }
                    Some(Visual::SignOff) => {
                        return response(
                            stream,
                            "200 OK",
                            "image/svg+xml",
                            include_bytes!("../assets/ui-icons/signature.svg"),
                        );
                    }
                    _ => {}
                }
                return refuse(stream, context, "404 Not Found", "Not found");
            }
            if let Some(id) = api.strip_prefix("thumbnail/") {
                // Only files from the catalog; the id is never used as a path.
                let path = shared
                    .catalog
                    .backgrounds
                    .iter()
                    .find(|background| background.id == id)
                    .map(|background| background.thumbnail.clone());
                drop(shared);
                return match path.and_then(|path| std::fs::read(path).ok()) {
                    Some(bytes) => response(stream, "200 OK", "image/jpeg", &bytes),
                    None => refuse(stream, context, "404 Not Found", "Not found"),
                };
            }
            drop(shared);
            if matches!(api, "apps.jpg" | "preview.jpg") {
                let query = request
                    .target
                    .split_once('?')
                    .map_or("", |(_, query)| query);
                let value = |name: &str| {
                    query
                        .split('&')
                        .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
                };
                let known = value("known").and_then(|key| key.parse().ok());
                if api == "apps.jpg" {
                    let page = value("page")
                        .and_then(|page| page.parse().ok())
                        .unwrap_or(0);
                    return sheet(stream, context, page, known);
                }
                return preview(stream, context, &request, known, value("wait") == Some("1"));
            }
            return refuse(stream, context, "404 Not Found", "Not found");
        }
        if let Some(path) = route.strip_prefix('/')
            && let Some((kind, body)) = crate::bundle::Page::Remote.asset(path)
        {
            return response(stream, "200 OK", kind, &body);
        }
        let (kind, body): (&str, &[u8]) = match route.as_str() {
            "/inter.woff2" => (
                "font/woff2",
                include_bytes!("../assets/fonts/inter-latin.woff2"),
            ),
            "/manifest.webmanifest" => (
                "application/manifest+json",
                include_bytes!("../assets/web-access/manifest.webmanifest"),
            ),
            "/icon-180.png" => (
                "image/png",
                include_bytes!("../assets/web-access/icon-180.png"),
            ),
            "/icon-192.png" => (
                "image/png",
                include_bytes!("../assets/web-access/icon-192.png"),
            ),
            "/icon-512.png" => (
                "image/png",
                include_bytes!("../assets/web-access/icon-512.png"),
            ),
            // Luma's own interface icons for the page's buttons.
            "/icon/bell.svg" => (
                "image/svg+xml",
                include_bytes!("../assets/ui-icons/bell.svg"),
            ),
            "/icon/heart.svg" => (
                "image/svg+xml",
                include_bytes!("../assets/ui-icons/heart.svg"),
            ),
            "/icon/heart-filled.svg" => (
                "image/svg+xml",
                include_bytes!("../assets/ui-icons/heart-filled.svg"),
            ),
            "/icon/eye.svg" => (
                "image/svg+xml",
                include_bytes!("../assets/ui-icons/eye.svg"),
            ),
            "/icon/eye-off.svg" => (
                "image/svg+xml",
                include_bytes!("../assets/ui-icons/eye-off.svg"),
            ),
            "/icon/remote-control.svg" => (
                "image/svg+xml",
                include_bytes!("../assets/ui-icons/remote-control.svg"),
            ),
            "/icon/house.svg" => (
                "image/svg+xml",
                include_bytes!("../assets/web-access/house.svg"),
            ),
            "/icon/left.svg" => (
                "image/svg+xml",
                include_bytes!("../assets/ui-icons/left.svg"),
            ),
            route if route.starts_with("/icon/tile-") => {
                let icon = route
                    .strip_prefix("/icon/tile-")
                    .and_then(|icon| icon.strip_suffix(".svg"))
                    .unwrap_or_default();
                match crate::tile_editor::icon_svg(icon) {
                    "" => return refuse(stream, context, "404 Not Found", "Not found"),
                    svg => ("image/svg+xml", svg.as_bytes()),
                }
            }
            route if route.starts_with("/icon/input-") => match input_icon(route) {
                Some(svg) => ("image/svg+xml", svg),
                None => return refuse(stream, context, "404 Not Found", "Not found"),
            },
            _ => return refuse(stream, context, "404 Not Found", "Not found"),
        };
        return response(stream, "200 OK", kind, body);
    }
    // A plain form or image request from another page cannot set this header.
    if request.method != "POST"
        || request.headers.get("x-luma-request").map(String::as_str) != Some("1")
    {
        drop(reader);
        return refuse(stream, context, "403 Forbidden", "Invalid request");
    }
    let kind = request.headers.get("content-type").map(|value| {
        value
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_owned()
    });
    if route == "/api/photo" {
        if kind.as_deref() != Some("image/jpeg") {
            drop(reader);
            return refuse(stream, context, "415 Unsupported Media Type", "Send a JPEG");
        }
        {
            let mut shared = context.shared.lock().unwrap();
            if shared.uploading {
                drop(shared);
                drop(reader);
                return refuse(stream, context, "503 Service Unavailable", "Busy");
            }
            shared.uploading = true;
        }
        let mut body = vec![0; request.length];
        let read = read_exact(&mut reader, &mut body, &valid, Instant::now() + PHOTO_TIME);
        drop(reader);
        let result = read.and_then(|()| add_photo(stream, context, &request, body));
        context.shared.lock().unwrap().uploading = false;
        return result;
    }
    // A 4 KiB text edit may expand sixfold through JSON escaping.
    let limit = if route == "/api/lua" {
        128 * 1024
    } else if route == "/api/action" || route == "/api/connection" {
        6 * 4096 + 128
    } else {
        MAX_BODY
    };
    if request.length > limit {
        drop(reader);
        return refuse(
            stream,
            context,
            "413 Content Too Large",
            "Request too large",
        );
    }
    if kind.as_deref() != Some("application/json") {
        drop(reader);
        return refuse(stream, context, "415 Unsupported Media Type", "Send JSON");
    }
    let mut body = vec![0; request.length];
    read_exact(&mut reader, &mut body, &valid, deadline)?;
    drop(reader);
    match route.as_str() {
        "/api/pair" => pair(stream, context, &body),
        "/api/settings" => save(stream, context, &request, &body),
        "/api/apps" => arrange(stream, context, &request, &body),
        "/api/inputs" => change_input(stream, context, &request, &body),
        "/api/stocks" => search_stocks(stream, context, &request, &body),
        "/api/places" => search_places(stream, context, &request, &body),
        "/api/location" => choose_place(stream, context, &request, &body),
        "/api/photo/delete" => delete_photo(stream, context, &request, &body),
        "/api/action" => system_action(stream, context, &request, &body),
        "/api/widgets" => change_widgets(stream, context, &request, &body),
        "/api/lua" => edit_lua(stream, context, &request, &body),
        "/api/connection" => change_connection(stream, context, &request, &body),
        "/api/key" | "/api/tap" | "/api/launch" => remote(stream, context, &request, &route, &body),
        "/api/text" => send_text(stream, context, &request, &body),
        "/api/tv" => tv_state(stream, context, &request, &body),
        "/api/tiles/save" | "/api/tiles/remove" | "/api/tiles/send" => {
            edit_tile(stream, context, &request, &route, &body)
        }
        "/api/content/jellyfin/playback" => jellyfin_playback(stream, context, &request, &body),
        "/api/content/jellyfin/home-rows" => jellyfin_home_rows(stream, context, &request, &body),
        "/api/content/jellyfin/signout" => jellyfin_signout(stream, context, &request, &body),
        "/api/forget" => forget(stream, context, &request),
        _ => refuse(stream, context, "404 Not Found", "Not found"),
    }
}

/// The launcher's current picture, asking it at most every `PREVIEW_CHECK` however many pages
/// wait. An unchanged scene is confirmed without drawing; a changed one is encoded here, off the
/// launcher's thread.
fn picture(context: &Context) -> Result<Picture, String> {
    picture_with(context, crate::platform::capture_display)
}

fn picture_with(
    context: &Context,
    capture: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<Picture, String> {
    if !context.full_control_authorized() {
        let mut shared = context.shared.lock().unwrap();
        if shared
            .preview
            .as_ref()
            .is_some_and(|picture| picture.source != Source::Luma)
        {
            shared.preview = None;
        }
    }
    let fresh = |cached: &Option<Picture>| {
        cached
            .as_ref()
            .filter(|p| p.checked.elapsed() < PREVIEW_CHECK)
            .cloned()
    };
    if let Some(picture) = fresh(&context.shared.lock().unwrap().preview) {
        return Ok(picture);
    }
    // Another page may have refreshed the picture while this one waited for its turn.
    let _turn = context.capture.lock().unwrap();
    let cached = context.shared.lock().unwrap().preview.clone();
    if let Some(picture) = fresh(&cached) {
        return Ok(picture);
    }
    let source = preview_source(context, cached.as_ref().map(|picture| picture.key))?;
    let (frame, source) = match source {
        Preview::Luma(frame) => (frame, Source::Luma),
        Preview::Switcher(frame) => (frame, Source::Switcher),
        Preview::Display => {
            if !context.full_control_authorized() {
                return Err("Full Control is not ready".into());
            }
            // Confirm the source on SDL at PREVIEW_CHECK cadence, but capture at most once
            // per second across all clients. No continuous work when nobody is watching.
            if let Some(picture) = &cached
                && picture.source == Source::Display
                && picture.captured.elapsed() < Duration::from_secs(1)
            {
                let picture = Picture {
                    checked: Instant::now(),
                    ..picture.clone()
                };
                context.shared.lock().unwrap().preview = Some(picture.clone());
                return Ok(picture);
            }
            {
                let mut shared = context.shared.lock().unwrap();
                if shared
                    .display_attempt
                    .is_some_and(|at| at.elapsed() < Duration::from_secs(1))
                {
                    return Err(shared
                        .display_error
                        .clone()
                        .unwrap_or_else(|| "Display capture retrying".into()));
                }
                shared.display_attempt = Some(Instant::now());
            }
            let jpeg = match capture() {
                Ok(jpeg) => {
                    context.shared.lock().unwrap().display_error = None;
                    jpeg
                }
                Err(error) => {
                    let error: String = error
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(1024)
                        .collect();
                    context.shared.lock().unwrap().display_error = Some(error.clone());
                    return Err(error);
                }
            };
            // A private Luma page, app transition or Full Control change during capture
            // invalidates its pixels. The delivery rechecks the paired device's grant too.
            match preview_source(context, None)? {
                Preview::Luma(frame) => (frame, Source::Luma),
                Preview::Switcher(frame) => (frame, Source::Switcher),
                Preview::Display => {
                    if !context.full_control_authorized() {
                        return Err("Full Control is not ready".into());
                    }
                    use std::hash::{Hash, Hasher};
                    let mut hash = std::collections::hash_map::DefaultHasher::new();
                    "display".hash(&mut hash);
                    jpeg.hash(&mut hash);
                    let picture = Picture {
                        key: hash.finish(),
                        on_screen: false,
                        source: Source::Display,
                        jpeg: Arc::new(jpeg),
                        checked: Instant::now(),
                        captured: Instant::now(),
                    };
                    context.shared.lock().unwrap().preview = Some(picture.clone());
                    return Ok(picture);
                }
            }
        }
    };
    let picture = match (frame.image, cached) {
        (Some(image), _) => {
            let jpeg = Arc::new(encode(&image)?);
            Picture {
                key: frame.key,
                on_screen: frame.on_screen,
                jpeg,
                checked: Instant::now(),
                source,
                captured: Instant::now(),
            }
        }
        (None, Some(picture)) if picture.source == source && picture.key == frame.key => Picture {
            checked: Instant::now(),
            ..picture
        },
        (None, _) => return Err("Try again".into()),
    };
    if source == Source::Switcher && !context.full_control_authorized() {
        return Err("Full Control is not ready".into());
    }
    context.shared.lock().unwrap().preview = Some(picture.clone());
    Ok(picture)
}

fn preview_source(context: &Context, known: Option<u64>) -> Result<Preview, String> {
    let (reply, answer) = mpsc::channel();
    let request = Event::Preview { known, reply };
    context.send(request)?;
    answer
        .recv_timeout(Duration::from_secs(6))
        .map_err(|_| "The TV is busy".to_owned())?
}

/// Draws or confirms one sheet during this connection's capture turn.
fn sheet_picture(context: &Context, page: usize) -> Result<Picture, (&'static str, String)> {
    let busy = |error: &str| ("503 Service Unavailable", error.to_owned());
    let _turn = context.capture.lock().unwrap();
    let cached = context.shared.lock().unwrap().sheets.get(&page).cloned();
    let (reply, answer) = mpsc::channel();
    let request = Event::AppSheet {
        page,
        known: cached.as_ref().map(|picture| picture.key),
        reply,
    };
    context
        .send(request)
        .map_err(|_| busy("Launcher stopped"))?;
    let frame = match answer.recv_timeout(Duration::from_secs(6)) {
        Ok(Ok(frame)) => frame,
        Ok(Err(error)) => {
            // A page past the last app (the list got shorter) is not kept.
            context.shared.lock().unwrap().sheets.remove(&page);
            return Err(("404 Not Found", error));
        }
        Err(_) => return Err(busy("The TV is busy")),
    };
    let picture = match (frame.image, cached) {
        (Some(image), _) => Picture {
            key: frame.key,
            on_screen: true,
            jpeg: Arc::new(encode(&image).map_err(|error| busy(&error))?),
            checked: Instant::now(),
            source: Source::Luma,
            captured: Instant::now(),
        },
        (None, Some(picture)) if picture.key == frame.key => picture,
        (None, _) => return Err(busy("Try again")),
    };
    context
        .shared
        .lock()
        .unwrap()
        .sheets
        .insert(page, picture.clone());
    Ok(picture)
}

/// One sheet of app tiles, cached until the launcher's tiles change (icons load in the
/// background, so the page asks again a few times with the fingerprint it has).
fn sheet(
    stream: &mut TcpStream,
    context: &Context,
    page: usize,
    shown: Option<u64>,
) -> Result<(), String> {
    // The page is answered after the capture turn is given back.
    let picture = match sheet_picture(context, page) {
        Ok(picture) => picture,
        Err((status, error)) => return refuse(stream, context, status, &error),
    };
    if shown == Some(picture.key) {
        return response_with(stream, "204 No Content", "image/jpeg", "", b"");
    }
    response_with(
        stream,
        "200 OK",
        "image/jpeg",
        &format!("X-Luma-Frame: {}\r\n", picture.key),
        &picture.jpeg,
    )
}

fn arrange(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    let mut shared = context.shared.lock().unwrap();
    let Some(name) = device(request, &shared).map(|device| device.name.clone()) else {
        drop(shared);
        return json(
            stream,
            "401 Unauthorized",
            &serde_json::json!({ "error": "This device was removed on the TV. Pair it again.", "pair": true }),
        );
    };
    let Ok(mut next) = serde_json::from_slice::<Arrangement>(body) else {
        drop(shared);
        return reload_required(stream, context);
    };
    // Show the page what the launcher will keep: known apps, favorites never hidden.
    let known = |id: &String| shared.catalog.library.apps.iter().any(|app| &app.id == id);
    next.favorites.retain(known);
    next.hidden
        .retain(|id| known(id) && !next.favorites.contains(id));
    shared.catalog.library.favorites = next.favorites.clone();
    shared.catalog.library.hidden = next.hidden.clone();
    shared.arranging = true;
    let mut reply = shared.listing();
    drop(shared);
    reply["device"] = serde_json::json!(name);
    context.send(Event::Arrange(next))?;
    json(stream, "200 OK", &reply)
}

fn change_input(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    let mut shared = context.shared.lock().unwrap();
    let Some(name) = device(request, &shared).map(|device| device.name.clone()) else {
        drop(shared);
        return json(
            stream,
            "401 Unauthorized",
            &serde_json::json!({ "error": "This device was removed on the TV. Pair it again.", "pair": true }),
        );
    };
    let Ok(mut change) = serde_json::from_slice::<InputChange>(body) else {
        drop(shared);
        return reload_required(stream, context);
    };
    change.name = crate::model::clean_input_name(&change.name);
    let known_icon = change.icon.is_empty()
        || crate::model::INPUT_ICONS
            .iter()
            .any(|(icon, _)| *icon == change.icon);
    let Some(input) = shared
        .catalog
        .inputs
        .iter_mut()
        .find(|input| input.id == change.id)
        .filter(|_| known_icon)
    else {
        drop(shared);
        return reload_required(stream, context);
    };
    input.name = change.name.clone();
    input.mode = change.mode;
    input.icon = change.icon.clone();
    shared.inputting = true;
    let mut reply = shared.listing();
    drop(shared);
    reply["device"] = serde_json::json!(name);
    context.send(Event::Input(change))?;
    json(stream, "200 OK", &reply)
}

fn unpaired(stream: &mut TcpStream, context: &Context) -> Result<(), String> {
    json(
        stream,
        "401 Unauthorized",
        &serde_json::json!({ "error": context.language().t("webDeviceRemoved"), "pair": true }),
    )
}

/// The TV's own words for messages a person can act on; technical ones stay as they are.
fn translate(language: crate::i18n::Language, message: &str) -> String {
    let key = match message {
        "Reload the page." | "Search again." | "Choose one of the icons shown." => "webReload",
        "The TV is busy" | "Try again" | "Launcher stopped" | "Busy" => "webBusy",
        "Pair this device first." | "This device is not paired." => "webDeviceRemoved",
        "Add a name for this shortcut." => "tileIncomplete",
        "Enter a valid http:// or https:// address with a host name." => "tileUrlInvalid",
        "No more shortcuts can be added." => "tileLimit",
        "Check the symbol." => "invalidMarketSymbol",
        "This shortcut was removed. Reload the page." | "This shortcut was already removed." => {
            "webReload"
        }
        message if message.starts_with("The wallpaper gallery is full") => "webGalleryFull",
        _ => return message.to_owned(),
    };
    language.t(key).to_owned()
}

fn reload_required(stream: &mut TcpStream, context: &Context) -> Result<(), String> {
    refuse(
        stream,
        context,
        "422 Unprocessable Content",
        "Reload the page.",
    )
}

/// An error response in the TV's language where the page can show it to a person.
fn refuse(
    stream: &mut TcpStream,
    context: &Context,
    status: &str,
    message: &str,
) -> Result<(), String> {
    error_response(stream, status, &translate(context.language(), message))
}

/// Waits briefly until the launcher's catalog reflects a gallery change, so the reply lists it.
fn await_backgrounds(context: &Context, done: impl Fn(&Catalog) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !done(&context.shared.lock().unwrap().catalog) {
        thread::sleep(Duration::from_millis(50));
    }
}

fn content_listing(shared: &Shared, name: &str) -> serde_json::Value {
    let mut reply = shared.listing();
    reply["device"] = serde_json::json!(name);
    reply
}

fn content_conflict(
    stream: &mut TcpStream,
    context: &Context,
    shared: MutexGuard<'_, Shared>,
    name: &str,
) -> Result<(), String> {
    let mut reply = content_listing(&shared, name);
    reply["stale"] = serde_json::json!(true);
    reply["error"] = serde_json::json!(context.language().t("webJellyfinStale"));
    drop(shared);
    json(stream, "409 Conflict", &reply)
}

fn content_unavailable_key(shared: &Shared) -> &'static str {
    match shared.catalog.content.status {
        ContentStatus::SessionExpired => "jellyfinSessionExpired",
        _ => "jellyfinNotConnected",
    }
}

/// Answer a paired-page Content mutation only after the launcher applied it (or refused it).
fn content_reply(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    name: &str,
    answer: Result<ContentReply, mpsc::RecvTimeoutError>,
) -> Result<(), String> {
    match answer {
        Ok(ContentReply::Updated) => {
            let shared = context.shared.lock().unwrap();
            let reply = content_listing(&shared, name);
            drop(shared);
            json(stream, "200 OK", &reply)
        }
        Ok(ContentReply::Conflict) => {
            let mut reply = {
                let shared = context.shared.lock().unwrap();
                content_listing(&shared, name)
            };
            reply["stale"] = serde_json::json!(true);
            reply["error"] = serde_json::json!(context.language().t("webJellyfinStale"));
            json(stream, "409 Conflict", &reply)
        }
        Ok(ContentReply::Unavailable) => {
            let key = {
                let shared = context.shared.lock().unwrap();
                content_unavailable_key(&shared)
            };
            error_response(
                stream,
                "422 Unprocessable Content",
                context.language().t(key),
            )
        }
        Ok(ContentReply::SignOutFailed) => error_response(
            stream,
            "503 Service Unavailable",
            context.language().t("jellyfinSignOutFailed"),
        ),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            let shared = context.shared.lock().unwrap();
            if device(request, &shared).is_none() {
                drop(shared);
                return unpaired(stream, context);
            }
            drop(shared);
            refuse(stream, context, "503 Service Unavailable", "The TV is busy")
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            refuse(stream, context, "503 Service Unavailable", "The TV is busy")
        }
    }
}

/// Jellyfin playback default from the page: validates, checks revision, waits for the launcher
/// to apply it, and answers with the resulting catalog. No secrets are ever included.
fn jellyfin_playback(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    let (name, app_id, expected) = {
        let shared = context.shared.lock().unwrap();
        let Some(name) = device(request, &shared).map(|device| device.name.clone()) else {
            drop(shared);
            return unpaired(stream, context);
        };
        if shared.catalog.content.status != ContentStatus::Connected {
            let key = content_unavailable_key(&shared);
            drop(shared);
            return error_response(
                stream,
                "422 Unprocessable Content",
                context.language().t(key),
            );
        }
        let Ok(change) = serde_json::from_slice::<PlaybackChange>(body) else {
            drop(shared);
            return refuse(
                stream,
                context,
                "422 Unprocessable Content",
                "Reload the page.",
            );
        };
        if !shared
            .catalog
            .content
            .playback_apps
            .iter()
            .any(|app| app.id == change.app_id)
        {
            drop(shared);
            return refuse(
                stream,
                context,
                "422 Unprocessable Content",
                "Reload the page.",
            );
        }
        if change.epoch != crate::web_settings::content_epoch()
            || change.revision != shared.content_revision
        {
            return content_conflict(stream, context, shared, &name);
        }
        if shared.catalog.content.playback_app == change.app_id
            && !shared.catalog.content.playback_missing
        {
            let reply = content_listing(&shared, &name);
            drop(shared);
            return json(stream, "200 OK", &reply);
        }
        let expected = shared.catalog.content.clone();
        (name, change.app_id, expected)
    };
    let (reply, answer) = mpsc::channel();
    context.send(Event::JellyfinPlayback {
        app_id,
        expected,
        reply,
    })?;
    let answer = answer.recv_timeout(CONTENT_ACK_TIME);
    content_reply(stream, context, request, &name, answer)
}

fn jellyfin_home_rows(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    let (name, rows, expected) = {
        let shared = context.shared.lock().unwrap();
        let Some(name) = device(request, &shared).map(|device| device.name.clone()) else {
            drop(shared);
            return unpaired(stream, context);
        };
        if shared.catalog.content.status != ContentStatus::Connected {
            let key = content_unavailable_key(&shared);
            drop(shared);
            return error_response(
                stream,
                "422 Unprocessable Content",
                context.language().t(key),
            );
        }
        let Ok(change) = serde_json::from_slice::<HomeRowsChange>(body) else {
            drop(shared);
            return refuse(
                stream,
                context,
                "422 Unprocessable Content",
                "Reload the page.",
            );
        };
        if change.epoch != crate::web_settings::content_epoch()
            || change.revision != shared.content_revision
        {
            return content_conflict(stream, context, shared, &name);
        }
        let rows = crate::model::JellyfinHomeRows {
            continue_watching: change.continue_watching,
            next_up: change.next_up,
            recently_added: change.recently_added,
        };
        if shared.catalog.content.home_rows == rows {
            let reply = content_listing(&shared, &name);
            drop(shared);
            return json(stream, "200 OK", &reply);
        }
        let expected = shared.catalog.content.clone();
        (name, rows, expected)
    };
    let (reply, answer) = mpsc::channel();
    context.send(Event::JellyfinHomeRows {
        rows,
        expected,
        reply,
    })?;
    let answer = answer.recv_timeout(CONTENT_ACK_TIME);
    content_reply(stream, context, request, &name, answer)
}

fn jellyfin_signout(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    let name = {
        let shared = context.shared.lock().unwrap();
        let Some(name) = device(request, &shared).map(|device| device.name.clone()) else {
            drop(shared);
            return unpaired(stream, context);
        };
        let valid_body = body.iter().all(|byte| byte.is_ascii_whitespace())
            || matches!(
                serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(body),
                Ok(fields) if fields.is_empty()
            );
        if !valid_body {
            drop(shared);
            return refuse(
                stream,
                context,
                "422 Unprocessable Content",
                "Reload the page.",
            );
        }
        name
    };
    let (reply, answer) = mpsc::channel();
    context.send(Event::JellyfinSignOut { reply })?;
    let answer = answer.recv_timeout(CONTENT_ACK_TIME);
    content_reply(stream, context, request, &name, answer)
}

fn reply_listing(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    extra: serde_json::Value,
) -> Result<(), String> {
    let shared = context.shared.lock().unwrap();
    let Some(name) = device(request, &shared).map(|device| device.name.clone()) else {
        drop(shared);
        return unpaired(stream, context);
    };
    let mut reply = shared.listing();
    drop(shared);
    reply["device"] = serde_json::json!(name);
    if let (Some(reply), serde_json::Value::Object(extra)) = (reply.as_object_mut(), extra) {
        reply.extend(extra);
    }
    json(stream, "200 OK", &reply)
}

/// Remote control inside Luma: buttons, taps on the live picture and opening apps. Answers
/// at once; the live picture shows the result.
fn remote(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    route: &str,
    body: &[u8],
) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Remote {
        key: Option<String>,
        x: Option<f32>,
        y: Option<f32>,
        id: Option<String>,
    }
    if device(request, &context.shared.lock().unwrap()).is_none() {
        return unpaired(stream, context);
    }
    let Ok(remote) = serde_json::from_slice::<Remote>(body) else {
        return reload_required(stream, context);
    };
    let event = match route {
        "/api/key" => remote.key.and_then(|key| known_key(&key)).map(Event::Key),
        "/api/tap" => match (remote.x, remote.y) {
            (Some(x), Some(y)) if (0. ..=1920.).contains(&x) && (0. ..=1080.).contains(&y) => {
                Some(Event::Tap(x, y))
            }
            _ => None,
        },
        "/api/launch" => remote
            .id
            .filter(|id| {
                let shared = context.shared.lock().unwrap();
                shared.catalog.library.apps.iter().any(|app| &app.id == id)
                    || shared.catalog.inputs.iter().any(|input| &input.id == id)
            })
            .map(Event::Launch),
        _ => None,
    };
    let Some(event) = event else {
        return reload_required(stream, context);
    };
    if matches!(event, Event::Key("switcher" | "quick" | "advanced"))
        && !context.full_control_authorized()
    {
        return error_response(
            stream,
            "403 Forbidden",
            context.language().t("webTvRemoteHint"),
        );
    }
    context.send(event)?;
    json(stream, "200 OK", &serde_json::json!({}))
}

/// Authoring and preview run on a paired HTTP worker.
fn edit_lua(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    use crate::widgets::{Edit, Installed};
    use luma_widget_runtime::Source;
    #[derive(Deserialize)]
    #[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
    enum Command {
        Examples,
        Inspect {
            code: String,
        },
        Export {
            widget: Option<HomeWidget>,
            revision: Option<String>,
        },
        Preview {
            source: Source,
            sample: String,
        },
        Read {
            revision: String,
        },
        Save {
            source: Source,
            previous: Option<String>,
        },
        Reset {
            revision: String,
        },
        Delete {
            revision: String,
        },
    }
    let invalid = |stream: &mut TcpStream, error: &str| {
        error_response(stream, "422 Unprocessable Content", error)
    };
    let Ok(command) = serde_json::from_slice::<Command>(body) else {
        return reload_required(stream, context);
    };
    let edit = match command {
        Command::Export {
            widget: None,
            revision: Some(id),
        } => Edit::Export(id),
        Command::Export {
            widget: Some(widget),
            revision: None,
        } if !matches!(widget, HomeWidget::Lua(_) | HomeWidget::Shortcut(_)) => {
            let entry = context
                .shared
                .lock()
                .unwrap()
                .catalog
                .widgets
                .iter()
                .find(|entry| {
                    entry.widget == widget
                        && entry.lua.is_none()
                        && (entry.present
                            || entry.market.is_some()
                            || entry.weather.is_some()
                            || matches!(widget, HomeWidget::Greeting | HomeWidget::WeatherForecast))
                })
                .cloned();
            let Some(entry) = entry else {
                return reload_required(stream, context);
            };
            let code = crate::widgets::export_source(&entry);
            return json(stream, "200 OK", &serde_json::json!({"code":code}));
        }
        Command::Export { .. } => return reload_required(stream, context),
        Command::Examples => {
            return json(
                stream,
                "200 OK",
                &serde_json::json!({
                    "clock": include_str!("../skills/luma-widget/examples/clock.lua"),
                    "outlook": include_str!("../skills/luma-widget/examples/adaptive-weather.lua"),
                    "timelineSample": serde_json::from_str::<serde_json::Value>(include_str!("../skills/luma-widget/examples/weather-timeline.json")).unwrap(),
                    "icons": luma_widget_runtime::ICONS,
                    "forecast": include_str!("../skills/luma-widget/examples/forecast.lua"),
                    "watchlist": include_str!("../skills/luma-widget/examples/watchlist.lua"),
                    "media": include_str!("../skills/luma-widget/examples/media.lua"),
                    "mediaSample": serde_json::from_str::<serde_json::Value>(include_str!("../skills/luma-widget/examples/media.json")).unwrap(),
                    "lights": include_str!("../skills/luma-widget/examples/lights.lua"),
                    "lightsSample": serde_json::from_str::<serde_json::Value>(include_str!("../skills/luma-widget/examples/lights.json")).unwrap(),
                    "visitors": include_str!("../skills/luma-widget/examples/visitors.lua"),
                    "visitorsSample": serde_json::from_str::<serde_json::Value>(include_str!("../skills/luma-widget/examples/visitors.json")).unwrap(),
                    "homeAssistant": include_str!("../skills/luma-widget/examples/home-assistant.lua"),
                    "homeAssistantSample": serde_json::from_str::<serde_json::Value>(include_str!("../skills/luma-widget/examples/home-assistant.json")).unwrap(),
                    "solarman": crate::widgets::SOLAR_SCRIPT,
                    "sdk": include_str!("../examples/widgets/prompt.txt"),
                }),
            );
        }
        Command::Inspect { code } => {
            let source = Source {
                code,
                ..Default::default()
            };
            return match source.inspect() {
                Ok(manifest) => json(stream, "200 OK", &serde_json::json!(manifest)),
                Err(error) => invalid(stream, &error),
            };
        }
        Command::Preview { source, sample } => {
            // Preview runs entirely on this paired HTTP worker, never contacts a feed.
            if sample.len() > 65536 {
                return invalid(stream, "JSON > 64 KiB");
            }
            let Ok(data) = serde_json::from_str::<serde_json::Value>(if sample.is_empty() {
                "null"
            } else {
                &sample
            }) else {
                return invalid(stream, "Invalid sample JSON");
            };
            let now = time::OffsetDateTime::now_local()
                .unwrap_or_else(|_| time::OffsetDateTime::now_utc());
            let manifest = match source.inspect() {
                Ok(m) => m,
                Err(e) => return invalid(stream, &e),
            };
            let connected = manifest.connection.is_some();
            let input = if manifest.provider.is_some()
                && !matches!(
                    manifest.provider,
                    Some(
                        luma_widget_runtime::Provider::Apps | luma_widget_runtime::Provider::Inputs
                    )
                ) {
                let (send, recv) = mpsc::channel();
                context.send(Event::LuaSnapshot(manifest, send))?;
                let Ok(Some(snapshot)) = recv.recv_timeout(Duration::from_secs(3)) else {
                    return reload_required(stream, context);
                };
                snapshot
            } else {
                crate::widgets::Snapshot::defaults(&context.shared.lock().unwrap().settings)
            };
            let feeds = data.get("feeds").filter(|feeds| feeds.is_object());
            let messages = data.get("messages").and_then(serde_json::Value::as_array);
            let mut live = crate::widgets::Live {
                feeds: feeds.unwrap_or(&serde_json::Value::Null),
                messages: messages.map_or(&[], Vec::as_slice),
                ..Default::default()
            };
            let named = connected || !source.feeds.is_empty();
            if named && !sample.is_empty() && feeds.is_none() && (!connected || messages.is_none())
            {
                return invalid(
                    stream,
                    if connected {
                        r#"Expected {"feeds":{...}} or {"messages":[...]}"#
                    } else {
                        r#"Expected {"feeds":{...},"data":...}"#
                    },
                );
            }
            // Report a mistake in the script's requests here. Preview never sends them, and
            // the sample messages take the way real ones would.
            let mut state = serde_json::Value::Null;
            if connected {
                match input.plan(&source, now, &live) {
                    Ok(plan) if plan.refused.is_none() => state = plan.state,
                    Ok(plan) => return invalid(stream, &plan.refused.unwrap_or_default()),
                    Err(error) => return invalid(stream, &error),
                }
            }
            live.messages = &[];
            live.live = &state;
            let primary = if named {
                data.get("data")
            } else {
                (!sample.is_empty()).then_some(&data)
            };
            return match input.render_with(&source, now, primary, &live) {
                Ok((manifest, rows)) => json(
                    stream,
                    "200 OK",
                    &serde_json::json!({"manifest":manifest,"rows":rows}),
                ),
                Err(error) => invalid(stream, &error),
            };
        }
        Command::Read { revision } => Edit::Read(revision),
        Command::Delete { revision } => Edit::Delete(revision),
        Command::Reset { revision } => Edit::Reset(revision),
        Command::Save { source, previous } => {
            let manifest = match source.inspect() {
                Ok(m) => m,
                Err(error) => return invalid(stream, &error),
            };
            Edit::Save {
                previous,
                widget: Box::new(Installed {
                    revision: crate::companion::random_token()?,
                    manifest,
                    source,
                    enabled: true,
                    position: Default::default(),
                }),
            }
        }
    };
    let (send, recv) = mpsc::channel();
    context.send(Event::Lua(edit, send))?;
    let result = recv
        .recv_timeout(Duration::from_secs(3))
        .unwrap_or(Err("Busy"));
    if device(request, &context.shared.lock().unwrap()).is_none() {
        return unpaired(stream, context);
    }
    match result {
        Ok(body) => json(stream, "200 OK", &body),
        Err(error) => refuse(stream, context, "409 Conflict", error),
    }
}

fn change_connection(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    if device(request, &context.shared.lock().unwrap()).is_none() {
        return unpaired(stream, context);
    }
    let Ok(change) = serde_json::from_slice(body) else {
        return reload_required(stream, context);
    };
    let (send, recv) = mpsc::channel();
    context.send(Event::Connection(change, send))?;
    let result = recv
        .recv_timeout(Duration::from_secs(3))
        .unwrap_or(Err("Busy"));
    if device(request, &context.shared.lock().unwrap()).is_none() {
        return unpaired(stream, context);
    }
    match result {
        Ok(body) => json(stream, "200 OK", &body),
        Err(error) => refuse(stream, context, "409 Conflict", error),
    }
}

fn change_widgets(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    let before = {
        let shared = context.shared.lock().unwrap();
        if device(request, &shared).is_none() {
            drop(shared);
            return unpaired(stream, context);
        }
        shared.catalog.widgets.clone()
    };
    let Ok(change) = serde_json::from_slice::<WidgetChange>(body) else {
        return reload_required(stream, context);
    };
    if let WidgetChange::Market { widget, symbol, .. } = &change
        && crate::markets::normalize_symbol(*widget, symbol).is_none()
    {
        return refuse(
            stream,
            context,
            "422 Unprocessable Content",
            "Check the symbol.",
        );
    }
    context.send(Event::Widgets(change))?;
    // A refused placement leaves the layout as it was; wait only briefly for that case.
    let deadline = Instant::now() + Duration::from_millis(600);
    while Instant::now() < deadline && context.shared.lock().unwrap().catalog.widgets == before {
        thread::sleep(Duration::from_millis(30));
    }
    reply_listing(stream, context, request, serde_json::json!({}))
}

/// Volume, picture and sleep timer through the TV's remote interface, and their current state.
fn tv_state(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    if device(request, &context.shared.lock().unwrap()).is_none() {
        return unpaired(stream, context);
    }
    let change = match serde_json::from_slice::<TvChange>(body) {
        Ok(change)
            if change.volume.is_none_or(|v| v <= 100)
                && change.sleep.is_none_or(|minutes| minutes <= SLEEP_MAX) =>
        {
            change
        }
        _ => {
            return reload_required(stream, context);
        }
    };
    let (reply, answer) = mpsc::channel();
    context.send(Event::Tv(change, reply))?;
    let Ok(answer) = answer.recv_timeout(Duration::from_secs(3)) else {
        return json(stream, "200 OK", &serde_json::json!({ "reading": null }));
    };
    // The TV answers within a few hundred milliseconds; a missing reading only hides the slider.
    let reading = answer.reading.recv_timeout(Duration::from_secs(4)).ok();
    json(
        stream,
        "200 OK",
        &serde_json::json!({
            "reading": reading,
            "sleepLeft": answer.sleep_left.map(|left| left.as_secs()),
        }),
    )
}

/// Text typed on the phone for the input field that has focus on the TV.
fn send_text(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Text {
        text: String,
        #[serde(default)]
        enter: bool,
    }
    if device(request, &context.shared.lock().unwrap()).is_none() {
        return unpaired(stream, context);
    }
    let Ok(Text { text, enter }) = serde_json::from_slice::<Text>(body) else {
        return reload_required(stream, context);
    };
    let text: String = text.chars().filter(|c| !c.is_control()).take(500).collect();
    context.send(Event::Text(text, enter))?;
    json(stream, "200 OK", &serde_json::json!({}))
}

fn valid_system_action(action: &str, shortcut_visible: bool) -> bool {
    if let Some(value) = action
        .strip_prefix("switcher_")
        .or_else(|| action.strip_prefix("quick_"))
        .or_else(|| action.strip_prefix("advanced_"))
    {
        return shortcut_visible && luma_tv_helper::shortcut_setting::switcher::valid(value);
    }
    crate::button_mapper::valid(action)
        || matches!(
            action,
            "refresh" | "reset_icons" | "update" | "tv_input" | "tv_input_status"
        )
        || shortcut_visible
            && action.strip_prefix("shortcut_").is_some_and(|button| {
                button == "status"
                    || crate::web_settings::SHORTCUT_OPTIONS
                        .iter()
                        .any(|&(key, _)| key == button)
            })
}

#[test]
fn shortcut_actions_accept_only_status_and_picker_options() {
    assert!(valid_system_action("switcher_back_long", true));
    assert!(valid_system_action("quick_settings_short", true));
    assert!(valid_system_action("advanced_settings_long", true));
    assert!(!valid_system_action("advanced_settings_long", false));
    assert!(!valid_system_action("advanced_back_short", true));
    assert!(valid_system_action("quick_code_241_short", true));
    assert!(!valid_system_action("quick_settings_short", false));
    assert!(!valid_system_action("quick_code_116_short", true));
    assert!(!valid_system_action("switcher_back_long", false));
    for action in [
        "switcher_back_short",
        "switcher_home_extra",
        "switcher_off extra",
        "switcher_back_long/blue",
    ] {
        assert!(!valid_system_action(action, true));
    }
    assert!(valid_system_action("shortcut_status", true));
    assert!(!valid_system_action("shortcut_status", false));
    assert!(!valid_system_action("shortcut_red", false));
    assert!(!valid_system_action("mapper_pause-python", true));
    for (key, _) in crate::web_settings::SHORTCUT_OPTIONS {
        assert!(valid_system_action(&format!("shortcut_{key}"), true));
    }
    for action in [
        "shortcut_",
        "shortcut_back",
        "shortcut_busy",
        "shortcut_conflict",
        "shortcut_off extra",
        "shortcut_red/blue",
    ] {
        assert!(!valid_system_action(action, true));
    }
}

fn system_action(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Action {
        action: String,
    }
    if device(request, &context.shared.lock().unwrap()).is_none() {
        return unpaired(stream, context);
    }
    let Ok(Action { action }) = serde_json::from_slice::<Action>(body) else {
        return reload_required(stream, context);
    };
    if !valid_system_action(
        &action,
        context.shared.lock().unwrap().catalog.system.button_mapper["shortcut"] == true,
    ) {
        return reload_required(stream, context);
    }
    context.send(Event::Action(action))?;
    // Give the launcher a moment so the reply already shows the started action.
    thread::sleep(Duration::from_millis(300));
    reply_listing(stream, context, request, serde_json::json!({}))
}

/// Stores a photo the page cropped to 1920×1080, through the wallpaper worker like an upload.
fn add_photo(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    bytes: Vec<u8>,
) -> Result<(), String> {
    let (reply, answer) = mpsc::channel();
    let id = device(request, &context.shared.lock().unwrap()).map(|d| d.id.clone());
    let Some(id) = id else {
        return unpaired(stream, context);
    };
    let shared = context.shared.clone();
    let epoch = context.epoch;
    let deadline = Instant::now() + PHOTO_TIME;
    let valid = Box::new(move || {
        let current = shared.lock().unwrap();
        Instant::now() < deadline && current.authorized(epoch, &id)
    });
    if context
        .send(Event::Photo {
            bytes,
            valid,
            reply,
        })
        .is_err()
    {
        return refuse(
            stream,
            context,
            "503 Service Unavailable",
            "Launcher stopped",
        );
    }
    let id = match answer.recv_timeout(PHOTO_TIME) {
        Ok(Ok(id)) => id,
        Ok(Err(error)) => return refuse(stream, context, "422 Unprocessable Content", &error),
        Err(_) => return refuse(stream, context, "503 Service Unavailable", "The TV is busy"),
    };
    await_backgrounds(context, |catalog| {
        catalog.backgrounds.iter().any(|item| item.id == id)
    });
    reply_listing(stream, context, request, serde_json::json!({ "id": id }))
}

fn delete_photo(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Delete {
        id: String,
    }
    let Ok(Delete { id }) = serde_json::from_slice::<Delete>(body) else {
        return reload_required(stream, context);
    };
    {
        let shared = context.shared.lock().unwrap();
        if device(request, &shared).is_none() {
            drop(shared);
            return unpaired(stream, context);
        }
        // Only the owner's own photos; packaged backgrounds and the current one stay.
        let known = shared.catalog.backgrounds.iter().any(|item| item.id == id);
        if !crate::wallpapers::valid_id(&id) || !known || shared.settings.background == id {
            drop(shared);
            return reload_required(stream, context);
        }
    }
    context.send(Event::DeletePhoto(id.clone()))?;
    await_backgrounds(context, |catalog| {
        !catalog.backgrounds.iter().any(|item| item.id == id)
    });
    reply_listing(stream, context, request, serde_json::json!({}))
}

/// Adds, changes, removes or test-sends a shortcut tile, with the TV tile editor's rules.
fn edit_tile(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    route: &str,
    body: &[u8],
) -> Result<(), String> {
    let mut shared = context.shared.lock().unwrap();
    let Some(name) = device(request, &shared).map(|device| device.name.clone()) else {
        drop(shared);
        return unpaired(stream, context);
    };
    let Ok(mut edit) = serde_json::from_slice::<crate::tile_editor::Edit>(body) else {
        drop(shared);
        return reload_required(stream, context);
    };
    // Blank means keep the existing secret. Never round-trip the stored URL to the browser.
    if edit.url.is_empty()
        && let Some(tile) = shared.catalog.tiles.iter().find(|t| t.id == edit.id)
    {
        edit.url.clone_from(&tile.url);
    }
    if route == "/api/tiles/send" {
        drop(shared);
        // Sent from the TV, so the test takes the same network path as a tile press.
        let tile = match edit.tile() {
            Ok(tile) => tile,
            Err(error) => return refuse(stream, context, "422 Unprocessable Content", &error),
        };
        return match crate::webhook::send(&crate::webhook::agent(), &tile) {
            Ok(()) => json(stream, "200 OK", &serde_json::json!({})),
            Err(_) => refuse(
                stream,
                context,
                "502 Bad Gateway",
                &context
                    .language()
                    .format("tileFailed", &[("tile", &tile.title)]),
            ),
        };
    }
    let mut tiles = shared.catalog.tiles.clone();
    let result = if route == "/api/tiles/save" {
        crate::tile_editor::save(&mut tiles, &edit).map(Some)
    } else {
        crate::tile_editor::remove(&mut tiles, &edit.id).map(|()| None)
    };
    let id = match result {
        Ok(id) => id,
        Err(error) => {
            drop(shared);
            return refuse(stream, context, "422 Unprocessable Content", &error);
        }
    };
    shared.catalog.tiles = tiles.clone();
    shared.tiling = true;
    let mut reply = shared.listing();
    drop(shared);
    reply["device"] = serde_json::json!(name);
    reply["id"] = serde_json::json!(id);
    context.send(Event::Tiles(tiles))?;
    json(stream, "200 OK", &reply)
}

// Read-only lookup. Selection still goes through the normal widget checks.
fn search_stocks(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Search {
        query: String,
    }
    let (client, language) = {
        let shared = context.shared.lock().unwrap();
        if device(request, &shared).is_none() {
            drop(shared);
            return unpaired(stream, context);
        }
        (shared.stock_search.clone(), shared.settings.language)
    };
    let Ok(search) = serde_json::from_slice::<Search>(body) else {
        return refuse(
            stream,
            context,
            "422 Unprocessable Content",
            "Reload the page.",
        );
    };
    if !crate::markets::valid_stock_query(&search.query) {
        return refuse(
            stream,
            context,
            "422 Unprocessable Content",
            language.t("stockSearch"),
        );
    }
    match client.and_then(|client| client.lookup(&search.query)) {
        Some(results) => json(stream, "200 OK", &serde_json::json!({"results":results})),
        None => refuse(
            stream,
            context,
            "502 Bad Gateway",
            language.t("stockSearchFailed"),
        ),
    }
}

/// Looks up places for the weather location, on this connection's thread.
fn search_places(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Search {
        query: String,
    }
    let (id, language) = {
        let shared = context.shared.lock().unwrap();
        let Some(device) = device(request, &shared) else {
            drop(shared);
            return unpaired(stream, context);
        };
        (device.id.clone(), shared.settings.language)
    };
    let Ok(search) = serde_json::from_slice::<Search>(body) else {
        return reload_required(stream, context);
    };
    if search.query.trim().chars().count() < 2 {
        return refuse(
            stream,
            context,
            "422 Unprocessable Content",
            language.t("enterCity"),
        );
    }
    match context.weather.search(&search.query, language) {
        Ok(places) => {
            let body = serde_json::json!({ "places": places });
            let mut shared = context.shared.lock().unwrap();
            // Only paired devices search, and a removed device's list goes with it.
            let devices = shared.devices.clone();
            shared
                .places
                .retain(|id, _| devices.iter().any(|device| &device.id == id));
            if devices.iter().any(|device| device.id == id) {
                shared.places.insert(id, places);
            }
            drop(shared);
            json(stream, "200 OK", &body)
        }
        Err(error) => {
            eprintln!("Luma web access: place search failed: {error}");
            refuse(
                stream,
                context,
                "502 Bad Gateway",
                language.t("searchUnavailable"),
            )
        }
    }
}

/// Sets the weather location to one of the last search's places, or removes it.
fn choose_place(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Choice {
        index: Option<usize>,
        /// The weather widget the place is for; the first one when left out.
        #[serde(default = "first_weather")]
        widget: HomeWidget,
    }
    fn first_weather() -> HomeWidget {
        HomeWidget::Weather
    }
    let mut shared = context.shared.lock().unwrap();
    let Some((id, name)) =
        device(request, &shared).map(|device| (device.id.clone(), device.name.clone()))
    else {
        drop(shared);
        return unpaired(stream, context);
    };
    let Ok(choice) = serde_json::from_slice::<Choice>(body) else {
        drop(shared);
        return reload_required(stream, context);
    };
    let place = match choice.index {
        Some(index) => match shared.places.get(&id).and_then(|places| places.get(index)) {
            Some(place) => Some(place.clone()),
            None => {
                drop(shared);
                return refuse(
                    stream,
                    context,
                    "422 Unprocessable Content",
                    "Search again.",
                );
            }
        },
        None => None,
    };
    if choice.widget == HomeWidget::Weather {
        shared.catalog.weather_location = place.clone();
    }
    shared.locating = true;
    let mut reply = shared.listing();
    drop(shared);
    reply["device"] = serde_json::json!(name);
    context.send(Event::WeatherLocation(choice.widget, place))?;
    json(stream, "200 OK", &reply)
}

/// Luma's screen for the page. The page passes the fingerprint it shows; with `wait` the request
/// is held until the screen changes (long polling), so changes arrive as soon as they are drawn.
fn preview(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    shown: Option<u64>,
    wait: bool,
) -> Result<(), String> {
    let deadline = Instant::now() + PREVIEW_WAIT;
    let picture = loop {
        if device(request, &context.shared.lock().unwrap()).is_none() {
            return unpaired(stream, context);
        }
        let picture = match picture(context) {
            Ok(picture) => picture,
            Err(error) => return refuse(stream, context, "503 Service Unavailable", &error),
        };
        // A device removed on the TV while its page waits gets no further pictures.
        if device(request, &context.shared.lock().unwrap()).is_none() {
            return unpaired(stream, context);
        }
        if picture.source != Source::Luma && !context.full_control_authorized() {
            return refuse(
                stream,
                context,
                "503 Service Unavailable",
                "Full Control is not ready",
            );
        }
        if Some(picture.key) != shown {
            break picture;
        }
        if !wait || Instant::now() >= deadline {
            return response_with(stream, "204 No Content", "image/jpeg", "", b"");
        }
        thread::sleep(PREVIEW_CHECK);
    };
    response_with(
        stream,
        "200 OK",
        "image/jpeg",
        &format!(
            "X-Luma-Frame: {}\r\nX-Luma-On-Screen: {}\r\nX-Luma-Display: {}\r\n",
            picture.key,
            picture.on_screen,
            picture.source == Source::Display
        ),
        &picture.jpeg,
    )
}

#[cfg(feature = "fast-preview")]
fn encode(image: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let (width, height) = image.dimensions();
    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, 75)
        .encode(
            image.as_raw(),
            u16::try_from(width).map_err(|e| e.to_string())?,
            u16::try_from(height).map_err(|e| e.to_string())?,
            jpeg_encoder::ColorType::Rgba,
        )
        .map_err(|e| e.to_string())?;
    Ok(jpeg)
}

/// Without the extra crate: image's own encoder, slower on the TV but no new dependency.
#[cfg(not(feature = "fast-preview"))]
fn encode(image: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let rgb = image::DynamicImage::ImageRgba8(image.clone()).into_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 75)
        .encode_image(&rgb)
        .map_err(|e| e.to_string())?;
    Ok(jpeg)
}

#[derive(Deserialize)]
struct PairRequest {
    pin: String,
    #[serde(default)]
    name: String,
}

fn pair(stream: &mut TcpStream, context: &Context, body: &[u8]) -> Result<(), String> {
    let Ok(request) = serde_json::from_slice::<PairRequest>(body) else {
        return refuse(stream, context, "400 Bad Request", "Invalid request");
    };
    let guess: String = request.pin.chars().filter(char::is_ascii_digit).collect();
    let mut shared = context.shared.lock().unwrap();
    if !shared.enabled || shared.stop || shared.epoch != context.epoch {
        drop(shared);
        return unpaired(stream, context);
    }
    let pairing = shared.pairing;
    let Some(pin) = shared.pin.as_mut().filter(|_| pairing != 0) else {
        let key = if shared.locked {
            "webPinLocked"
        } else {
            "webPairIntro"
        };
        drop(shared);
        return error_response(stream, "409 Conflict", context.language().t(key));
    };
    if Instant::now() >= pin.expires {
        let replaced = issue_pin(&mut shared)
            .and_then(|pin| pairing_for(context.address, &pin))
            .map_err(|error| error.to_string());
        drop(shared);
        let _ = context
            .sender
            .send(Event::Pairing(pairing, replaced).into());
        return error_response(
            stream,
            "409 Conflict",
            context.language().t("webPinExpired"),
        );
    }
    if !same(pin.code.as_bytes(), guess.as_bytes()) {
        pin.attempts += 1;
        if pin.attempts < PIN_ATTEMPTS {
            drop(shared);
            return error_response(stream, "403 Forbidden", context.language().t("webWrongPin"));
        }
        // No new PIN until someone at the TV reopens the dialog, so guessing cannot go on.
        shared.pin = None;
        shared.locked = true;
        drop(shared);
        let _ = context
            .sender
            .send(Event::Pairing(pairing, Err(LOCKED.into())).into());
        return error_response(
            stream,
            "403 Forbidden",
            context.language().t("webPinLocked"),
        );
    }
    if shared.devices.len() >= DEVICE_LIMIT {
        drop(shared);
        return error_response(
            stream,
            "409 Conflict",
            context.language().t("webTooManyDevices"),
        );
    }
    let id = crate::companion::random_token()?;
    let key = hex(&random_bytes::<32>()?);
    let name = crate::model::clean_input_name(&request.name);
    let device = Device {
        verified: false,
        id: id.clone(),
        name: if name.is_empty() {
            "Browser".into()
        } else {
            name
        },
        hash: key_hash(&key),
        paired: unix_now(),
        last_seen: unix_now(),
        last_ip: Some(context.peer.ip()),
    };
    let mut next = shared.devices.clone();
    next.push(device.clone());
    if let Err(error) = save_devices(&context.path, &next) {
        drop(shared);
        return storage_error(stream, context, error);
    }
    shared.devices = next;
    shared.devices_changed = true;
    shared.pin = None;
    if let Some(connection) = shared.connections.get_mut(&context.peer) {
        connection.device = Some(id.clone());
    }
    drop(shared);
    let _ = context
        .sender
        .send(Event::Paired(device.name.clone()).into());
    response_with(
        stream,
        "200 OK",
        "application/json; charset=utf-8",
        &device_cookie(&id, &key),
        serde_json::json!({ "device": device.name })
            .to_string()
            .as_bytes(),
    )
}

fn save(
    stream: &mut TcpStream,
    context: &Context,
    request: &Request,
    body: &[u8],
) -> Result<(), String> {
    let mut shared = context.shared.lock().unwrap();
    let Some(name) = device(request, &shared).map(|device| device.name.clone()) else {
        drop(shared);
        return json(
            stream,
            "401 Unauthorized",
            &serde_json::json!({ "error": "This device was removed on the TV. Pair it again.", "pair": true }),
        );
    };
    let Ok(mut next) = serde_json::from_slice::<Settings>(body).map(Settings::cleaned) else {
        drop(shared);
        return refuse(
            stream,
            context,
            "422 Unprocessable Content",
            "These settings are not valid. Reload the page.",
        );
    };
    // Older pages may omit these settings. A stale snapshot must not undo changes
    // made on the TV or in another browser.
    let change = request.target.strip_prefix("/api/settings?change=");
    let current = &shared.settings;
    for (key, incoming, saved) in [
        (
            "show_whats_new",
            &mut next.show_whats_new,
            current.show_whats_new,
        ),
        (
            "update_notifications",
            &mut next.update_notifications,
            current.update_notifications,
        ),
        (
            "switcher_clock",
            &mut next.switcher_clock,
            current.switcher_clock,
        ),
    ] {
        if change != Some(key) {
            *incoming = saved;
        } else if incoming.is_none() {
            drop(shared);
            return reload_required(stream, context);
        }
    }
    if change != Some("switcher_style") {
        next.switcher_style = current.switcher_style;
    } else if next.switcher_style.is_none() {
        drop(shared);
        return reload_required(stream, context);
    }
    // A cached page's old boolean default must not pin an automatic clock.
    if change != Some("hour_24") {
        next.hour_24 = current.hour_24;
    }
    // Saving a stale settings snapshot must not re-enable whole-TV control.
    if change != Some("tv_remote") {
        next.tv_remote = current.tv_remote;
    }
    if change != Some("web_access") {
        next.web_access = current.web_access;
    }
    if change != Some("guest_wifi") {
        next.guest_wifi = current.guest_wifi;
    }
    let event = (next != shared.settings).then(|| {
        shared.settings = next.clone();
        shared.revision += 1;
        Event::Settings(shared.revision, next)
    });
    let mut reply = shared.listing();
    drop(shared);
    reply["device"] = serde_json::json!(name);
    // Queue the change before replying; it applies even if the phone misses the reply.
    if let Some(event) = event {
        context.send(event)?;
    }
    json(stream, "200 OK", &reply)
}

fn storage_error(stream: &mut TcpStream, context: &Context, error: String) -> Result<(), String> {
    eprintln!("Luma web access: {error}");
    refuse(
        stream,
        context,
        "500 Internal Server Error",
        context.language().t("webDeviceSaveError"),
    )
}

fn forget(stream: &mut TcpStream, context: &Context, request: &Request) -> Result<(), String> {
    let mut shared = context.shared.lock().unwrap();
    let Some(id) = device(request, &shared).map(|device| device.id.clone()) else {
        drop(shared);
        return refuse(
            stream,
            context,
            "401 Unauthorized",
            "This device is not paired.",
        );
    };
    let result = shared.revoke(&context.path, Some(&id), Some(context.peer));
    drop(shared);
    if let Err(error) = result {
        return storage_error(stream, context, error);
    }
    response_with(
        stream,
        "200 OK",
        "application/json; charset=utf-8",
        &format!("Set-Cookie: {COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict\r\n"),
        b"{}",
    )
}

#[cfg(test)]
#[path = "web-access-tests.rs"]
mod tests;
