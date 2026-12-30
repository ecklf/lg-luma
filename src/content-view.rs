use super::{
    Assets, Scene, WHITE, c, capability_chip_width, draw_capability_chip, draw_preferred_badge,
    preferred_badge_width, text,
};
use crate::discovery::model::Provider;
use crate::discovery::playback::Handoff;
use crate::state::{Rect, State, Target};

/// Full-screen Jellyfin item details: backdrop art, metadata and app chooser.
pub fn render(out: &mut Scene, state: &State, assets: &Assets) {
    let Some(item) = state.content_detail_item() else {
        return;
    };
    let language = state.preferences.language;
    let choices = state.content_detail_choices();

    out.shape(Rect::new(0., 0., 1920., 1080.), 0., c(0x070a10, 1.));
    let backdrop = state.content_item_backdrop_path(item);
    let has_art = backdrop.is_some() || state.content_primary_path(&item.id).is_some();
    if let Some(path) = backdrop {
        out.image(path.to_owned(), Rect::new(0., 0., 1920., 1080.), 0., false);
    } else if let Some(path) = state.content_primary_path(&item.id) {
        out.shape(Rect::new(0., 0., 1920., 1080.), 0., c(0x111823, 1.));
        out.image(path.to_owned(), Rect::new(0., 0., 1920., 1080.), 0., true);
    } else {
        let (accent, _) = Provider::Jellyfin.colors();
        out.draw.push(crate::renderer::Draw::RoundedGradient(
            Rect::new(0., 0., 1920., 1080.),
            0.,
            c(0x162431, 1.),
            c(0x070b11, 1.),
        ));
        out.icon(
            assets,
            "tv",
            Rect::new(860., 310., 200., 200.),
            [accent[0], accent[1], accent[2], 0.22],
        );
    }
    // Keep controls readable over bright backdrops without hiding the art or
    // replacing the removed half-screen seam with another hard edge.
    out.draw.push(crate::renderer::Draw::RoundedGradient(
        Rect::new(0., 0., 1920., 1080.),
        0.,
        c(0x04070c, 0.18),
        c(0x04070c, 0.94),
    ));
    // Smooth full-width top chrome and lower-third reading shades.
    out.draw.push(crate::renderer::Draw::RoundedGradient(
        Rect::new(0., 0., 1920., 200.),
        0.,
        c(0x04070c, 0.68),
        c(0x04070c, 0.0),
    ));
    out.draw.push(crate::renderer::Draw::RoundedGradient(
        Rect::new(0., 380., 1920., 700.),
        0.,
        c(0x04070c, 0.0),
        c(0x04070c, 0.74),
    ));

    let provider = item.provider.title();
    out.icon(assets, "tv", Rect::new(84., 70., 26., 26.), c(0xd8d4ff, 1.));
    out.text(
        provider,
        Rect::new(122., 67., 700., 30.),
        text(15.5, 650, 0.09),
        c(0xffffff, 0.86),
        false,
    );

    let info_w = 1080.;
    let (title, title_style) = assets.fit_line(&item.title, text(54., 650, -0.03), info_w, 34.);
    out.text(
        title,
        Rect::new(84., 566., info_w, 70.),
        title_style,
        WHITE,
        false,
    );
    let (subtitle, subtitle_style) =
        assets.fit_line(&item.subtitle, text(21., 500, 0.), info_w, 16.);
    out.text(
        subtitle,
        Rect::new(84., 640., info_w, 30.),
        subtitle_style,
        c(0xffffff, 0.78),
        false,
    );
    let (metadata, metadata_style) =
        assets.fit_line(&item.metadata, text(17.5, 450, 0.), info_w, 12.5);
    out.text(
        metadata,
        Rect::new(84., 677., info_w, 26.),
        metadata_style,
        c(0xffffff, 0.64),
        false,
    );
    let (description, description_style) =
        assets.fit_line(&item.description, text(18.5, 400, 0.), info_w, 14.);
    out.text(
        description,
        Rect::new(84., 710., info_w, 32.),
        description_style,
        c(0xffffff, 0.78),
        false,
    );
    if let Some(progress) = item.progress {
        let progress = progress.clamp(0., 1.);
        let bar = Rect::new(84., 766., info_w, 8.);
        out.shape(bar, 4., c(0xffffff, 0.18));
        out.shape(
            Rect::new(bar.x, bar.y, (bar.w * progress).max(4.).min(bar.w), bar.h),
            4.,
            c(0xffffff, 0.94),
        );
        let percent = language.format(
            "jellyfinWatchedPercent",
            &[("percent", &((progress * 100.).round() as u32).to_string())],
        );
        out.text(
            percent,
            Rect::new(84., 786., 400., 26.),
            text(16., 550, 0.),
            c(0xffffff, 0.86),
            false,
        );
    }

    if choices.is_empty() {
        let panel = Rect::new(1240., 212., 596., 210.);
        out.modal = Some(panel);
        neutral_panel(out, panel);
        out.icon(
            assets,
            "alert",
            Rect::new(panel.x + 28., panel.y + 28., 32., 32.),
            c(0xf3ddbd, 1.),
        );
        out.text(
            language.t("jellyfinNoCompatibleApp"),
            Rect::new(panel.x + 74., panel.y + 24., panel.w - 100., 28.),
            text(21.5, 600, -0.01),
            WHITE,
            false,
        );
        out.text(
            language.t("jellyfinChooseAnother"),
            Rect::new(panel.x + 74., panel.y + 66., panel.w - 100., 110.),
            text(15.5, 400, 0.).leading(1.35),
            c(0xffffff, 0.76),
            false,
        );
    } else {
        let rows_height = choices.len() as f32 * DETAILS_ROW_HEIGHT
            + choices.len().saturating_sub(1) as f32 * DETAILS_ROW_GAP;
        let panel_h = DETAILS_ROWS_TOP + rows_height + DETAILS_BOTTOM_PAD;
        let panel = Rect::new(1240., 212., 596., panel_h);
        out.modal = Some(panel);
        neutral_panel(out, panel);
        out.text(
            language.t("contentOpenWith"),
            Rect::new(panel.x + 26., panel.y + 24., panel.w - 52., 26.),
            text(21.5, 600, -0.01),
            c(0xffffff, 0.88),
            false,
        );
        let mut y = panel.y + DETAILS_ROWS_TOP;
        for app in &choices {
            let target = Target::ContentApp(app.app_id.clone());
            let focused = state.focus == target;
            let row = Rect::new(panel.x + 26., y, panel.w - 52., DETAILS_ROW_HEIGHT);
            let (fill, text_color, sub_color, icon_color) = if focused {
                (
                    c(0xe5ebf0, 1.),
                    c(0x171c20, 1.),
                    c(0x3d444d, 1.),
                    c(0x171c20, 1.),
                )
            } else {
                (c(0x1c232d, 0.98), WHITE, c(0xffffff, 0.68), WHITE)
            };
            out.shape(row, 18., fill);
            if focused {
                // The focus ring sits inside the row so the 10px row gap stays clear.
                out.border(row.inset(4.), 14., 2.5, c(0x171c20, 0.66));
            }
            out.border(
                row,
                18.,
                if focused { 1.5 } else { 1. },
                if focused {
                    c(0x171c20, 0.22)
                } else {
                    c(0xffffff, 0.10)
                },
            );
            let right = row.x + row.w - 18.;
            let chip_width = capability_chip_width(assets, language, app.handoff);
            let pref_width = if app.preferred {
                preferred_badge_width(assets, language)
            } else {
                0.
            };
            let trailing_width = chip_width;
            let name_width = (row.w - 68. - 18. - trailing_width - 14.).max(140.);
            let subtitle_width =
                (row.w - 68. - 18. - if app.preferred { pref_width } else { 0. } - 14.).max(160.);
            out.icon(
                assets,
                &app.icon,
                Rect::new(row.x + 20., row.y + 24., 32., 32.),
                icon_color,
            );
            let (name, name_style) =
                assets.fit_line(&app.app_name, text(20., 550, -0.01), name_width, 18.);
            out.text(
                name,
                Rect::new(row.x + 68., row.y + 12., name_width, 26.),
                name_style,
                text_color,
                false,
            );
            let subtitle = match app.handoff {
                Handoff::Item => language.t("jellyfinOpensItem"),
                Handoff::AppOnly => language.t("jellyfinOpensAppOnlyNoHandoff"),
            };
            let (subtitle, subtitle_style) =
                assets.fit_line(subtitle, text(13.5, 400, 0.), subtitle_width, 13.);
            out.text(
                subtitle,
                Rect::new(row.x + 68., row.y + 43., subtitle_width, 20.),
                subtitle_style,
                sub_color,
                false,
            );
            let _ = draw_capability_chip(
                out,
                assets,
                language,
                app.handoff,
                right,
                row.y + 8.,
                focused,
            );
            if app.preferred {
                let _ = draw_preferred_badge(out, assets, language, right, row.y + 46., focused);
            }
            out.control(target, row, false);
            y += DETAILS_ROW_HEIGHT + DETAILS_ROW_GAP;
        }
    }

    let close = Rect::new(1692., 54., 144., 52.);
    let close_focused = state.focus == Target::ContentClose;
    out.shadow(close, 26., 18., 4., 0.16);
    if close_focused {
        out.shape(close, 26., c(0xe5ebf0, 1.));
        out.border(close, 26., 1.5, c(0xffffff, 0.7));
        out.border(close.inset(-3.), 29., 2.5, c(0xf0f0f0, 0.95));
    } else {
        out.shape(close, 26., c(0x10151c, 0.96));
        out.border(close, 26., 1., c(0xffffff, 0.30));
    }
    out.text(
        language.t("close"),
        Rect::new(close.x, close.y + 14., close.w, 26.),
        text(18.5, 550, 0.),
        if close_focused {
            c(0x171c20, 1.)
        } else {
            WHITE
        },
        true,
    );
    out.control(Target::ContentClose, close, false);

    if item.missing_artwork && !has_art {
        out.text(
            language.t("artworkUnavailable"),
            Rect::new(84., 440., 600., 24.),
            text(14., 500, 0.),
            c(0xffffff, 0.6),
            false,
        );
    }
}

const DETAILS_ROW_HEIGHT: f32 = 80.;
const DETAILS_ROW_GAP: f32 = 10.;
const DETAILS_ROWS_TOP: f32 = 62.;
const DETAILS_BOTTOM_PAD: f32 = 26.;

/// Neutral frosted prompt surface: an optional adaptive glass underlay followed by
/// an always-present neutral veil, rim and top sheen so readability never depends
/// on the glass atlas or bright wallpaper leakage.
fn neutral_panel(out: &mut Scene, panel: Rect) {
    out.shadow(panel, 24., 36., 12., 0.24);
    out.draw
        .push(crate::renderer::Draw::Glass(panel, 24., c(0x0b1017, 0.66)));
    out.shape(panel, 24., c(0x0b1017, 0.66));
    out.border(panel, 24., 1., c(0xffffff, 0.20));
    out.shape(
        Rect::new(panel.x + 24., panel.y + 1., panel.w - 48., 1.),
        0.5,
        c(0xffffff, 0.14),
    );
}
