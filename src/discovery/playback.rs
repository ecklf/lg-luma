//! Playback application declarations: who can open which content, and whether
//! their launch contract can hand off the exact item. No launch params here.
use super::model::{ContentItem, ContentKind, ContentRef, LaunchRequest, Provider};

/// Breezyfin exact-item launch app ID.
pub const BREEZYFIN_APP_ID: &str = "com.breezyfin.app";

/// Per-resolution/launch context. Session IDs and URLs are normalized and validated
/// inside the Breezyfin adapter; the request ID is fresh on every resolve/launch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchContext {
    pub breezyfin_launch_version: Option<u32>,
    pub jellyfin_server_id: String,
    pub jellyfin_server_url: String,
    pub jellyfin_user_id: String,
    pub request_id: String,
}

/// A fresh opaque request ID matching `^[A-Za-z0-9_-]{1,100}$`.
pub fn fresh_request_id() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::getrandom(&mut bytes).is_err() {
        // Keep request IDs valid and unique if the entropy source is unavailable.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let count = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        return format!("luma-{nanos:x}-{count:x}");
    }
    let mut id = String::from("luma-");
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(id, "{byte:02x}");
    }
    id
}

pub fn valid_request_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Normalize a Jellyfin GUID: trim, lowercase, remove hyphens, require 32 ASCII hex.
pub fn normalize_jellyfin_guid(input: &str) -> Option<String> {
    let mut normalized = String::with_capacity(32);
    for character in input.trim().chars() {
        if character == '-' {
            continue;
        }
        if !character.is_ascii_hexdigit() || normalized.len() == 32 {
            return None;
        }
        normalized.push(character.to_ascii_lowercase());
    }
    (normalized.len() == 32).then_some(normalized)
}

fn normalize_server_url(input: &str) -> Option<String> {
    let normalized = crate::jellyfin::normalize_server_url(input).ok()?;
    let url = normalized.url;
    (!url.ends_with('/')).then_some(url)
}

/// Whether the session context permits a Breezyfin item launch (ignoring item reference).
pub fn breezyfin_launch_ready(context: &LaunchContext) -> bool {
    context.breezyfin_launch_version == Some(1)
        && valid_request_id(&context.request_id)
        && normalize_jellyfin_guid(&context.jellyfin_server_id).is_some()
        && normalize_jellyfin_guid(&context.jellyfin_user_id).is_some()
        && normalize_server_url(&context.jellyfin_server_url).is_some()
}

/// Exact Breezyfin item-launch params. Returns `None` so callers fall back to app-only `{}`.
pub fn breezyfin_item_request(
    item: &ContentItem,
    context: &LaunchContext,
) -> Option<LaunchRequest> {
    if item.provider != Provider::Jellyfin
        || !matches!(
            item.kind,
            ContentKind::Movie | ContentKind::Episode | ContentKind::Season
        )
        || !breezyfin_launch_ready(context)
    {
        return None;
    }
    let ContentRef::Jellyfin(item_id) = &item.reference else {
        return None;
    };
    let item_id = normalize_jellyfin_guid(item_id)?;
    let server_id = normalize_jellyfin_guid(&context.jellyfin_server_id)?;
    let user_id = normalize_jellyfin_guid(&context.jellyfin_user_id)?;
    let server_url = normalize_server_url(&context.jellyfin_server_url)?;
    Some(LaunchRequest {
        app_id: BREEZYFIN_APP_ID.into(),
        params: serde_json::json!({
            "breezyfinHome": {
                "version": 1,
                "action": "play",
                "requestId": context.request_id,
                "itemId": item_id,
                "serverId": server_id,
                "serverUrl": server_url,
                "userId": user_id,
            }
        }),
    })
}

/// Effective handoff for a concrete item; Breezyfin is Item only with valid context and ref.
pub fn effective_handoff(
    app: &PlaybackApp,
    item: &ContentItem,
    context: &LaunchContext,
) -> Handoff {
    if app.app_id == BREEZYFIN_APP_ID {
        if breezyfin_item_request(item, context).is_some() {
            Handoff::Item
        } else {
            Handoff::AppOnly
        }
    } else {
        app.handoff
    }
}

/// Effective handoff for installed listings without a concrete item reference.
pub fn effective_listing_handoff(app: &PlaybackApp, context: &LaunchContext) -> Handoff {
    if app.app_id == BREEZYFIN_APP_ID {
        if breezyfin_launch_ready(context) {
            Handoff::Item
        } else {
            Handoff::AppOnly
        }
    } else {
        app.handoff
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Handoff {
    /// The launch request identifies the exact content item.
    Item,
    /// The app has no verified content-launch contract: launch its root only.
    AppOnly,
}

#[derive(Clone, Copy, Debug)]
pub struct PlaybackApp {
    pub app_id: &'static str,
    pub app_name: &'static str,
    pub icon: &'static str,
    pub handoff: Handoff,
    pub supports: fn(&ContentItem) -> bool,
}

impl PlaybackApp {
    pub fn supports(&self, item: &ContentItem) -> bool {
        (self.supports)(item)
    }
}

fn supports_litefin(item: &ContentItem) -> bool {
    item.provider == Provider::Jellyfin && matches!(item.reference, ContentRef::Jellyfin(_))
}

fn supports_jellyfin(item: &ContentItem) -> bool {
    item.provider == Provider::Jellyfin
}

fn supports_immich(item: &ContentItem) -> bool {
    item.provider == Provider::Immich
}

fn supports_youtube(item: &ContentItem) -> bool {
    item.provider == Provider::YouTube && matches!(item.reference, ContentRef::YouTube(_))
}

/// Installed app IDs are matched against these declarations. Adapters format
/// the launch request for the app IDs declared here.
pub const PLAYBACK_APPS: [PlaybackApp; 10] = [
    PlaybackApp {
        app_id: "org.litefin.app",
        app_name: "Litefin",
        icon: "sparkles",
        handoff: Handoff::Item,
        supports: supports_litefin,
    },
    PlaybackApp {
        app_id: BREEZYFIN_APP_ID,
        app_name: "Breezyfin",
        icon: "tv",
        handoff: Handoff::AppOnly,
        supports: supports_jellyfin,
    },
    PlaybackApp {
        app_id: "org.jellyfin.webos",
        app_name: "Jellyfin for webOS",
        icon: "tv",
        handoff: Handoff::AppOnly,
        supports: supports_jellyfin,
    },
    PlaybackApp {
        app_id: "nl.timsas.jellyfin.multiuser",
        app_name: "Jellyfin-Multiuser",
        icon: "tv",
        handoff: Handoff::AppOnly,
        supports: supports_jellyfin,
    },
    PlaybackApp {
        app_id: "org.moonfin.webos",
        app_name: "Moonfin",
        icon: "tv",
        handoff: Handoff::AppOnly,
        supports: supports_jellyfin,
    },
    PlaybackApp {
        app_id: "com.sostk.nativejelly",
        app_name: "Native Jelly",
        icon: "tv",
        handoff: Handoff::AppOnly,
        supports: supports_jellyfin,
    },
    PlaybackApp {
        app_id: "com.ocenfin.app",
        app_name: "OcenFin",
        icon: "tv",
        handoff: Handoff::AppOnly,
        supports: supports_jellyfin,
    },
    PlaybackApp {
        app_id: "app.pelagica.pelagica",
        app_name: "Pelagica",
        icon: "tv",
        handoff: Handoff::AppOnly,
        supports: supports_jellyfin,
    },
    PlaybackApp {
        app_id: "com.seeky91.immichtv",
        app_name: "Immich TV",
        icon: "grid",
        handoff: Handoff::AppOnly,
        supports: supports_immich,
    },
    PlaybackApp {
        app_id: "youtube.leanback.v4",
        app_name: "YouTube AdFree",
        icon: "globe",
        handoff: Handoff::Item,
        supports: supports_youtube,
    },
];

/// A Jellyfin-compatible playback app with a launch adapter, for preference migration.
pub fn valid_jellyfin_playback_app(app_id: &str) -> bool {
    if super::adapters::adapter_for(app_id).is_none() {
        return false;
    }
    let probe = ContentItem {
        id: "jellyfin-probe".into(),
        provider: Provider::Jellyfin,
        kind: super::model::ContentKind::Movie,
        title: String::new(),
        subtitle: String::new(),
        metadata: String::new(),
        description: String::new(),
        progress: None,
        missing_artwork: false,
        has_thumb: false,
        has_backdrop: false,
        has_primary: false,
        backdrop_id: None,
        thumb_id: None,
        card_backdrop_id: None,
        reference: ContentRef::Jellyfin("probe".into()),
    };
    PLAYBACK_APPS
        .iter()
        .any(|app| app.app_id == app_id && app.supports(&probe))
}

/// Resolves installed Jellyfin-capable playback apps, Item handoff first then by name/id.
/// Playback compatibility always comes from real installed inventory, including in
/// review builds that enable mock Home rows.
#[allow(dead_code)]
pub fn compatible_jellyfin_apps(installed_ids: &[String], mock: bool) -> Vec<PlaybackApp> {
    compatible_jellyfin_apps_with_context(installed_ids, mock, &LaunchContext::default())
}

/// Dynamic installed listing using the effective Breezyfin handoff from the launch context.
pub fn compatible_jellyfin_apps_with_context(
    installed_ids: &[String],
    _mock: bool,
    context: &LaunchContext,
) -> Vec<PlaybackApp> {
    let mut apps: Vec<_> = PLAYBACK_APPS
        .iter()
        .filter(|app| installed_ids.iter().any(|id| id == app.app_id))
        .filter(|app| valid_jellyfin_playback_app(app.app_id))
        .map(|app| {
            let mut resolved = *app;
            resolved.handoff = effective_listing_handoff(app, context);
            resolved
        })
        .collect();
    apps.sort_by_key(|app| (app.handoff != Handoff::Item, app.app_name, app.app_id));
    apps
}
