//! Jellyfin Home feed rows.
use super::model::{ContentItem, Provider};
use crate::model::JellyfinHomeRows;
use serde::{Deserialize, Serialize};

/// Jellyfin Home rows in their fixed display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum JellyfinHomeRow {
    ContinueWatching,
    NextUp,
    RecentlyAdded,
}

impl JellyfinHomeRow {
    pub const ALL: [Self; 3] = [Self::ContinueWatching, Self::NextUp, Self::RecentlyAdded];

    pub fn index(self) -> usize {
        match self {
            Self::ContinueWatching => 0,
            Self::NextUp => 1,
            Self::RecentlyAdded => 2,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::ContinueWatching => "Continue Watching",
            Self::NextUp => "Next Up",
            Self::RecentlyAdded => "Recently Added",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::ContinueWatching => "jellyfinContinueWatching",
            Self::NextUp => "jellyfinNextUp",
            Self::RecentlyAdded => "jellyfinRecentlyAdded",
        }
    }

    pub fn enabled(self, rows: &JellyfinHomeRows) -> bool {
        match self {
            Self::ContinueWatching => rows.continue_watching,
            Self::NextUp => rows.next_up,
            Self::RecentlyAdded => rows.recently_added,
        }
    }

    pub fn set_enabled(self, rows: &mut JellyfinHomeRows, enabled: bool) {
        match self {
            Self::ContinueWatching => rows.continue_watching = enabled,
            Self::NextUp => rows.next_up = enabled,
            Self::RecentlyAdded => rows.recently_added = enabled,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HomeRow {
    pub kind: JellyfinHomeRow,
    pub items: Vec<ContentItem>,
}

/// Shared row geometry carried by every ordered content-row descriptor so the
/// drawer and Home peek draw the same cards without provider-specific constants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContentRowGeometry {
    pub card_width: f32,
    pub art_height: f32,
    pub card_gap: f32,
    pub meta_height: f32,
    pub header_height: f32,
    pub section_gap: f32,
    pub visible_cards: usize,
    pub radius: f32,
}

pub const JELLYFIN_ROW_GEOMETRY: ContentRowGeometry = ContentRowGeometry {
    card_width: 320.,
    art_height: crate::state::HOME_FEED_CARD_HEIGHT,
    card_gap: 24.,
    meta_height: crate::state::HOME_FEED_CARD_META,
    header_height: crate::state::HOME_FEED_ROW_HEADER,
    section_gap: crate::state::HOME_FEED_SECTION_GAP,
    visible_cards: crate::discovery::VISIBLE_CARDS,
    radius: 18.,
};

/// Provider-neutral ordered content-row descriptor consumed by both the Apps
/// drawer layout and the Home peek. Future providers append their enabled rows
/// here with their own geometry; neither renderer branches on provider.
#[derive(Clone, Debug, PartialEq)]
pub struct ContentRowPreview {
    pub provider: Provider,
    pub title: &'static str,
    pub title_key: Option<&'static str>,
    pub items: Vec<ContentItem>,
    pub kind: Option<JellyfinHomeRow>,
    pub row_index: usize,
    pub error: Option<&'static str>,
    pub geometry: ContentRowGeometry,
}

impl ContentRowPreview {
    #[cfg(test)]
    pub fn jellyfin(
        kind: JellyfinHomeRow,
        items: Vec<ContentItem>,
        error: Option<&'static str>,
    ) -> Self {
        Self {
            provider: Provider::Jellyfin,
            title: kind.title(),
            title_key: Some(kind.label_key()),
            items,
            kind: Some(kind),
            row_index: kind.index(),
            error,
            geometry: JELLYFIN_ROW_GEOMETRY,
        }
    }

    #[cfg(test)]
    pub fn view(&self) -> ContentRowView<'_> {
        ContentRowView {
            provider: self.provider,
            title: self.title,
            title_key: self.title_key,
            items: &self.items,
            kind: self.kind,
            row_index: self.row_index,
            error: self.error,
            geometry: self.geometry,
        }
    }
}

/// Borrowed row descriptor for per-frame rendering without cloning loaded items.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContentRowView<'a> {
    pub provider: Provider,
    pub title: &'static str,
    pub title_key: Option<&'static str>,
    pub items: &'a [ContentItem],
    pub kind: Option<JellyfinHomeRow>,
    pub row_index: usize,
    pub error: Option<&'static str>,
    pub geometry: ContentRowGeometry,
}

impl ContentRowView<'_> {
    pub fn to_owned(self) -> ContentRowPreview {
        ContentRowPreview {
            provider: self.provider,
            title: self.title,
            title_key: self.title_key,
            items: self.items.to_vec(),
            kind: self.kind,
            row_index: self.row_index,
            error: self.error,
            geometry: self.geometry,
        }
    }
}
