use super::{ErrorKind, JellyfinError, Result, err};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub const CACHE_MAX_ITEMS: usize = 256;
pub const CACHE_MAX_BYTES: usize = 2 * 1024 * 1024;
const CACHE_VERSION: u32 = 4;

fn cache_error() -> JellyfinError {
    err(ErrorKind::CacheError)
}

/// Sibling of the active preferences file, scoped to its file name so
/// `scroll-preview-preferences.json` never shares cache with the real
/// preferences: `<preferences-dir>/jellyfin-cache.json` for the default and
/// `<preferences-dir>/jellyfin-<scope>-cache.json` for other preference files.
pub fn cache_path(preferences: &Path) -> PathBuf {
    let parent = preferences
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let scope = super::credentials::preference_scope(preferences);
    if scope == "jellyfin" {
        parent.join("jellyfin-cache.json")
    } else {
        parent.join(format!("{scope}-cache.json"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheKey {
    pub server_url: String,
    pub account_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CachedItem {
    pub id: String,
    #[serde(default)]
    pub row: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub metadata: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub progress: Option<f32>,
    #[serde(default)]
    pub missing_artwork: bool,
    #[serde(default)]
    pub has_thumb: bool,
    #[serde(default)]
    pub has_backdrop: bool,
    #[serde(default)]
    pub has_primary: bool,
    /// Resolved backdrop source ID (series ID for episodes) when known.
    #[serde(default)]
    pub backdrop_id: Option<String>,
    /// Explicit resolved Thumb owner/source ID when inherited from a parent item.
    #[serde(default)]
    pub thumb_id: Option<String>,
    /// Explicit resolved Home-card Backdrop fallback owner/source ID.
    #[serde(default)]
    pub card_backdrop_id: Option<String>,
    /// Jellyfin item ID used for detail/launch requests when it differs from the card ID
    /// (grouped season cards keep the newest episode reference).
    #[serde(default)]
    pub reference_id: Option<String>,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CacheSnapshot {
    pub key: CacheKey,
    pub items: Vec<CachedItem>,
}

#[derive(Serialize, Deserialize)]
struct CacheFile {
    version: u32,
    server_url: String,
    account_id: String,
    #[serde(default)]
    stale: bool,
    #[serde(default)]
    items: Vec<CachedItem>,
}

#[derive(Clone)]
struct CacheState {
    invalidated: bool,
}

#[derive(Clone)]
pub struct CacheStore {
    path: PathBuf,
    state: Arc<Mutex<CacheState>>,
}

#[cfg(unix)]
fn sync_parent_directory(path: &Path) -> Result<()> {
    let Some(directory) = path.parent() else {
        return Err(cache_error());
    };
    fs::File::open(directory)
        .and_then(|file| file.sync_all())
        .map_err(|_| cache_error())
}

#[cfg(not(unix))]
fn sync_parent_directory(_path: &Path) -> Result<()> {
    Ok(())
}

impl CacheStore {
    pub fn new(preferences: &Path) -> Self {
        Self {
            path: cache_path(preferences),
            state: Arc::new(Mutex::new(CacheState { invalidated: false })),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn marker_path(&self) -> PathBuf {
        let mut value = self.path.as_os_str().to_os_string();
        value.push(".revoked");
        PathBuf::from(value)
    }

    fn marker_exists(&self) -> Result<bool> {
        match fs::symlink_metadata(self.marker_path()) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(cache_error()),
        }
    }

    fn write_marker(&self) -> Result<()> {
        let marker = self.marker_path();
        if let Some(parent) = marker
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent).map_err(|_| cache_error())?;
        }
        crate::storage::write_atomic(&marker, b"revoked").map_err(|_| cache_error())?;
        sync_parent_directory(&marker)
    }

    fn remove_marker(&self) -> Result<()> {
        match fs::remove_file(self.marker_path()) {
            Ok(()) => sync_parent_directory(&self.path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(cache_error()),
        }
    }

    fn normalized_key(key: &CacheKey) -> Result<CacheKey> {
        let server =
            super::client::normalize_server_url(&key.server_url).map_err(|_| cache_error())?;
        let account_id = key.account_id.trim().to_string();
        if account_id.is_empty() {
            return Err(cache_error());
        }
        Ok(CacheKey {
            server_url: server.url,
            account_id,
        })
    }

    fn read_file(path: &Path) -> Result<Option<CacheFile>> {
        let mut bytes = Vec::new();
        match fs::File::open(path) {
            Ok(file) => {
                file.take(CACHE_MAX_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| cache_error())?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(cache_error()),
        }
        if bytes.len() > CACHE_MAX_BYTES {
            return Ok(None);
        }
        let file: CacheFile = match serde_json::from_slice(&bytes) {
            Ok(file) => file,
            Err(_) => return Ok(None),
        };
        if file.version != CACHE_VERSION {
            return Ok(None);
        }
        Ok(Some(file))
    }

    fn write_file(&self, file: &CacheFile) -> Result<()> {
        let bytes = serde_json::to_vec(file).map_err(|_| cache_error())?;
        if bytes.len() > CACHE_MAX_BYTES {
            return Err(cache_error());
        }
        crate::storage::write_atomic(&self.path, &bytes).map_err(|_| cache_error())?;
        sync_parent_directory(&self.path)
    }

    fn evict_oldest(items: &mut Vec<CachedItem>) {
        if items.is_empty() {
            return;
        }
        let mut oldest = 0;
        for index in 1..items.len() {
            if items[index].updated_at < items[oldest].updated_at {
                oldest = index;
            }
        }
        items.remove(oldest);
    }

    /// Save normalized items for an account/server key, evicting the oldest
    /// entries to stay within 256 items and 2 MiB.
    pub fn save(&self, key: &CacheKey, items: &[CachedItem]) -> Result<()> {
        let key = Self::normalized_key(key)?;
        let mut state = self.state.lock().unwrap();
        let mut items = items.to_vec();
        while items.len() > CACHE_MAX_ITEMS {
            Self::evict_oldest(&mut items);
        }
        loop {
            let file = CacheFile {
                version: CACHE_VERSION,
                server_url: key.server_url.clone(),
                account_id: key.account_id.clone(),
                stale: false,
                items: items.clone(),
            };
            let bytes = serde_json::to_vec(&file).map_err(|_| cache_error())?;
            if bytes.len() <= CACHE_MAX_BYTES {
                if let Some(parent) = self
                    .path
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                {
                    fs::create_dir_all(parent).map_err(|_| cache_error())?;
                }
                crate::storage::write_atomic(&self.path, &bytes).map_err(|_| cache_error())?;
                sync_parent_directory(&self.path)?;
                if self.marker_exists()? && self.remove_marker().is_err() {
                    state.invalidated = true;
                    return Err(cache_error());
                }
                state.invalidated = false;
                return Ok(());
            }
            if items.is_empty() {
                return Err(cache_error());
            }
            Self::evict_oldest(&mut items);
        }
    }

    /// Load cached items only when the file is fresh (not stale/invalidated,
    /// not durably revoked) and belongs to the exact server/account key.
    pub fn load(&self, key: &CacheKey) -> Result<Option<CacheSnapshot>> {
        let key = Self::normalized_key(key)?;
        let state = self.state.lock().unwrap();
        if state.invalidated || self.marker_exists()? {
            return Ok(None);
        }
        let Some(file) = Self::read_file(&self.path)? else {
            return Ok(None);
        };
        if file.stale || file.server_url != key.server_url || file.account_id != key.account_id {
            return Ok(None);
        }
        Ok(Some(CacheSnapshot {
            key,
            items: file.items,
        }))
    }

    fn discard_locked(&self, state: &mut CacheState) -> Result<()> {
        // Write the durable marker before touching the cache file so a crash or
        // failed delete can never leave the previous cache readable.
        state.invalidated = true;
        if self.write_marker().is_err() {
            return Err(cache_error());
        }
        match fs::remove_file(&self.path) {
            Ok(()) => {
                let _ = sync_parent_directory(&self.path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(cache_error()),
        }
        self.remove_marker()?;
        state.invalidated = false;
        Ok(())
    }

    /// Delete all cached Jellyfin content. A failure leaves a durable
    /// revocation marker and the store gated in memory.
    pub fn clear(&self) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        if self.write_marker().is_err() {
            state.invalidated = true;
            return Err(cache_error());
        }
        match fs::remove_file(&self.path) {
            Ok(()) => {
                let _ = sync_parent_directory(&self.path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                state.invalidated = true;
                return Err(cache_error());
            }
        }
        if self.remove_marker().is_err() {
            state.invalidated = true;
            return Err(cache_error());
        }
        state.invalidated = false;
        Ok(())
    }

    /// Keep the cache file but durably mark it revoked/stale until a later
    /// clear or fresh save removes the gate. A revocation-marker failure is
    /// reported instead of silently leaving the cache readable.
    pub fn invalidate(&self) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        state.invalidated = true;
        let marker = self.write_marker();
        let file = match Self::read_file(&self.path) {
            Ok(Some(mut file)) => {
                if file.stale {
                    Ok(())
                } else {
                    file.stale = true;
                    self.write_file(&file)
                }
            }
            Ok(None) => Ok(()),
            Err(_) => Err(cache_error()),
        };
        if marker.is_err() || file.is_err() {
            Err(cache_error())
        } else {
            Ok(())
        }
    }

    /// Retry cleanup of a durably revoked cache. Returns `None` when no
    /// revocation marker exists, otherwise the cleanup result.
    pub(crate) fn cleanup_revoked(&self) -> Option<Result<()>> {
        match self.marker_exists() {
            Ok(false) => None,
            Ok(true) => {
                let mut state = self.state.lock().unwrap();
                Some(self.discard_locked(&mut state))
            }
            Err(_) => Some(Err(cache_error())),
        }
    }

    /// After a successful sign-in: keep a fresh same-key cache only. A revoked,
    /// stale or different-account cache is discarded rather than resurrected.
    pub fn activate(&self, key: &CacheKey) -> Result<()> {
        let key = Self::normalized_key(key)?;
        let mut state = self.state.lock().unwrap();
        let marker = self.marker_exists()?;
        if marker || state.invalidated {
            return self.discard_locked(&mut state);
        }
        let Some(file) = Self::read_file(&self.path)? else {
            state.invalidated = false;
            return Ok(());
        };
        if file.stale || file.server_url != key.server_url || file.account_id != key.account_id {
            return self.discard_locked(&mut state);
        }
        state.invalidated = false;
        Ok(())
    }
}
