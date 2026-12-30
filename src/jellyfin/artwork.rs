//! Bounded on-disk artwork cache for normalized Jellyfin items.
use super::{ErrorKind, Result, library::ArtworkKind};
use std::{
    collections::HashSet,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

const MAX_FILES: usize = 256;
const MAX_DIR_BYTES: u64 = 64 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_DIMENSION: u32 = 4096;
const MAX_ALLOC: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileIdentity {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
}

impl FileIdentity {
    fn from_metadata(metadata: &fs::Metadata) -> Self {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Self {
                len: metadata.len(),
                modified: metadata.modified().ok(),
                dev: metadata.dev(),
                ino: metadata.ino(),
            }
        }
        #[cfg(not(unix))]
        {
            Self {
                len: metadata.len(),
                modified: metadata.modified().ok(),
            }
        }
    }
}

/// A file selected for eviction, paired with its identity so a concurrent save that
/// replaces the same path is never deleted by the deferred cleanup pass.
#[derive(Clone, Debug)]
pub(crate) struct ArtworkEviction {
    pub(crate) path: PathBuf,
    identity: FileIdentity,
}

fn artwork_error() -> super::JellyfinError {
    super::err(ErrorKind::CacheError)
}

#[derive(Clone)]
pub struct ArtworkStore {
    directory: PathBuf,
    lock: Arc<Mutex<()>>,
    published: Arc<Mutex<HashSet<PathBuf>>>,
}

impl ArtworkStore {
    /// Sibling of the active preferences file, scoped like the cache path:
    /// `<preferences-dir>/jellyfin-artwork` for the default and
    /// `<preferences-dir>/<scope>-artwork` for other preference files.
    pub fn new(preferences: &Path) -> Self {
        let parent = preferences
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let scope = super::credentials::preference_scope(preferences);
        let directory = if scope == "jellyfin" {
            parent.join("jellyfin-artwork")
        } else {
            parent.join(format!("{scope}-artwork"))
        };
        Self {
            directory,
            lock: Arc::new(Mutex::new(())),
            published: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    /// Mark a path as published for the current worker state, atomically with
    /// its existence check so a cancelled task cannot unlink it afterwards.
    pub(crate) fn publish_path(&self, path: &Path) -> bool {
        let mut published = super::lock(&self.published);
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
                published.insert(path.to_path_buf());
                true
            }
            _ => false,
        }
    }

    /// Remove a just-saved path after cancellation only if no current refresh
    /// published it and its identity still matches the bytes this task wrote.
    pub(crate) fn discard_unpublished(&self, path: &Path, identity: FileIdentity) {
        let _guard = super::lock(&self.lock);
        let published = super::lock(&self.published);
        if published.contains(path) {
            return;
        }
        let Ok(metadata) = fs::symlink_metadata(path) else {
            return;
        };
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || FileIdentity::from_metadata(&metadata) != identity
        {
            return;
        }
        let _ = fs::remove_file(path);
    }

    fn stem(server_url: &str, account_id: &str, item_id: &str, kind: ArtworkKind) -> String {
        let input = format!("{server_url}\0{account_id}\0{item_id}\0{}", kind.key());
        let digest = ring::digest::digest(&ring::digest::SHA256, input.as_bytes());
        let mut hex = String::with_capacity(64);
        for byte in digest.as_ref() {
            use std::fmt::Write as _;
            write!(hex, "{byte:02x}").expect("writing to String cannot fail");
        }
        hex
    }

    /// Deterministic cache lookup across the image formats the cache stores.
    pub(crate) fn existing_path(
        &self,
        server_url: &str,
        account_id: &str,
        item_id: &str,
        kind: ArtworkKind,
    ) -> Option<PathBuf> {
        let _guard = super::lock(&self.lock);
        let mut published = super::lock(&self.published);
        let stem = Self::stem(server_url, account_id, item_id, kind);
        for extension in ["jpg", "png", "webp"] {
            let path = self.directory.join(format!("{stem}.{extension}"));
            match fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
                    published.insert(path.clone());
                    return Some(path);
                }
                _ => {}
            }
        }
        None
    }

    /// Create the cache directory privately and inherit the preferences owner
    /// so a root-Home-created cache remains writable after app-mode handoff.
    fn ensure_directory(&self) -> Result<()> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&self.directory) {
            Ok(()) => self.inherit_owner()?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let metadata =
                    fs::symlink_metadata(&self.directory).map_err(|_| artwork_error())?;
                if !metadata.is_dir() || metadata.file_type().is_symlink() {
                    return Err(artwork_error());
                }
                self.inherit_owner()?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&self.directory, fs::Permissions::from_mode(0o700))
                        .map_err(|_| artwork_error())?;
                }
            }
            Err(_) => return Err(artwork_error()),
        }
        Ok(())
    }

    fn inherit_owner(&self) -> Result<()> {
        #[cfg(all(feature = "webos", unix))]
        // SAFETY: `geteuid` has no preconditions and only reads the process EUID.
        if unsafe { libc::geteuid() } == 0 {
            use std::os::{fd::AsRawFd, unix::fs::MetadataExt};
            let parent = self.directory.parent().ok_or_else(artwork_error)?;
            let owner = fs::symlink_metadata(parent).map_err(|_| artwork_error())?;
            if !owner.is_dir() {
                return Err(artwork_error());
            }
            use std::os::unix::fs::OpenOptionsExt;
            let file = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&self.directory)
                .map_err(|_| artwork_error())?;
            // SAFETY: `file` is an open directory descriptor and its raw fd remains valid
            // for the duration of this call; uid/gid come from the verified parent metadata.
            if unsafe { libc::fchown(file.as_raw_fd(), owner.uid(), owner.gid()) } != 0 {
                return Err(artwork_error());
            }
        }
        Ok(())
    }

    /// Validate, decode and atomically store an image. Returns the stored
    /// path and eviction candidates; the caller removes candidates only after
    /// committing the new file so a cancelled save cannot delete live paths.
    #[cfg(test)]
    pub(crate) fn save_image(
        &self,
        server_url: &str,
        account_id: &str,
        item_id: &str,
        kind: ArtworkKind,
        bytes: &[u8],
    ) -> Result<(PathBuf, FileIdentity, Vec<ArtworkEviction>)> {
        self.save_image_if_current(server_url, account_id, item_id, kind, bytes, || true)
    }

    pub(crate) fn save_image_if_current(
        &self,
        server_url: &str,
        account_id: &str,
        item_id: &str,
        kind: ArtworkKind,
        bytes: &[u8],
        is_current: impl FnOnce() -> bool,
    ) -> Result<(PathBuf, FileIdentity, Vec<ArtworkEviction>)> {
        let _guard = super::lock(&self.lock);
        if !is_current() {
            return Err(super::err(ErrorKind::Cancelled));
        }
        if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
            return Err(artwork_error());
        }
        let format = image::guess_format(bytes).map_err(|_| artwork_error())?;
        let extension = match format {
            image::ImageFormat::Jpeg => "jpg",
            image::ImageFormat::Png => "png",
            image::ImageFormat::WebP => "webp",
            _ => return Err(artwork_error()),
        };
        let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_DIMENSION);
        limits.max_image_height = Some(MAX_DIMENSION);
        limits.max_alloc = Some(MAX_ALLOC);
        reader.limits(limits);
        let decoder = reader.into_decoder().map_err(|_| artwork_error())?;
        let _decoded = image::DynamicImage::from_decoder(decoder).map_err(|_| artwork_error())?;

        self.ensure_directory()?;
        let stem = Self::stem(server_url, account_id, item_id, kind);
        let path = self.directory.join(format!("{stem}.{extension}"));
        crate::storage::write_atomic(&path, bytes).map_err(|_| artwork_error())?;
        let metadata = fs::symlink_metadata(&path).map_err(|_| artwork_error())?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(artwork_error());
        }
        let identity = FileIdentity::from_metadata(&metadata);
        let mut published = super::lock(&self.published);
        for other in ["jpg", "png", "webp"] {
            if other != extension {
                let other_path = self.directory.join(format!("{stem}.{other}"));
                let _ = fs::remove_file(&other_path);
                published.remove(&other_path);
            }
        }
        drop(published);
        #[cfg(unix)]
        if let Some(parent) = path.parent()
            && let Ok(directory) = fs::File::open(parent)
        {
            let _ = directory.sync_all();
        }
        let evicted = self.evict(&path);
        Ok((path, identity, evicted))
    }

    /// Remove deferred eviction candidates only when they still have the identity
    /// captured under the artwork lock, so a concurrent save that reused the same
    /// path keeps its new file and library reference.
    pub(crate) fn remove_evicted(&self, evicted: &[ArtworkEviction]) -> Vec<String> {
        let _guard = super::lock(&self.lock);
        let mut published = super::lock(&self.published);
        let mut removed = Vec::new();
        for candidate in evicted {
            let Ok(metadata) = fs::symlink_metadata(&candidate.path) else {
                continue;
            };
            if !metadata.is_file()
                || metadata.file_type().is_symlink()
                || FileIdentity::from_metadata(&metadata) != candidate.identity
            {
                continue;
            }
            if fs::remove_file(&candidate.path).is_ok() {
                published.remove(&candidate.path);
                removed.push(candidate.path.to_string_lossy().into_owned());
            }
        }
        removed
    }

    fn evict(&self, keep: &Path) -> Vec<ArtworkEviction> {
        let Ok(entries) = fs::read_dir(&self.directory) else {
            return Vec::new();
        };
        let mut files = Vec::new();
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if !metadata.is_file() {
                continue;
            }
            let identity = FileIdentity::from_metadata(&metadata);
            let modified = identity.modified.unwrap_or(SystemTime::UNIX_EPOCH);
            files.push((entry.path(), modified, identity));
        }
        let mut total: u64 = files.iter().map(|(_, _, identity)| identity.len).sum();
        if files.len() <= MAX_FILES && total <= MAX_DIR_BYTES {
            return Vec::new();
        }
        files.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let mut count = files.len();
        let mut removed = Vec::new();
        for (path, _, identity) in files {
            if count <= MAX_FILES && total <= MAX_DIR_BYTES {
                break;
            }
            if path == keep {
                continue;
            }
            count = count.saturating_sub(1);
            total = total.saturating_sub(identity.len);
            removed.push(ArtworkEviction { path, identity });
        }
        removed
    }

    /// Remove all cached artwork files.
    pub(crate) fn clear(&self) -> Result<()> {
        let _guard = super::lock(&self.lock);
        let mut published = super::lock(&self.published);
        published.clear();
        if let Ok(metadata) = fs::symlink_metadata(&self.directory)
            && metadata.file_type().is_symlink()
        {
            return fs::remove_file(&self.directory).map_err(|_| artwork_error());
        }
        match fs::remove_dir_all(&self.directory) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => match fs::remove_file(&self.directory) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(_) => Err(artwork_error()),
            },
        }
    }
}
