use crate::{
    APP, BREEZYFIN_APP_ID, ROOTS, Result,
    system::{self, System},
    valid_app_id,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
};

fn resolve(directory: &Path, icon: &str) -> Option<PathBuf> {
    if icon.is_empty() || icon.len() > 4096 || icon.chars().any(char::is_control) {
        return None;
    }
    let icon = icon.strip_prefix("file://").unwrap_or(icon);
    if icon.contains("://") {
        return None;
    }
    let path = Path::new(icon);
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    let path = if path.is_absolute() {
        path.into()
    } else {
        directory.join(path)
    };
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    (ROOTS.iter().any(|root| path.starts_with(root))
        && matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp"))
    .then_some(path)
}
#[derive(Deserialize)]
pub struct IconSource {
    pub id: String,
    pub directory: Option<String>,
    pub large_icon: Option<String>,
    pub icon: Option<String>,
}
pub fn read_icons(system: &impl System, source: &IconSource) -> Result<Value> {
    if !valid_app_id(&source.id) {
        return Err("Invalid application ID".into());
    }
    let mut directories: Vec<_> = ROOTS
        .iter()
        .map(|root| Path::new(root).join(&source.id))
        .collect();
    if let Some(directory) = &source.directory {
        let p = PathBuf::from(directory);
        if ROOTS
            .iter()
            .any(|root| p == Path::new(root).join(&source.id))
            && !p.components().any(|c| matches!(c, Component::ParentDir))
        {
            directories.retain(|old| old != &p);
            directories.insert(0, p);
        }
    }
    let mut remaining = 512 * 1024;
    let mut seen = HashSet::new();
    let mut icons = vec![];
    for directory in directories {
        let manifest = system::read(system, directory.join("appinfo.json"), 64 * 1024)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .filter(|m| m["id"] == source.id)
            .unwrap_or(Value::Null);
        for icon in [
            source.large_icon.as_deref(),
            manifest["largeIcon"].as_str(),
            source.icon.as_deref(),
            manifest["icon"].as_str(),
            Some("icon.png"),
        ]
        .into_iter()
        .flatten()
        {
            let Some(path) = resolve(&directory, icon) else {
                continue;
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            if let Ok(bytes) = system::read(system, &path, remaining) {
                if bytes.is_empty() {
                    continue;
                }
                remaining -= bytes.len();
                let alphabet = b"0123456789abcdef";
                let mut hex = String::with_capacity(bytes.len() * 2);
                for byte in bytes {
                    hex.push(alphabet[(byte >> 4) as usize] as char);
                    hex.push(alphabet[(byte & 15) as usize] as char);
                }
                icons.push(hex);
            }
        }
    }
    Ok(json!({"returnValue":true,"icons":icons}))
}
fn installed(system: &impl System, directory: &Path) -> Result<Value> {
    if !ROOTS[..3]
        .iter()
        .any(|root| directory == Path::new(root).join(APP))
    {
        return Err("Invalid Luma installation directory".into());
    }
    let app = system::json(system, directory.join("appinfo.json"))?;
    if app["id"] != APP || app["type"] != "native" || app["main"] != "luma" {
        return Err("Requires an installed native Luma package".into());
    }
    Ok(app)
}
/// Return only whether the installed Breezyfin manifest declares the exact number 1.
pub fn read_breezyfin_launch_v1(system: &impl System, source: &IconSource) -> Result<Value> {
    if source.id != BREEZYFIN_APP_ID || !valid_app_id(&source.id) {
        return Err("Invalid application ID".into());
    }
    let mut directories: Vec<_> = ROOTS
        .iter()
        .map(|root| Path::new(root).join(&source.id))
        .collect();
    if let Some(directory) = &source.directory {
        let path = PathBuf::from(directory);
        if ROOTS
            .iter()
            .any(|root| path == Path::new(root).join(&source.id))
            && !path.components().any(|c| matches!(c, Component::ParentDir))
        {
            directories.retain(|old| old != &path);
            directories.insert(0, path);
        }
    }
    let mut supported = false;
    for directory in directories {
        let Ok(bytes) = system::read(system, directory.join("appinfo.json"), 64 * 1024) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        if manifest.get("id").and_then(Value::as_str) != Some(source.id.as_str()) {
            continue;
        }
        supported = manifest
            .get("breezyfinLaunchVersion")
            .and_then(Value::as_u64)
            == Some(1);
        break;
    }
    Ok(json!({"returnValue":true,"breezyfinLaunchV1": supported}))
}

/// Stage the package's static launch screen without consulting user preferences.
pub(crate) fn stage_splash(system: &impl System, directory: &Path) -> Result<()> {
    installed(system, directory)?;
    let bytes = system::read(system, directory.join("splash.png"), 32 * 1024 * 1024)?;
    system::write_home_asset(system, "/var/lib/luma-home/app/splash.png", &bytes)
}
