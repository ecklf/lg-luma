//! Jellyfin provider foundation for Phase 7: URL/TLS-safe HTTP client, Quick
//! Connect and password authentication state machines, secure credential
//! storage, bounded cache and a generation-aware off-SDL worker.
#![allow(dead_code, unused_imports)]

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

pub(crate) use artwork::ArtworkStore;
pub use cache::{
    CACHE_MAX_BYTES, CACHE_MAX_ITEMS, CacheKey, CacheSnapshot, CacheStore, CachedItem, cache_path,
};
pub use client::{Client, NormalizedServerUrl, ServerInfo, normalize_server_url};
pub(crate) use credentials::wipe_string;
pub use credentials::{SecretString, credentials_path};
pub(crate) use discovery::discover_servers;
pub use library::{ArtworkKind, LibraryRow};
pub use worker::{
    Command, Event, RestoredSession, Service, ServiceConfig, SessionInfo, restored_session,
};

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
    pub const fn new(kind: ErrorKind) -> Self {
        Self { kind }
    }

    pub const fn kind(self) -> ErrorKind {
        self.kind
    }

    pub fn code(self) -> &'static str {
        self.kind.code()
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
