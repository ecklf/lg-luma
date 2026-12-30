//! Jellyfin library row endpoints, normalization and cache conversion.
use super::{
    ErrorKind, Result,
    cache::CachedItem,
    client::{Client, NormalizedServerUrl, encode_component},
    err,
};
use crate::discovery::{
    home::JellyfinHomeRow,
    model::{ContentItem, ContentKind, ContentRef, Provider},
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const LIBRARY_PAGE_SIZE: usize = 12;
const MAX_TOTAL_RECORD_COUNT: usize = 10_000_000;
const MAX_ITEM_ID: usize = 200;
const MAX_ITEMS_PER_PAGE: usize = 200;
const MAX_TITLE: usize = 200;
const MAX_DESCRIPTION: usize = 2000;
const TICKS_PER_SECOND: f64 = 10_000_000.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LibraryRow {
    pub row: JellyfinHomeRow,
    pub items: Vec<ContentItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtworkKind {
    Primary,
    Backdrop,
    Thumb,
}

impl ArtworkKind {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Backdrop => "backdrop",
            Self::Thumb => "thumb",
        }
    }
}

pub(crate) struct RowPage {
    pub items: Vec<ContentItem>,
    pub total: Option<usize>,
    pub next_offset: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ItemsResponseDto {
    items: Vec<BaseItemDto>,
    #[serde(default)]
    total_record_count: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct BaseItemDto {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "Type", default)]
    item_type: Option<String>,
    #[serde(default)]
    series_name: Option<String>,
    #[serde(default)]
    series_id: Option<String>,
    #[serde(default)]
    season_id: Option<String>,
    #[serde(default)]
    parent_index_number: Option<u32>,
    #[serde(default)]
    index_number: Option<u32>,
    #[serde(default)]
    run_time_ticks: Option<i64>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    production_year: Option<i32>,
    #[serde(default)]
    official_rating: Option<String>,
    #[serde(default)]
    genres: Option<Vec<String>>,
    #[serde(default)]
    image_tags: Option<ImageTagsDto>,
    #[serde(default)]
    backdrop_image_tags: Option<Vec<String>>,
    #[serde(default)]
    parent_backdrop_item_id: Option<String>,
    #[serde(default)]
    parent_backdrop_image_tags: Option<Vec<String>>,
    #[serde(default)]
    parent_thumb_item_id: Option<String>,
    #[serde(default)]
    parent_thumb_image_tag: Option<String>,
    #[serde(default)]
    user_data: Option<UserDataDto>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ImageTagsDto {
    #[serde(default)]
    primary: Option<String>,
    #[serde(default)]
    backdrop: Option<String>,
    #[serde(default)]
    thumb: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UserDataDto {
    #[serde(default)]
    playback_position_ticks: Option<i64>,
}

pub(crate) fn row_path(row: JellyfinHomeRow, user_id: &str, offset: usize) -> String {
    let user = encode_component(user_id);
    let limit = LIBRARY_PAGE_SIZE;
    let fields = "Overview,SeriesName,SeasonNumber,EpisodeNumber,RunTimeTicks";
    match row {
        JellyfinHomeRow::ContinueWatching => {
            format!(
                "/Users/{user}/Items/Resume?Limit={limit}&StartIndex={offset}&MediaTypes=Video&Fields={fields}"
            )
        }
        JellyfinHomeRow::NextUp => {
            format!("/Shows/NextUp?UserId={user}&Limit={limit}&StartIndex={offset}&Fields={fields}")
        }
        JellyfinHomeRow::RecentlyAdded => format!(
            "/Items?Recursive=true&IncludeItemTypes=Movie,Episode&SortBy=DateCreated&SortOrder=Descending&Limit={limit}&StartIndex={offset}&Fields={fields},SeasonId"
        ),
    }
}

pub(crate) fn fetch_row_page(
    client: &Client,
    server: &NormalizedServerUrl,
    allow_http: bool,
    token: &str,
    user_id: &str,
    row: JellyfinHomeRow,
    offset: usize,
) -> Result<RowPage> {
    let path = row_path(row, user_id, offset);
    let value = client.fetch_authenticated_json(server, allow_http, token, &path)?;
    let dto: ItemsResponseDto =
        serde_json::from_value(value).map_err(|_| err(ErrorKind::InvalidResponse))?;
    let total = dto
        .total_record_count
        .and_then(|value| usize::try_from(value).ok())
        .filter(|value| *value <= MAX_TOTAL_RECORD_COUNT);
    let raw_items = dto
        .items
        .into_iter()
        .take(MAX_ITEMS_PER_PAGE)
        .collect::<Vec<_>>();
    let raw_count = raw_items.len();
    let items = normalize_page_items(row, raw_items);
    // Paging offsets are Jellyfin raw item indices; normalization may filter or group items.
    let next_offset = (raw_count > 0
        && total.map_or(raw_count >= LIBRARY_PAGE_SIZE, |total| {
            offset.saturating_add(raw_count) < total
        }))
    .then(|| offset.saturating_add(raw_count));
    Ok(RowPage {
        items,
        total,
        next_offset,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum SeasonKey {
    Id(String),
    Fallback { series_id: String, season: u32 },
}

struct SeasonSource {
    key: SeasonKey,
    card_id: String,
    season: Option<u32>,
    series_title: Option<String>,
}

fn season_source(item: &BaseItemDto) -> Option<SeasonSource> {
    let (key, card_id) = match item.season_id.as_deref().and_then(clean_id) {
        Some(season_id) => (SeasonKey::Id(season_id.clone()), season_id),
        None => {
            let series_id = item.series_id.as_deref().and_then(clean_id)?;
            let season = item.parent_index_number?;
            let card_id = clean_id(&format!("season:{series_id}:{season}"))?;
            (SeasonKey::Fallback { series_id, season }, card_id)
        }
    };
    let series_title = item
        .series_name
        .as_deref()
        .map(|value| clean_text(value, MAX_TITLE))
        .filter(|value| !value.is_empty());
    Some(SeasonSource {
        key,
        card_id,
        season: item.parent_index_number,
        series_title,
    })
}

fn season_card(source: &SeasonSource, newest: ContentItem) -> ContentItem {
    let synthetic = matches!(source.key, SeasonKey::Fallback { .. });
    let subtitle = source
        .season
        .map(|season| format!("S{season}"))
        .unwrap_or_else(|| "Season".to_string());
    let title = source
        .series_title
        .clone()
        .unwrap_or_else(|| newest.title.clone());
    let mut item = ContentItem {
        id: source.card_id.clone(),
        provider: Provider::Jellyfin,
        kind: ContentKind::Season,
        title: clip(title, MAX_TITLE),
        subtitle,
        metadata: newest.metadata,
        description: String::new(),
        progress: None,
        missing_artwork: synthetic || newest.missing_artwork,
        has_thumb: newest.has_thumb,
        has_backdrop: newest.has_backdrop,
        has_primary: newest.has_primary,
        backdrop_id: newest.card_backdrop_id.clone().or(newest.backdrop_id),
        thumb_id: newest.thumb_id,
        card_backdrop_id: newest.card_backdrop_id,
        reference: newest.reference,
    };
    if synthetic {
        item.missing_artwork = true;
        item.has_thumb = false;
        item.has_backdrop = false;
        item.has_primary = false;
        item.thumb_id = None;
        item.card_backdrop_id = None;
    }
    item
}

enum PageEntry {
    Item(ContentItem),
    Season { item: ContentItem, synthetic: bool },
}

fn normalize_page_items(row: JellyfinHomeRow, raw_items: Vec<BaseItemDto>) -> Vec<ContentItem> {
    let group_seasons = row == JellyfinHomeRow::RecentlyAdded;
    let mut entries: Vec<PageEntry> = Vec::new();
    let mut season_indices: HashMap<SeasonKey, usize> = HashMap::new();
    for raw in raw_items {
        let source = group_seasons.then(|| season_source(&raw)).flatten();
        let Some(normalized) = normalize_item(row, raw) else {
            continue;
        };
        if normalized.kind == ContentKind::Episode
            && let Some(source) = source
        {
            if let Some(&index) = season_indices.get(&source.key) {
                if let Some(PageEntry::Season { item, synthetic }) = entries.get_mut(index)
                    && !*synthetic
                {
                    item.has_primary |= normalized.has_primary;
                    item.missing_artwork &= normalized.missing_artwork;
                }
                continue;
            }
            let synthetic = matches!(source.key, SeasonKey::Fallback { .. });
            let item = season_card(&source, normalized);
            let index = entries.len();
            season_indices.insert(source.key, index);
            entries.push(PageEntry::Season { item, synthetic });
        } else {
            entries.push(PageEntry::Item(normalized));
        }
    }
    entries
        .into_iter()
        .map(|entry| match entry {
            PageEntry::Item(item) | PageEntry::Season { item, .. } => item,
        })
        .collect()
}

fn normalize_item(row: JellyfinHomeRow, item: BaseItemDto) -> Option<ContentItem> {
    let id = clean_id(&item.id)?;
    let kind = match item.item_type.as_deref() {
        Some(value) if value.eq_ignore_ascii_case("movie") => ContentKind::Movie,
        Some(value) if value.eq_ignore_ascii_case("episode") => ContentKind::Episode,
        Some(_) => return None,
        None if item.series_name.is_some() => ContentKind::Episode,
        None => ContentKind::Movie,
    };
    let series_id = item.series_id.as_deref().and_then(clean_id);
    let progress = if row == JellyfinHomeRow::ContinueWatching {
        Some(resume_progress(&item)?)
    } else {
        None
    };
    let name = clean_text(&item.name, MAX_TITLE);
    let name = if name.is_empty() {
        "Untitled".to_string()
    } else {
        name
    };
    let series = item
        .series_name
        .as_deref()
        .map(|value| clean_text(value, MAX_TITLE))
        .filter(|value| !value.is_empty());
    let season = item.parent_index_number;
    let episode = item.index_number;
    let duration = format_duration(item.run_time_ticks);
    let year = item
        .production_year
        .filter(|year| *year > 0 && *year < 10_000)
        .map(|year| year.to_string());
    let rating = item
        .official_rating
        .as_deref()
        .map(|value| clean_text(value, 40))
        .filter(|value| !value.is_empty());
    let genres: Vec<String> = item
        .genres
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|value| clean_text(value, 60))
        .filter(|value| !value.is_empty())
        .take(3)
        .collect();
    let description = item
        .overview
        .as_deref()
        .map(clean_description)
        .unwrap_or_default();
    let has_primary = item
        .image_tags
        .as_ref()
        .and_then(|tags| tags.primary.as_deref())
        .is_some_and(|value| !value.trim().is_empty());
    let legacy_backdrop = item
        .image_tags
        .as_ref()
        .and_then(|tags| tags.backdrop.as_deref())
        .is_some_and(|value| !value.trim().is_empty());
    let legacy_thumb = item
        .image_tags
        .as_ref()
        .and_then(|tags| tags.thumb.as_deref())
        .is_some_and(|value| !value.trim().is_empty());
    let top_backdrop = item
        .backdrop_image_tags
        .as_deref()
        .is_some_and(|tags| tags.iter().any(|tag| !tag.trim().is_empty()));
    let parent_backdrop_id = item
        .parent_backdrop_item_id
        .as_deref()
        .and_then(clean_id)
        .filter(|_| {
            item.parent_backdrop_image_tags
                .as_deref()
                .is_some_and(|tags| tags.iter().any(|tag| !tag.trim().is_empty()))
        });
    let parent_thumb_id = item
        .parent_thumb_item_id
        .as_deref()
        .and_then(clean_id)
        .filter(|_| {
            item.parent_thumb_image_tag
                .as_deref()
                .is_some_and(|tag| !tag.trim().is_empty())
        });
    let has_thumb = legacy_thumb || parent_thumb_id.is_some();
    let has_backdrop = top_backdrop || legacy_backdrop || parent_backdrop_id.is_some();
    let thumb_id = if legacy_thumb {
        Some(id.clone())
    } else if has_thumb {
        parent_thumb_id.clone()
    } else {
        None
    };
    let (backdrop_id, card_backdrop_id) = if top_backdrop {
        (None, Some(id.clone()))
    } else if legacy_backdrop {
        if kind == ContentKind::Episode && series_id.is_some() {
            (series_id.clone(), series_id.clone())
        } else {
            (None, Some(id.clone()))
        }
    } else if let Some(parent) = parent_backdrop_id {
        (Some(parent.clone()), Some(parent))
    } else if kind == ContentKind::Episode && series_id.is_some() {
        (series_id, None)
    } else {
        (None, None)
    };
    let (title, subtitle, metadata) = match kind {
        ContentKind::Episode => {
            let marker = match (season, episode) {
                (Some(season), Some(episode)) => Some(format!("S{season} E{episode}")),
                (Some(season), None) => Some(format!("S{season}")),
                (None, Some(episode)) => Some(format!("E{episode}")),
                (None, None) => None,
            };
            let title = match (series, marker.is_some()) {
                (Some(series), true) => series,
                (Some(series), false) if series != name => format!("{series} · {name}"),
                (Some(series), false) => series,
                (None, _) => name,
            };
            let mut subtitle_parts = Vec::new();
            if let Some(marker) = marker {
                subtitle_parts.push(marker);
            }
            if let Some(duration) = &duration {
                subtitle_parts.push(duration.clone());
            }
            if subtitle_parts.is_empty() {
                subtitle_parts.push("Episode".to_string());
            }
            let mut metadata_parts = genres;
            if let Some(rating) = rating {
                metadata_parts.push(rating);
            }
            if metadata_parts.is_empty() {
                metadata_parts.push("Episode".to_string());
            }
            (
                clip(title, MAX_TITLE),
                clip(subtitle_parts.join(" · "), MAX_TITLE),
                clip(metadata_parts.join(" · "), MAX_TITLE),
            )
        }
        _ => {
            let mut subtitle_parts = Vec::new();
            if let Some(year) = year {
                subtitle_parts.push(year);
            }
            if let Some(duration) = duration {
                subtitle_parts.push(duration);
            }
            if let Some(rating) = &rating {
                subtitle_parts.push(rating.clone());
            }
            if subtitle_parts.is_empty() {
                subtitle_parts.push("Movie".to_string());
            }
            let metadata = if genres.is_empty() {
                "Movie".to_string()
            } else {
                genres.join(" · ")
            };
            (
                name,
                clip(subtitle_parts.join(" · "), MAX_TITLE),
                clip(metadata, MAX_TITLE),
            )
        }
    };
    let reference = ContentRef::Jellyfin(id.clone());
    Some(ContentItem {
        id,
        provider: Provider::Jellyfin,
        kind,
        title,
        subtitle,
        metadata,
        description,
        progress,
        missing_artwork: !has_primary && !has_backdrop && !has_thumb,
        has_thumb,
        has_backdrop,
        has_primary,
        backdrop_id,
        thumb_id,
        card_backdrop_id,
        reference,
    })
}

fn resume_progress(item: &BaseItemDto) -> Option<f32> {
    let position = item
        .user_data
        .as_ref()
        .and_then(|data| data.playback_position_ticks)
        .unwrap_or(0);
    let runtime = item.run_time_ticks.unwrap_or(0);
    if position <= 0 || runtime <= 0 {
        return None;
    }
    let ratio = position as f64 / runtime as f64;
    if !ratio.is_finite() || ratio <= 0.0 {
        return None;
    }
    Some(ratio.clamp(0.001, 0.999) as f32)
}

fn clean_id(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty() && value.len() <= MAX_ITEM_ID && !value.chars().any(char::is_control))
        .then(|| value.to_string())
}

fn clean_text(value: &str, max: usize) -> String {
    let joined = value.split_whitespace().collect::<Vec<_>>().join(" ");
    clip(joined, max)
}

fn clean_description(value: &str) -> String {
    let joined = value.split_whitespace().collect::<Vec<_>>().join(" ");
    clip(joined, MAX_DESCRIPTION)
}

fn clip(value: String, max: usize) -> String {
    if value.chars().count() <= max {
        value
    } else {
        value.chars().take(max).collect()
    }
}

fn format_duration(ticks: Option<i64>) -> Option<String> {
    let ticks = ticks.filter(|ticks| *ticks > 0)?;
    let seconds = (ticks as f64 / TICKS_PER_SECOND).round() as u64;
    if seconds == 0 {
        return None;
    }
    if seconds < 60 {
        return Some(format!("{seconds}s"));
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return Some(format!("{minutes}m"));
    }
    let hours = minutes / 60;
    let rem = minutes % 60;
    Some(if rem == 0 {
        format!("{hours}h")
    } else {
        format!("{hours}h {rem}m")
    })
}

fn row_key(row: JellyfinHomeRow) -> &'static str {
    match row {
        JellyfinHomeRow::ContinueWatching => "continue_watching",
        JellyfinHomeRow::NextUp => "next_up",
        JellyfinHomeRow::RecentlyAdded => "recently_added",
    }
}

fn parse_row(value: &str) -> Option<JellyfinHomeRow> {
    match value.trim() {
        "continue_watching" | "ContinueWatching" | "continue-watching" | "resume" => {
            Some(JellyfinHomeRow::ContinueWatching)
        }
        "next_up" | "NextUp" | "next-up" => Some(JellyfinHomeRow::NextUp),
        "recently_added" | "RecentlyAdded" | "recently-added" => {
            Some(JellyfinHomeRow::RecentlyAdded)
        }
        _ => None,
    }
}

fn kind_key(kind: ContentKind) -> &'static str {
    match kind {
        ContentKind::Movie => "movie",
        ContentKind::Episode => "episode",
        ContentKind::Season => "season",
        ContentKind::Photo => "photo",
        ContentKind::Album => "album",
        ContentKind::Video => "video",
    }
}

fn parse_kind(value: &str) -> Option<ContentKind> {
    match value.trim().to_ascii_lowercase().as_str() {
        "movie" => Some(ContentKind::Movie),
        "episode" => Some(ContentKind::Episode),
        "season" => Some(ContentKind::Season),
        "photo" => Some(ContentKind::Photo),
        "album" => Some(ContentKind::Album),
        "video" => Some(ContentKind::Video),
        _ => None,
    }
}

fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs().min(i64::MAX as u64) as i64)
        .unwrap_or(0)
}

/// Rebuild fixed-order library rows from cached entries, skipping disabled or
/// malformed entries and preserving stored item order.
pub(crate) fn rows_from_cached_items(items: &[CachedItem], enabled: [bool; 3]) -> Vec<LibraryRow> {
    let mut buckets: [Vec<ContentItem>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for item in items {
        let Some(row) = parse_row(&item.row) else {
            continue;
        };
        let index = row.index();
        if !enabled[index] {
            continue;
        }
        let Some(id) = clean_id(&item.id) else {
            continue;
        };
        let Some(kind) = parse_kind(&item.kind) else {
            continue;
        };
        let progress = item
            .progress
            .filter(|value| value.is_finite())
            .map(|value| value.clamp(0.0, 1.0));
        let reference_id = item
            .reference_id
            .as_deref()
            .and_then(clean_id)
            .unwrap_or_else(|| id.clone());
        buckets[index].push(ContentItem {
            id: id.clone(),
            provider: Provider::Jellyfin,
            kind,
            title: item.title.clone(),
            subtitle: item.subtitle.clone(),
            metadata: item.metadata.clone(),
            description: item.description.clone(),
            progress,
            missing_artwork: item.missing_artwork,
            has_thumb: item.has_thumb,
            has_backdrop: item.has_backdrop,
            has_primary: item.has_primary,
            backdrop_id: item.backdrop_id.as_deref().and_then(clean_id),
            thumb_id: item.thumb_id.as_deref().and_then(clean_id),
            card_backdrop_id: item.card_backdrop_id.as_deref().and_then(clean_id),
            reference: ContentRef::Jellyfin(reference_id),
        });
    }
    JellyfinHomeRow::ALL
        .into_iter()
        .filter_map(|row| {
            let index = row.index();
            let items = std::mem::take(&mut buckets[index]);
            (enabled[index] && !items.is_empty()).then_some(LibraryRow { row, items })
        })
        .collect()
}

/// Convert currently loaded rows into cache entries for enabled rows only.
pub(crate) fn cached_items_from_rows(
    rows: &[Option<Vec<ContentItem>>; 3],
    enabled: [bool; 3],
) -> Vec<CachedItem> {
    let updated_at = now_seconds();
    let mut cached = Vec::new();
    for row in JellyfinHomeRow::ALL {
        let index = row.index();
        if !enabled[index] {
            continue;
        }
        let Some(items) = rows[index].as_ref() else {
            continue;
        };
        for item in items {
            let reference_id = match &item.reference {
                ContentRef::Jellyfin(id) => clean_id(id),
                _ => None,
            };
            cached.push(CachedItem {
                id: item.id.clone(),
                row: row_key(row).to_string(),
                kind: kind_key(item.kind).to_string(),
                title: item.title.clone(),
                subtitle: item.subtitle.clone(),
                metadata: item.metadata.clone(),
                description: item.description.clone(),
                progress: item.progress,
                missing_artwork: item.missing_artwork,
                has_thumb: item.has_thumb,
                has_backdrop: item.has_backdrop,
                has_primary: item.has_primary,
                backdrop_id: item.backdrop_id.clone(),
                thumb_id: item.thumb_id.clone(),
                card_backdrop_id: item.card_backdrop_id.clone(),
                reference_id,
                updated_at,
            });
        }
    }
    cached
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episode_backdrop_uses_series_id_and_falls_back_to_own_id() {
        let with_series: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "ep-1",
            "Name": "Episode",
            "Type": "Episode",
            "SeriesName": "Show",
            "SeriesId": "series-1",
            "ImageTags": { "Backdrop": "own" }
        }))
        .unwrap();
        let item = normalize_item(JellyfinHomeRow::NextUp, with_series).unwrap();
        assert_eq!(item.backdrop_id.as_deref(), Some("series-1"));
        assert_eq!(item.backdrop_source_id(), "series-1");

        let no_series: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "ep-2",
            "Name": "Episode",
            "Type": "Episode",
            "SeriesName": "Show",
            "ImageTags": { "Backdrop": "own" }
        }))
        .unwrap();
        let item = normalize_item(JellyfinHomeRow::NextUp, no_series).unwrap();
        assert_eq!(item.backdrop_id, None);
        assert_eq!(item.backdrop_source_id(), "ep-2");

        let movie: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "movie-1",
            "Name": "Movie",
            "Type": "Movie",
            "SeriesId": "not-a-series"
        }))
        .unwrap();
        let item = normalize_item(JellyfinHomeRow::NextUp, movie).unwrap();
        assert_eq!(item.backdrop_id, None);
        assert_eq!(item.backdrop_source_id(), "movie-1");
    }

    fn dto(value: serde_json::Value) -> BaseItemDto {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn recently_added_groups_episodes_by_season_preserving_newest_card_order() {
        let raw = vec![
            dto(serde_json::json!({
                "Id": "movie-first",
                "Name": "Dune",
                "Type": "Movie",
                "ProductionYear": 2021,
                "Genres": ["Sci-Fi"]
            })),
            dto(serde_json::json!({
                "Id": "ep-newest",
                "Name": "The Body",
                "Type": "Episode",
                "SeriesName": "The Body Show",
                "SeriesId": "series-body",
                "SeasonId": "season-body-1",
                "ParentIndexNumber": 1,
                "IndexNumber": 2,
                "Genres": ["Drama", "Mystery"],
                "OfficialRating": "TV-MA",
                "Overview": "Do not reuse this episode overview.",
                "ImageTags": { "Primary": "ep-primary", "Backdrop": "ep-backdrop", "Thumb": "ep-thumb" }
            })),
            dto(serde_json::json!({
                "Id": "ep-older",
                "Name": "The Body Old",
                "Type": "Episode",
                "SeriesName": "The Body Show",
                "SeriesId": "series-body",
                "SeasonId": "season-body-1",
                "ParentIndexNumber": 1,
                "IndexNumber": 1,
                "Genres": ["Comedy"],
                "OfficialRating": "TV-14",
                "Overview": "Older episode overview."
            })),
            dto(serde_json::json!({
                "Id": "ep-season-2",
                "Name": "Second Season",
                "Type": "Episode",
                "SeriesName": "The Body Show",
                "SeriesId": "series-body",
                "SeasonId": "season-body-2",
                "ParentIndexNumber": 2,
                "IndexNumber": 1,
                "Genres": ["Drama"],
                "OfficialRating": "TV-MA",
                "ImageTags": { "Primary": "ep-s2-primary" }
            })),
            dto(serde_json::json!({
                "Id": "movie-last",
                "Name": "Arrival",
                "Type": "Movie",
                "ProductionYear": 2016
            })),
        ];
        let items = normalize_page_items(JellyfinHomeRow::RecentlyAdded, raw);
        assert_eq!(
            items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec![
                "movie-first",
                "season-body-1",
                "season-body-2",
                "movie-last"
            ]
        );
        let movie = &items[0];
        assert_eq!(movie.kind, ContentKind::Movie);
        assert_eq!(movie.title, "Dune");
        let season = &items[1];
        assert_eq!(season.kind, ContentKind::Season);
        assert_eq!(season.kind.title(), "SEASON");
        assert_eq!(season.title, "The Body Show");
        assert_eq!(season.subtitle, "S1");
        assert_eq!(season.metadata, "Drama · Mystery · TV-MA");
        assert_eq!(season.description, "");
        assert_eq!(season.progress, None);
        assert!(!season.missing_artwork);
        assert_eq!(season.backdrop_id.as_deref(), Some("series-body"));
        assert_eq!(season.reference, ContentRef::Jellyfin("ep-newest".into()));
        assert!(season.has_thumb);
        assert!(season.has_backdrop);
        assert!(season.has_primary);
        assert_eq!(season.thumb_source_id(), "ep-newest");
        assert_eq!(season.home_backdrop_source_id(), "series-body");
        assert_eq!(season.backdrop_source_id(), "series-body");
        let season_two = &items[2];
        assert_eq!(season_two.kind, ContentKind::Season);
        assert_eq!(season_two.title, "The Body Show");
        assert_eq!(season_two.subtitle, "S2");
        assert_eq!(
            season_two.reference,
            ContentRef::Jellyfin("ep-season-2".into())
        );
        assert!(season_two.has_primary);
        assert!(!season_two.has_thumb);
        assert!(!season_two.has_backdrop);
    }

    #[test]
    fn recently_added_season_fallback_uses_series_and_season_identity_only() {
        let raw = vec![
            dto(serde_json::json!({
                "Id": "fallback-new",
                "Name": "Fallback New",
                "Type": "Episode",
                "SeriesName": "Fallback Show",
                "SeriesId": "series-fallback",
                "ParentIndexNumber": 2,
                "IndexNumber": 4,
                "ImageTags": { "Primary": "ep-primary" }
            })),
            dto(serde_json::json!({
                "Id": "fallback-old",
                "Name": "Fallback Old",
                "Type": "Episode",
                "SeriesName": "Fallback Show",
                "SeriesId": "series-fallback",
                "ParentIndexNumber": 2,
                "IndexNumber": 3
            })),
            dto(serde_json::json!({
                "Id": "no-stable-id",
                "Name": "Orphan Episode",
                "Type": "Episode",
                "SeriesName": "Orphan Show",
                "ParentIndexNumber": 1,
                "IndexNumber": 1
            })),
            dto(serde_json::json!({
                "Id": "season-without-number",
                "Name": "Special",
                "Type": "Episode",
                "SeriesName": "Numberless Show",
                "SeriesId": "series-numberless",
                "SeasonId": "season-numberless",
                "IndexNumber": 1
            })),
        ];
        let items = normalize_page_items(JellyfinHomeRow::RecentlyAdded, raw);
        assert_eq!(items.len(), 3);
        let fallback = &items[0];
        assert_eq!(fallback.id, "season:series-fallback:2");
        assert_eq!(fallback.kind, ContentKind::Season);
        assert_eq!(fallback.title, "Fallback Show");
        assert_eq!(fallback.subtitle, "S2");
        assert!(
            fallback.missing_artwork,
            "synthetic fallback IDs cannot fetch Jellyfin primary art"
        );
        assert_eq!(
            fallback.reference,
            ContentRef::Jellyfin("fallback-new".into())
        );
        assert_eq!(fallback.backdrop_id.as_deref(), Some("series-fallback"));
        assert_eq!(items[1].id, "no-stable-id");
        assert_eq!(items[1].kind, ContentKind::Episode);
        assert_eq!(items[2].id, "season-numberless");
        assert_eq!(items[2].kind, ContentKind::Season);
        assert_eq!(items[2].subtitle, "Season");
        assert!(items[2].missing_artwork);
        assert!(!fallback.has_thumb && !fallback.has_backdrop && !fallback.has_primary);
    }

    #[test]
    fn non_recent_rows_and_movies_keep_existing_episode_items() {
        for row in [JellyfinHomeRow::ContinueWatching, JellyfinHomeRow::NextUp] {
            let raw = vec![
                dto(serde_json::json!({
                    "Id": "resume-a",
                    "Name": "Newest",
                    "Type": "Episode",
                    "SeriesName": "Show",
                    "SeriesId": "series-1",
                    "SeasonId": "season-1",
                    "ParentIndexNumber": 1,
                    "IndexNumber": 2,
                    "RunTimeTicks": 1_200_i64 * 10_000_000,
                    "UserData": { "PlaybackPositionTicks": 600_i64 * 10_000_000 }
                })),
                dto(serde_json::json!({
                    "Id": "resume-b",
                    "Name": "Older",
                    "Type": "Episode",
                    "SeriesName": "Show",
                    "SeriesId": "series-1",
                    "SeasonId": "season-1",
                    "ParentIndexNumber": 1,
                    "IndexNumber": 1,
                    "RunTimeTicks": 1_200_i64 * 10_000_000,
                    "UserData": { "PlaybackPositionTicks": 600_i64 * 10_000_000 }
                })),
            ];
            let items = normalize_page_items(row, raw);
            assert_eq!(items.len(), 2);
            assert!(items.iter().all(|item| item.kind == ContentKind::Episode));
            assert_eq!(items[0].id, "resume-a");
            assert_eq!(items[1].id, "resume-b");
        }

        let raw = vec![dto(serde_json::json!({
            "Id": "movie-1",
            "Name": "The Matrix",
            "Type": "Movie",
            "SeasonId": "ignored-movie-season",
            "ProductionYear": 1999
        }))];
        let items = normalize_page_items(JellyfinHomeRow::RecentlyAdded, raw);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, ContentKind::Movie);
        assert_eq!(items[0].id, "movie-1");
        assert_eq!(items[0].title, "The Matrix");
    }

    #[test]
    fn regular_item_art_hints_and_sources_keep_series_backdrop_for_episodes() {
        let raw = vec![
            dto(serde_json::json!({
                "Id": "movie-art",
                "Name": "Movie Art",
                "Type": "Movie",
                "ImageTags": { "Primary": "p", "Backdrop": "b", "Thumb": "t" }
            })),
            dto(serde_json::json!({
                "Id": "ep-art",
                "Name": "Episode Art",
                "Type": "Episode",
                "SeriesName": "Show",
                "SeriesId": "series-art",
                "ParentIndexNumber": 1,
                "IndexNumber": 1,
                "ImageTags": { "Primary": "p" }
            })),
        ];
        let items = normalize_page_items(JellyfinHomeRow::NextUp, raw);
        assert_eq!(items.len(), 2);
        let movie = &items[0];
        assert!(movie.has_thumb && movie.has_backdrop && movie.has_primary);
        assert_eq!(movie.thumb_source_id(), "movie-art");
        assert_eq!(movie.home_backdrop_source_id(), "movie-art");
        assert_eq!(movie.backdrop_source_id(), "movie-art");
        let episode = &items[1];
        assert!(!episode.has_thumb);
        assert!(!episode.has_backdrop);
        assert!(episode.has_primary);
        assert!(!episode.home_backdrop_available());
        assert!(!episode.details_backdrop_available());
        assert_eq!(episode.thumb_source_id(), "ep-art");
        assert_eq!(episode.home_backdrop_source_id(), "series-art");
        assert_eq!(episode.backdrop_source_id(), "series-art");
    }

    #[test]
    fn real_jellyfin_backdrop_and_parent_thumb_fields_drive_hints_and_owners() {
        let raw = vec![
            dto(serde_json::json!({
                "Id": "movie-top-backdrop",
                "Name": "Movie With Backdrop",
                "Type": "Movie",
                "BackdropImageTags": ["backdrop-hash"]
            })),
            dto(serde_json::json!({
                "Id": "ep-inherited",
                "Name": "Inherited Episode",
                "Type": "Episode",
                "SeriesName": "Parent Show",
                "SeriesId": "series-child",
                "ParentBackdropItemId": "series-parent",
                "ParentBackdropImageTags": ["parent-backdrop"],
                "ParentThumbItemId": "series-thumb-parent",
                "ParentThumbImageTag": "parent-thumb"
            })),
            dto(serde_json::json!({
                "Id": "ep-own-top-backdrop",
                "Name": "Own Backdrop Episode",
                "Type": "Episode",
                "SeriesName": "Own Show",
                "SeriesId": "series-own",
                "BackdropImageTags": ["own-backdrop"]
            })),
            dto(serde_json::json!({
                "Id": "ep-absent",
                "Name": "Absent Art Episode",
                "Type": "Episode",
                "SeriesName": "No Art Show",
                "SeriesId": "series-no-art",
                "ParentBackdropItemId": "series-no-art",
                "ParentThumbItemId": "series-no-art"
            })),
            dto(serde_json::json!({
                "Id": "ep-season-newest",
                "Name": "Season Newest",
                "Type": "Episode",
                "SeriesName": "Season Real",
                "SeriesId": "series-season-real",
                "SeasonId": "season-real-1",
                "ParentIndexNumber": 1,
                "IndexNumber": 1,
                "ParentBackdropItemId": "series-season-owner",
                "ParentBackdropImageTags": ["season-parent-backdrop"],
                "ImageTags": { "Primary": "poster", "Thumb": "own-thumb" }
            })),
        ];
        let items = normalize_page_items(JellyfinHomeRow::RecentlyAdded, raw);
        let by_id = |id: &str| {
            items
                .iter()
                .find(|item| item.id == id)
                .unwrap_or_else(|| panic!("missing item {id}"))
        };
        let movie = by_id("movie-top-backdrop");
        assert!(movie.has_backdrop);
        assert!(!movie.has_thumb && !movie.has_primary);
        assert!(!movie.missing_artwork);
        assert_eq!(movie.backdrop_id, None);
        assert_eq!(movie.backdrop_source_id(), "movie-top-backdrop");
        assert_eq!(movie.home_backdrop_source_id(), "movie-top-backdrop");
        assert_eq!(
            movie.card_backdrop_id.as_deref(),
            Some("movie-top-backdrop")
        );
        assert!(movie.details_backdrop_available());

        let inherited = by_id("ep-inherited");
        assert!(inherited.has_backdrop && inherited.has_thumb);
        assert!(!inherited.has_primary && !inherited.missing_artwork);
        assert_eq!(inherited.thumb_source_id(), "series-thumb-parent");
        assert_eq!(inherited.backdrop_source_id(), "series-parent");
        assert_eq!(inherited.home_backdrop_source_id(), "series-parent");
        assert_eq!(inherited.backdrop_id.as_deref(), Some("series-parent"));
        assert_eq!(inherited.card_backdrop_id.as_deref(), Some("series-parent"));
        assert!(inherited.details_backdrop_available());

        let own = by_id("ep-own-top-backdrop");
        assert!(own.has_backdrop && !own.has_primary && !own.has_thumb);
        assert_eq!(own.backdrop_source_id(), "ep-own-top-backdrop");
        assert_eq!(own.home_backdrop_source_id(), "ep-own-top-backdrop");
        assert_eq!(own.backdrop_id, None);

        let absent = by_id("ep-absent");
        assert!(!absent.has_backdrop && !absent.has_thumb && !absent.has_primary);
        assert!(absent.missing_artwork);
        assert!(!absent.home_backdrop_available());
        assert!(!absent.details_backdrop_available());
        assert_eq!(absent.card_backdrop_id, None);
        assert_eq!(absent.thumb_id, None);

        let season = by_id("season-real-1");
        assert_eq!(season.kind, ContentKind::Season);
        assert!(season.has_backdrop && season.has_thumb && season.has_primary);
        assert_eq!(season.thumb_source_id(), "ep-season-newest");
        assert_eq!(season.home_backdrop_source_id(), "series-season-owner");
        assert_eq!(season.backdrop_source_id(), "series-season-owner");
        assert_eq!(
            season.card_backdrop_id.as_deref(),
            Some("series-season-owner")
        );
        assert_eq!(
            season.reference,
            ContentRef::Jellyfin("ep-season-newest".into())
        );
    }

    #[test]
    fn season_cache_round_trip_persists_kind_backdrop_and_reference_id() {
        let mut season = ContentItem {
            id: "season-body-1".into(),
            provider: Provider::Jellyfin,
            kind: ContentKind::Season,
            title: "The Body Show".into(),
            subtitle: "S1".into(),
            metadata: "Drama".into(),
            description: String::new(),
            progress: None,
            missing_artwork: false,
            has_thumb: true,
            has_backdrop: true,
            has_primary: true,
            backdrop_id: Some("series-body".into()),
            thumb_id: Some("ep-newest".into()),
            card_backdrop_id: Some("series-body".into()),
            reference: ContentRef::Jellyfin("ep-newest".into()),
        };
        let rows = [None, None, Some(vec![season.clone()])];
        let cached = cached_items_from_rows(&rows, [false, false, true]);
        assert_eq!(cached.len(), 1);
        assert_eq!(cached[0].kind, "season");
        assert_eq!(cached[0].backdrop_id.as_deref(), Some("series-body"));
        assert_eq!(cached[0].thumb_id.as_deref(), Some("ep-newest"));
        assert_eq!(cached[0].card_backdrop_id.as_deref(), Some("series-body"));
        assert_eq!(cached[0].reference_id.as_deref(), Some("ep-newest"));
        let restored = rows_from_cached_items(&cached, [false, false, true]);
        assert_eq!(restored.len(), 1);
        let card = &restored[0].items[0];
        assert_eq!(card.id, "season-body-1");
        assert_eq!(card.kind, ContentKind::Season);
        assert!(card.has_thumb && card.has_backdrop && card.has_primary);
        assert_eq!(card.thumb_id.as_deref(), Some("ep-newest"));
        assert_eq!(card.card_backdrop_id.as_deref(), Some("series-body"));
        assert_eq!(card.reference, ContentRef::Jellyfin("ep-newest".into()));

        season.reference = ContentRef::Jellyfin("season-body-1".into());
        let legacy = CachedItem {
            id: "legacy-episode".into(),
            row: "recently_added".into(),
            kind: "episode".into(),
            title: "Legacy".into(),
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
            reference_id: None,
            updated_at: 1,
        };
        let restored = rows_from_cached_items(&[legacy], [false, false, true]);
        assert_eq!(
            restored[0].items[0].reference,
            ContentRef::Jellyfin("legacy-episode".into())
        );
    }

    #[test]
    fn episode_without_numbers_keeps_distinct_name_and_numbered_episode_is_compact() {
        let unnamed: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "ep-unnumbered",
            "Name": "Pilot",
            "Type": "Episode",
            "SeriesName": "Show",
            "RunTimeTicks": 15000000000_i64
        }))
        .unwrap();
        let unnamed = normalize_item(JellyfinHomeRow::NextUp, unnamed).unwrap();
        assert_eq!(unnamed.title, "Show · Pilot");
        assert_eq!(unnamed.subtitle, "25m");

        let numbered: BaseItemDto = serde_json::from_value(serde_json::json!({
            "Id": "ep-numbered",
            "Name": "Episode 8",
            "Type": "Episode",
            "SeriesName": "The Bear",
            "ParentIndexNumber": 2,
            "IndexNumber": 8,
            "RunTimeTicks": 15600000000_i64
        }))
        .unwrap();
        let numbered = normalize_item(JellyfinHomeRow::NextUp, numbered).unwrap();
        assert_eq!(numbered.title, "The Bear");
        assert_eq!(numbered.subtitle, "S2 E8 · 26m");
    }
}
