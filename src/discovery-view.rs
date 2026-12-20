//! Native full-screen Unified Content Discovery mock UI.
use super::*;
use crate::discovery::{Scenario, model::ContentItem, playback::Handoff, providers};
use crate::i18n::Language;

const CARD_W: f32 = 320.;
const ART_H: f32 = 180.;
const CARD_GAP: f32 = 24.;
const ROW_GAP: f32 = 14.;

pub fn notice(out: &mut Scene, state: &State, assets: &Assets, notice: &str) {
    let start = out.draw.len();
    let notice = notice.trim_end_matches(['.', '。']);
    let (label, style) = assets.fit_line(notice, text(17., 550, -0.01), 700., 13.);
    let width = (assets.width(&label, style).ceil() + 44.).clamp(100., 740.);
    let height = style.size * style.line_height + 20.;
    let rect = Rect::new(960. - width / 2., 52., width, height);
    out.shadow(rect, height / 2., 18., 4., 0.12);
    out.draw
        .push(Draw::Glass(rect, height / 2., c(0x202020, 0.96)));
    out.border(rect, height / 2., 1., c(0xffffff, 0.18));
    out.text(
        label,
        Rect::new(rect.x + 22., rect.y + 10., width - 44., height - 20.),
        style,
        WHITE,
        true,
    );
    if !state.preferences.reduced_motion
        && let Some((_, opened)) = &state.notice
    {
        out.fade(start, (opened.elapsed().as_secs_f32() / 0.12).min(1.), 1.);
    }
}

pub fn render(out: &mut Scene, state: &State, assets: &Assets) {
    out.modal = Some(Rect::new(0., 0., 1920., 1080.));
    out.draw.push(Draw::RoundedGradient(
        Rect::new(0., 0., 1920., 1080.),
        0.,
        c(0x101827, 1.),
        c(0x070a11, 1.),
    ));
    let selected_item = state
        .discovery
        .selected_item
        .as_ref()
        .and_then(|id| providers::find_item(state.discovery.scenario, id));
    top_bar(out, state, assets, selected_item.is_none());
    match state.discovery.scenario {
        Scenario::Loading => {
            out.icon(
                assets,
                "refresh",
                Rect::new(936., 438., 48., 48.),
                c(0xffffff, 0.58),
            );
            out.text(
                "Loading content…",
                Rect::new(360., 508., 1200., 40.),
                text(28., 550, -0.02),
                WHITE,
                true,
            );
            out.text(
                "Mock loading state · providers are retrieving content locally",
                Rect::new(360., 552., 1200., 24.),
                text(15., 400, 0.),
                c(0xffffff, 0.55),
                true,
            );
        }
        Scenario::Empty => {
            out.icon(
                assets,
                "grid",
                Rect::new(938., 432., 44., 44.),
                c(0xffffff, 0.45),
            );
            out.text(
                "Nothing to discover yet",
                Rect::new(360., 500., 1200., 40.),
                text(28., 550, -0.02),
                WHITE,
                true,
            );
            out.text(
                "No mock provider returned content in this state.",
                Rect::new(360., 544., 1200., 24.),
                text(15., 400, 0.),
                c(0xffffff, 0.55),
                true,
            );
        }
        _ => render_rows(out, state, assets),
    }
    if let Some(item) = selected_item {
        out.controls.clear();
        render_details(out, state, assets, &item);
    } else {
        footer(out, state);
    }
}

fn top_bar(out: &mut Scene, state: &State, assets: &Assets, interactive: bool) {
    out.icon(
        assets,
        "sparkles",
        Rect::new(84., 52., 32., 32.),
        c(0xf4f7ff, 1.),
    );
    out.text(
        "Discover",
        Rect::new(130., 40., 420., 48.),
        text(34., 600, -0.025),
        WHITE,
        false,
    );
    out.text(
        "Mock content · Local prototype data",
        Rect::new(132., 84., 600., 22.),
        text(14., 500, 0.),
        c(0xffffff, 0.58),
        false,
    );
    let mut right = 1836.;
    let back = Rect::new(right - 150., 48., 150., 48.);
    right -= 174.;
    button(
        out,
        state,
        assets,
        interactive.then_some(Target::DiscoverBack),
        back,
        "Back",
        "left",
    );
    if matches!(
        state.discovery.scenario,
        Scenario::Empty | Scenario::ProviderError
    ) {
        let retry = Rect::new(right - 150., 48., 150., 48.);
        right -= 174.;
        button(
            out,
            state,
            assets,
            interactive.then_some(Target::DiscoverRetry),
            retry,
            "Retry",
            "refresh",
        );
    }
    let badge = Rect::new(right - 168., 54., 168., 36.);
    out.shape(badge, 18., c(0xffffff, 0.08));
    out.border(badge, 18., 1., c(0xffffff, 0.14));
    out.text(
        "MOCK DEMO",
        Rect::new(badge.x, badge.y + 10., badge.w, 18.),
        text(12.5, 650, 0.10),
        c(0xffffff, 0.72),
        true,
    );
}

fn button(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    target: Option<Target>,
    rect: Rect,
    label: &str,
    icon: &str,
) {
    let focused = target.as_ref() == Some(&state.focus);
    out.pill(rect, focused, false);
    let fg = if focused { c(0x20242b, 1.) } else { WHITE };
    out.icon(
        assets,
        icon,
        Rect::new(rect.x + 18., rect.y + 15., 18., 18.),
        fg,
    );
    out.text(
        label,
        Rect::new(rect.x + 46., rect.y + 12., rect.w - 56., 24.),
        text(17., 550, 0.),
        fg,
        false,
    );
    if let Some(target) = target {
        out.control(target, rect, false);
    }
}

fn render_rows(out: &mut Scene, state: &State, assets: &Assets) {
    let mut y = 132.;
    for row in providers::catalog(state.discovery.scenario) {
        let provider = row.provider;
        let (top, _) = provider.colors();
        out.icon(
            assets,
            provider.icon(),
            Rect::new(84., y + 2., 24., 24.),
            top,
        );
        out.text(
            provider.title(),
            Rect::new(120., y, 320., 28.),
            text(22., 600, -0.01),
            WHITE,
            false,
        );
        let status = match &row.state {
            providers::RowState::Ready(items) => format!("{} items", items.len()),
            providers::RowState::Loading => "Loading".into(),
            providers::RowState::Empty => "No items".into(),
            providers::RowState::Error(_) => "Provider error".into(),
        };
        out.text(
            &status,
            Rect::new(360., y + 5., 260., 20.),
            text(13.5, 500, 0.02),
            c(0xffffff, 0.50),
            false,
        );
        y += 34.;
        let row_height = match &row.state {
            providers::RowState::Ready(_) => ART_H + 62.,
            providers::RowState::Error(_) => 92.,
            providers::RowState::Loading | providers::RowState::Empty => 86.,
        };
        match &row.state {
            providers::RowState::Ready(items) => {
                let start = state.discovery.row_starts[provider.index()]
                    .min(items.len().saturating_sub(crate::discovery::VISIBLE_CARDS));
                for (column, item) in items
                    .iter()
                    .enumerate()
                    .skip(start)
                    .take(crate::discovery::VISIBLE_CARDS)
                {
                    let visible_index = column - start;
                    card(
                        out,
                        state,
                        assets,
                        item,
                        Rect::new(
                            84. + visible_index as f32 * (CARD_W + CARD_GAP),
                            y,
                            CARD_W,
                            ART_H,
                        ),
                    );
                }
            }
            providers::RowState::Loading => {
                out.text(
                    "Loading…",
                    Rect::new(84., y + 58., 500., 26.),
                    text(17., 400, 0.),
                    c(0xffffff, 0.55),
                    false,
                );
            }
            providers::RowState::Empty => {
                out.text(
                    "No items returned by this provider.",
                    Rect::new(84., y + 58., 600., 26.),
                    text(17., 400, 0.),
                    c(0xffffff, 0.50),
                    false,
                );
            }
            providers::RowState::Error(message) => {
                let rect = Rect::new(84., y, 820., 92.);
                out.shape(rect, 18., c(0xad7c3e, 0.13));
                out.border(rect, 18., 1., c(0xedc596, 0.30));
                out.icon(
                    assets,
                    "alert",
                    Rect::new(rect.x + 22., rect.y + 30., 28., 28.),
                    c(0xf3ddbd, 1.),
                );
                out.text(
                    "Provider unavailable",
                    Rect::new(rect.x + 68., rect.y + 20., 700., 26.),
                    text(18., 550, 0.),
                    c(0xf3ddbd, 1.),
                    false,
                );
                out.text(
                    message,
                    Rect::new(rect.x + 68., rect.y + 48., 720., 22.),
                    text(14., 400, 0.),
                    c(0xf3ddbd, 0.78),
                    false,
                );
            }
        }
        y += row_height + ROW_GAP;
    }
}

fn card(out: &mut Scene, state: &State, assets: &Assets, item: &ContentItem, rect: Rect) {
    let target = Target::DiscoverItem(item.id.clone());
    let focused = state.focus == target;
    let art = rect;
    out.shadow(art, 18., 24., 8., 0.22);
    paint_artwork(
        out,
        assets,
        item,
        art,
        state.preferences.language,
        true,
        true,
        18.,
        true,
        true,
    );
    if focused {
        out.ring(art, 18.);
    }
    let (title, title_style) = assets.fit_line(&item.title, text(16.5, 600, -0.01), rect.w, 12.);
    out.text(
        title,
        Rect::new(rect.x, rect.y + ART_H + 9., rect.w, 22.),
        title_style,
        WHITE,
        false,
    );
    let (subtitle, subtitle_style) =
        assets.fit_line(&item.subtitle, text(12.5, 500, 0.), rect.w, 10.);
    out.text(
        subtitle,
        Rect::new(rect.x, rect.y + ART_H + 31., rect.w, 18.),
        subtitle_style,
        c(0xffffff, 0.64),
        false,
    );
    let (metadata, metadata_style) =
        assets.fit_line(&item.metadata, text(11.5, 400, 0.), rect.w, 9.5);
    out.text(
        metadata,
        Rect::new(rect.x, rect.y + ART_H + 49., rect.w, 17.),
        metadata_style,
        c(0xffffff, 0.46),
        false,
    );
    out.control(target, art, false);
}

fn artwork_hash(item: &ContentItem) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in item
        .id
        .bytes()
        .chain(item.title.bytes())
        .chain(item.kind.title().bytes())
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn hsl(hue: f32, saturation: f32, lightness: f32) -> Color {
    let hue = hue.rem_euclid(360.) / 60.;
    let chroma = (1. - (2. * lightness - 1.).abs()) * saturation;
    let x = chroma * (1. - (hue % 2. - 1.).abs());
    let (r, g, b) = match hue as u32 {
        0 => (chroma, x, 0.),
        1 => (x, chroma, 0.),
        2 => (0., chroma, x),
        3 => (0., x, chroma),
        4 => (x, 0., chroma),
        _ => (chroma, 0., x),
    };
    let m = lightness - chroma / 2.;
    [r + m, g + m, b + m, 1.]
}

fn artwork_palette(item: &ContentItem) -> (Color, Color, Color) {
    let hash = artwork_hash(item);
    let hue = (hash % 360) as f32;
    let top = hsl(hue, 0.54, 0.48);
    let bottom = hsl((hue + 26.) % 360., 0.50, 0.19);
    let accent = hsl((hue + 155.) % 360., 0.62, 0.72);
    (top, bottom, accent)
}

fn kind_icon(kind: crate::discovery::model::ContentKind) -> &'static str {
    use crate::discovery::model::ContentKind;
    match kind {
        ContentKind::Movie => "tv",
        ContentKind::Episode => "right",
        ContentKind::Season => "panels-top-left",
        ContentKind::Photo | ContentKind::Album => "grid",
        ContentKind::Video => "globe",
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_artwork(
    out: &mut Scene,
    assets: &Assets,
    item: &ContentItem,
    rect: Rect,
    language: Language,
    labels: bool,
    show_progress: bool,
    radius: f32,
    show_title: bool,
    show_badge: bool,
) {
    let has_progress = show_progress && item.progress.is_some();
    if item.missing_artwork {
        // Deliberate local placeholder: no missing image path is ever referenced.
        out.draw.push(Draw::RoundedGradient(
            rect,
            radius,
            c(0x1e2736, 1.),
            c(0x0e131c, 1.),
        ));
        out.border(rect, radius, 1.5, c(0xffffff, 0.18));
        out.border(
            rect.inset(12.),
            (radius - 7.).max(2.),
            1.,
            c(0xffffff, 0.10),
        );
        out.shape(
            Rect::new(rect.x + 16., rect.y + 16., 44., 44.),
            12.,
            c(0xffffff, 0.07),
        );
        if show_badge {
            out.icon(
                assets,
                kind_icon(item.kind),
                Rect::new(rect.x + 25., rect.y + 25., 26., 26.),
                c(0xffffff, 0.46),
            );
            out.icon(
                assets,
                "alert",
                Rect::new(
                    rect.x + rect.w / 2. - 17.,
                    rect.y + rect.h / 2. - 38.,
                    34.,
                    34.,
                ),
                c(0xffffff, 0.46),
            );
        }
        if show_title {
            out.text(
                language.t("artworkUnavailable"),
                Rect::new(rect.x + 16., rect.y + rect.h / 2. + 4., rect.w - 32., 22.),
                text(13., 500, 0.),
                c(0xffffff, 0.64),
                true,
            );
        }
    } else {
        let (top, bottom, accent) = artwork_palette(item);
        let hash = artwork_hash(item);
        out.draw
            .push(Draw::RoundedGradient(rect, radius, top, bottom));
        let w = rect.w;
        let h = rect.h;
        match (hash >> 9) % 4 {
            0 => {
                out.shape(
                    Rect::new(rect.x + 1., rect.y + h * 0.55, w - 2., h * 0.45 - 1.),
                    17.,
                    [accent[0], accent[1], accent[2], 0.18],
                );
                out.shape(
                    Rect::new(rect.x + 2., rect.y + h * 0.78, w - 4., h * 0.22 - 2.),
                    15.,
                    c(0x000000, 0.22),
                );
                out.shape(
                    Rect::new(rect.x + w * 0.68, rect.y + 18., w * 0.16, h - 36.),
                    10.,
                    c(0xffffff, 0.07),
                );
            }
            1 => {
                let split = rect.x + w * 0.56;
                out.shape(
                    Rect::new(split, rect.y + 2., rect.x + w - split - 2., h - 4.),
                    16.,
                    [accent[0], accent[1], accent[2], 0.16],
                );
                out.shape(
                    Rect::new(split - w * 0.08, rect.y + h * 0.18, w * 0.16, h * 0.64),
                    10.,
                    c(0x000000, 0.16),
                );
            }
            2 => {
                let column_w = (w - 36.) / 4.;
                for (index, height) in [0.58, 0.78, 0.48, 0.68].into_iter().enumerate() {
                    out.shape(
                        Rect::new(
                            rect.x + 18. + index as f32 * column_w,
                            rect.y + h * (1. - height) * 0.56,
                            column_w - 10.,
                            h * height * 0.84,
                        ),
                        8.,
                        [
                            accent[0],
                            accent[1],
                            accent[2],
                            0.12 + (index % 2) as f32 * 0.05,
                        ],
                    );
                }
            }
            _ => {
                out.shape(
                    Rect::new(rect.x + w * 0.44, rect.y + 14., w * 0.48, h * 0.52),
                    14.,
                    [accent[0], accent[1], accent[2], 0.17],
                );
                out.shape(
                    Rect::new(rect.x + w * 0.34, rect.y + h * 0.56, w * 0.48, h * 0.30),
                    12.,
                    c(0x000000, 0.20),
                );
            }
        }
        if show_title {
            let (title_text, title_style) = assets.fit_line(
                &item.title,
                text(if labels { 30. } else { 26. }, 650, -0.03),
                w - 96.,
                16.,
            );
            out.text(
                &title_text,
                Rect::new(rect.x + 18., rect.y + h * 0.34, w - 86., 34.),
                title_style,
                c(0xffffff, 0.90),
                false,
            );
        }
        if show_badge {
            let badge = Rect::new(rect.x + w - 52., rect.y + 14., 36., 36.);
            out.shape(badge, 10., c(0x000000, 0.26));
            out.icon(
                assets,
                kind_icon(item.kind),
                Rect::new(badge.x + 8., badge.y + 8., 20., 20.),
                c(0xffffff, 0.82),
            );
        }
    }
    if labels {
        out.text(
            item.provider.title(),
            Rect::new(rect.x + 16., rect.y + 14., 180., 18.),
            text(11.5, 650, 0.08),
            c(0xffffff, 0.86),
            false,
        );
        let kind_y = if has_progress {
            rect.y + rect.h - 38.
        } else {
            rect.y + rect.h - 30.
        };
        out.text(
            item.kind.title(),
            Rect::new(rect.x + 16., kind_y, 160., 18.),
            text(11.5, 650, 0.08),
            c(0xffffff, 0.78),
            false,
        );
    }
    if has_progress && let Some(progress) = item.progress {
        let progress = progress.clamp(0., 1.);
        let percent = language.format(
            "jellyfinWatchedPercent",
            &[("percent", &((progress * 100.).round() as u32).to_string())],
        );
        let bar = Rect::new(rect.x + 16., rect.y + rect.h - 14., rect.w - 32., 6.);
        out.shape(bar, 3., c(0x000000, 0.42));
        out.shape(
            Rect::new(bar.x, bar.y, (bar.w * progress).max(4.).min(bar.w), bar.h),
            3.,
            c(0xffffff, 0.94),
        );
        out.text(
            &percent,
            Rect::new(rect.x + rect.w - 170., rect.y + rect.h - 38., 154., 18.),
            text(11.5, 600, 0.).right(),
            c(0xffffff, 0.9),
            false,
        );
    }
}

fn shift_draws_y(out: &mut Scene, from: usize, dy: f32) {
    if dy == 0. {
        return;
    }
    for draw in &mut out.draw[from..] {
        let rect = match draw {
            Draw::Glass(rect, ..)
            | Draw::Shape(rect, ..)
            | Draw::RoundedGradient(rect, ..)
            | Draw::Shadow(rect, ..)
            | Draw::Text(_, rect, ..)
            | Draw::Image(_, rect, ..)
            | Draw::TintedImage(_, rect, ..)
            | Draw::AppImage(_, rect, ..) => Some(rect),
            _ => None,
        };
        if let Some(rect) = rect {
            rect.y += dy;
        }
    }
}

/// Art-only tvOS Home peek for the first enabled non-empty row (skipping
/// empty/error-only slots with no cards). Only cards with a cached home-art
/// path are drawn; if that row has no cached paths it returns false so the
/// caller falls back to the app-grid peek and never searches later non-empty
/// rows. Decode-pending paths show a quiet base until the image is ready.
pub fn home_content_peek(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    rows: &[crate::discovery::home::ContentRowPreview],
    y: f32,
) -> bool {
    let Some(row) = rows.iter().find(|row| !row.items.is_empty()) else {
        return false;
    };
    let geometry = row.geometry;
    let mut drew = false;
    for (column, item) in row
        .items
        .iter()
        .take(geometry.visible_cards + 1)
        .enumerate()
    {
        let Some(path) = state.content_item_home_art_path(item) else {
            continue;
        };
        let rect = Rect::new(
            84. + column as f32 * (geometry.card_width + geometry.card_gap),
            y,
            geometry.card_width,
            geometry.art_height,
        );
        paint_artwork(
            out,
            assets,
            item,
            rect,
            state.preferences.language,
            false,
            false,
            geometry.radius,
            false,
            false,
        );
        out.image(path.to_owned(), rect, geometry.radius, true);
        drew = true;
    }
    drew
}

/// Ordered provider-neutral content rows at the top of the Apps drawer. Row
/// geometry, titles, errors and items all come from the same descriptors as
/// the Home peek; pointer-stable anchors remain keyed by row index.
pub fn home_rows(out: &mut Scene, state: &State, assets: &Assets, offset: f32) {
    let language = state.preferences.language;
    let s = state.scroll;
    let start_draw = out.draw.len();
    let layouts = state.home_row_layouts();
    for (row_position, layout) in layouts.iter().enumerate() {
        let row = &layout.row;
        let geometry = row.geometry;
        let header_y = layout.header_y - s;
        let cards_y = layout.cards_y - s;
        let icon_color = c(0xd8d4ff, 1.);
        out.icon(
            assets,
            row.provider.icon(),
            Rect::new(84., header_y + 8., 26., 26.),
            icon_color,
        );
        let title = row.title_key.map_or(row.title, |key| language.t(key));
        let first_for_provider =
            row_position == 0 || layouts[row_position - 1].row.provider != row.provider;
        let label = if first_for_provider {
            format!("{} · {title}", row.provider.title())
        } else {
            title.to_owned()
        };
        out.text(
            label,
            Rect::new(122., header_y, 700., 34.),
            text(28., 600, -0.02),
            WHITE,
            false,
        );
        if row.items.is_empty() {
            let error = row.error.unwrap_or("contentRowError");
            let kind_index = row.row_index;
            let focused = state.focus == Target::HomeRowRetry(kind_index);
            let panel = Rect::new(84., cards_y, 820., crate::state::HOME_FEED_ERROR_HEIGHT);
            out.shape(panel, 18., c(0xad7c3e, 0.12));
            out.border(panel, 18., 1., c(0xedc596, 0.28));
            out.icon(
                assets,
                "alert",
                Rect::new(panel.x + 24., panel.y + 38., 32., 32.),
                c(0xf3ddbd, 1.),
            );
            out.text(
                language.t(error),
                Rect::new(panel.x + 76., panel.y + 26., 520., 28.),
                text(20., 550, 0.),
                c(0xf3ddbd, 1.),
                false,
            );
            let button = Rect::new(panel.x + panel.w - 150., panel.y + 32., 120., 44.);
            out.pill(button, focused, false);
            if focused {
                out.border(button.inset(-4.), 26., 2.5, c(0xf0f0f0, 0.95));
            } else {
                out.border(button, 22., 1., c(0xffffff, 0.20));
            }
            out.text(
                language.t("retry"),
                Rect::new(button.x, button.y + 10., button.w, 24.),
                text(16.5, 550, 0.),
                if focused { c(0x171c20, 1.) } else { WHITE },
                true,
            );
            out.control(Target::HomeRowRetry(kind_index), panel, true);
            continue;
        }
        let max_start = row.items.len().saturating_sub(geometry.visible_cards);
        let start = state.home_row_start(row.row_index).min(max_start);
        for (column, item) in row
            .items
            .iter()
            .enumerate()
            .skip(start)
            .take(geometry.visible_cards + 1)
        {
            let rect = Rect::new(
                84. + (column - start) as f32 * (geometry.card_width + geometry.card_gap),
                cards_y,
                geometry.card_width,
                geometry.art_height,
            );
            home_card(out, state, assets, row, item, rect);
        }
    }
    shift_draws_y(out, start_draw, offset);
}

pub(super) fn home_card(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    row: &crate::discovery::home::ContentRowPreview,
    item: &ContentItem,
    rect: Rect,
) {
    let geometry = row.geometry;
    let target = Target::HomeRowItem(row.row_index, item.id.clone());
    let focused = state.focus == target;
    let viewport = state.apps_viewport();
    let partial = rect.x + rect.w > viewport.x + viewport.w;
    let art = rect;
    out.shadow(art, geometry.radius, 16., 4., 0.10);
    // Keep a deterministic per-item placeholder under real art so a pending/
    // failed texture never exposes a dark slab or unrelated backdrop. Ready-art
    // cards use the quiet palette/shapes base (no duplicate title or badge);
    // genuinely missing paths keep the full explicit placeholder treatment.
    let path = state.content_item_home_art_path(item);
    let explicit_placeholder = path.is_none();
    paint_artwork(
        out,
        assets,
        item,
        art,
        state.preferences.language,
        false,
        false,
        geometry.radius,
        explicit_placeholder,
        explicit_placeholder,
    );
    if let Some(path) = path {
        out.image(path.to_owned(), art, geometry.radius, true);
    }
    if focused && !partial {
        out.ring(art, geometry.radius);
    }
    let art_bottom = rect.y + geometry.art_height;
    let progress = (row.kind == Some(crate::discovery::home::JellyfinHomeRow::ContinueWatching))
        .then_some(item.progress)
        .flatten()
        .map(|progress| progress.clamp(0., 1.));
    let percent = (focused && !partial)
        .then_some(progress)
        .flatten()
        .map(|progress| {
            (
                state.preferences.language.format(
                    "jellyfinWatchedPercent",
                    &[("percent", &((progress * 100.).round() as u32).to_string())],
                ),
                text(14.5, 550, 0.),
            )
        });
    if !partial {
        if let Some(progress) = progress {
            let bar = Rect::new(rect.x, art_bottom + 10., rect.w, 6.);
            out.shape(bar, 3., c(0xffffff, 0.18));
            out.shape(
                Rect::new(bar.x, bar.y, (bar.w * progress).max(6.).min(bar.w), bar.h),
                3.,
                c(0xffffff, 0.92),
            );
        }
        let title_top = art_bottom + if progress.is_some() { 22. } else { 12. };
        let (title, title_style) = assets.fit_line(&item.title, text(20., 600, -0.01), rect.w, 14.);
        out.text(
            title,
            Rect::new(rect.x, title_top, rect.w, 24.),
            title_style,
            WHITE,
            false,
        );
        let subtitle_top = title_top + 25.;
        let percent_width = percent.as_ref().map_or(0., |(label, style)| {
            (assets.width(label, *style) + 12.).ceil()
        });
        let subtitle_width = (rect.w - percent_width).max(80.);
        let (subtitle, subtitle_style) =
            assets.fit_line(&item.subtitle, text(15., 500, 0.), subtitle_width, 11.5);
        out.text(
            subtitle,
            Rect::new(rect.x, subtitle_top, subtitle_width, 18.),
            subtitle_style,
            c(0xffffff, 0.78),
            false,
        );
        if let Some((label, style)) = &percent {
            let width = assets.width(label, *style).ceil().max(1.);
            out.text(
                label,
                Rect::new(rect.x + rect.w - width, subtitle_top, width, 18.),
                style.right(),
                c(0xffffff, 0.88),
                false,
            );
        }
    }
    out.control(
        target,
        Rect::new(
            rect.x,
            rect.y,
            rect.w,
            if partial {
                geometry.art_height
            } else {
                geometry.art_height + geometry.meta_height
            },
        ),
        true,
    );
}

fn render_details(out: &mut Scene, state: &State, assets: &Assets, item: &ContentItem) {
    let language = state.preferences.language;
    let choices = state.discovery_choices(item);
    let content_height = if choices.is_empty() {
        128.
    } else {
        choices.len() as f32 * 88. - 12.
    };
    let panel_height = (310. + 36. + content_height + 64.).max(520.);
    out.shape(Rect::new(0., 0., 1920., 1080.), 0., c(0x03060b, 0.72));
    let panel = Rect::new(260., 132., 1400., panel_height);
    // Backdrop clicks outside the panel close details via the normal Back path.
    out.modal = Some(panel);
    out.shadow(panel, 28., 60., 24., 0.38);
    out.modal_surface(panel, 28.);
    out.border(panel, 28., 1., c(0xffffff, 0.10));

    let art = Rect::new(panel.x + 44., panel.y + 48., 360., 202.5);
    paint_artwork(
        out, assets, item, art, language, true, true, 18., true, true,
    );
    let info_x = art.x + art.w + 40.;
    let info_w = panel.x + panel.w - 44. - info_x;
    out.text(
        item.provider.title().to_uppercase(),
        Rect::new(info_x, panel.y + 44., info_w, 20.),
        text(13., 650, 0.08),
        c(0xffffff, 0.62),
        false,
    );
    let (title, title_style) = assets.fit_line(&item.title, text(34., 600, -0.025), info_w, 24.);
    out.text(
        title,
        Rect::new(info_x, panel.y + 74., info_w, 46.),
        title_style,
        WHITE,
        false,
    );
    let (subtitle, subtitle_style) =
        assets.fit_line(&item.subtitle, text(17., 500, 0.), info_w, 14.);
    out.text(
        subtitle,
        Rect::new(info_x, panel.y + 124., info_w, 24.),
        subtitle_style,
        c(0xffffff, 0.70),
        false,
    );
    let (metadata, metadata_style) =
        assets.fit_line(&item.metadata, text(14., 400, 0.), info_w, 12.);
    out.text(
        metadata,
        Rect::new(info_x, panel.y + 150., info_w, 20.),
        metadata_style,
        c(0xffffff, 0.50),
        false,
    );
    let (description, description_style) =
        assets.fit_line(&item.description, text(14.5, 400, 0.), info_w, 12.);
    out.text(
        description,
        Rect::new(info_x, panel.y + 180., info_w, 22.),
        description_style,
        c(0xffffff, 0.68),
        false,
    );
    if let Some(progress) = item.progress {
        let progress = progress.clamp(0., 1.);
        let bar = Rect::new(info_x, panel.y + 222., info_w, 8.);
        out.shape(bar, 4., c(0xffffff, 0.16));
        out.shape(
            Rect::new(bar.x, bar.y, (bar.w * progress).max(4.).min(bar.w), bar.h),
            4.,
            c(0xffffff, 0.90),
        );
        out.text(
            format!(
                "{}% watched",
                (progress.clamp(0., 1.) * 100.).round() as u32
            ),
            Rect::new(info_x, panel.y + 238., info_w, 18.),
            text(12.5, 500, 0.),
            c(0xffffff, 0.58),
            false,
        );
    }

    let close = Rect::new(panel.x + panel.w - 144., panel.y + 28., 100., 42.);
    let close_focused = state.focus == Target::DiscoverClose;
    out.glass(close, 21.);
    if close_focused {
        out.border(close.inset(-4.), 25., 2.5, c(0xf0f0f0, 0.95));
    }
    out.border(
        close,
        21.,
        1.5,
        if close_focused {
            c(0xffffff, 0.92)
        } else {
            c(0xffffff, 0.14)
        },
    );
    out.text(
        "Close",
        Rect::new(close.x, close.y + 11., close.w, 20.),
        text(15., 550, 0.),
        WHITE,
        true,
    );
    out.control(Target::DiscoverClose, close, false);

    let section_y = panel.y + 310.;
    out.text(
        "OPEN WITH",
        Rect::new(panel.x + 44., section_y, 300., 22.),
        text(13., 650, 0.09),
        c(0xffffff, 0.58),
        false,
    );
    let has_preferred = choices.iter().any(|app| app.preferred);
    let mut y = section_y + 36.;
    if choices.is_empty() {
        let rect = Rect::new(panel.x + 44., y, panel.w - 88., 128.);
        out.shape(rect, 18., c(0xad7c3e, 0.12));
        out.border(rect, 18., 1., c(0xedc596, 0.28));
        out.icon(
            assets,
            "alert",
            Rect::new(rect.x + 24., rect.y + 46., 32., 32.),
            c(0xf3ddbd, 1.),
        );
        out.text(
            "No compatible app installed",
            Rect::new(rect.x + 76., rect.y + 30., 900., 28.),
            text(21., 550, 0.),
            c(0xf3ddbd, 1.),
            false,
        );
        out.text(
            "Install a playback app that supports this item, or choose another item.",
            Rect::new(rect.x + 76., rect.y + 65., 1000., 22.),
            text(14.5, 400, 0.),
            c(0xf3ddbd, 0.74),
            false,
        );
    } else {
        for (index, app) in choices.iter().enumerate() {
            let target = Target::DiscoverApp(app.app_id.clone());
            let focused = state.focus == target;
            let row = Rect::new(panel.x + 44., y, panel.w - 88., 76.);
            out.shape(
                row,
                18.,
                if focused {
                    c(0xffffff, 0.14)
                } else {
                    c(0xffffff, 0.055)
                },
            );
            if focused {
                out.border(row.inset(-4.), 22., 2.5, c(0xf0f0f0, 0.95));
            }
            out.border(
                row,
                18.,
                if focused { 1.5 } else { 1. },
                c(0xffffff, if focused { 0.62 } else { 0.08 }),
            );
            out.icon(
                assets,
                &app.icon,
                Rect::new(row.x + 22., row.y + 22., 32., 32.),
                WHITE,
            );
            out.text(
                &app.app_name,
                Rect::new(row.x + 72., row.y + 15., 420., 26.),
                text(20., 550, 0.),
                WHITE,
                false,
            );
            out.text(
                language.t(match app.handoff {
                    Handoff::Item => "jellyfinOpensItem",
                    Handoff::AppOnly => "jellyfinOpensAppOnlyNoHandoff",
                }),
                Rect::new(row.x + 72., row.y + 43., 480., 20.),
                text(13.5, 400, 0.),
                c(0xffffff, 0.56),
                false,
            );
            let right = row.x + row.w - 20.;
            let _ = draw_capability_chip(
                out,
                assets,
                language,
                app.handoff,
                right,
                row.y + 10.,
                false,
            );
            if app.preferred {
                let _ = draw_preferred_badge(out, assets, language, right, row.y + 43., false);
            } else if index == 0 && !has_preferred {
                let default = Rect::new(right - 96., row.y + 43., 96., 22.);
                out.shape(default, 11., c(0xffffff, 0.10));
                out.border(default, 11., 1., c(0xffffff, 0.14));
                out.text(
                    "Default",
                    Rect::new(default.x, default.y + 3., default.w, 16.),
                    text(11.5, 600, 0.01),
                    WHITE,
                    true,
                );
            }
            out.control(target, row, false);
            y += 88.;
        }
    }
    let hint = if choices.is_empty() || state.focus == Target::DiscoverClose {
        "OK Close · Back Return"
    } else {
        "Up / Down Select app · OK Launch (mock) · Back Return"
    };
    out.text(
        hint,
        Rect::new(panel.x + 44., panel.y + panel.h - 44., panel.w - 88., 22.),
        text(13.5, 400, 0.),
        c(0xffffff, 0.46),
        false,
    );
}

fn footer(out: &mut Scene, state: &State) {
    let hint = match state.discovery.scenario {
        Scenario::Loading => "Back Close · Mock launches are recorded, not sent",
        Scenario::Empty => {
            "OK Retry · D-pad Navigate · Back Close · Mock launches are recorded, not sent"
        }
        Scenario::ProviderError => {
            "D-pad Navigate · OK Details / Retry · Back Close · Mock launches are recorded, not sent"
        }
        _ => "D-pad Navigate · OK Details · Back Close · Mock launches are recorded, not sent",
    };
    out.text(
        hint,
        Rect::new(84., 1018., 1752., 22.),
        text(13.5, 400, 0.02),
        c(0xffffff, 0.46),
        false,
    );
}
