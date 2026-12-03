//! Installs an update of an installed Homebrew app that Luma downloaded from Homebrew Channel's
//! repository (opt-in setting). Everything Luma checked is checked again here as root: the app is
//! a Homebrew installation, it is not running, and the package matches its repository checksum.
use crate::{
    APP, Result, accepted,
    system::{self, System},
    valid_app_id,
};
use serde_json::{Value, json};
use std::{io::Read, path::Path};

/// Homebrew Channel installs apps here, as developer-mode packages.
pub const APPS: &str = "/media/developer/apps/usr/palm/applications";
/// Updated by their own mechanisms: Luma's self-update and Homebrew Channel's updater.
pub const EXCLUDED: [&str; 2] = [APP, "org.webosbrew.hbchannel"];
const WORK: &str = "/var/lib/luma-update/apps";
const MAX_IPK: u64 = 96 * 1024 * 1024;

pub fn valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 32
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

fn numbers(version: &str) -> Option<Vec<u64>> {
    version.split('.').map(|part| part.parse().ok()).collect()
}

/// Whether `candidate` is a newer dotted version than `current` (1.10 is newer than 1.9).
pub fn newer(current: &str, candidate: &str) -> bool {
    let (Some(mut current), Some(mut candidate)) = (numbers(current), numbers(candidate)) else {
        return false;
    };
    let length = current.len().max(candidate.len());
    current.resize(length, 0);
    candidate.resize(length, 0);
    candidate > current
}

/// The webOS release in `/etc/starfish-release` ("Rockhopper release 5.6.2-21" is 5.6.2).
pub fn webos_release(text: &str) -> Option<String> {
    let release = text.split_whitespace().nth(2)?;
    let version = release.split('-').next()?;
    valid_version(version).then(|| version.to_owned())
}

/// Whether a webOS release meets a repository requirement such as ">=5.0". Anything else the
/// repository might state is not understood, and the update is then not installed.
pub fn meets(release: &str, requirement: &str) -> bool {
    let Some(minimum) = requirement.trim().strip_prefix(">=").map(str::trim) else {
        return false;
    };
    valid_version(minimum) && valid_version(release) && !newer(release, minimum)
}

fn valid_sha256(sha: &str) -> bool {
    sha.len() == 64
        && sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The version of an installed Homebrew app, or an error if it is not one.
pub fn installed_version(system: &impl System, id: &str) -> Result<String> {
    let manifest = system::json(system, format!("{APPS}/{id}/appinfo.json"))?;
    if manifest["id"] != id {
        return Err("Not an installed Homebrew app".into());
    }
    manifest["version"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "Installed app has no version".into())
}

fn running(system: &impl System, id: &str) -> Result<bool> {
    let reply = accepted(system::luna(
        system,
        "com.webos.applicationManager",
        "running",
        &json!({}),
    )?)?;
    Ok(reply["running"]
        .as_array()
        .is_some_and(|apps| apps.iter().any(|app| app["id"] == id)))
}

fn sha256(system: &impl System, path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(system.path(path)).map_err(|e| e.to_string())?;
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = vec![0; 64 * 1024];
    let mut total = 0u64;
    loop {
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > MAX_IPK {
            return Err("Package too large".into());
        }
        digest.update(&buffer[..count]);
    }
    Ok(digest
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Installs `ipk` as `version` of the Homebrew app `id`. The package is first copied into a
/// root-owned directory, so nothing can change it between the checksum check and LG's installer.
/// `requirement` is the repository's webOS requirement for the package (such as ">=5.0").
pub fn install(
    system: &impl System,
    id: &str,
    version: &str,
    sha: &str,
    ipk: &Path,
    requirement: Option<&str>,
) -> Result<Value> {
    system::root(system)?;
    if !valid_app_id(id) || EXCLUDED.contains(&id) {
        return Err("This app is not updated by Luma".into());
    }
    if !valid_version(version) || !valid_sha256(sha) || !ipk.is_absolute() {
        return Err("Invalid update request".into());
    }
    if let Some(requirement) = requirement {
        let text = String::from_utf8(system::read(
            system,
            Path::new("/etc/starfish-release"),
            4096,
        )?)
        .map_err(|e| e.to_string())?;
        if !webos_release(&text).is_some_and(|release| meets(&release, requirement)) {
            return Err(format!("This update needs webOS {requirement}"));
        }
    }
    // Only ever newer: the owner may have installed a newer version while Luma downloaded.
    let current = installed_version(system, id)?;
    if !newer(&current, version) {
        return Ok(json!({"returnValue": true, "version": current, "changed": false}));
    }
    if running(system, id)? {
        return Err("The app is running; the update waits until it is closed".into());
    }
    system::mkdir(system, "/var/lib/luma-update")?;
    system::mkdir(system, WORK)?;
    let copy = Path::new(WORK).join(format!("{id}.ipk"));
    let result = (|| {
        let bytes = system::read(system, ipk, MAX_IPK as usize)?;
        system::write(system, &copy, &bytes, 0o600)?;
        if sha256(system, &copy)? != sha {
            return Err("The package does not match its repository checksum".into());
        }
        // Checked once more right before installing: the user may have opened the app meanwhile.
        if running(system, id)? {
            return Err("The app is running; the update waits until it is closed".into());
        }
        accepted(system::luna(
            system,
            "com.webos.appInstallService",
            "dev/install",
            &json!({"id": id, "ipkUrl": copy.to_string_lossy(), "subscribe": false}),
        )?)?;
        // LG's installer answers before it finishes; the installed manifest is the proof.
        for _ in 0..240 {
            if installed_version(system, id).is_ok_and(|v| v == version) {
                return Ok(());
            }
            system.pause();
        }
        Err(format!("{id} was not updated to {version} in time"))
    })();
    let _ = system::remove(system, &copy);
    result?;
    Ok(json!({"returnValue": true, "version": version, "changed": true}))
}
