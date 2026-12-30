use super::{ErrorKind, JellyfinError, Result, err};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ops::Deref;
use std::sync::atomic::{Ordering, compiler_fence};
use std::{
    fmt, fs,
    hash::{Hash, Hasher},
    io::Read,
    path::{Path, PathBuf},
};

const MAX_CREDENTIAL_BYTES: usize = 64 * 1024;
const MAX_DEVICE_ID_BYTES: usize = 256;
pub(crate) const MAX_SERVER_URL: usize = 2048;
pub(crate) const MAX_ID_LENGTH: usize = 128;
pub(crate) const MAX_TOKEN_LENGTH: usize = 4096;
pub(crate) const MAX_QC_SECRET_LENGTH: usize = 1024;
const MAX_DEVICE_ID_LENGTH: usize = 128;

fn zero_bytes(bytes: &mut [u8]) {
    for byte in bytes {
        // Volatile store keeps the wipe from being optimized away.
        // SAFETY: `byte` is a valid, aligned, exclusive reference for this iteration.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

fn zero_vec(vec: &mut Vec<u8>) {
    let ptr = vec.as_mut_ptr();
    for index in 0..vec.capacity() {
        // Include spare capacity because shrinking operations can leave secret
        // bytes past the current length.
        // SAFETY: `index < vec.capacity()` and `ptr` points to the live allocation;
        // writing zero to any byte in the allocation, including spare capacity, is valid.
        unsafe { std::ptr::write_volatile(ptr.add(index), 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

pub(crate) fn wipe_string(value: &mut String) {
    // SAFETY: `zero_bytes` writes only through the exclusive byte slice; all bytes
    // are NUL (valid UTF-8) when it returns, before the `as_bytes_mut` borrow ends.
    unsafe { zero_bytes(value.as_bytes_mut()) };
    value.clear();
}

/// Secret string whose bytes are overwritten on drop and never printed by
/// Debug.
#[derive(Clone, Default)]
pub struct SecretString(Vec<u8>);

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        let value = value.into();
        Self(value.into_bytes())
    }

    pub fn expose(&self) -> &str {
        std::str::from_utf8(&self.0).expect("BUG: SecretString must contain UTF-8")
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn clear(&mut self) {
        zero_vec(&mut self.0);
        self.0.clear();
    }

    pub fn push_str(&mut self, value: &str) {
        if value.is_empty() {
            return;
        }
        if self.0.capacity() < self.0.len() + value.len() {
            let mut next =
                Vec::with_capacity((self.0.len() + value.len()).max(self.0.capacity() * 2));
            next.extend_from_slice(&self.0);
            zero_vec(&mut self.0);
            self.0 = next;
        }
        self.0.extend_from_slice(value.as_bytes());
    }

    pub fn pop(&mut self) {
        if let Some((index, _)) = self.expose().char_indices().next_back() {
            zero_bytes(&mut self.0[index..]);
            self.0.truncate(index);
        }
    }
}

impl From<String> for SecretString {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<&str> for SecretString {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<&SecretString> for String {
    fn from(value: &SecretString) -> Self {
        value.expose().to_owned()
    }
}

impl Deref for SecretString {
    type Target = str;

    fn deref(&self) -> &str {
        self.expose()
    }
}

impl PartialEq for SecretString {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for SecretString {}

impl PartialEq<str> for SecretString {
    fn eq(&self, other: &str) -> bool {
        self.expose() == other
    }
}

impl PartialEq<&str> for SecretString {
    fn eq(&self, other: &&str) -> bool {
        self.expose() == *other
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("\"<redacted>\"")
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        zero_vec(&mut self.0);
    }
}

impl Serialize for SecretString {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.expose())
    }
}

impl<'de> Deserialize<'de> for SecretString {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct SecretVisitor;
        impl Visitor<'_> for SecretVisitor {
            type Value = SecretString;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a string")
            }
            fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<Self::Value, E> {
                Ok(SecretString::new(value))
            }
            fn visit_string<E: de::Error>(
                self,
                value: String,
            ) -> std::result::Result<Self::Value, E> {
                Ok(SecretString::new(value))
            }
        }
        deserializer.deserialize_string(SecretVisitor)
    }
}

/// Byte buffer whose contents are overwritten on drop.
pub(crate) struct SecretBytes(Vec<u8>);

impl SecretBytes {
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub(crate) fn expose(&self) -> &[u8] {
        &self.0
    }

    pub(crate) fn read_from<R: Read>(&mut self, reader: &mut R) -> std::io::Result<u64> {
        let mut chunk = [0u8; 8192];
        let mut total = 0u64;
        let result = loop {
            match reader.read(&mut chunk) {
                Ok(0) => break Ok(total),
                Ok(count) => {
                    if self.0.capacity() < self.0.len() + count {
                        let capacity = (self.0.len() + count)
                            .max(self.0.capacity().saturating_mul(2))
                            .max(8192);
                        let mut next = Vec::with_capacity(capacity);
                        next.extend_from_slice(&self.0);
                        zero_vec(&mut self.0);
                        self.0 = next;
                    }
                    self.0.extend_from_slice(&chunk[..count]);
                    total = total.saturating_add(count as u64);
                }
                Err(error) => break Err(error),
            }
        };
        zero_bytes(&mut chunk);
        result
    }
}

impl Deref for SecretBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for SecretBytes {
    fn drop(&mut self) {
        zero_vec(&mut self.0);
    }
}

fn credential_error() -> JellyfinError {
    err(ErrorKind::CredentialError)
}

fn preference_parent(preferences: &Path) -> &Path {
    preferences
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

pub(crate) fn preference_scope(preferences: &Path) -> String {
    let file_name = preferences
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    if file_name == "preferences.json" || file_name.is_empty() {
        return "jellyfin".to_owned();
    }
    let stem = preferences
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let sanitized: String = stem
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        .collect();
    if !sanitized.is_empty() && sanitized == stem && sanitized.len() <= 80 {
        format!("jellyfin-{sanitized}")
    } else {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        preferences.as_os_str().hash(&mut hasher);
        format!("jellyfin-{:016x}", hasher.finish())
    }
}

/// Sibling of the active preferences file, scoped to its file name so
/// `scroll-preview-preferences.json` never shares credentials with the real
/// preferences: `<preferences-dir>/credentials/jellyfin.json` for the default
/// and `credentials/jellyfin-<scope>.json` for other preference files.
pub fn credentials_path(preferences: &Path) -> PathBuf {
    preference_parent(preferences)
        .join("credentials")
        .join(format!("{}.json", preference_scope(preferences)))
}

pub(crate) fn device_id_path(preferences: &Path) -> PathBuf {
    preference_parent(preferences)
        .join("credentials")
        .join(format!("{}.device-id", preference_scope(preferences)))
}

fn valid_device_id(value: &str) -> bool {
    valid_bounded(value, MAX_DEVICE_ID_LENGTH)
}

fn load_device_id(path: &Path) -> Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            validate_file_metadata(path)?;
            let parent = path.parent().ok_or_else(credential_error)?;
            validate_private_directory(parent, true)?;
            let mut bytes = Vec::new();
            fs::File::open(path)
                .map_err(|_| credential_error())?
                .take(MAX_DEVICE_ID_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| credential_error())?;
            if bytes.len() > MAX_DEVICE_ID_BYTES {
                return Err(credential_error());
            }
            let text = String::from_utf8(bytes).map_err(|_| credential_error())?;
            let value = text.trim();
            valid_device_id(value)
                .then(|| value.to_owned())
                .ok_or_else(credential_error)
                .map(Some)
        }
        Ok(_) => Err(credential_error()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(credential_error()),
    }
}

fn save_device_id(path: &Path, device_id: &str) -> Result<()> {
    prepare_directory(path)?;
    crate::storage::write_atomic(path, device_id.as_bytes())
        .map_err(|_| credential_error())
        .and_then(|()| sync_parent_directory(path))
}

fn generate_device_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).map_err(|_| credential_error())?;
    let mut device_id = String::with_capacity(32);
    for byte in bytes {
        use std::fmt::Write as _;
        write!(&mut device_id, "{byte:02x}").expect("writing to String cannot fail");
    }
    Ok(device_id)
}

pub(crate) fn ephemeral_device_id() -> String {
    generate_device_id().unwrap_or_else(|_| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| u64::try_from(time.as_nanos()).unwrap_or(u64::MAX));
        format!("{nanos:016x}{:08x}", std::process::id())
    })
}

pub(crate) fn load_or_create_device_id(preferences: &Path) -> Result<String> {
    let path = device_id_path(preferences);
    prepare_directory(&path)?;
    if let Some(device_id) = load_device_id(&path)? {
        return Ok(device_id);
    }
    // Preserve the identifier of an existing saved session when upgrading.
    match load(&credentials_path(preferences)) {
        Ok(Some(stored)) if valid_device_id(&stored.device_id) => {
            save_device_id(&path, &stored.device_id)?;
            return Ok(stored.device_id);
        }
        Ok(Some(_)) => return Err(credential_error()),
        Ok(None) => {}
        Err(error) => return Err(error),
    }
    let device_id = generate_device_id()?;
    save_device_id(&path, &device_id)?;
    Ok(device_id)
}

pub(crate) struct StoredCredentials {
    pub server_url: String,
    pub server_id: Option<String>,
    pub account_id: String,
    pub access_token: SecretString,
    pub device_id: String,
}

impl fmt::Debug for StoredCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredCredentials")
            .field("server_url", &self.server_url)
            .field("server_id", &self.server_id)
            .field("account_id", &self.account_id)
            .field("access_token", &"<redacted>")
            .field("device_id", &self.device_id)
            .finish()
    }
}

#[derive(Deserialize)]
struct StoredCredentialsFile {
    server_url: String,
    #[serde(default)]
    server_id: Option<String>,
    account_id: String,
    access_token: SecretString,
    #[serde(default)]
    device_id: String,
}

#[derive(Serialize)]
struct StoredCredentialsRef<'a> {
    server_url: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    server_id: Option<&'a str>,
    account_id: &'a str,
    access_token: &'a str,
    device_id: &'a str,
}

#[cfg(unix)]
fn current_euid() -> Option<u32> {
    #[cfg(feature = "webos")]
    {
        // SAFETY: `geteuid` has no preconditions and only reads the process EUID.
        Some(unsafe { libc::geteuid() })
    }
    #[cfg(not(feature = "webos"))]
    {
        use std::os::unix::fs::MetadataExt;
        fs::metadata("/proc/self").ok().map(|meta| meta.uid())
    }
}

#[cfg(not(unix))]
fn current_euid() -> Option<u32> {
    None
}

#[cfg(unix)]
fn validate_private_directory(directory: &Path, require_exact_mode: bool) -> Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let metadata = fs::symlink_metadata(directory).map_err(|_| credential_error())?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(credential_error());
    }
    if let Some(euid) = current_euid()
        && euid != 0
        && metadata.uid() != euid
    {
        return Err(credential_error());
    }
    let mode = metadata.permissions().mode() & 0o777;
    if require_exact_mode {
        if mode != 0o700 {
            return Err(credential_error());
        }
    } else if mode & 0o077 != 0 {
        return Err(credential_error());
    }
    Ok(())
}

#[cfg(not(unix))]
fn validate_private_directory(directory: &Path, _require_exact_mode: bool) -> Result<()> {
    let metadata = fs::symlink_metadata(directory).map_err(|_| credential_error())?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(credential_error());
    }
    Ok(())
}

#[cfg(all(feature = "webos", unix))]
fn inherit_preferences_owner(directory: &Path) -> Result<()> {
    use std::os::{fd::AsRawFd, unix::fs::MetadataExt};
    // SAFETY: `geteuid` has no preconditions and only reads the process EUID.
    if unsafe { libc::geteuid() } != 0 {
        return Ok(());
    }
    let parent = directory.parent().ok_or_else(credential_error)?;
    let owner = fs::symlink_metadata(parent).map_err(|_| credential_error())?;
    if !owner.is_dir() {
        return Err(credential_error());
    }
    use std::os::unix::fs::OpenOptionsExt;
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(directory)
        .map_err(|_| credential_error())?;
    // SAFETY: `file` is an open directory descriptor and its raw fd remains valid
    // for the duration of this call; uid/gid come from the verified parent metadata.
    if unsafe { libc::fchown(file.as_raw_fd(), owner.uid(), owner.gid()) } != 0 {
        return Err(credential_error());
    }
    Ok(())
}

#[cfg(not(all(feature = "webos", unix)))]
fn inherit_preferences_owner(_directory: &Path) -> Result<()> {
    Ok(())
}

fn prepare_directory(path: &Path) -> Result<()> {
    let directory = path.parent().ok_or_else(credential_error)?;
    if let Some(parent) = directory.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|_| credential_error())?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
        match fs::DirBuilder::new().mode(0o700).create(directory) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(credential_error()),
        }
        let mut metadata = fs::symlink_metadata(directory).map_err(|_| credential_error())?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(credential_error());
        }
        if let Some(euid) = current_euid()
            && euid != 0
            && metadata.uid() != euid
        {
            // A root-home launch can leave its private credential directory
            // owned by root. A jailed app cannot read it, but if the parent
            // preferences directory belongs to this app, move the unreadable
            // directory aside without trusting it and start a private one.
            let parent = directory.parent().ok_or_else(credential_error)?;
            let owner = fs::symlink_metadata(parent).map_err(|_| credential_error())?;
            if !owner.is_dir() || owner.file_type().is_symlink() || owner.uid() != euid {
                return Err(credential_error());
            }
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|time| time.as_nanos())
                .unwrap_or(0);
            let quarantine = directory.with_file_name(format!(
                "credentials-unreadable-{}-{stamp}",
                std::process::id()
            ));
            let quarantine_source = directory.to_path_buf();
            fs::rename(&quarantine_source, &quarantine).map_err(|_| credential_error())?;
            // A root-owned directory is normally not removable by the jailed
            // app; best-effort cleanup avoids retaining an old token if it is.
            let _ = fs::remove_dir_all(&quarantine);
            fs::DirBuilder::new()
                .mode(0o700)
                .create(directory)
                .map_err(|_| credential_error())?;
            metadata = fs::symlink_metadata(directory).map_err(|_| credential_error())?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() || metadata.uid() != euid {
                return Err(credential_error());
            }
        }
        inherit_preferences_owner(directory)?;
        // Repair an owned directory created with a sloppy mode before writing,
        // while still rejecting symlinks and foreign owners above.
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))
            .map_err(|_| credential_error())?;
        let repaired = fs::symlink_metadata(directory).map_err(|_| credential_error())?;
        if repaired.permissions().mode() & 0o777 != 0o700 {
            return Err(credential_error());
        }
    }
    #[cfg(not(unix))]
    {
        match fs::create_dir(directory) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(credential_error()),
        }
        validate_private_directory(directory, false)?;
    }
    Ok(())
}

fn valid_bounded(value: &str, max: usize) -> bool {
    !value.is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

fn validate_fields(
    server_url: &str,
    server_id: Option<&str>,
    account_id: &str,
    device_id: &str,
    access_token: &str,
) -> Result<()> {
    if !valid_bounded(server_url, MAX_SERVER_URL)
        || super::client::normalize_server_url(server_url).is_err()
        || !valid_bounded(account_id, MAX_ID_LENGTH)
        || !valid_bounded(device_id, MAX_DEVICE_ID_LENGTH)
        || !valid_bounded(access_token, MAX_TOKEN_LENGTH)
        || server_id.is_some_and(|id| !valid_bounded(id, MAX_ID_LENGTH))
    {
        return Err(credential_error());
    }
    Ok(())
}

#[cfg(unix)]
fn sync_parent_directory(path: &Path) -> Result<()> {
    super::sync_parent_directory(path).map_err(|_| credential_error())
}

pub(crate) fn save(
    path: &Path,
    server_url: &str,
    server_id: Option<&str>,
    account_id: &str,
    device_id: &str,
    access_token: &str,
) -> Result<()> {
    validate_fields(server_url, server_id, account_id, device_id, access_token)?;
    prepare_directory(path)?;
    let file = StoredCredentialsRef {
        server_url,
        server_id,
        account_id,
        access_token,
        device_id,
    };
    let mut bytes = serde_json::to_vec(&file).map_err(|_| credential_error())?;
    let result = crate::storage::write_atomic(path, &bytes)
        .map_err(|error| {
            eprintln!("Luma Jellyfin credentials: could not store sign-in: {error}");
            credential_error()
        })
        .and_then(|()| sync_parent_directory(path));
    zero_bytes(&mut bytes);
    result
}

#[cfg(unix)]
fn validate_file_metadata(path: &Path) -> Result<std::fs::Metadata> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let metadata = fs::symlink_metadata(path).map_err(|_| credential_error())?;
    if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
        return Err(credential_error());
    }
    if let Some(euid) = current_euid()
        && euid != 0
        && metadata.uid() != euid
    {
        return Err(credential_error());
    }
    if metadata.permissions().mode() & 0o777 != 0o600 {
        return Err(credential_error());
    }
    Ok(metadata)
}

#[cfg(not(unix))]
fn validate_file_metadata(path: &Path) -> Result<std::fs::Metadata> {
    let metadata = fs::symlink_metadata(path).map_err(|_| credential_error())?;
    if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
        return Err(credential_error());
    }
    Ok(metadata)
}

pub(crate) fn load(path: &Path) -> Result<Option<StoredCredentials>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(_) => validate_file_metadata(path)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(credential_error()),
    };
    if metadata.len() > MAX_CREDENTIAL_BYTES as u64 {
        return Err(credential_error());
    }
    let parent = path.parent().ok_or_else(credential_error)?;
    validate_private_directory(parent, true)?;
    let mut bytes = SecretBytes::new(Vec::new());
    let mut reader = fs::File::open(path)
        .map_err(|_| credential_error())?
        .take(MAX_CREDENTIAL_BYTES as u64 + 1);
    bytes
        .read_from(&mut reader)
        .map_err(|_| credential_error())?;
    if bytes.len() > MAX_CREDENTIAL_BYTES {
        return Err(credential_error());
    }
    let file: StoredCredentialsFile =
        serde_json::from_slice(bytes.expose()).map_err(|_| credential_error())?;
    let server_url = file.server_url.trim().to_string();
    let account_id = file.account_id.trim().to_string();
    let server_id = file
        .server_id
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty());
    let device_id = file.device_id.trim().to_string();
    validate_fields(
        &server_url,
        server_id.as_deref(),
        &account_id,
        &device_id,
        file.access_token.expose(),
    )?;
    Ok(Some(StoredCredentials {
        server_url,
        server_id,
        account_id,
        access_token: file.access_token,
        device_id,
    }))
}

pub(crate) fn delete(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => match fs::remove_file(path) {
            Ok(()) => {
                let _ = sync_parent_directory(path);
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(err(ErrorKind::SignoutDeleteFailed)),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(err(ErrorKind::SignoutDeleteFailed)),
    }
}
