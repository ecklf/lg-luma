//! Jellyfin Home feed rows and the mock review data used by Phase 6.
use super::model::{ContentItem, ContentKind, Provider, Scenario};
use super::providers;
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
}

/// Mock Jellyfin content is enabled in tests, debug desktop previews and
/// labeled review builds only. Release builds without `review-discovery` stay
/// unconfigured until the real provider worker arrives in Phase 7.
pub fn mock_enabled() -> bool {
    cfg!(feature = "review-discovery") || cfg!(debug_assertions) || cfg!(test)
}

/// Pure review-mock gate, accepting the compile-time flag so tests can exercise release behavior.
pub fn discovery_allowed(mock: bool) -> bool {
    mock
}

fn mock_items() -> Vec<ContentItem> {
    providers::catalog(Scenario::Ready)
        .into_iter()
        .filter(|row| row.provider == Provider::Jellyfin)
        .filter_map(|row| match row.state {
            providers::RowState::Ready(items) => Some(items),
            _ => None,
        })
        .flatten()
        .collect()
}

fn mock_row_items(kind: JellyfinHomeRow, items: &[ContentItem]) -> Vec<ContentItem> {
    match kind {
        JellyfinHomeRow::ContinueWatching => {
            let mut continue_watching: Vec<ContentItem> = items
                .iter()
                .filter(|item| item.progress.is_some())
                .cloned()
                .collect();
            let variants: Vec<ContentItem> = items
                .iter()
                .filter(|item| item.kind == ContentKind::Episode && item.progress.is_none())
                .take(2)
                .enumerate()
                .map(|(index, item)| {
                    let mut variant = item.clone();
                    variant.progress = Some(if index == 0 { 0.34 } else { 0.18 });
                    variant
                })
                .collect();
            continue_watching.extend(variants);
            continue_watching
        }
        JellyfinHomeRow::NextUp => items
            .iter()
            .filter(|item| item.kind == ContentKind::Episode)
            .cloned()
            .map(|mut item| {
                item.progress = None;
                match item.id.as_str() {
                    "jellyfin-episode" => {
                        item.id = "jellyfin-next-bear".into();
                        item.title = "The Bear".into();
                        item.subtitle = "S2 E8 · 26m".into();
                        item.reference =
                            crate::discovery::model::ContentRef::Jellyfin("mock-bear-s2e8".into());
                    }
                    "jellyfin-extra-1" => {
                        item.id = "jellyfin-next-severance".into();
                        item.title = "Severance".into();
                        item.subtitle = "S1 E2 · 52m".into();
                        item.reference = crate::discovery::model::ContentRef::Jellyfin(
                            "mock-severance-s1e2".into(),
                        );
                    }
                    "jellyfin-extra-3" => {
                        item.id = "jellyfin-next-tlou".into();
                        item.title = "The Last of Us".into();
                        item.subtitle = "S1 E4 · 48m".into();
                        item.reference =
                            crate::discovery::model::ContentRef::Jellyfin("mock-tlou-s1e4".into());
                    }
                    _ => {}
                }
                item
            })
            .collect(),
        JellyfinHomeRow::RecentlyAdded => items.to_vec(),
    }
}

/// Builds Home rows from the existing mock Jellyfin items without app knowledge.
#[cfg(test)]
pub fn mock_rows() -> Vec<HomeRow> {
    let items = mock_items();
    JellyfinHomeRow::ALL
        .into_iter()
        .map(|kind| HomeRow {
            kind,
            items: mock_row_items(kind, &items),
        })
        .collect()
}

/// Enabled, non-empty rows for a connected Jellyfin session. Rows are omitted
/// entirely when disabled, empty or disconnected, leaving no dead headers.
#[cfg(test)]
pub fn select_rows(rows: Vec<HomeRow>, flags: &JellyfinHomeRows, connected: bool) -> Vec<HomeRow> {
    if !connected {
        return Vec::new();
    }
    rows.into_iter()
        .filter(|row| row.kind.enabled(flags) && !row.items.is_empty())
        .collect()
}

pub(super) fn visible_rows_for(
    flags: &JellyfinHomeRows,
    connected: bool,
    mock: bool,
    mut build_row: impl FnMut(JellyfinHomeRow) -> Vec<ContentItem>,
) -> Vec<HomeRow> {
    if !discovery_allowed(mock) || !connected {
        return Vec::new();
    }
    JellyfinHomeRow::ALL
        .into_iter()
        .filter(|kind| kind.enabled(flags))
        .filter_map(|kind| {
            let items = build_row(kind);
            (!items.is_empty()).then_some(HomeRow { kind, items })
        })
        .collect()
}

pub fn visible_rows_with_mock(
    flags: &JellyfinHomeRows,
    connected: bool,
    mock: bool,
) -> Vec<HomeRow> {
    if !discovery_allowed(mock)
        || !connected
        || !JellyfinHomeRow::ALL.iter().any(|kind| kind.enabled(flags))
    {
        return Vec::new();
    }
    let mut items: Option<Vec<ContentItem>> = None;
    visible_rows_for(flags, connected, mock, |kind| {
        let items = items.get_or_insert_with(mock_items);
        mock_row_items(kind, items)
    })
}

#[cfg(test)]
pub fn visible_rows(rows: &JellyfinHomeRows, connected: bool) -> Vec<HomeRow> {
    visible_rows_with_mock(rows, connected, mock_enabled())
}
