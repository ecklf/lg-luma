//! Jellyfin provider foundation: URL/TLS-safe HTTP client, Quick Connect and
//! password authentication state machines, secure credential storage, bounded
//! cache and a generation-aware off-SDL worker.

mod artwork;
mod cache;
mod client;
mod credentials;
mod discovery;
mod library;
mod worker;

#[cfg(test)]
mod tests;

use std::fmt;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// Recover poisoned state instead of permanently panicking cache/worker callers:
/// each operation validates or rebuilds the state it touches before committing.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Directory fsync is extra durability after the file itself was fsynced and renamed.
/// Some TV filesystems reject it, so treat those errors as unsupported rather than failed.
pub(super) fn sync_parent_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        let directory = path.parent().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "path has no parent")
        })?;
        match std::fs::File::open(directory).and_then(|file| file.sync_all()) {
            Ok(()) => Ok(()),
            Err(error) if matches!(error.raw_os_error(), Some(22 | 95 | 30)) => Ok(()),
            Err(error) => Err(error),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

#[cfg(test)]
pub(crate) use artwork::ArtworkStore;
pub use cache::CacheSnapshot;
#[cfg(test)]
pub use cache::{CACHE_MAX_BYTES, CACHE_MAX_ITEMS, CacheKey, CacheStore, CachedItem, cache_path};
pub use client::{Client, ServerInfo, normalize_server_url};
pub use credentials::SecretString;
#[cfg(test)]
pub use credentials::credentials_path;
pub(crate) use credentials::wipe_string;
pub(crate) use discovery::discover_servers;
pub use library::ArtworkKind;
#[cfg(test)]
pub use library::LibraryRow;
pub use worker::{Command, Event, Service, ServiceConfig};
#[cfg(test)]
pub use worker::{RestoredSession, SessionInfo, restored_session};

/// Stable, local error categories. Messages never contain raw server bodies or
/// credentials.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    InvalidUrl,
    HttpNotAllowed,
    Unreachable,
    Unavailable,
    Tls,
    Timeout,
    NotJellyfin,
    QuickConnectDisabled,
    QuickConnectExpired,
    Unauthorized,
    Forbidden,
    ServerError,
    SignoutDeleteFailed,
    CredentialError,
    Cancelled,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "stale cache command results are test-only")
    )]
    Stale,
    InvalidResponse,
    ResponseTooLarge,
    Redirect,
    CacheError,
}

impl ErrorKind {
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidUrl => "invalid_url",
            Self::HttpNotAllowed => "http_not_allowed",
            Self::Unreachable => "unreachable",
            Self::Unavailable => "unavailable",
            Self::Tls => "tls",
            Self::Timeout => "timeout",
            Self::NotJellyfin => "not_jellyfin",
            Self::QuickConnectDisabled => "quick_connect_disabled",
            Self::QuickConnectExpired => "quick_connect_expired",
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::ServerError => "server_error",
            Self::SignoutDeleteFailed => "signout_delete_failed",
            Self::CredentialError => "credential_error",
            Self::Cancelled => "cancelled",
            Self::Stale => "stale",
            Self::InvalidResponse => "invalid_response",
            Self::ResponseTooLarge => "response_too_large",
            Self::Redirect => "redirect",
            Self::CacheError => "cache_error",
        }
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct JellyfinError {
    pub kind: ErrorKind,
}

impl JellyfinError {
    #[cfg(test)]
    pub const fn new(kind: ErrorKind) -> Self {
        Self { kind }
    }

    pub const fn kind(self) -> ErrorKind {
        self.kind
    }
}

impl fmt::Display for JellyfinError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.kind.code())
    }
}

impl std::error::Error for JellyfinError {}

pub(crate) type Result<T> = std::result::Result<T, JellyfinError>;

pub(crate) const fn err(kind: ErrorKind) -> JellyfinError {
    JellyfinError { kind }
}
