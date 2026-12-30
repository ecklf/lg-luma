//! Normalised content model shared by providers, adapters and the Discovery UI.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Provider {
    Jellyfin,
    YouTube,
}

impl Provider {
    pub fn id(self) -> &'static str {
        match self {
            Self::Jellyfin => "jellyfin",
            Self::YouTube => "youtube",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Jellyfin => "Jellyfin",
            Self::YouTube => "YouTube",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Jellyfin => "tv",
            Self::YouTube => "globe",
        }
    }

    pub fn colors(self) -> ([f32; 4], [f32; 4]) {
        let rgb = |value: u32, alpha: f32| {
            [
                ((value >> 16) & 0xff) as f32 / 255.,
                ((value >> 8) & 0xff) as f32 / 255.,
                (value & 0xff) as f32 / 255.,
                alpha,
            ]
        };
        match self {
            Self::Jellyfin => (rgb(0x6b5ce7, 1.), rgb(0x23264a, 1.)),
            Self::YouTube => (rgb(0xdc4a45, 1.), rgb(0x451a1a, 1.)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentKind {
    Movie,
    Episode,
    Season,
    Photo,
    Album,
    Video,
}

impl ContentKind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Movie => "MOVIE",
            Self::Episode => "EPISODE",
            Self::Season => "SEASON",
            Self::Photo => "PHOTO",
            Self::Album => "ALBUM",
            Self::Video => "VIDEO",
        }
    }
}

/// Provider-owned identifiers are kept structured so adapters never parse titles.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentRef {
    Jellyfin(String),
    YouTube(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContentItem {
    pub id: String,
    pub provider: Provider,
    pub kind: ContentKind,
    pub title: String,
    pub subtitle: String,
    pub metadata: String,
    pub description: String,
    /// 0..=1 watched fraction for resumable video items.
    pub progress: Option<f32>,
    pub missing_artwork: bool,
    /// DTO/cache artwork availability hints for the card's resolved sources.
    #[serde(default)]
    pub has_thumb: bool,
    #[serde(default)]
    pub has_backdrop: bool,
    #[serde(default)]
    pub has_primary: bool,
    /// Jellyfin item ID whose backdrop represents this item (the series for episodes).
    #[serde(default)]
    pub backdrop_id: Option<String>,
    /// Explicit resolved Thumb owner/source ID when inherited or overridden by DTO metadata.
    #[serde(default)]
    pub thumb_id: Option<String>,
    /// Explicit resolved Home-card Backdrop fallback owner/source ID.
    #[serde(default)]
    pub card_backdrop_id: Option<String>,
    pub reference: ContentRef,
}

impl ContentItem {
    pub fn backdrop_source_id(&self) -> &str {
        self.backdrop_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| self.id.trim())
    }

    fn reference_jellyfin_id(&self) -> Option<&str> {
        match &self.reference {
            ContentRef::Jellyfin(id) => Some(id.trim()).filter(|id| !id.is_empty()),
            _ => None,
        }
    }

    fn explicit_source_id(value: Option<&String>) -> Option<&str> {
        value.map(|id| id.trim()).filter(|id| !id.is_empty())
    }

    /// Stable source ID for a Home card's 16:9 Thumb image.
    pub fn thumb_source_id(&self) -> &str {
        if let Some(id) = Self::explicit_source_id(self.thumb_id.as_ref()) {
            return id;
        }
        match self.kind {
            ContentKind::Season => self
                .reference_jellyfin_id()
                .unwrap_or_else(|| self.id.trim()),
            _ => self.id.trim(),
        }
    }

    /// Source ID for the Home card's 16:9 Backdrop fallback.
    pub fn home_backdrop_source_id(&self) -> &str {
        if let Some(id) = Self::explicit_source_id(self.card_backdrop_id.as_ref()) {
            return id;
        }
        self.backdrop_source_id()
    }

    /// Whether the resolved Home-card Backdrop source is expected to have art.
    pub fn home_backdrop_available(&self) -> bool {
        self.has_backdrop
    }

    /// Whether the resolved details/background Backdrop source should be requested.
    pub fn details_backdrop_available(&self) -> bool {
        self.has_backdrop
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LaunchRequest {
    pub app_id: String,
    pub params: serde_json::Value,
}

/// Stable preference key: provider-scoped so equal content IDs cannot collide.
pub fn preference_key(item: &ContentItem) -> String {
    format!("{}:{}", item.provider.id(), item.id)
}
