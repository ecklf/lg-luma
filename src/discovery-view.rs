//! Home content-row cards and peek drawing.
use super::*;
use crate::discovery::model::ContentItem;
use crate::i18n::Language;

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

#[expect(
    clippy::too_many_arguments,
    reason = "card artwork rendering combines item, layout and label flags"
)]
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
#[cfg(test)]
pub fn home_content_peek(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    rows: &[crate::discovery::home::ContentRowPreview],
    y: f32,
) -> bool {
    let views: Vec<_> = rows.iter().map(|row| row.view()).collect();
    home_content_peek_views(out, state, assets, &views, y)
}

pub fn home_content_peek_views(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    rows: &[crate::discovery::home::ContentRowView<'_>],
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
    let layouts = state.home_row_layout_views();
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
            home_card_view(out, state, assets, row, item, rect);
        }
    }
    shift_draws_y(out, start_draw, offset);
}

#[cfg(test)]
pub(super) fn home_card(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    row: &crate::discovery::home::ContentRowPreview,
    item: &ContentItem,
    rect: Rect,
) {
    home_card_view(out, state, assets, &row.view(), item, rect);
}

fn home_card_view(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    row: &crate::discovery::home::ContentRowView<'_>,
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
