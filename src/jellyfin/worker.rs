use super::{
    ErrorKind, JellyfinError, Result,
    artwork::{ArtworkEviction, ArtworkStore},
    cache::{CacheKey, CacheStore},
    client::{
        AuthResult, Client, NormalizedServerUrl, QuickConnectData, ServerInfo, normalize_server_url,
    },
    credentials::{self, SecretString, StoredCredentials},
    discover_servers, err,
    library::{self, ArtworkKind, LibraryRow, RowPage},
};
use crate::discovery::{home::JellyfinHomeRow, model::ContentItem};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fmt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, RecvTimeoutError, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(test)]
use super::cache::CachedItem;

const MAX_EMPTY_ROW_PAGE_SCANS: usize = 16;

#[derive(Clone, Debug)]
pub struct ServiceConfig {
    pub quick_connect_poll_initial: Duration,
    pub quick_connect_poll_backoff: Duration,
    pub quick_connect_max_duration: Duration,
}

impl Default for ServiceConfig {
    fn default() -> Self {
        Self {
            quick_connect_poll_initial: Duration::from_secs(2),
            quick_connect_poll_backoff: Duration::from_secs(5),
            // Quick Connect expiry is capped locally at 15 minutes from
            // initiation; never poll forever.
            quick_connect_max_duration: Duration::from_secs(15 * 60),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub server_url: String,
    pub server_id: String,
    pub account_id: String,
    pub account_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoredSession {
    pub server_url: String,
    pub server_id: String,
    pub account_id: String,
}

/// Non-secret session metadata restored from `credentials/jellyfin.json`.
#[cfg(test)]
pub fn restored_session(preferences: &Path) -> Result<Option<RestoredSession>> {
    let path = credentials::credentials_path(preferences);
    let Some(stored) = credentials::load(&path)? else {
        return Ok(None);
    };
    let server = normalize_server_url(&stored.server_url).map_err(|_| invalid_credential())?;
    Ok(Some(RestoredSession {
        server_url: server.url,
        server_id: stored.server_id.unwrap_or_default(),
        account_id: stored.account_id.clone(),
    }))
}

fn invalid_credential() -> JellyfinError {
    err(ErrorKind::CredentialError)
}

#[derive(PartialEq)]
pub enum Command {
    ValidateServer {
        generation: u64,
        url: String,
    },
    BeginQuickConnect {
        generation: u64,
        url: String,
        allow_http: bool,
    },
    AuthenticatePassword {
        generation: u64,
        url: String,
        allow_http: bool,
        username: String,
        password: SecretString,
    },
    CancelAuth {
        generation: u64,
    },
    RestoreSession {
        generation: u64,
    },
    SignOut {
        generation: u64,
    },
    TokenRejected {
        generation: u64,
    },
    #[cfg(test)]
    SaveCache {
        generation: u64,
        server_url: String,
        account_id: String,
        items: Vec<CachedItem>,
    },
    #[cfg(test)]
    LoadCache {
        generation: u64,
        server_url: String,
        account_id: String,
    },
    ClearCache {
        generation: u64,
    },
    DiscoverServers {
        generation: u64,
        saved_url: String,
    },
    FetchLibrary {
        generation: u64,
        rows: [bool; 3],
        refresh: bool,
    },
    LoadRowPage {
        generation: u64,
        row: JellyfinHomeRow,
        offset: usize,
    },
    FetchArtwork {
        generation: u64,
        item_id: String,
        kind: ArtworkKind,
    },
    FetchArtworkPreview {
        generation: u64,
        item_id: String,
    },
}

impl Command {
    pub fn generation(&self) -> u64 {
        match self {
            Self::ValidateServer { generation, .. }
            | Self::BeginQuickConnect { generation, .. }
            | Self::AuthenticatePassword { generation, .. }
            | Self::CancelAuth { generation }
            | Self::RestoreSession { generation }
            | Self::SignOut { generation }
            | Self::TokenRejected { generation }
            | Self::ClearCache { generation }
            | Self::DiscoverServers { generation, .. }
            | Self::FetchLibrary { generation, .. }
            | Self::LoadRowPage { generation, .. }
            | Self::FetchArtwork { generation, .. }
            | Self::FetchArtworkPreview { generation, .. } => *generation,
            #[cfg(test)]
            Self::SaveCache { generation, .. } | Self::LoadCache { generation, .. } => *generation,
        }
    }
}

impl fmt::Debug for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ValidateServer { generation, url } => f
                .debug_struct("ValidateServer")
                .field("generation", generation)
                .field("url", url)
                .finish(),
            Self::BeginQuickConnect {
                generation,
                url,
                allow_http,
            } => f
                .debug_struct("BeginQuickConnect")
                .field("generation", generation)
                .field("url", url)
                .field("allow_http", allow_http)
                .finish(),
            Self::AuthenticatePassword {
                generation,
                url,
                allow_http,
                username,
                ..
            } => f
                .debug_struct("AuthenticatePassword")
                .field("generation", generation)
                .field("url", url)
                .field("allow_http", allow_http)
                .field("username", username)
                .field("password", &"<redacted>")
                .finish(),
            Self::CancelAuth { generation } => f
                .debug_struct("CancelAuth")
                .field("generation", generation)
                .finish(),
            Self::RestoreSession { generation } => f
                .debug_struct("RestoreSession")
                .field("generation", generation)
                .finish(),
            Self::SignOut { generation } => f
                .debug_struct("SignOut")
                .field("generation", generation)
                .finish(),
            Self::TokenRejected { generation } => f
                .debug_struct("TokenRejected")
                .field("generation", generation)
                .finish(),
            #[cfg(test)]
            Self::SaveCache {
                generation,
                server_url,
                account_id,
                items,
            } => f
                .debug_struct("SaveCache")
                .field("generation", generation)
                .field("server_url", server_url)
                .field("account_id", account_id)
                .field("items", &items.len())
                .finish(),
            #[cfg(test)]
            Self::LoadCache {
                generation,
                server_url,
                account_id,
            } => f
                .debug_struct("LoadCache")
                .field("generation", generation)
                .field("server_url", server_url)
                .field("account_id", account_id)
                .finish(),
            Self::ClearCache { generation } => f
                .debug_struct("ClearCache")
                .field("generation", generation)
                .finish(),
            Self::DiscoverServers {
                generation,
                saved_url,
            } => f
                .debug_struct("DiscoverServers")
                .field("generation", generation)
                .field("saved_url", saved_url)
                .finish(),
            Self::FetchLibrary {
                generation,
                rows,
                refresh,
            } => f
                .debug_struct("FetchLibrary")
                .field("generation", generation)
                .field("rows", rows)
                .field("refresh", refresh)
                .finish(),
            Self::LoadRowPage {
                generation,
                row,
                offset,
            } => f
                .debug_struct("LoadRowPage")
                .field("generation", generation)
                .field("row", row)
                .field("offset", offset)
                .finish(),
            Self::FetchArtwork {
                generation,
                item_id,
                kind,
            } => f
                .debug_struct("FetchArtwork")
                .field("generation", generation)
                .field("item_id", item_id)
                .field("kind", kind)
                .finish(),
            Self::FetchArtworkPreview {
                generation,
                item_id,
            } => f
                .debug_struct("FetchArtworkPreview")
                .field("generation", generation)
                .field("item_id", item_id)
                .finish(),
        }
    }
}

#[derive(Clone, PartialEq)]
pub enum Event {
    ServerValidated {
        generation: u64,
        result: Result<ServerInfo>,
    },
    QuickConnectStarted {
        generation: u64,
        server_url: String,
        code: SecretString,
    },
    QuickConnectExpired {
        generation: u64,
    },
    QuickConnectFailed {
        generation: u64,
        error: JellyfinError,
    },
    PasswordFailed {
        generation: u64,
        error: JellyfinError,
    },
    AuthCancelled {
        generation: u64,
    },
    Connected {
        generation: u64,
        session: SessionInfo,
    },
    SessionRestored {
        generation: u64,
        result: Result<Option<RestoredSession>>,
    },
    SignedOut {
        generation: u64,
        cache_stale: bool,
    },
    SignOutFailed {
        generation: u64,
        error: JellyfinError,
    },
    SessionExpired {
        generation: u64,
        credential_delete_failed: bool,
        cache_stale: bool,
    },
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "cache command results are test-only")
    )]
    CacheSaved {
        generation: u64,
        result: Result<()>,
    },
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "cache command results are test-only")
    )]
    CacheLoaded {
        generation: u64,
        result: Result<Option<super::CacheSnapshot>>,
    },
    CacheCleared {
        generation: u64,
        result: Result<()>,
    },
    ServersDiscovered {
        generation: u64,
        result: Result<Vec<ServerInfo>>,
    },
    LibraryLoaded {
        generation: u64,
        rows: Vec<LibraryRow>,
    },
    RowLoaded {
        generation: u64,
        row: JellyfinHomeRow,
        items: Vec<ContentItem>,
        total: Option<usize>,
        next_offset: Option<usize>,
        append: bool,
    },
    RowFailed {
        generation: u64,
        row: JellyfinHomeRow,
        error: JellyfinError,
        append: bool,
    },
    ArtworkReady {
        generation: u64,
        item_id: String,
        kind: ArtworkKind,
        path: String,
    },
    ArtworkFailed {
        generation: u64,
        item_id: String,
        kind: ArtworkKind,
    },
    ArtworkEvicted {
        generation: u64,
        paths: Vec<String>,
    },
    LibraryFailed {
        generation: u64,
        error: JellyfinError,
    },
}

impl fmt::Debug for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ServerValidated { generation, result } => f
                .debug_struct("ServerValidated")
                .field("generation", generation)
                .field("result", result)
                .finish(),
            Self::QuickConnectStarted {
                generation,
                server_url,
                ..
            } => f
                .debug_struct("QuickConnectStarted")
                .field("generation", generation)
                .field("server_url", server_url)
                .field("code", &"<redacted>")
                .finish(),
            Self::QuickConnectExpired { generation } => f
                .debug_struct("QuickConnectExpired")
                .field("generation", generation)
                .finish(),
            Self::QuickConnectFailed { generation, error } => f
                .debug_struct("QuickConnectFailed")
                .field("generation", generation)
                .field("error", error)
                .finish(),
            Self::PasswordFailed { generation, error } => f
                .debug_struct("PasswordFailed")
                .field("generation", generation)
                .field("error", error)
                .finish(),
            Self::AuthCancelled { generation } => f
                .debug_struct("AuthCancelled")
                .field("generation", generation)
                .finish(),
            Self::Connected {
                generation,
                session,
            } => f
                .debug_struct("Connected")
                .field("generation", generation)
                .field("session", session)
                .finish(),
            Self::SessionRestored { generation, result } => f
                .debug_struct("SessionRestored")
                .field("generation", generation)
                .field("result", result)
                .finish(),
            Self::SignedOut {
                generation,
                cache_stale,
            } => f
                .debug_struct("SignedOut")
                .field("generation", generation)
                .field("cache_stale", cache_stale)
                .finish(),
            Self::SignOutFailed { generation, error } => f
                .debug_struct("SignOutFailed")
                .field("generation", generation)
                .field("error", error)
                .finish(),
            Self::SessionExpired {
                generation,
                credential_delete_failed,
                cache_stale,
            } => f
                .debug_struct("SessionExpired")
                .field("generation", generation)
                .field("credential_delete_failed", credential_delete_failed)
                .field("cache_stale", cache_stale)
                .finish(),
            Self::CacheSaved { generation, result } => f
                .debug_struct("CacheSaved")
                .field("generation", generation)
                .field("result", result)
                .finish(),
            Self::CacheLoaded { generation, result } => f
                .debug_struct("CacheLoaded")
                .field("generation", generation)
                .field("result", result)
                .finish(),
            Self::CacheCleared { generation, result } => f
                .debug_struct("CacheCleared")
                .field("generation", generation)
                .field("result", result)
                .finish(),
            Self::ServersDiscovered { generation, result } => f
                .debug_struct("ServersDiscovered")
                .field("generation", generation)
                .field("result", result)
                .finish(),
            Self::LibraryLoaded { generation, rows } => f
                .debug_struct("LibraryLoaded")
                .field("generation", generation)
                .field("rows", rows)
                .finish(),
            Self::RowLoaded {
                generation,
                row,
                items,
                total,
                next_offset,
                append,
            } => f
                .debug_struct("RowLoaded")
                .field("generation", generation)
                .field("row", row)
                .field("items", &items.len())
                .field("total", total)
                .field("next_offset", next_offset)
                .field("append", append)
                .finish(),
            Self::RowFailed {
                generation,
                row,
                error,
                append,
            } => f
                .debug_struct("RowFailed")
                .field("generation", generation)
                .field("row", row)
                .field("error", error)
                .field("append", append)
                .finish(),
            Self::ArtworkReady {
                generation,
                item_id,
                kind,
                path,
            } => f
                .debug_struct("ArtworkReady")
                .field("generation", generation)
                .field("item_id", item_id)
                .field("kind", kind)
                .field("path", path)
                .finish(),
            Self::ArtworkFailed {
                generation,
                item_id,
                kind,
            } => f
                .debug_struct("ArtworkFailed")
                .field("generation", generation)
                .field("item_id", item_id)
                .field("kind", kind)
                .finish(),
            Self::ArtworkEvicted { generation, paths } => f
                .debug_struct("ArtworkEvicted")
                .field("generation", generation)
                .field("paths", paths)
                .finish(),
            Self::LibraryFailed { generation, error } => f
                .debug_struct("LibraryFailed")
                .field("generation", generation)
                .field("error", error)
                .finish(),
        }
    }
}

#[derive(Default)]
struct Shared {
    generation: u64,
    cancel_epoch: u64,
}

enum Message {
    Command(Command),
    ValidateFinished {
        generation: u64,
        cancel_token: u64,
        result: Result<ServerInfo>,
    },
    QuickConnectBegan {
        generation: u64,
        cancel_token: u64,
        server: NormalizedServerUrl,
        allow_http: bool,
        result: Result<QuickConnectData>,
    },
    QuickConnectPolled {
        generation: u64,
        cancel_token: u64,
        outcome: PollOutcome,
    },
    PasswordFinished {
        generation: u64,
        cancel_token: u64,
        server: NormalizedServerUrl,
        allow_http: bool,
        result: Result<AuthResult>,
    },
    LogoutFinished {
        result: Result<()>,
    },
    DiscoverFinished {
        generation: u64,
        cancel_token: u64,
        result: Result<Vec<ServerInfo>>,
    },
    RestoreFinished {
        generation: u64,
        cancel_token: u64,
        outcome: RestoreOutcome,
    },
    RowFetchFinished {
        generation: u64,
        cancel_token: u64,
        row: JellyfinHomeRow,
        offset: usize,
        append: bool,
        result: Result<RowPage>,
    },
    ArtworkFinished {
        generation: u64,
        cancel_token: u64,
        item_id: String,
        kind: ArtworkKind,
        bulk: bool,
        epoch: u64,
        result: Result<(String, Vec<ArtworkEviction>)>,
    },
    Shutdown,
}

enum PollOutcome {
    Pending,
    Approved(Result<AuthResult>),
    PollFailed(JellyfinError),
}

enum RestoreOutcome {
    Done(Result<Option<RestoredSession>>),
    Restored {
        public: RestoredSession,
        session: Box<ActiveSession>,
        previous_account_id: String,
        device_id: String,
    },
    Rejected,
}

#[derive(Default)]
struct LibraryState {
    enabled: [bool; 3],
    rows_requested: [bool; 3],
    page_offsets: [HashSet<usize>; 3],
    rows: [Option<Vec<ContentItem>>; 3],
    cache_loaded: bool,
    artwork_requested: HashSet<(String, ArtworkKind)>,
    artwork_notified: HashSet<(String, ArtworkKind)>,
    artwork_paths: HashMap<PathBuf, (String, ArtworkKind)>,
    cache_tails: [Option<Vec<ContentItem>>; 3],
}

type ArtworkTarget = (String, ArtworkKind);
type ArtworkFallbackChains = HashMap<ArtworkTarget, Vec<Vec<ArtworkTarget>>>;

struct ArtJob {
    generation: u64,
    cancel_token: u64,
    session: ActiveSession,
    item_id: String,
    kind: ArtworkKind,
    preview: bool,
    bulk: bool,
    epoch: u64,
}

pub struct Service {
    sender: Option<mpsc::Sender<Message>>,
    shared: Arc<Mutex<Shared>>,
    pub receiver: mpsc::Receiver<Event>,
    worker: Option<JoinHandle<()>>,
}

impl Service {
    pub fn new(client: Client, preferences: &Path) -> Self {
        Self::with_config(client, preferences, ServiceConfig::default())
    }

    pub fn with_config(client: Client, preferences: &Path, config: ServiceConfig) -> Self {
        let (message_sender, message_receiver) = mpsc::channel();
        let (event_sender, event_receiver) = mpsc::channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let worker_shared = shared.clone();
        let worker_messages = message_sender.clone();
        let credentials_path = credentials::credentials_path(preferences);
        let cache = CacheStore::new(preferences);
        let artwork = ArtworkStore::new(preferences);
        let worker = thread::spawn(move || {
            run_worker(
                client,
                credentials_path,
                cache,
                artwork,
                config,
                message_receiver,
                worker_messages,
                event_sender,
                worker_shared,
            );
        });
        Self {
            sender: Some(message_sender),
            shared,
            receiver: event_receiver,
            worker: Some(worker),
        }
    }

    #[cfg(test)]
    pub(crate) fn cancellation_watcher(&self) -> impl Fn() -> (u64, u64) + Send + Sync + 'static {
        let shared = self.shared.clone();
        move || {
            let shared = super::lock(&shared);
            (shared.generation, shared.cancel_epoch)
        }
    }

    pub fn send(&self, command: Command) {
        let generation = command.generation();
        {
            let mut shared = super::lock(&self.shared);
            if generation < shared.generation {
                return;
            }
            if generation > shared.generation {
                shared.generation = generation;
            }
            if matches!(
                &command,
                Command::CancelAuth { .. } | Command::SignOut { .. }
            ) {
                shared.cancel_epoch = shared.cancel_epoch.wrapping_add(1);
            }
        }
        if let Some(sender) = &self.sender {
            let _ = sender.send(Message::Command(command));
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // Invalidate in-flight work before Shutdown so blocked auth tasks
        // cannot chain another request while the worker joins them.
        {
            let mut shared = super::lock(&self.shared);
            shared.generation = shared.generation.saturating_add(1);
            shared.cancel_epoch = shared.cancel_epoch.wrapping_add(1);
        }
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(Message::Shutdown);
            drop(sender);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AuthFlow {
    QuickConnect,
    Password,
}

#[derive(Clone)]
struct ActiveSession {
    server: NormalizedServerUrl,
    server_id: String,
    account_id: String,
    account_name: String,
    token: SecretString,
    allow_http: bool,
}

impl ActiveSession {
    fn info(&self) -> SessionInfo {
        SessionInfo {
            server_url: self.server.url.clone(),
            server_id: self.server_id.clone(),
            account_id: self.account_id.clone(),
            account_name: self.account_name.clone(),
        }
    }

    fn key(&self) -> CacheKey {
        CacheKey {
            server_url: self.server.url.clone(),
            account_id: self.account_id.clone(),
        }
    }
}

struct ActiveQuickConnect {
    generation: u64,
    cancel_token: u64,
    server: NormalizedServerUrl,
    allow_http: bool,
    secret: Arc<SecretString>,
    started: Instant,
    next_poll: Instant,
    poll_in_flight: bool,
}

struct Worker {
    client: Client,
    credentials_path: PathBuf,
    cache: CacheStore,
    artwork: ArtworkStore,
    config: ServiceConfig,
    events: mpsc::Sender<Event>,
    message_sender: mpsc::Sender<Message>,
    shared: Arc<Mutex<Shared>>,
    current_generation: u64,
    active_qc: Option<ActiveQuickConnect>,
    active_session: Option<ActiveSession>,
    validated_server: Option<ServerInfo>,
    last_validation_generation: Option<u64>,
    last_auth: Option<(u64, AuthFlow)>,
    last_restore_generation: Option<u64>,
    last_cancel_generation: Option<u64>,
    last_token_rejected_generation: Option<u64>,
    last_discovery_generation: Option<u64>,
    library: LibraryState,
    art_queue: VecDeque<ArtJob>,
    /// Ordered Home-card artwork fallback chains by requested source/kind.
    art_fallbacks: ArtworkFallbackChains,
    art_active: usize,
    /// Bulk Primary/Thumb jobs keep at most one slot so an interactive job can start immediately.
    art_active_bulk: usize,
    library_epoch: u64,
    preview_target: Option<String>,
    tasks: Vec<JoinHandle<()>>,
}

fn is_current_shared(shared: &Mutex<Shared>, generation: u64, cancel_token: u64) -> bool {
    let shared = super::lock(shared);
    shared.generation == generation && shared.cancel_epoch == cancel_token
}

fn restore_outcome(
    client: &Client,
    credentials_path: &Path,
    shared: &Mutex<Shared>,
    generation: u64,
    cancel_token: u64,
) -> Option<RestoreOutcome> {
    let stored = match credentials::load(credentials_path) {
        Err(error) => return Some(RestoreOutcome::Done(Err(error))),
        Ok(None) => return Some(RestoreOutcome::Done(Ok(None))),
        Ok(Some(stored)) => stored,
    };
    let server = match normalize_server_url(&stored.server_url) {
        Ok(server) => server,
        Err(_) => return Some(RestoreOutcome::Done(Err(invalid_credential()))),
    };
    if !is_current_shared(shared, generation, cancel_token) {
        return None;
    }
    // Credentials are only saved after the TV HTTP consent flow, so a stored
    // plain-HTTP session may restore and fetch content without re-prompting.
    let allow_http = server.needs_http_consent;
    let probe = client.probe_session(&server, allow_http, stored.access_token.expose());
    if !is_current_shared(shared, generation, cancel_token) {
        return None;
    }
    let StoredCredentials {
        server_url: _,
        server_id,
        account_id,
        access_token,
        device_id,
    } = stored;
    match probe {
        Ok(user) => {
            let server_id = server_id
                .filter(|value| !value.is_empty())
                .or(user.server_id)
                .unwrap_or_default();
            let previous_account_id = account_id;
            let public = RestoredSession {
                server_url: server.url.clone(),
                server_id: server_id.clone(),
                account_id: user.id.clone(),
            };
            let session = ActiveSession {
                server,
                server_id,
                account_id: user.id,
                account_name: user.name,
                token: access_token,
                allow_http,
            };
            Some(RestoreOutcome::Restored {
                public,
                session: Box::new(session),
                previous_account_id,
                device_id,
            })
        }
        Err(error) if matches!(error.kind(), ErrorKind::Unauthorized | ErrorKind::Forbidden) => {
            Some(RestoreOutcome::Rejected)
        }
        Err(_) => {
            let server_id = server_id.unwrap_or_default();
            let public = RestoredSession {
                server_url: server.url.clone(),
                server_id: server_id.clone(),
                account_id: account_id.clone(),
            };
            let session = ActiveSession {
                server,
                server_id,
                account_id: account_id.clone(),
                account_name: String::new(),
                token: access_token,
                allow_http,
            };
            Some(RestoreOutcome::Restored {
                public,
                session: Box::new(session),
                previous_account_id: account_id,
                device_id,
            })
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "artwork task mirrors worker job context"
)]
fn run_artwork_task(
    client: &Client,
    artwork: &ArtworkStore,
    shared: &Mutex<Shared>,
    generation: u64,
    cancel_token: u64,
    session: &ActiveSession,
    item_id: &str,
    kind: ArtworkKind,
) -> Result<(String, Vec<ArtworkEviction>)> {
    if !is_current_shared(shared, generation, cancel_token) {
        return Err(err(ErrorKind::Cancelled));
    }
    let image = client.fetch_artwork_image(
        &session.server,
        session.allow_http,
        session.token.expose(),
        item_id,
        kind,
    )?;
    if !is_current_shared(shared, generation, cancel_token) {
        return Err(err(ErrorKind::Cancelled));
    }
    let (path, identity, evicted) = artwork.save_image_if_current(
        &session.server.url,
        &session.account_id,
        item_id,
        kind,
        &image.bytes,
        || is_current_shared(shared, generation, cancel_token),
    )?;
    if !is_current_shared(shared, generation, cancel_token) {
        // Clean up only if the new generation has not already published this
        // path; all older cache files stay for the normal eviction cycle.
        artwork.discard_unpublished(&path, identity);
        drop(evicted);
        return Err(err(ErrorKind::Cancelled));
    }
    Ok((path.to_string_lossy().into_owned(), evicted))
}

fn promote_queued_backdrop_preview(queue: &mut VecDeque<ArtJob>, item_id: &str) -> bool {
    if let Some(index) = queue
        .iter()
        .position(|job| job.preview && job.item_id == item_id)
    {
        if let Some(job) = queue.remove(index) {
            queue.push_front(job);
        }
        true
    } else if let Some(index) = queue
        .iter()
        .position(|job| !job.preview && job.item_id == item_id && job.kind == ArtworkKind::Backdrop)
    {
        if let Some(mut job) = queue.remove(index) {
            // Promote without making it preview-only so stale-preview pruning cannot
            // discard a pending Home fallback chain.
            job.bulk = false;
            queue.push_front(job);
        }
        true
    } else {
        false
    }
}

fn home_art_candidates(item: &ContentItem) -> Vec<(String, ArtworkKind)> {
    let mut candidates: Vec<(String, ArtworkKind)> = Vec::new();
    let mut push = |source: &str, kind: ArtworkKind| {
        let source = source.trim();
        if !source.is_empty()
            && !candidates
                .iter()
                .any(|(existing, existing_kind)| existing == source && *existing_kind == kind)
        {
            candidates.push((source.to_string(), kind));
        }
    };
    if item.has_thumb {
        push(item.thumb_source_id(), ArtworkKind::Thumb);
    }
    if item.home_backdrop_available() {
        push(item.home_backdrop_source_id(), ArtworkKind::Backdrop);
    }
    if item.has_primary {
        push(&item.id, ArtworkKind::Primary);
    }
    candidates
}

#[expect(
    clippy::too_many_arguments,
    reason = "worker entry point receives isolated service dependencies"
)]
fn run_worker(
    client: Client,
    credentials_path: PathBuf,
    cache: CacheStore,
    artwork: ArtworkStore,
    config: ServiceConfig,
    messages: mpsc::Receiver<Message>,
    message_sender: mpsc::Sender<Message>,
    events: mpsc::Sender<Event>,
    shared: Arc<Mutex<Shared>>,
) {
    let mut worker = Worker {
        client,
        credentials_path,
        cache,
        artwork,
        config,
        events,
        message_sender,
        shared,
        current_generation: 0,
        active_qc: None,
        active_session: None,
        validated_server: None,
        last_validation_generation: None,
        last_auth: None,
        last_restore_generation: None,
        last_cancel_generation: None,
        last_token_rejected_generation: None,
        last_discovery_generation: None,
        library: LibraryState::default(),
        art_queue: VecDeque::new(),
        art_fallbacks: HashMap::new(),
        art_active: 0,
        art_active_bulk: 0,
        library_epoch: 0,
        preview_target: None,
        tasks: Vec::new(),
    };
    loop {
        worker.reap_tasks();
        let deadline = worker.next_deadline();
        let message = match deadline {
            Some(deadline) => {
                let now = Instant::now();
                if now >= deadline {
                    match messages.try_recv() {
                        Ok(message) => Some(message),
                        Err(TryRecvError::Empty) => {
                            worker.tick(now);
                            None
                        }
                        Err(TryRecvError::Disconnected) => break,
                    }
                } else {
                    match messages.recv_timeout(deadline - now) {
                        Ok(message) => Some(message),
                        Err(RecvTimeoutError::Timeout) => {
                            worker.tick(Instant::now());
                            None
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            }
            None => match messages.recv() {
                Ok(message) => Some(message),
                Err(_) => break,
            },
        };
        if let Some(message) = message {
            match message {
                Message::Command(command) => worker.handle_command(command),
                Message::ValidateFinished {
                    generation,
                    cancel_token,
                    result,
                } => worker.handle_validate_finished(generation, cancel_token, result),
                Message::QuickConnectBegan {
                    generation,
                    cancel_token,
                    server,
                    allow_http,
                    result,
                } => worker.handle_quick_connect_began(
                    generation,
                    cancel_token,
                    server,
                    allow_http,
                    result,
                ),
                Message::QuickConnectPolled {
                    generation,
                    cancel_token,
                    outcome,
                } => worker.handle_quick_connect_polled(generation, cancel_token, outcome),
                Message::PasswordFinished {
                    generation,
                    cancel_token,
                    server,
                    allow_http,
                    result,
                } => worker.handle_password_finished(
                    generation,
                    cancel_token,
                    server,
                    allow_http,
                    result,
                ),
                Message::LogoutFinished { result } => {
                    if let Err(error) = result {
                        eprintln!("Luma Jellyfin logout: {error}");
                    }
                }
                Message::DiscoverFinished {
                    generation,
                    cancel_token,
                    result,
                } => worker.handle_discover_finished(generation, cancel_token, result),
                Message::RestoreFinished {
                    generation,
                    cancel_token,
                    outcome,
                } => worker.handle_restore_finished(generation, cancel_token, outcome),
                Message::RowFetchFinished {
                    generation,
                    cancel_token,
                    row,
                    offset,
                    append,
                    result,
                } => worker.handle_row_fetch_finished(
                    generation,
                    cancel_token,
                    row,
                    offset,
                    append,
                    result,
                ),
                Message::ArtworkFinished {
                    generation,
                    cancel_token,
                    item_id,
                    kind,
                    bulk,
                    epoch,
                    result,
                } => worker.handle_artwork_finished(
                    generation,
                    cancel_token,
                    item_id,
                    kind,
                    bulk,
                    epoch,
                    result,
                ),
                Message::Shutdown => break,
            }
        }
    }
    worker.join_tasks();
}

impl Worker {
    fn reap_tasks(&mut self) {
        let mut pending = Vec::new();
        for task in self.tasks.drain(..) {
            if task.is_finished() {
                let _ = task.join();
            } else {
                pending.push(task);
            }
        }
        self.tasks = pending;
    }

    fn join_tasks(&mut self) {
        self.active_qc = None;
        for task in self.tasks.drain(..) {
            let _ = task.join();
        }
    }

    fn shared_snapshot(&self) -> (u64, u64) {
        let shared = super::lock(&self.shared);
        (shared.generation, shared.cancel_epoch)
    }

    fn is_current(&self, generation: u64, cancel_token: u64) -> bool {
        is_current_shared(&self.shared, generation, cancel_token)
    }

    fn emit(&self, generation: u64, cancel_token: u64, event: Event) {
        let shared = super::lock(&self.shared);
        if shared.generation == generation && shared.cancel_epoch == cancel_token {
            let _ = self.events.send(event);
        }
    }

    fn emit_auth_failure(
        &self,
        generation: u64,
        cancel_token: u64,
        flow: AuthFlow,
        error: JellyfinError,
    ) {
        let event = match flow {
            AuthFlow::QuickConnect => Event::QuickConnectFailed { generation, error },
            AuthFlow::Password => Event::PasswordFailed { generation, error },
        };
        self.emit(generation, cancel_token, event);
    }

    fn next_deadline(&self) -> Option<Instant> {
        self.active_qc.as_ref().map(|auth| {
            let expiry = auth.started + self.config.quick_connect_max_duration;
            if auth.poll_in_flight {
                expiry
            } else {
                auth.next_poll.min(expiry)
            }
        })
    }

    fn handle_command(&mut self, command: Command) {
        let generation = command.generation();
        let (shared_generation, cancel_token) = self.shared_snapshot();
        if generation < shared_generation {
            return;
        }
        if generation > self.current_generation {
            self.active_qc = None;
            self.current_generation = generation;
            self.reset_library_work();
        }
        if !self.is_current(generation, cancel_token) {
            return;
        }
        match command {
            Command::ValidateServer { generation, url } => {
                if self.last_validation_generation == Some(generation) {
                    return;
                }
                self.last_validation_generation = Some(generation);
                self.handle_validate_server(generation, cancel_token, url);
            }
            Command::BeginQuickConnect {
                generation,
                url,
                allow_http,
            } => {
                if self.last_auth == Some((generation, AuthFlow::QuickConnect)) {
                    return;
                }
                self.last_auth = Some((generation, AuthFlow::QuickConnect));
                self.active_qc = None;
                self.handle_begin_quick_connect(generation, cancel_token, url, allow_http);
            }
            Command::AuthenticatePassword {
                generation,
                url,
                allow_http,
                username,
                password,
            } => {
                if self.last_auth == Some((generation, AuthFlow::Password)) {
                    return;
                }
                self.last_auth = Some((generation, AuthFlow::Password));
                self.active_qc = None;
                self.handle_authenticate_password(
                    generation,
                    cancel_token,
                    url,
                    allow_http,
                    username,
                    password,
                );
            }
            Command::CancelAuth { generation } => {
                let cancel_token = self.advance_cancel_epoch();
                self.reset_library_work();
                let had_active = self.active_qc.take().is_some();
                if self.last_cancel_generation == Some(generation) && !had_active {
                    return;
                }
                self.last_cancel_generation = Some(generation);
                self.emit(
                    generation,
                    cancel_token,
                    Event::AuthCancelled { generation },
                );
            }
            Command::RestoreSession { generation } => {
                if self.last_restore_generation == Some(generation) {
                    return;
                }
                self.last_restore_generation = Some(generation);
                self.handle_restore_session(generation, cancel_token);
            }
            Command::SignOut { generation } => {
                let cancel_token = self.advance_cancel_epoch();
                self.handle_sign_out(generation, cancel_token);
            }
            Command::TokenRejected { generation } => {
                let cancel_token = self.advance_cancel_epoch();
                if self.last_token_rejected_generation == Some(generation) {
                    return;
                }
                self.last_token_rejected_generation = Some(generation);
                self.handle_token_rejected(generation, cancel_token);
            }
            #[cfg(test)]
            Command::SaveCache {
                generation,
                server_url,
                account_id,
                items,
            } => {
                self.handle_save_cache(generation, cancel_token, server_url, account_id, items);
            }
            #[cfg(test)]
            Command::LoadCache {
                generation,
                server_url,
                account_id,
            } => {
                self.handle_load_cache(generation, cancel_token, server_url, account_id);
            }
            Command::ClearCache { generation } => {
                let result = self.cache.clear();
                self.clear_artwork();
                self.art_fallbacks.clear();
                self.library.artwork_requested.clear();
                self.library.artwork_notified.clear();
                self.library.artwork_paths.clear();
                self.emit(
                    generation,
                    cancel_token,
                    Event::CacheCleared { generation, result },
                );
            }
            Command::DiscoverServers {
                generation,
                saved_url,
            } => {
                if self.last_discovery_generation == Some(generation) {
                    return;
                }
                self.last_discovery_generation = Some(generation);
                let client = self.client.clone();
                let sender = self.message_sender.clone();
                let shared = self.shared.clone();
                let task = thread::spawn(move || {
                    let result = discover_servers(&client, &saved_url, &|| {
                        !is_current_shared(&shared, generation, cancel_token)
                    });
                    let _ = sender.send(Message::DiscoverFinished {
                        generation,
                        cancel_token,
                        result,
                    });
                });
                self.tasks.push(task);
            }
            Command::FetchLibrary {
                generation,
                rows,
                refresh,
            } => {
                self.handle_fetch_library(generation, cancel_token, rows, refresh);
            }
            Command::LoadRowPage {
                generation,
                row,
                offset,
            } => {
                self.handle_load_row_page(generation, cancel_token, row, offset);
            }
            Command::FetchArtwork {
                generation,
                item_id,
                kind,
            } => {
                self.handle_fetch_artwork(generation, cancel_token, item_id, kind);
            }
            Command::FetchArtworkPreview {
                generation,
                item_id,
            } => {
                self.handle_fetch_artwork_preview(generation, cancel_token, item_id);
            }
        }
    }

    fn handle_validate_server(&mut self, generation: u64, cancel_token: u64, url: String) {
        let server = match normalize_server_url(&url) {
            Ok(server) => server,
            Err(error) => {
                self.emit(
                    generation,
                    cancel_token,
                    Event::ServerValidated {
                        generation,
                        result: Err(error),
                    },
                );
                return;
            }
        };
        let client = self.client.clone();
        let sender = self.message_sender.clone();
        let task = thread::spawn(move || {
            let result = client.validate_server(&server);
            let _ = sender.send(Message::ValidateFinished {
                generation,
                cancel_token,
                result,
            });
        });
        self.tasks.push(task);
    }

    fn handle_validate_finished(
        &mut self,
        generation: u64,
        cancel_token: u64,
        result: Result<ServerInfo>,
    ) {
        if self.last_validation_generation != Some(generation)
            || !self.is_current(generation, cancel_token)
        {
            return;
        }
        if let Ok(info) = &result {
            self.validated_server = Some(info.clone());
        }
        self.emit(
            generation,
            cancel_token,
            Event::ServerValidated { generation, result },
        );
    }

    fn handle_begin_quick_connect(
        &mut self,
        generation: u64,
        cancel_token: u64,
        url: String,
        allow_http: bool,
    ) {
        let server = match normalize_server_url(&url) {
            Ok(server) => server,
            Err(error) => {
                self.emit_auth_failure(generation, cancel_token, AuthFlow::QuickConnect, error);
                return;
            }
        };
        if server.needs_http_consent && !allow_http {
            self.emit_auth_failure(
                generation,
                cancel_token,
                AuthFlow::QuickConnect,
                err(ErrorKind::HttpNotAllowed),
            );
            return;
        }
        if !self.is_current(generation, cancel_token) {
            return;
        }
        let client = self.client.clone();
        let sender = self.message_sender.clone();
        let shared = self.shared.clone();
        let server_for_task = server.clone();
        let task = thread::spawn(move || {
            let result = client
                .quick_connect_enabled(&server_for_task, allow_http)
                .and_then(|_| {
                    if !is_current_shared(&shared, generation, cancel_token) {
                        return Err(err(ErrorKind::Cancelled));
                    }
                    client.initiate_quick_connect(&server_for_task, allow_http)
                });
            let _ = sender.send(Message::QuickConnectBegan {
                generation,
                cancel_token,
                server,
                allow_http,
                result,
            });
        });
        self.tasks.push(task);
    }

    fn handle_quick_connect_began(
        &mut self,
        generation: u64,
        cancel_token: u64,
        server: NormalizedServerUrl,
        allow_http: bool,
        result: Result<QuickConnectData>,
    ) {
        if self.last_auth != Some((generation, AuthFlow::QuickConnect))
            || !self.is_current(generation, cancel_token)
        {
            return;
        }
        let data = match result {
            Ok(data) => data,
            Err(error) => {
                self.emit_auth_failure(generation, cancel_token, AuthFlow::QuickConnect, error);
                return;
            }
        };
        let QuickConnectData { secret, code, .. } = data;
        let started = Instant::now();
        let next_poll = started + self.config.quick_connect_poll_initial;
        self.active_qc = Some(ActiveQuickConnect {
            generation,
            cancel_token,
            server: server.clone(),
            allow_http,
            secret: Arc::new(secret),
            started,
            next_poll,
            poll_in_flight: false,
        });
        self.emit(
            generation,
            cancel_token,
            Event::QuickConnectStarted {
                generation,
                server_url: server.url,
                code,
            },
        );
    }

    fn handle_authenticate_password(
        &mut self,
        generation: u64,
        cancel_token: u64,
        url: String,
        allow_http: bool,
        username: String,
        password: SecretString,
    ) {
        let server = match normalize_server_url(&url) {
            Ok(server) => server,
            Err(error) => {
                self.emit_auth_failure(generation, cancel_token, AuthFlow::Password, error);
                return;
            }
        };
        if server.needs_http_consent && !allow_http {
            self.emit_auth_failure(
                generation,
                cancel_token,
                AuthFlow::Password,
                err(ErrorKind::HttpNotAllowed),
            );
            return;
        }
        if !self.is_current(generation, cancel_token) {
            return;
        }
        let client = self.client.clone();
        let sender = self.message_sender.clone();
        let task = thread::spawn(move || {
            let result =
                client.authenticate_by_name(&server, allow_http, &username, password.expose());
            drop(password);
            let _ = sender.send(Message::PasswordFinished {
                generation,
                cancel_token,
                server,
                allow_http,
                result,
            });
        });
        self.tasks.push(task);
    }

    fn handle_password_finished(
        &mut self,
        generation: u64,
        cancel_token: u64,
        server: NormalizedServerUrl,
        allow_http: bool,
        result: Result<AuthResult>,
    ) {
        if self.last_auth != Some((generation, AuthFlow::Password))
            || !self.is_current(generation, cancel_token)
        {
            return;
        }
        match result {
            Ok(auth) => self.complete_auth(
                generation,
                cancel_token,
                server,
                allow_http,
                auth,
                AuthFlow::Password,
            ),
            Err(error) => {
                self.emit_auth_failure(generation, cancel_token, AuthFlow::Password, error);
            }
        }
    }

    fn complete_auth(
        &mut self,
        generation: u64,
        cancel_token: u64,
        server: NormalizedServerUrl,
        allow_http: bool,
        auth: AuthResult,
        flow: AuthFlow,
    ) {
        let AuthResult {
            user_id,
            user_name,
            access_token,
            server_id,
        } = auth;
        let server_id = if server_id.is_empty() {
            self.validated_server
                .as_ref()
                .filter(|info| info.server_url == server.url)
                .map(|info| info.server_id.clone())
                .unwrap_or_default()
        } else {
            server_id
        };
        let session = ActiveSession {
            server: server.clone(),
            server_id,
            account_id: user_id,
            account_name: user_name,
            token: access_token,
            allow_http,
        };
        if !self.is_current(generation, cancel_token) {
            return;
        }
        if let Err(error) = credentials::save(
            &self.credentials_path,
            &session.server.url,
            if session.server_id.is_empty() {
                None
            } else {
                Some(&session.server_id)
            },
            &session.account_id,
            self.client.device_id(),
            session.token.expose(),
        ) {
            self.emit_auth_failure(generation, cancel_token, flow, error);
            return;
        }
        if !self.is_current(generation, cancel_token) {
            let _ = credentials::delete(&self.credentials_path);
            return;
        }
        let key = session.key();
        let changed_account = self.active_session.as_ref().is_none_or(|previous| {
            previous.server.url != session.server.url || previous.account_id != session.account_id
        });
        if changed_account {
            self.clear_artwork();
        }
        if let Err(error) = self.cache.activate(&key) {
            eprintln!("Luma Jellyfin cache: {error}");
        }
        let info = session.info();
        self.active_session = Some(session);
        self.reset_library_work();
        self.emit(
            generation,
            cancel_token,
            Event::Connected {
                generation,
                session: info,
            },
        );
    }

    fn tick(&mut self, now: Instant) {
        let Some(auth) = self.active_qc.as_ref() else {
            return;
        };
        let generation = auth.generation;
        let cancel_token = auth.cancel_token;
        if !self.is_current(generation, cancel_token) {
            self.active_qc = None;
            return;
        }
        let expiry = auth.started + self.config.quick_connect_max_duration;
        if now >= expiry {
            self.active_qc = None;
            self.emit(
                generation,
                cancel_token,
                Event::QuickConnectExpired { generation },
            );
            return;
        }
        if auth.poll_in_flight || now < auth.next_poll {
            return;
        }
        let server = auth.server.clone();
        let allow_http = auth.allow_http;
        let secret = auth.secret.clone();
        if let Some(auth) = self.active_qc.as_mut() {
            auth.poll_in_flight = true;
        }
        let client = self.client.clone();
        let sender = self.message_sender.clone();
        let shared = self.shared.clone();
        let task = thread::spawn(move || {
            let outcome = match client.poll_quick_connect(&server, allow_http, secret.expose()) {
                Ok(data) if data.authenticated => {
                    if !is_current_shared(&shared, generation, cancel_token) {
                        return;
                    }
                    PollOutcome::Approved(client.authenticate_quick_connect(
                        &server,
                        allow_http,
                        secret.expose(),
                    ))
                }
                Ok(_) => PollOutcome::Pending,
                Err(error) => PollOutcome::PollFailed(error),
            };
            let _ = sender.send(Message::QuickConnectPolled {
                generation,
                cancel_token,
                outcome,
            });
        });
        self.tasks.push(task);
    }

    fn handle_quick_connect_polled(
        &mut self,
        generation: u64,
        cancel_token: u64,
        outcome: PollOutcome,
    ) {
        let Some(auth) = self.active_qc.as_ref() else {
            return;
        };
        if auth.generation != generation || auth.cancel_token != cancel_token {
            return;
        }
        if !self.is_current(generation, cancel_token) {
            self.active_qc = None;
            return;
        }
        match outcome {
            PollOutcome::Pending => {
                let next_poll = Instant::now() + self.config.quick_connect_poll_initial;
                if let Some(auth) = self.active_qc.as_mut() {
                    auth.poll_in_flight = false;
                    auth.next_poll = next_poll;
                }
            }
            PollOutcome::Approved(result) => {
                let Some(auth) = self.active_qc.take() else {
                    return;
                };
                let server = auth.server.clone();
                let allow_http = auth.allow_http;
                match result {
                    Ok(auth_result) => self.complete_auth(
                        generation,
                        cancel_token,
                        server,
                        allow_http,
                        auth_result,
                        AuthFlow::QuickConnect,
                    ),
                    Err(error) => {
                        self.emit_auth_failure(
                            generation,
                            cancel_token,
                            AuthFlow::QuickConnect,
                            error,
                        );
                    }
                }
            }
            PollOutcome::PollFailed(error) => match error.kind {
                ErrorKind::QuickConnectExpired => {
                    self.active_qc = None;
                    self.emit(
                        generation,
                        cancel_token,
                        Event::QuickConnectExpired { generation },
                    );
                }
                ErrorKind::Timeout | ErrorKind::Unreachable | ErrorKind::ServerError => {
                    let next_poll = Instant::now() + self.config.quick_connect_poll_backoff;
                    if let Some(auth) = self.active_qc.as_mut() {
                        auth.poll_in_flight = false;
                        auth.next_poll = next_poll;
                    }
                }
                _ => {
                    self.active_qc = None;
                    self.emit_auth_failure(generation, cancel_token, AuthFlow::QuickConnect, error);
                }
            },
        }
    }

    fn handle_restore_session(&mut self, generation: u64, cancel_token: u64) {
        let client = self.client.clone();
        let credentials_path = self.credentials_path.clone();
        let shared = self.shared.clone();
        let sender = self.message_sender.clone();
        let task = thread::spawn(move || {
            let outcome = restore_outcome(
                &client,
                &credentials_path,
                &shared,
                generation,
                cancel_token,
            );
            if let Some(outcome) = outcome {
                let _ = sender.send(Message::RestoreFinished {
                    generation,
                    cancel_token,
                    outcome,
                });
            }
        });
        self.tasks.push(task);
    }

    fn handle_restore_finished(
        &mut self,
        generation: u64,
        cancel_token: u64,
        outcome: RestoreOutcome,
    ) {
        if self.last_restore_generation != Some(generation)
            || !self.is_current(generation, cancel_token)
        {
            return;
        }
        match outcome {
            RestoreOutcome::Done(result) => {
                self.active_session = None;
                self.emit(
                    generation,
                    cancel_token,
                    Event::SessionRestored { generation, result },
                );
            }
            RestoreOutcome::Restored {
                public,
                session,
                previous_account_id,
                device_id,
            } => {
                if session.account_id != previous_account_id {
                    // Keep the credential file aligned with /Users/Me so restarts do not
                    // clear the same server/account cache every launch. Save on the worker
                    // thread and verify the restore is still current before committing it.
                    let server_id =
                        (!session.server_id.is_empty()).then_some(session.server_id.as_str());
                    if let Err(error) = credentials::save(
                        &self.credentials_path,
                        &session.server.url,
                        server_id,
                        &session.account_id,
                        &device_id,
                        session.token.expose(),
                    ) {
                        eprintln!("Luma Jellyfin credentials: {error}");
                    }
                    if !self.is_current(generation, cancel_token) {
                        let _ = credentials::delete(&self.credentials_path);
                        return;
                    }
                    let _ = self.cache.clear();
                    self.clear_artwork();
                }
                self.active_session = Some(*session);
                self.reset_library_work();
                self.emit(
                    generation,
                    cancel_token,
                    Event::SessionRestored {
                        generation,
                        result: Ok(Some(public)),
                    },
                );
            }
            RestoreOutcome::Rejected => {
                let _ = self.reject_token_in_worker(generation);
                return;
            }
        }
        if let Some(result) = self.cache.cleanup_revoked() {
            self.clear_artwork();
            self.emit(
                generation,
                cancel_token,
                Event::CacheCleared { generation, result },
            );
        }
    }

    fn handle_sign_out(&mut self, generation: u64, cancel_token: u64) {
        self.active_qc = None;
        self.reset_library_work();
        let stored = credentials::load(&self.credentials_path).ok().flatten();
        let allow_http = self
            .active_session
            .as_ref()
            .map(|session| session.allow_http)
            .unwrap_or(false);
        let (logout_server, logout_token) = match stored {
            Some(stored) => {
                let server = self
                    .active_session
                    .as_ref()
                    .map(|session| session.server.clone())
                    .or_else(|| normalize_server_url(&stored.server_url).ok());
                (server, Some(stored.access_token))
            }
            None => (None, None),
        };
        if let Err(error) = credentials::delete(&self.credentials_path) {
            self.emit(
                generation,
                cancel_token,
                Event::SignOutFailed { generation, error },
            );
            return;
        }
        self.active_session = None;
        self.clear_artwork();
        let cache_stale = match self.cache.clear() {
            Ok(()) => false,
            Err(_) => {
                if let Err(error) = self.cache.invalidate() {
                    eprintln!("Luma Jellyfin cache gate: {error}");
                }
                true
            }
        };
        self.emit(
            generation,
            cancel_token,
            Event::SignedOut {
                generation,
                cache_stale,
            },
        );
        if let (Some(server), Some(token)) = (logout_server, logout_token) {
            let client = self.client.clone();
            let sender = self.message_sender.clone();
            let task = thread::spawn(move || {
                let result = client.logout(&server, allow_http, token.expose());
                drop(token);
                let _ = sender.send(Message::LogoutFinished { result });
            });
            self.tasks.push(task);
        }
    }

    fn handle_token_rejected(&mut self, generation: u64, cancel_token: u64) {
        self.active_qc = None;
        self.active_session = None;
        self.reset_library_work();
        self.clear_artwork();
        let credential_delete_failed = credentials::delete(&self.credentials_path).is_err();
        // A successful invalidate durably gates the cache, so only a failed
        // gate needs State's persistent ClearCache retry/error treatment.
        let cache_stale = match self.cache.invalidate() {
            Ok(()) => false,
            Err(error) => {
                eprintln!("Luma Jellyfin cache gate: {error}");
                true
            }
        };
        self.emit(
            generation,
            cancel_token,
            Event::SessionExpired {
                generation,
                credential_delete_failed,
                cache_stale,
            },
        );
    }

    fn handle_discover_finished(
        &mut self,
        generation: u64,
        cancel_token: u64,
        result: Result<Vec<ServerInfo>>,
    ) {
        if self.last_discovery_generation != Some(generation)
            || !self.is_current(generation, cancel_token)
        {
            return;
        }
        let result = match result {
            Err(error) if error.kind() != ErrorKind::Cancelled => Err(error),
            Err(_) => return,
            Ok(servers) => Ok(servers),
        };
        self.emit(
            generation,
            cancel_token,
            Event::ServersDiscovered { generation, result },
        );
    }

    fn advance_cancel_epoch(&self) -> u64 {
        let mut shared = super::lock(&self.shared);
        shared.cancel_epoch = shared.cancel_epoch.wrapping_add(1);
        shared.cancel_epoch
    }

    fn reset_library_work(&mut self) {
        self.library = LibraryState::default();
        self.art_queue.clear();
        self.art_fallbacks.clear();
        self.art_active_bulk = 0;
        self.library_epoch = self.library_epoch.wrapping_add(1);
        self.preview_target = None;
        // Old-epoch tasks still occupy the shared two-task limit until they finish/cancel,
        // but epoch-checked accounting keeps them from blocking the new bulk slot.
    }

    fn clear_artwork(&self) {
        if let Err(error) = self.artwork.clear() {
            eprintln!("Luma Jellyfin artwork: {error}");
        }
    }

    fn reject_token_in_worker(&mut self, generation: u64) -> u64 {
        let cancel_token = self.advance_cancel_epoch();
        self.handle_token_rejected(generation, cancel_token);
        cancel_token
    }

    fn save_library_cache(&self) {
        let Some(session) = self.active_session.as_ref() else {
            return;
        };
        let mut rows = self.library.rows.clone();
        for (index, row) in rows.iter_mut().enumerate() {
            if let (Some(current), Some(tail)) =
                (row.as_mut(), self.library.cache_tails[index].as_ref())
            {
                for item in tail {
                    if !current.iter().any(|existing| existing.id == item.id) {
                        current.push(item.clone());
                    }
                }
            }
        }
        let items = library::cached_items_from_rows(&rows, self.library.enabled);
        if let Err(error) = self.cache.save(&session.key(), &items) {
            eprintln!("Luma Jellyfin cache: {error}");
        }
    }

    fn notify_existing_artwork(
        &mut self,
        generation: u64,
        cancel_token: u64,
        items: &[ContentItem],
    ) {
        let Some(session) = self.active_session.clone() else {
            return;
        };
        for item in items {
            let mut candidates = vec![
                (item.id.clone(), ArtworkKind::Primary),
                (item.thumb_source_id().to_owned(), ArtworkKind::Thumb),
                (item.backdrop_source_id().to_owned(), ArtworkKind::Backdrop),
            ];
            if item.home_backdrop_source_id() != item.backdrop_source_id() {
                candidates.push((
                    item.home_backdrop_source_id().to_owned(),
                    ArtworkKind::Backdrop,
                ));
            }
            for (item_id, kind) in candidates {
                if item_id.trim().is_empty() {
                    continue;
                }
                let item_id = item_id.trim().to_owned();
                if let Some(path) = self.artwork.existing_path(
                    &session.server.url,
                    &session.account_id,
                    &item_id,
                    kind,
                ) {
                    let key = (item_id.clone(), kind);
                    self.library.artwork_requested.insert(key.clone());
                    self.library.artwork_paths.insert(path.clone(), key.clone());
                    if self.library.artwork_notified.insert(key) {
                        self.emit(
                            generation,
                            cancel_token,
                            Event::ArtworkReady {
                                generation,
                                item_id,
                                kind,
                                path: path.to_string_lossy().into_owned(),
                            },
                        );
                    }
                }
            }
        }
    }

    fn ensure_artwork(
        &mut self,
        generation: u64,
        cancel_token: u64,
        item_id: &str,
        kind: ArtworkKind,
        preview: bool,
        bulk: bool,
    ) {
        let Some(session) = self.active_session.clone() else {
            return;
        };
        let key = (item_id.to_string(), kind);
        if let Some(path) =
            self.artwork
                .existing_path(&session.server.url, &session.account_id, item_id, kind)
        {
            self.art_fallbacks.remove(&key);
            self.library.artwork_requested.insert(key.clone());
            self.library.artwork_paths.insert(path.clone(), key.clone());
            if self.library.artwork_notified.insert(key) {
                self.emit(
                    generation,
                    cancel_token,
                    Event::ArtworkReady {
                        generation,
                        item_id: item_id.to_string(),
                        kind,
                        path: path.to_string_lossy().into_owned(),
                    },
                );
            }
            return;
        }
        if !self.library.artwork_requested.insert(key) {
            return;
        }
        let job = ArtJob {
            generation,
            cancel_token,
            session,
            item_id: item_id.to_string(),
            kind,
            preview,
            bulk,
            epoch: self.library_epoch,
        };
        if !bulk {
            self.art_queue.push_front(job);
        } else {
            self.art_queue.push_back(job);
        }
    }

    fn start_art_jobs(&mut self) {
        while self.art_active < 2 {
            let next =
                self.art_queue.iter().position(|job| !job.bulk).or_else(|| {
                    (self.art_active_bulk == 0 && !self.art_queue.is_empty()).then_some(0)
                });
            let Some(index) = next else {
                break;
            };
            let Some(mut job) = self.art_queue.remove(index) else {
                break;
            };
            if job.preview && self.preview_target.as_deref() != Some(job.item_id.as_str()) {
                let key = (job.item_id.clone(), job.kind);
                if self.art_fallbacks.contains_key(&key) {
                    // Shares a pending Home fallback chain: keep it as fallback work.
                    job.preview = false;
                } else {
                    self.library.artwork_requested.remove(&key);
                    self.emit(
                        job.generation,
                        job.cancel_token,
                        Event::ArtworkFailed {
                            generation: job.generation,
                            item_id: job.item_id.clone(),
                            kind: job.kind,
                        },
                    );
                    continue;
                }
            }
            if !self.is_current(job.generation, job.cancel_token) {
                continue;
            }
            let matches_session = self.active_session.as_ref().is_some_and(|session| {
                session.server.url == job.session.server.url
                    && session.account_id == job.session.account_id
            });
            if !matches_session {
                continue;
            }
            let bulk = job.bulk;
            self.art_active += 1;
            if bulk {
                self.art_active_bulk += 1;
            }
            let client = self.client.clone();
            let artwork = self.artwork.clone();
            let sender = self.message_sender.clone();
            let shared = self.shared.clone();
            let generation = job.generation;
            let cancel_token = job.cancel_token;
            let session = job.session;
            let item_id = job.item_id;
            let kind = job.kind;
            let epoch = job.epoch;
            let task = thread::spawn(move || {
                let result = run_artwork_task(
                    &client,
                    &artwork,
                    &shared,
                    generation,
                    cancel_token,
                    &session,
                    &item_id,
                    kind,
                );
                let _ = sender.send(Message::ArtworkFinished {
                    generation,
                    cancel_token,
                    item_id,
                    kind,
                    bulk,
                    epoch,
                    result,
                });
            });
            self.tasks.push(task);
        }
    }

    fn spawn_row_fetch(
        &mut self,
        generation: u64,
        cancel_token: u64,
        session: ActiveSession,
        row: JellyfinHomeRow,
        offset: usize,
        append: bool,
    ) {
        let client = self.client.clone();
        let sender = self.message_sender.clone();
        let shared = self.shared.clone();
        let task = thread::spawn(move || {
            let result = (|| {
                let mut scan_offset = offset;
                for _ in 0..MAX_EMPTY_ROW_PAGE_SCANS {
                    if !is_current_shared(&shared, generation, cancel_token) {
                        return Err(err(ErrorKind::Cancelled));
                    }
                    let page = library::fetch_row_page(
                        &client,
                        &session.server,
                        session.allow_http,
                        session.token.expose(),
                        &session.account_id,
                        row,
                        scan_offset,
                    )?;
                    if !is_current_shared(&shared, generation, cancel_token) {
                        return Err(err(ErrorKind::Cancelled));
                    }
                    if page.items.is_empty()
                        && let Some(next_offset) = page.next_offset
                        && next_offset > scan_offset
                    {
                        scan_offset = next_offset;
                        continue;
                    }
                    return Ok(page);
                }
                Err(err(ErrorKind::InvalidResponse))
            })();
            let _ = sender.send(Message::RowFetchFinished {
                generation,
                cancel_token,
                row,
                offset,
                append,
                result,
            });
        });
        self.tasks.push(task);
    }

    fn auto_home_artwork(&mut self, generation: u64, cancel_token: u64, items: &[ContentItem]) {
        for item in items {
            let candidates = home_art_candidates(item);
            for (index, candidate) in candidates.iter().enumerate() {
                let rest = candidates[index + 1..].to_vec();
                let chains = self.art_fallbacks.entry(candidate.clone()).or_default();
                if !chains.contains(&rest) {
                    chains.push(rest);
                }
            }
            if let Some((item_id, kind)) = candidates.first() {
                self.ensure_artwork(generation, cancel_token, item_id, *kind, false, true);
            }
        }
        self.start_art_jobs();
    }

    fn queue_art_fallback(
        &mut self,
        generation: u64,
        cancel_token: u64,
        item_id: &str,
        kind: ArtworkKind,
    ) {
        let key = (item_id.to_string(), kind);
        let Some(chains) = self.art_fallbacks.remove(&key) else {
            return;
        };
        for mut chain in chains {
            let Some((next_id, next_kind)) = chain.first().cloned() else {
                continue;
            };
            let rest = chain.split_off(1);
            let next_chains = self
                .art_fallbacks
                .entry((next_id.clone(), next_kind))
                .or_default();
            if !next_chains.contains(&rest) {
                next_chains.push(rest);
            }
            self.ensure_artwork(generation, cancel_token, &next_id, next_kind, false, true);
        }
    }

    fn handle_fetch_library(
        &mut self,
        generation: u64,
        cancel_token: u64,
        rows: [bool; 3],
        refresh: bool,
    ) {
        let Some(session) = self.active_session.clone() else {
            self.emit(
                generation,
                cancel_token,
                Event::LibraryFailed {
                    generation,
                    error: err(ErrorKind::Unavailable),
                },
            );
            return;
        };
        self.library.enabled = rows;
        for (index, enabled) in rows.iter().enumerate() {
            if !enabled {
                self.library.rows[index] = None;
            }
        }
        let _ = refresh;
        if !self.library.cache_loaded {
            self.library.cache_loaded = true;
            match self.cache.load(&session.key()) {
                Ok(Some(snapshot)) => {
                    let cached = library::rows_from_cached_items(&snapshot.items, rows);
                    self.library.cache_tails = [None, None, None];
                    for row in &cached {
                        self.library.rows[row.row.index()] = Some(row.items.clone());
                    }
                    if snapshot.items.len()
                        != cached.iter().map(|row| row.items.len()).sum::<usize>()
                    {
                        self.save_library_cache();
                    }
                    if !cached.is_empty() {
                        self.emit(
                            generation,
                            cancel_token,
                            Event::LibraryLoaded {
                                generation,
                                rows: cached.clone(),
                            },
                        );
                        for row in &cached {
                            self.notify_existing_artwork(generation, cancel_token, &row.items);
                        }
                    }
                }
                Ok(None) => {}
                Err(error) => eprintln!("Luma Jellyfin cache: {error}"),
            }
        }
        for row in JellyfinHomeRow::ALL {
            let index = row.index();
            if !rows[index] || self.library.rows_requested[index] {
                continue;
            }
            self.library.rows_requested[index] = true;
            self.spawn_row_fetch(generation, cancel_token, session.clone(), row, 0, false);
        }
    }

    fn handle_load_row_page(
        &mut self,
        generation: u64,
        cancel_token: u64,
        row: JellyfinHomeRow,
        offset: usize,
    ) {
        let Some(session) = self.active_session.clone() else {
            self.emit(
                generation,
                cancel_token,
                Event::LibraryFailed {
                    generation,
                    error: err(ErrorKind::Unavailable),
                },
            );
            return;
        };
        let index = row.index();
        if !self.library.page_offsets[index].insert(offset) {
            return;
        }
        self.spawn_row_fetch(generation, cancel_token, session, row, offset, offset > 0);
    }

    fn handle_fetch_artwork(
        &mut self,
        generation: u64,
        cancel_token: u64,
        item_id: String,
        kind: ArtworkKind,
    ) {
        if self.active_session.is_none() {
            self.emit(
                generation,
                cancel_token,
                Event::LibraryFailed {
                    generation,
                    error: err(ErrorKind::Unavailable),
                },
            );
            return;
        }
        if item_id.is_empty() || item_id.len() > 200 || item_id.chars().any(char::is_control) {
            self.emit(
                generation,
                cancel_token,
                Event::ArtworkFailed {
                    generation,
                    item_id,
                    kind,
                },
            );
            return;
        }
        self.ensure_artwork(generation, cancel_token, &item_id, kind, false, false);
        self.start_art_jobs();
    }

    fn handle_fetch_artwork_preview(
        &mut self,
        generation: u64,
        cancel_token: u64,
        item_id: String,
    ) {
        if self.active_session.is_none() {
            self.emit(
                generation,
                cancel_token,
                Event::LibraryFailed {
                    generation,
                    error: err(ErrorKind::Unavailable),
                },
            );
            return;
        }
        if item_id.is_empty() || item_id.len() > 200 || item_id.chars().any(char::is_control) {
            self.emit(
                generation,
                cancel_token,
                Event::ArtworkFailed {
                    generation,
                    item_id,
                    kind: ArtworkKind::Backdrop,
                },
            );
            return;
        }
        self.preview_target = Some(item_id.clone());
        let mut retained = VecDeque::with_capacity(self.art_queue.len());
        let mut stale = Vec::new();
        while let Some(mut job) = self.art_queue.pop_front() {
            if job.preview && job.item_id != item_id {
                let key = (job.item_id.clone(), job.kind);
                if self.art_fallbacks.contains_key(&key) {
                    // Do not lose a pending Home fallback chain shared with this key.
                    job.preview = false;
                    retained.push_back(job);
                } else {
                    stale.push(job);
                }
            } else {
                retained.push_back(job);
            }
        }
        self.art_queue = retained;
        for job in stale {
            self.library
                .artwork_requested
                .remove(&(job.item_id.clone(), job.kind));
            self.emit(
                job.generation,
                job.cancel_token,
                Event::ArtworkFailed {
                    generation: job.generation,
                    item_id: job.item_id.clone(),
                    kind: job.kind,
                },
            );
            self.queue_art_fallback(job.generation, job.cancel_token, &job.item_id, job.kind);
        }
        if !promote_queued_backdrop_preview(&mut self.art_queue, &item_id) {
            self.ensure_artwork(
                generation,
                cancel_token,
                &item_id,
                ArtworkKind::Backdrop,
                true,
                false,
            );
        }
        self.start_art_jobs();
    }

    fn handle_row_fetch_finished(
        &mut self,
        generation: u64,
        cancel_token: u64,
        row: JellyfinHomeRow,
        offset: usize,
        append: bool,
        result: Result<RowPage>,
    ) {
        if !self.is_current(generation, cancel_token) {
            return;
        }
        match result {
            Ok(page) => {
                let index = row.index();
                if append {
                    if let Some(existing) = self.library.rows[index].as_mut() {
                        for item in &page.items {
                            if !existing.iter().any(|current| current.id == item.id) {
                                existing.push(item.clone());
                            }
                        }
                    } else {
                        self.library.rows[index] = Some(page.items.clone());
                    }
                    if page.next_offset.is_none() {
                        self.library.cache_tails[index] = None;
                    }
                } else {
                    let previous = self.library.rows[index].clone().unwrap_or_default();
                    self.library.rows[index] = Some(page.items.clone());
                    if offset == 0
                        && page.next_offset.is_some()
                        && previous.len() > page.items.len()
                    {
                        // Keep the cached tail across a first-page refresh until
                        // later pages replace it or the server reports the end.
                        self.library.cache_tails[index] = Some(previous);
                    } else {
                        self.library.cache_tails[index] = None;
                    }
                }
                self.save_library_cache();
                self.emit(
                    generation,
                    cancel_token,
                    Event::RowLoaded {
                        generation,
                        row,
                        items: page.items.clone(),
                        total: page.total,
                        next_offset: page.next_offset,
                        append,
                    },
                );
                self.auto_home_artwork(generation, cancel_token, &page.items);
            }
            Err(error)
                if matches!(error.kind(), ErrorKind::Unauthorized | ErrorKind::Forbidden) =>
            {
                self.reject_token_in_worker(generation);
            }
            Err(error) if error.kind() == ErrorKind::Cancelled => {}
            Err(error) => {
                self.library.page_offsets[row.index()].remove(&offset);
                self.emit(
                    generation,
                    cancel_token,
                    Event::RowFailed {
                        generation,
                        row,
                        error,
                        append,
                    },
                );
            }
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "artwork completion carries worker job context"
    )]
    fn handle_artwork_finished(
        &mut self,
        generation: u64,
        cancel_token: u64,
        item_id: String,
        kind: ArtworkKind,
        bulk: bool,
        epoch: u64,
        result: Result<(String, Vec<ArtworkEviction>)>,
    ) {
        self.art_active = self.art_active.saturating_sub(1);
        if bulk && epoch == self.library_epoch {
            self.art_active_bulk = self.art_active_bulk.saturating_sub(1);
        }
        if self.is_current(generation, cancel_token) {
            match result {
                Ok((path, evicted)) => {
                    let path_buf = PathBuf::from(&path);
                    if !self.artwork.publish_path(&path_buf) {
                        let key = (item_id.clone(), kind);
                        self.library.artwork_requested.remove(&key);
                        self.library.artwork_notified.remove(&key);
                        self.library.artwork_paths.remove(&path_buf);
                        self.emit(
                            generation,
                            cancel_token,
                            Event::ArtworkFailed {
                                generation,
                                item_id: item_id.clone(),
                                kind,
                            },
                        );
                        self.queue_art_fallback(generation, cancel_token, &item_id, kind);
                    } else {
                        let key = (item_id.clone(), kind);
                        let removed = self.artwork.remove_evicted(&evicted);
                        let mut keys = Vec::new();
                        for old in &removed {
                            if let Some(key) = self.library.artwork_paths.remove(Path::new(old)) {
                                keys.push(key);
                            }
                        }
                        for key in keys {
                            self.library.artwork_requested.remove(&key);
                            self.library.artwork_notified.remove(&key);
                        }
                        self.art_fallbacks.remove(&key);
                        self.library.artwork_paths.insert(path_buf, key.clone());
                        if !removed.is_empty() {
                            self.emit(
                                generation,
                                cancel_token,
                                Event::ArtworkEvicted {
                                    generation,
                                    paths: removed,
                                },
                            );
                        }
                        if self.library.artwork_notified.insert(key) {
                            // A superseded active preview may still satisfy a coalesced State
                            // request (focus/details returning to this item): publish the path.
                            self.emit(
                                generation,
                                cancel_token,
                                Event::ArtworkReady {
                                    generation,
                                    item_id,
                                    kind,
                                    path,
                                },
                            );
                        }
                    }
                }
                Err(error)
                    if matches!(error.kind(), ErrorKind::Unauthorized | ErrorKind::Forbidden) =>
                {
                    self.reject_token_in_worker(generation);
                }
                Err(error) if error.kind() == ErrorKind::Cancelled => {}
                Err(_) => {
                    self.library
                        .artwork_requested
                        .remove(&(item_id.clone(), kind));
                    self.emit(
                        generation,
                        cancel_token,
                        Event::ArtworkFailed {
                            generation,
                            item_id: item_id.clone(),
                            kind,
                        },
                    );
                    self.queue_art_fallback(generation, cancel_token, &item_id, kind);
                }
            }
        }
        self.start_art_jobs();
    }

    #[cfg(test)]
    fn handle_save_cache(
        &mut self,
        generation: u64,
        cancel_token: u64,
        server_url: String,
        account_id: String,
        items: Vec<CachedItem>,
    ) {
        let Some(session) = self.active_session.as_ref() else {
            self.emit(
                generation,
                cancel_token,
                Event::CacheSaved {
                    generation,
                    result: Err(err(ErrorKind::Stale)),
                },
            );
            return;
        };
        let server = match normalize_server_url(&server_url) {
            Ok(server) => server,
            Err(error) => {
                self.emit(
                    generation,
                    cancel_token,
                    Event::CacheSaved {
                        generation,
                        result: Err(error),
                    },
                );
                return;
            }
        };
        if server.url != session.server.url || account_id != session.account_id {
            self.emit(
                generation,
                cancel_token,
                Event::CacheSaved {
                    generation,
                    result: Err(err(ErrorKind::Stale)),
                },
            );
            return;
        }
        let key = session.key();
        let result = self.cache.save(&key, &items);
        self.emit(
            generation,
            cancel_token,
            Event::CacheSaved { generation, result },
        );
    }

    #[cfg(test)]
    fn handle_load_cache(
        &mut self,
        generation: u64,
        cancel_token: u64,
        server_url: String,
        account_id: String,
    ) {
        let Some(session) = self.active_session.as_ref() else {
            self.emit(
                generation,
                cancel_token,
                Event::CacheLoaded {
                    generation,
                    result: Ok(None),
                },
            );
            return;
        };
        let server = match normalize_server_url(&server_url) {
            Ok(server) => server,
            Err(error) => {
                self.emit(
                    generation,
                    cancel_token,
                    Event::CacheLoaded {
                        generation,
                        result: Err(error),
                    },
                );
                return;
            }
        };
        let result = if server.url == session.server.url && account_id == session.account_id {
            self.cache.load(&session.key())
        } else {
            Ok(None)
        };
        self.emit(
            generation,
            cancel_token,
            Event::CacheLoaded { generation, result },
        );
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    fn job(id: &str, kind: ArtworkKind, preview: bool, bulk: bool) -> ArtJob {
        ArtJob {
            generation: 1,
            cancel_token: 1,
            session: ActiveSession {
                server: NormalizedServerUrl {
                    url: "https://jellyfin.example".into(),
                    scheme: "https".into(),
                    host: "jellyfin.example".into(),
                    port: None,
                    base_path: String::new(),
                    used_http_default: false,
                    needs_http_consent: false,
                },
                server_id: "server".into(),
                account_id: "account".into(),
                account_name: "Account".into(),
                token: SecretString::new("token"),
                allow_http: false,
            },
            item_id: id.into(),
            kind,
            preview,
            bulk,
            epoch: 0,
        }
    }

    #[test]
    fn preview_promotes_queued_bulk_backdrop_without_becoming_preview_only() {
        let mut queue = VecDeque::from([
            job("third", ArtworkKind::Backdrop, false, true),
            job("target", ArtworkKind::Backdrop, false, true),
        ]);
        assert!(promote_queued_backdrop_preview(&mut queue, "target"));
        let front = queue.front().unwrap();
        assert_eq!(front.item_id, "target");
        assert!(!front.bulk);
        assert!(
            !front.preview,
            "promoted fallback work must survive stale-preview pruning"
        );
        assert_eq!(queue.get(1).unwrap().item_id, "third");

        let mut preview = VecDeque::from([
            job("other", ArtworkKind::Backdrop, false, true),
            job("target", ArtworkKind::Backdrop, true, false),
        ]);
        assert!(promote_queued_backdrop_preview(&mut preview, "target"));
        let front = preview.front().unwrap();
        assert_eq!(front.item_id, "target");
        assert!(front.preview);
        assert!(!front.bulk);
    }
}
