//! Mock content providers. Each provider retrieves and normalises its own items;
//! none knows which playback applications exist.
use super::model::{ContentItem, ContentKind, ContentRef, Provider, Scenario};

pub enum RowState {
    Ready(Vec<ContentItem>),
    Loading,
    Empty,
    Error(String),
}

pub struct ProviderRow {
    pub provider: Provider,
    pub state: RowState,
}

pub trait ContentProvider {
    fn provider(&self) -> Provider;
    fn fetch(&self, scenario: Scenario) -> Result<Vec<ContentItem>, String>;
}

struct JellyfinMock;
struct ImmichMock;
struct YouTubeMock;

impl ContentProvider for JellyfinMock {
    fn provider(&self) -> Provider {
        Provider::Jellyfin
    }

    fn fetch(&self, scenario: Scenario) -> Result<Vec<ContentItem>, String> {
        if scenario == Scenario::ProviderError {
            return Err("Mock Jellyfin provider error: server did not respond".into());
        }
        if scenario == Scenario::Empty {
            return Ok(vec![]);
        }
        let missing = scenario == Scenario::MissingArtwork;
        let mut items = vec![
            ContentItem {
                id: "jellyfin-movie".into(),
                provider: Provider::Jellyfin,
                kind: ContentKind::Movie,
                title: "The Matrix".into(),
                subtitle: "1999 · 2h 16m · PG-13".into(),
                metadata: "Sci-Fi · Action".into(),
                description: "A hacker learns the truth about his reality and joins a rebellion against the machines.".into(),
                progress: None,
                missing_artwork: missing,
                has_thumb: !missing,
                has_backdrop: !missing,
                has_primary: !missing,
                backdrop_id: None,
                thumb_id: None,
                card_backdrop_id: None,
                reference: ContentRef::Jellyfin("mock-matrix-001".into()),
            },
            ContentItem {
                id: "jellyfin-episode".into(),
                provider: Provider::Jellyfin,
                kind: ContentKind::Episode,
                title: "The Bear".into(),
                subtitle: "S2 E7 · 26m".into(),
                metadata: "Comedy · Drama · TV-MA".into(),
                description: "Carmy and the team push through a chaotic dinner service." .into(),
                progress: Some(0.62),
                missing_artwork: false,
                has_thumb: true,
                has_backdrop: true,
                has_primary: true,
                backdrop_id: None,
                thumb_id: None,
                card_backdrop_id: None,
                reference: ContentRef::Jellyfin("mock-bear-s2e7".into()),
            },
        ];
        for (index, (title, kind, ref_id, subtitle, metadata)) in [
            (
                "Dune",
                ContentKind::Movie,
                "mock-dune",
                "2021 · 2h 35m",
                "Sci-Fi · Adventure",
            ),
            (
                "Severance",
                ContentKind::Episode,
                "mock-severance-s1e1",
                "S1 E1 · 57m",
                "Drama · Mystery · TV-MA",
            ),
            (
                "Arrival",
                ContentKind::Movie,
                "mock-arrival",
                "2016 · 1h 56m",
                "Sci-Fi · Drama · PG-13",
            ),
            (
                "The Last of Us",
                ContentKind::Episode,
                "mock-tlou-s1e3",
                "S1 E3 · 56m",
                "Drama · Horror · TV-MA",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            items.push(ContentItem {
                id: format!("jellyfin-extra-{index}"),
                provider: Provider::Jellyfin,
                kind,
                title: title.into(),
                subtitle: subtitle.into(),
                metadata: metadata.into(),
                description: "Additional mock library item for horizontal row scrolling.".into(),
                progress: None,
                missing_artwork: false,
                has_thumb: true,
                has_backdrop: true,
                has_primary: true,
                backdrop_id: None,
                thumb_id: None,
                card_backdrop_id: None,
                reference: ContentRef::Jellyfin(ref_id.into()),
            });
        }
        Ok(items)
    }
}

impl ContentProvider for ImmichMock {
    fn provider(&self) -> Provider {
        Provider::Immich
    }

    fn fetch(&self, scenario: Scenario) -> Result<Vec<ContentItem>, String> {
        if scenario == Scenario::Empty {
            return Ok(vec![]);
        }
        let missing = scenario == Scenario::MissingArtwork;
        let mut items = vec![
            ContentItem {
                id: "immich-photo".into(),
                provider: Provider::Immich,
                kind: ContentKind::Photo,
                title: "Sunset over the lake".into(),
                subtitle: "Immich · Recent photos".into(),
                metadata: "Today · 4032×3024".into(),
                description: "Evening light across the lake, shared from the family library."
                    .into(),
                progress: None,
                missing_artwork: missing,
                has_thumb: !missing,
                has_backdrop: !missing,
                has_primary: !missing,
                backdrop_id: None,
                thumb_id: None,
                card_backdrop_id: None,
                reference: ContentRef::Immich("mock-photo-001".into()),
            },
            ContentItem {
                id: "immich-album".into(),
                provider: Provider::Immich,
                kind: ContentKind::Album,
                title: "Summer 2026".into(),
                subtitle: "Immich · Albums".into(),
                metadata: "48 items · Updated yesterday".into(),
                description: "A shared album of trips, dinners and weekends from this summer."
                    .into(),
                progress: None,
                missing_artwork: false,
                has_thumb: true,
                has_backdrop: true,
                has_primary: true,
                backdrop_id: None,
                thumb_id: None,
                card_backdrop_id: None,
                reference: ContentRef::Immich("mock-album-001".into()),
            },
        ];
        for (index, (title, kind)) in [
            ("Mountain morning", ContentKind::Photo),
            ("Holiday favourites", ContentKind::Album),
            ("Kitchen garden", ContentKind::Photo),
            ("Weekend in Vienna", ContentKind::Album),
        ]
        .into_iter()
        .enumerate()
        {
            items.push(ContentItem {
                id: format!("immich-extra-{index}"),
                provider: Provider::Immich,
                kind,
                title: title.into(),
                subtitle: match kind {
                    ContentKind::Album => "Immich · Albums".into(),
                    _ => "Immich · Recent photos".into(),
                },
                metadata: match kind {
                    ContentKind::Album => "24 items · Shared".into(),
                    _ => "Yesterday · 4032×3024".into(),
                },
                description: "Additional mock library item for horizontal row scrolling.".into(),
                progress: None,
                missing_artwork: false,
                has_thumb: true,
                has_backdrop: true,
                has_primary: true,
                backdrop_id: None,
                thumb_id: None,
                card_backdrop_id: None,
                reference: ContentRef::Immich(format!("mock-immich-extra-{index}")),
            });
        }
        Ok(items)
    }
}

impl ContentProvider for YouTubeMock {
    fn provider(&self) -> Provider {
        Provider::YouTube
    }

    fn fetch(&self, scenario: Scenario) -> Result<Vec<ContentItem>, String> {
        if scenario == Scenario::Empty {
            return Ok(vec![]);
        }
        let missing = scenario == Scenario::MissingArtwork;
        let mut items = vec![
            ContentItem {
                id: "youtube-rust-tv".into(),
                provider: Provider::YouTube,
                kind: ContentKind::Video,
                title: "Rust on the LG TV".into(),
                subtitle: "YouTube · Subscriptions".into(),
                metadata: "18:42 · Luma Dev".into(),
                description: "Building a native Rust launcher for webOS with SDL2 and OpenGL ES 2."
                    .into(),
                progress: None,
                missing_artwork: missing,
                has_thumb: !missing,
                has_backdrop: !missing,
                has_primary: !missing,
                backdrop_id: None,
                thumb_id: None,
                card_backdrop_id: None,
                reference: ContentRef::YouTube("F8PGWLvn1mQ".into()),
            },
            ContentItem {
                id: "youtube-launcher".into(),
                provider: Provider::YouTube,
                kind: ContentKind::Video,
                title: "Building a native launcher".into(),
                subtitle: "YouTube · Recommended".into(),
                metadata: "24:10 · TV Interface Lab".into(),
                description: "A walkthrough of TV-first navigation, focus rings and remote input."
                    .into(),
                progress: None,
                missing_artwork: false,
                has_thumb: true,
                has_backdrop: true,
                has_primary: true,
                backdrop_id: None,
                thumb_id: None,
                card_backdrop_id: None,
                reference: ContentRef::YouTube("dQw4w9WgXcQ".into()),
            },
        ];
        for (index, title) in [
            "TV focus states in 10 minutes",
            "OpenGL ES 2 on set-top boxes",
            "Rust memory safety on the couch",
            "Designing a 10-foot interface",
        ]
        .into_iter()
        .enumerate()
        {
            items.push(ContentItem {
                id: format!("youtube-extra-{index}"),
                provider: Provider::YouTube,
                kind: ContentKind::Video,
                title: title.into(),
                subtitle: "YouTube · Recommended".into(),
                metadata: "12:30 · TV Interface Lab".into(),
                description: "Additional mock video for horizontal row scrolling.".into(),
                progress: None,
                missing_artwork: false,
                has_thumb: true,
                has_backdrop: true,
                has_primary: true,
                backdrop_id: None,
                thumb_id: None,
                card_backdrop_id: None,
                reference: ContentRef::YouTube(format!("mockVideo{index}")),
            });
        }
        Ok(items)
    }
}

pub fn catalog(scenario: Scenario) -> Vec<ProviderRow> {
    let providers: [&'static dyn ContentProvider; 3] = [&JellyfinMock, &ImmichMock, &YouTubeMock];
    providers
        .into_iter()
        .map(|provider| {
            let state = match scenario {
                Scenario::Loading => RowState::Loading,
                Scenario::Empty => RowState::Empty,
                _ => match provider.fetch(scenario) {
                    Ok(items) if items.is_empty() => RowState::Empty,
                    Ok(items) => RowState::Ready(items),
                    Err(error) => RowState::Error(error),
                },
            };
            ProviderRow {
                provider: provider.provider(),
                state,
            }
        })
        .collect()
}

pub fn all_items(scenario: Scenario) -> Vec<ContentItem> {
    catalog(scenario)
        .into_iter()
        .filter_map(|row| match row.state {
            RowState::Ready(items) => Some(items),
            _ => None,
        })
        .flatten()
        .collect()
}

pub fn find_item(scenario: Scenario, id: &str) -> Option<ContentItem> {
    all_items(scenario).into_iter().find(|item| item.id == id)
}
