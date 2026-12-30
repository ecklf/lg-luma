//! Remote-first Liquid Glass surfaces in a logical 1920×1080 layout.
use crate::{
    connections::Status,
    discovery::playback::Handoff,
    i18n::Language,
    model::{
        App, BACKGROUNDS, HOME_GRID_CELLS, HOME_GRID_COLUMNS, HOME_GRID_ROWS, HomeWidget, Input,
        InputMode, WeatherIconStyle, WidgetPosition,
    },
    renderer::{Color, Draw, TextStyle, WHITE},
    state::{
        APPS_COLUMNS, APPS_SECTION, CONTROL_CENTER_SECTION, Control, DRAWER_NAME_HEIGHT,
        DRAWER_NAME_TOP, HOME_BACKDROP_FADE, HOME_DOCK_PADDING, HOME_DOCK_SLOTS, HOME_TILE_HEIGHT,
        HOME_TILE_PITCH, HOME_TILE_WIDTH, HomeBackgroundLayer, INPUTS_SECTION, KEYS, Overlay, Page,
        Rect, SETTINGS_MARGIN, SETTINGS_RIGHT, SETTINGS_WIDTH, SETTINGS_X, SYSTEM_SECTION, State,
        Subpage, TV_INPUT_ROW, Target, TextField, TvInput, WIDGETS_SECTION,
    },
    weather::Unit,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Instant,
};
use time::OffsetDateTime;

const MAIN_TOP: f32 = 108.8;
const SETTINGS_GAP: f32 = 72.;
const SIDEBAR_WIDTH: f32 = SETTINGS_X - SETTINGS_MARGIN - SETTINGS_GAP;
pub(crate) const APP_CARD_RADIUS: f32 = 19.2;
const COMPANION_BACKGROUND: u32 = 0x1b2023;

fn input_icon_width(name: &str, size: f32) -> f32 {
    size * match name {
        "input-sony" => 5. / 3.,
        "input-apple-tv" | "input-dvd" | "input-blu-ray" => 4. / 3.,
        "input-playstation" => 7. / 6.,
        _ => 1.,
    }
}

#[path = "content-view.rs"]
mod content_view;
#[path = "discovery-view.rs"]
mod discovery_view;

pub struct Assets {
    pub root: PathBuf,
    pub version: String,
    pub metrics: BTreeMap<String, crate::font_metrics::Advances>,
    pub artwork: crate::app_artwork::Service,
}
impl Assets {
    pub fn load(root: PathBuf, webos: bool) -> Result<Self, String> {
        let load = |file: &str| {
            std::fs::read(root.join(file))
                .map_err(|e| format!("Native assets are missing: {e}. Run pnpm assets."))
        };
        // Generated artwork may outlive a binary rebuild; version the running app, not the assets.
        let version = env!("CARGO_PKG_VERSION").to_owned();
        let metrics =
            serde_json::from_slice(&load("font-metrics.json")?).map_err(|e| e.to_string())?;
        Ok(Self {
            root,
            version,
            metrics,
            artwork: crate::app_artwork::Service::new(webos),
        })
    }
    fn path(&self, path: impl AsRef<Path>) -> String {
        self.root.join(path).to_string_lossy().into_owned()
    }

    fn background(&self, state: &State, id: &str) -> String {
        if let Some(item) = state.wallpapers.iter().find(|item| item.id == id) {
            return if !state.preferences.wallpaper_gradient {
                item.unshaded_image()
            } else if state.preferences.subtle_photo_gradient {
                item.subtle_image()
            } else {
                item.image()
            };
        }
        let id = if BACKGROUNDS.iter().any(|(known, _)| *known == id) {
            id
        } else {
            crate::model::DEFAULT_BACKGROUND
        };
        let suffix = if state.preferences.wallpaper_gradient {
            ""
        } else {
            "-plain"
        };
        self.path(format!("wallpapers/{id}{suffix}.jpg"))
    }

    pub(crate) fn width(&self, value: &str, style: TextStyle) -> f32 {
        let key = format!(
            "{}{}",
            if style.size >= 32. { "display-" } else { "" },
            style.weight
        );
        let advances = self.metrics.get(&key);
        let fallback = self.metrics.get(if style.weight >= 500 {
            "fallback-500"
        } else {
            "fallback-400"
        });
        value
            .chars()
            .map(|c| {
                (advances
                    .and_then(|a| a.get(&c))
                    .or_else(|| fallback.and_then(|a| a.get(&c)))
                    .copied()
                    .unwrap_or(if c == ' ' { 0.28 } else { 0.53 })
                    + style.tracking)
                    * style.size
            })
            .sum()
    }

    fn fit_text(&self, value: &str, mut style: TextStyle, width: f32) -> TextStyle {
        // Leave a pixel for floating-point differences from the renderer's
        // font advances. Re-measure if shrinking crosses the display-font
        // threshold at 32px, where a different optical font is selected.
        let available = width - 1.;
        for _ in 0..2 {
            let measured = self.width(value, style);
            if measured <= available {
                break;
            }
            style.size *= available / measured;
        }
        style
    }

    /// One line in `width`: shrink down to `min` px, then cut with an ellipsis.
    pub(crate) fn fit_line(
        &self,
        value: &str,
        style: TextStyle,
        width: f32,
        min: f32,
    ) -> (String, TextStyle) {
        let mut style = self.fit_text(value, style, width);
        if style.size >= min {
            return (value.into(), style);
        }
        style.size = min;
        let mut chars: Vec<char> = value.chars().collect();
        let mut line = value.to_owned();
        while !chars.is_empty() && self.width(&line, style) > width - 1. {
            chars.pop();
            line = format!("{}…", chars.iter().collect::<String>().trim_end());
        }
        (line, style)
    }

    fn lines(&self, value: &str, style: TextStyle, width: f32) -> usize {
        let key = format!(
            "{}{}",
            if style.size >= 32. { "display-" } else { "" },
            style.weight
        );
        let advances = self.metrics.get(&key);
        let fallback = self.metrics.get(if style.weight >= 500 {
            "fallback-500"
        } else {
            "fallback-400"
        });
        let advance = |c: char| {
            (advances
                .and_then(|a| a.get(&c))
                .or_else(|| fallback.and_then(|a| a.get(&c)))
                .copied()
                .unwrap_or(if c == ' ' { 0.28 } else { 0.53 })
                + style.tracking)
                * style.size
        };
        let mut lines = 1;
        let mut used = 0.;
        for word in value.split_inclusive(char::is_whitespace) {
            let w: f32 = word.chars().map(advance).sum();
            if used > 0. && used + w > width {
                lines += 1;
                used = 0.;
            }
            for c in word.chars() {
                if c == '\n' {
                    lines += 1;
                    used = 0.;
                    continue;
                }
                let w = advance(c);
                if used > 0. && used + w > width {
                    lines += 1;
                    used = 0.;
                }
                used += w;
            }
        }
        lines
    }
}

pub struct Scene {
    pub draw: Vec<Draw>,
    pub controls: Vec<Control>,
    pub modal: Option<Rect>,
    /// Draws and controls that stay left to right in a mirrored (Hebrew) layout:
    /// QR codes and the Latin on-screen keyboard.
    keep_ltr: Vec<(std::ops::Range<usize>, std::ops::Range<usize>)>,
}
impl Scene {
    fn glass(&mut self, rect: Rect, radius: f32) {
        self.draw.push(Draw::Glass(rect, radius, c(0x202020, 0.96)));
    }
    fn modal_surface(&mut self, rect: Rect, radius: f32) {
        self.draw.push(Draw::RoundedGradient(
            rect,
            radius,
            c(0x34383b, 1.),
            c(0x24282d, 1.),
        ));
    }
    pub(crate) fn new() -> Self {
        Self {
            draw: Vec::new(),
            controls: Vec::new(),
            modal: None,
            keep_ltr: Vec::new(),
        }
    }
    /// Keeps everything drawn since `draw`/`controls` out of RTL mirroring.
    fn keep_ltr(&mut self, draw: usize, controls: usize) {
        self.keep_ltr
            .push((draw..self.draw.len(), controls..self.controls.len()));
    }
    /// Mirrors the finished left-to-right layout for a right-to-left language.
    /// Positions flip around the screen's vertical axis; glyphs, logos and
    /// photos are not flipped. Start-aligned text becomes right-aligned and
    /// right-aligned text becomes start (left) aligned. Direction-bearing icons
    /// swap for their mirrored counterparts.
    pub(crate) fn mirror(&mut self) {
        let flip = Rect::mirror;
        let kept = |ranges: &[(std::ops::Range<usize>, std::ops::Range<usize>)],
                    index: usize,
                    controls: bool| {
            ranges.iter().any(|(draw, control)| {
                if controls {
                    control.contains(&index)
                } else {
                    draw.contains(&index)
                }
            })
        };
        for (index, draw) in self.draw.iter_mut().enumerate() {
            if kept(&self.keep_ltr, index, false) {
                continue;
            }
            match draw {
                Draw::Glass(rect, ..)
                | Draw::Shape(rect, ..)
                | Draw::RoundedGradient(rect, ..)
                | Draw::Shadow(rect, ..)
                | Draw::Image(_, rect, ..)
                | Draw::AppImage(_, rect, ..) => flip(rect),
                Draw::Curve(rect, values, _) => {
                    flip(rect);
                    values.reverse();
                }
                Draw::TintedImage(path, rect, ..) => {
                    flip(rect);
                    *path = mirrored_icon(path);
                }
                Draw::Text(_, rect, style, _, centered) => {
                    flip(rect);
                    if !*centered {
                        style.align_right = !style.align_right;
                    }
                }
                Draw::Clip(Some(rect)) => flip(rect),
                // Edge fades are vertical only.
                Draw::Clip(None) | Draw::EdgeFade(_) => {}
                Draw::Perspective(_) => {}
            }
        }
        for (index, control) in self.controls.iter_mut().enumerate() {
            if !kept(&self.keep_ltr, index, true) {
                flip(&mut control.rect);
            }
        }
        if let Some(modal) = &mut self.modal {
            flip(modal);
        }
    }
    fn shape(&mut self, rect: Rect, radius: f32, fill: Color) {
        self.draw.push(Draw::Shape(rect, radius, 0., fill));
    }
    fn border(&mut self, rect: Rect, radius: f32, width: f32, color: Color) {
        self.draw.push(Draw::Shape(rect, radius, width, color));
    }
    fn text(
        &mut self,
        text: impl Into<String>,
        rect: Rect,
        style: TextStyle,
        color: Color,
        center: bool,
    ) {
        self.draw
            .push(Draw::Text(text.into(), rect, style, color, center));
    }
    fn image(&mut self, path: String, rect: Rect, radius: f32, contain: bool) {
        self.draw.push(Draw::Image(path, rect, radius, contain));
    }
    fn icon(&mut self, assets: &Assets, name: &str, rect: Rect, color: Color) {
        // Wide device wordmarks need more room than square hardware symbols.
        // Contain preserves their proportions; trimmed meshes remove source padding.
        let width = input_icon_width(name, rect.w);
        let rect = Rect::new(rect.x + (rect.w - width) / 2., rect.y, width, rect.h);
        self.draw.push(Draw::TintedImage(
            assets.path(format!("ui-icons/{name}.lvec")),
            rect,
            0.,
            true,
            color,
        ));
    }
    fn control(&mut self, target: Target, rect: Rect, scrollable: bool) {
        self.controls.push(Control {
            target,
            rect,
            scrollable,
        });
    }
    fn ring(&mut self, rect: Rect, radius: f32) {
        self.border(rect.inset(-6.9), radius + 6.9, 3.7, c(0xffffff, 0.10));
        self.border(rect.inset(-3.2), radius + 3.2, 3.2, c(0xf0f0f0, 1.));
    }
    fn shadow(&mut self, rect: Rect, radius: f32, blur: f32, y: f32, alpha: f32) {
        self.draw.push(Draw::Shadow(
            Rect::new(rect.x, rect.y + y, rect.w, rect.h),
            radius,
            blur,
            c(0, alpha),
        ));
    }
    fn pill(&mut self, rect: Rect, focused: bool, selected: bool) {
        self.shadow(rect, rect.h / 2., 18., 4., 0.06);
        if focused {
            self.draw
                .push(Draw::Glass(rect, rect.h / 2., c(0xe5ebf0, 1.)));
            self.border(rect, rect.h / 2., 1.5, c(0xffffff, 0.7));
        } else {
            self.glass(rect, rect.h / 2.);
            if selected {
                self.shape(rect, rect.h / 2., c(0xffffff, 0.08));
            }
        }
    }
    pub(crate) fn fade(&mut self, from: usize, alpha: f32, brightness: f32) {
        for draw in &mut self.draw[from..] {
            let apply = |color: &mut Color| {
                for channel in &mut color[..3] {
                    *channel *= brightness;
                }
                color[3] *= alpha;
            };
            match draw {
                Draw::Glass(_, _, color)
                | Draw::Curve(_, _, color)
                | Draw::Shape(_, _, _, color)
                | Draw::Shadow(_, _, _, color)
                | Draw::Text(_, _, _, color, _)
                | Draw::TintedImage(_, _, _, _, color)
                | Draw::AppImage(_, _, _, color) => apply(color),
                Draw::RoundedGradient(_, _, a, b) => {
                    apply(a);
                    apply(b);
                }
                Draw::Image(path, rect, radius, contain) => {
                    *draw = Draw::TintedImage(
                        std::mem::take(path),
                        *rect,
                        *radius,
                        *contain,
                        [brightness, brightness, brightness, alpha],
                    );
                }
                Draw::Clip(_) | Draw::EdgeFade(_) => {}
                Draw::Perspective(_) => {}
            }
        }
    }
}

/// The strings a companion dialog shows around its QR code, as message keys.
struct Companion {
    title: &'static str,
    keep_open: &'static str,
    private: &'static str,
    error: &'static str,
    starting: &'static str,
}

fn wallpaper_upload(out: &mut Scene, state: &State, assets: &Assets) {
    companion(
        out,
        state,
        assets,
        state.wallpaper_upload.as_ref(),
        None,
        Companion {
            title: "uploadWallpaper",
            keep_open: "wallpaperUploadKeepOpen",
            private: "wallpaperUploadPrivate",
            error: "wallpaperUploadError",
            starting: "wallpaperUploadStarting",
        },
    );
}

fn guest_wifi_settings(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let preferences = &state.preferences;
    let editing = state.text_input_active();
    let ssid = if editing && state.keyboard_field == TextField::GuestWifiSsid {
        state.editing_display()
    } else {
        preferences.guest_wifi_ssid.clone()
    };
    let password = if editing && state.keyboard_field == TextField::GuestWifiPassword {
        state.editing_display()
    } else if preferences.guest_wifi_password.is_empty() {
        language.t("guestWifiOpen").to_owned()
    } else {
        "••••••••".to_owned()
    };
    for (position, (target, key, icon, value)) in [
        (
            Target::GuestWifiToggle,
            "guestWifi",
            "wifi",
            language.t(if preferences.guest_wifi {
                "stateOn"
            } else {
                "stateOff"
            }),
        ),
        (
            Target::GuestWifiSsid,
            "guestWifiSsid",
            "wifi",
            ssid.as_str(),
        ),
        (
            Target::GuestWifiPassword,
            "guestWifiPassword",
            "eye-off",
            password.as_str(),
        ),
        (Target::GuestWifiClearPassword, "guestWifiOpen", "wifi", ""),
    ]
    .into_iter()
    .enumerate()
    {
        Row::setting(
            target,
            164.8 + position as f32 * 84. - state.scroll,
            language.t(key),
        )
        .icon(Some(icon))
        .value(Some(value))
        .draw(out, state, assets);
    }
    out.text(
        language.t("guestWifiHint"),
        Rect::new(SETTINGS_X + 24., 540. - state.scroll, 1040., 180.),
        text(21., 450, -0.02).leading(1.5),
        c(0xffffff, 0.73),
        false,
    );
}

fn web_access_pair(out: &mut Scene, state: &State, assets: &Assets) {
    let session = state.web_access_pairing.as_ref().map(|result| {
        result
            .as_ref()
            .map(|pairing| pairing.session.clone())
            .map_err(Clone::clone)
    });
    let pin = match &state.web_access_pairing {
        Some(Ok(pairing)) => Some(format!("{} {}", &pairing.pin[..3], &pairing.pin[3..])),
        _ => None,
    };
    companion(
        out,
        state,
        assets,
        session.as_ref(),
        pin.as_deref(),
        Companion {
            title: "webAccessPairTitle",
            keep_open: "webAccessPin",
            private: "webAccessPrivate",
            error: if matches!(&state.web_access_pairing, Some(Err(error)) if error == crate::web_access::LOCKED)
            {
                "webAccessLocked"
            } else {
                "webAccessError"
            },
            starting: "webAccessStarting",
        },
    );
}

fn tile_editor(out: &mut Scene, state: &State, assets: &Assets) {
    companion(
        out,
        state,
        assets,
        state.tile_editor.as_ref(),
        None,
        Companion {
            title: "editTilesElsewhere",
            keep_open: "tileEditorKeepOpen",
            private: "tileEditorPrivate",
            error: "tileEditorError",
            starting: "tileEditorStarting",
        },
    );
}

/// A QR code and address for a page on the owner's phone or computer, with a Close button.
fn companion(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    session: Option<&Result<crate::companion::Session, String>>,
    pin: Option<&str>,
    strings: Companion,
) {
    let language = state.preferences.language;
    let guest_wifi = matches!(state.overlay, Some(Overlay::GuestWifi { .. }));
    let panel = Rect::new(520., 144., 880., 816.);
    out.modal = Some(panel);
    out.shadow(panel, 24., 40., 12., 0.3);
    out.shape(panel, 24., c(COMPANION_BACKGROUND, 1.));
    out.text(
        language.t(strings.title),
        Rect::new(584., 198., 752., 48.),
        text(32., 550, -0.02),
        WHITE,
        true,
    );
    out.text(
        language.t("wallpaperUploadHint"),
        Rect::new(604., 264., 712., 32.),
        text(19., 400, 0.).leading(1.5),
        c(0xffffff, 0.65),
        true,
    );
    match session {
        Some(Ok(session)) => {
            let scale = (336. / (session.qr_size + 8) as f32).floor();
            let size = (session.qr_size + 8) as f32 * scale;
            let x = (1920. - size) / 2.;
            let y = 310.;
            // Invert the normal QR polarity to blend into the dark modal, while
            // retaining a high-contrast foreground and the full quiet zone.
            let background = c(COMPANION_BACKGROUND, 1.);
            let modules = c(0xf5f4ef, 1.);
            // A mirrored QR code may not scan.
            let (qr_draw, qr_controls) = (out.draw.len(), out.controls.len());
            out.shape(Rect::new(x, y, size, size), 0., background);
            for row in 0..session.qr_size {
                // Merge contiguous modules so QR rendering stays a few hundred quads.
                let mut column = 0;
                while column < session.qr_size {
                    let mark_start = (session.qr_size - 11) / 2;
                    let in_mark = (mark_start..mark_start + 11).contains(&row)
                        && (mark_start..mark_start + 11).contains(&column);
                    if in_mark {
                        column += 1;
                        continue;
                    }
                    if !session.qr[(row * session.qr_size + column) as usize] {
                        column += 1;
                        continue;
                    }
                    let start = column;
                    while column < session.qr_size {
                        let in_mark = (mark_start..mark_start + 11).contains(&row)
                            && (mark_start..mark_start + 11).contains(&column);
                        if in_mark || !session.qr[(row * session.qr_size + column) as usize] {
                            break;
                        }
                        column += 1;
                    }
                    out.shape(
                        Rect::new(
                            x + (start + 4) as f32 * scale,
                            y + (row + 4) as f32 * scale,
                            (column - start) as f32 * scale,
                            scale,
                        ),
                        0.,
                        modules,
                    );
                }
            }
            out.keep_ltr(qr_draw, qr_controls);
            let mark_start = (session.qr_size - 11) / 2;
            let mark_plate = Rect::new(
                x + (mark_start + 4) as f32 * scale,
                y + (mark_start + 4) as f32 * scale,
                11. * scale,
                11. * scale,
            );
            out.shape(mark_plate, 1.1 * scale, background);
            let mark = Rect::new(
                mark_plate.x + 1.25 * scale,
                mark_plate.y + 1.25 * scale,
                8.5 * scale,
                8.5 * scale,
            );
            out.icon(assets, "luma-mark", mark, WHITE);
            out.text(
                language.t(if guest_wifi {
                    "guestWifiSsid"
                } else {
                    "wallpaperUploadBrowser"
                }),
                Rect::new(604., 670., 712., 32.),
                text(19., 400, 0.).leading(1.5),
                c(0xffffff, 0.65),
                true,
            );
            // A fragment (the pairing PIN) is for the QR code only.
            let display_url = if guest_wifi {
                state.preferences.guest_wifi_ssid.as_str()
            } else {
                session
                    .url
                    .split('#')
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches('/')
            };
            out.text(
                display_url,
                Rect::new(568., 716., 784., 36.),
                assets.fit_text(display_url, text(26., 600, 0.), 784.),
                WHITE,
                true,
            );
            if let Some(pin) = pin {
                let line = language.format(strings.keep_open, &[("pin", pin)]);
                out.text(
                    &line,
                    Rect::new(604., 762., 712., 48.),
                    text(34., 650, 0.08),
                    WHITE,
                    true,
                );
            } else {
                out.text(
                    language.t(strings.keep_open),
                    Rect::new(604., 766., 712., if guest_wifi { 76. } else { 52. }),
                    text(16., 400, 0.).leading(1.4),
                    c(0xffffff, 0.75),
                    true,
                );
            }
            if !guest_wifi {
                out.text(
                    language.t(strings.private),
                    Rect::new(604., 820., 712., 22.),
                    text(15., 400, 0.),
                    c(0xffffff, 0.5),
                    true,
                );
            }
        }
        result => {
            let key = if result.is_some() {
                strings.error
            } else {
                strings.starting
            };
            out.text(
                language.t(key),
                Rect::new(604., 470., 712., 90.),
                text(22., 450, 0.).leading(1.5),
                c(0xffffff, 0.75),
                true,
            );
        }
    }
    let close = Rect::new(812., 862., 296., 56.);
    out.pill(close, state.focus == Target::CloseDialog, false);
    out.text(
        language.t("close"),
        Rect::new(close.x, close.y + 15., close.w, 28.),
        text(20., 550, 0.),
        c(0x171c20, 1.),
        true,
    );
    out.control(Target::CloseDialog, close, false);
}

pub(crate) fn c(rgb: u32, alpha: f32) -> Color {
    [
        ((rgb >> 16) & 255) as f32 / 255.,
        ((rgb >> 8) & 255) as f32 / 255.,
        (rgb & 255) as f32 / 255.,
        alpha,
    ]
}
const CAPABILITY_CHIP_HEIGHT: f32 = 32.;
const CAPABILITY_CHIP_FONT: f32 = 15.5;
const CAPABILITY_CHIP_ICON: f32 = 18.;
const PREFERRED_BADGE_HEIGHT: f32 = 24.;
const PREFERRED_BADGE_FONT: f32 = 12.5;

fn capability_chip_label(language: Language, handoff: Handoff) -> &'static str {
    language.t(match handoff {
        Handoff::Item => "contentDirectPlay",
        Handoff::AppOnly => "contentAppOnly",
    })
}

fn capability_chip_width(assets: &Assets, language: Language, handoff: Handoff) -> f32 {
    let label = capability_chip_label(language, handoff);
    let text_width = assets
        .width(label, text(CAPABILITY_CHIP_FONT, 650, 0.015))
        .ceil()
        .max(1.);
    11. + CAPABILITY_CHIP_ICON + 7. + text_width + 11.
}

/// Capability chip shared by the TV chooser, legacy Discover list and Settings row.
/// `light_row` selects the focused-light variants of the semantic/neutral tokens.
fn draw_capability_chip(
    out: &mut Scene,
    assets: &Assets,
    language: Language,
    handoff: Handoff,
    right: f32,
    y: f32,
    light_row: bool,
) -> f32 {
    let label = capability_chip_label(language, handoff);
    let style = text(CAPABILITY_CHIP_FONT, 650, 0.015);
    let text_width = assets.width(label, style).ceil().max(1.);
    let width = 11. + CAPABILITY_CHIP_ICON + 7. + text_width + 11.;
    let rect = Rect::new(right - width, y, width, CAPABILITY_CHIP_HEIGHT);
    let (fill, rim, ink, icon) = match (handoff, light_row) {
        (Handoff::Item, false) => (c(0x255b9e, 1.), c(0xffffff, 0.32), WHITE, "play"),
        (Handoff::Item, true) => (c(0x1b4275, 1.), c(0xffffff, 0.42), WHITE, "play"),
        (Handoff::AppOnly, false) => (
            c(0xffffff, 0.08),
            c(0xffffff, 0.18),
            c(0xd5dce8, 0.84),
            "app-window",
        ),
        (Handoff::AppOnly, true) => (
            c(0x171c20, 0.07),
            c(0x171c20, 0.22),
            c(0x46515e, 1.),
            "app-window",
        ),
    };
    out.shape(rect, CAPABILITY_CHIP_HEIGHT / 2., fill);
    out.border(rect, CAPABILITY_CHIP_HEIGHT / 2., 1.2, rim);
    out.icon(
        assets,
        icon,
        Rect::new(
            rect.x + 11.,
            y + (CAPABILITY_CHIP_HEIGHT - CAPABILITY_CHIP_ICON) / 2.,
            CAPABILITY_CHIP_ICON,
            CAPABILITY_CHIP_ICON,
        ),
        ink,
    );
    out.text(
        label,
        Rect::new(rect.x + 36., y + 5., text_width + 1.5, 22.),
        style,
        ink,
        false,
    );
    width
}

fn preferred_badge_width(assets: &Assets, language: Language) -> f32 {
    let text_width = assets
        .width(
            language.t("contentPreferred"),
            text(PREFERRED_BADGE_FONT, 600, 0.01),
        )
        .ceil()
        .max(1.);
    8. + 12. + 4. + text_width + 8.
}

/// Smaller separate Preferred badge (`check` + text) drawn only for preferred apps.
fn draw_preferred_badge(
    out: &mut Scene,
    assets: &Assets,
    language: Language,
    right: f32,
    y: f32,
    light_row: bool,
) -> f32 {
    let label = language.t("contentPreferred");
    let style = text(PREFERRED_BADGE_FONT, 600, 0.01);
    let text_width = assets.width(label, style).ceil().max(1.);
    let width = 8. + 12. + 4. + text_width + 8.;
    let rect = Rect::new(right - width, y, width, PREFERRED_BADGE_HEIGHT);
    let (fill, rim, ink) = if light_row {
        (c(0x171c20, 0.08), c(0x171c20, 0.16), c(0x333a42, 1.))
    } else {
        (c(0xffffff, 0.12), c(0xffffff, 0.16), WHITE)
    };
    out.shape(rect, PREFERRED_BADGE_HEIGHT / 2., fill);
    out.border(rect, PREFERRED_BADGE_HEIGHT / 2., 1., rim);
    out.icon(
        assets,
        "check",
        Rect::new(rect.x + 8., y + 6., 12., 12.),
        ink,
    );
    out.text(
        label,
        Rect::new(rect.x + 24., y + 4., text_width + 1.5, 17.),
        style,
        ink,
        false,
    );
    width
}

fn text(size: f32, weight: u16, tracking: f32) -> TextStyle {
    TextStyle::new(size).weight(weight).tracking(tracking)
}

fn draw_home_background_layer(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    layer: &HomeBackgroundLayer,
    alpha: f32,
) {
    let rect = Rect::new(0., 0., 1920., 1080.);
    let alpha = alpha.clamp(0., 1.);
    match layer {
        HomeBackgroundLayer::Wallpaper(id) => {
            let path = assets.background(state, id);
            if alpha >= 1. {
                out.image(path, rect, 0., false);
            } else {
                out.draw.push(Draw::TintedImage(
                    path,
                    rect,
                    0.,
                    false,
                    [1., 1., 1., alpha],
                ));
            }
        }
        HomeBackgroundLayer::Backdrop(path) => {
            if alpha >= 1. {
                out.image(path.clone(), rect, 0., false);
            } else {
                out.draw.push(Draw::TintedImage(
                    path.clone(),
                    rect,
                    0.,
                    false,
                    [1., 1., 1., alpha],
                ));
            }
            // Restrained dark scrim keeps Home readable over a bright title backdrop.
            out.draw.push(Draw::RoundedGradient(
                rect,
                0.,
                c(0x04070c, 0.46 * alpha),
                c(0x04070c, 0.72 * alpha),
            ));
        }
    }
}

/// Arrows and chevrons that point along the reading direction.
fn mirrored_icon(path: &str) -> String {
    for (from, to) in [
        ("ui-icons/right.lvec", "ui-icons/chevron-left.lvec"),
        ("ui-icons/chevron-left.lvec", "ui-icons/right.lvec"),
        ("ui-icons/arrow.lvec", "ui-icons/left.lvec"),
        ("ui-icons/left.lvec", "ui-icons/arrow.lvec"),
    ] {
        if let Some(prefix) = path.strip_suffix(from) {
            return format!("{prefix}{to}");
        }
    }
    path.to_owned()
}

pub fn scene(state: &State, assets: &Assets, now: OffsetDateTime) -> Scene {
    let mut out = scene_ltr(state, assets, now, false);
    if state.layout_rtl() {
        out.mirror();
    }
    out
}

mod whats_new;

/// The switcher owns its controls and optional clock. Preserve the underlying
/// page and focus for Back without drawing a second carousel on Home.
pub(crate) fn switcher_backdrop(state: &State, assets: &Assets, now: OffsetDateTime) -> Vec<Draw> {
    let mut out = scene_ltr(state, assets, now, true);
    if state.layout_rtl() {
        out.mirror();
    }
    out.shape(Rect::new(0., 0., 1920., 1080.), 0., c(0x000000, 0.30));
    out.draw
}

fn scene_ltr(state: &State, assets: &Assets, now: OffsetDateTime, behind_switcher: bool) -> Scene {
    if let Some(Overlay::WhatsNew {
        page,
        indicator_from,
        confirming,
    }) = state.overlay
    {
        return whats_new::scene(state, assets, page, indicator_from, confirming);
    }
    let mut out = Scene::new();
    let transition = state
        .home_background_transition
        .as_ref()
        .filter(|_| !state.preferences.reduced_motion)
        .map(|transition| {
            let progress = (Instant::now()
                .saturating_duration_since(transition.started)
                .as_secs_f32()
                / HOME_BACKDROP_FADE)
                .clamp(0., 1.);
            (transition, progress)
        });
    if let Some((transition, progress)) = transition {
        if progress < 1. {
            for (layer, alpha) in &transition.base {
                if *alpha > 0. {
                    draw_home_background_layer(&mut out, state, assets, layer, *alpha);
                }
            }
            draw_home_background_layer(&mut out, state, assets, &transition.to, progress);
        } else {
            draw_home_background_layer(&mut out, state, assets, &transition.to, 1.);
        }
    } else {
        let rest = state.home_background.clone().unwrap_or_else(|| {
            if let Some(path) = state.home_backdrop_path() {
                HomeBackgroundLayer::Backdrop(path.to_owned())
            } else {
                HomeBackgroundLayer::Wallpaper(state.preferences.background.clone())
            }
        });
        match rest {
            HomeBackgroundLayer::Backdrop(_) => {
                draw_home_background_layer(&mut out, state, assets, &rest, 1.);
            }
            HomeBackgroundLayer::Wallpaper(id) => {
                if let Some((previous, start)) = &state.previous_background
                    && id == state.preferences.background
                {
                    out.image(
                        assets.background(state, previous),
                        Rect::new(0., 0., 1920., 1080.),
                        0.,
                        false,
                    );
                    let alpha = (start.elapsed().as_secs_f32() / state.background_fade).min(1.);
                    out.draw.push(Draw::TintedImage(
                        assets.background(state, &state.preferences.background),
                        Rect::new(0., 0., 1920., 1080.),
                        0.,
                        false,
                        [1., 1., 1., alpha],
                    ));
                } else {
                    draw_home_background_layer(
                        &mut out,
                        state,
                        assets,
                        &HomeBackgroundLayer::Wallpaper(id),
                        1.,
                    );
                }
            }
        }
    }
    if matches!(state.overlay, Some(Overlay::Discover)) {
        discovery_view::render(&mut out, state, assets);
        if let Some((notice, _)) = &state.notice {
            discovery_view::notice(&mut out, state, assets, notice);
        }
        return out;
    }
    if matches!(state.overlay, Some(Overlay::ContentDetails)) {
        content_view::render(&mut out, state, assets);
        if let Some((notice, _)) = &state.notice {
            discovery_view::notice(&mut out, state, assets, notice);
        }
        return out;
    }
    let viewport = state.content_viewport();
    let main_bottom = viewport.y + viewport.h;
    if state.page == Page::Home {
        out.draw.push(Draw::Clip(Some(viewport)));
    }
    match state.page {
        Page::Home if behind_switcher && state.overlay.is_none() => {
            home_widgets(&mut out, state, assets, now)
        }
        Page::Home => home(&mut out, state, assets, now),
        Page::Apps => library(&mut out, state, assets, now),
        Page::Settings => settings(&mut out, state, assets, now),
    }
    if let Some(error) = &state.error
        && !state.inventory.apps.is_empty()
        && !out
            .controls
            .iter()
            .any(|control| control.target == Target::Retry)
    {
        let rect = Rect::new(84., main_bottom - 66., 1752., 54.);
        out.shape(rect, 11.2, c(0xad7c3e, 0.07));
        out.border(rect, 11.2, 1., c(0xedc596, 0.19));
        out.icon(
            assets,
            "alert",
            Rect::new(104., rect.y + 18., 18., 18.),
            c(0xf3ddbd, 1.),
        );
        out.text(
            error,
            Rect::new(138., rect.y + 16., 1500., 35.),
            text(14.4, 400, 0.),
            c(0xf3ddbd, 1.),
            false,
        );
        let retry = Rect::new(1720., rect.y + 8., 96., 38.);
        out.text(
            state.preferences.language.t("retry"),
            Rect::new(retry.x, retry.y + 10., retry.w, 20.),
            text(14.4, 500, 0.),
            c(0xf3ddbd, 1.),
            true,
        );
        if state.focus == Target::Retry {
            out.border(retry, 6.4, 2., WHITE);
        }
        out.control(Target::Retry, retry, false);
    }
    out.draw.push(Draw::EdgeFade(None));
    out.draw.push(Draw::Clip(None));
    if !behind_switcher || state.overlay.is_some() {
        header(&mut out, state, assets, now);
    }
    if matches!(state.overlay, Some(Overlay::Inputs | Overlay::Settings)) {
        corner_menu(&mut out, state, assets);
    }
    if let Some(
        overlay @ (Overlay::Options { .. }
        | Overlay::UpdateConfirmation { .. }
        | Overlay::MapperReset { .. }
        | Overlay::Delete { .. }
        | Overlay::BackgroundOptions { .. }
        | Overlay::BackgroundDelete { .. }
        | Overlay::LuaDetail { .. }
        | Overlay::WidgetOptions { .. }
        | Overlay::WidgetCatalog { .. }
        | Overlay::Keyboard
        | Overlay::WallpaperUpload
        | Overlay::TileEditor
        | Overlay::WebAccessPair
        | Overlay::GuestWifi { .. }
        | Overlay::JellyfinSignOut
        | Overlay::JellyfinChangeServer
        | Overlay::JellyfinHttpConsent),
    ) = &state.overlay
    {
        let anchor = match overlay {
            Overlay::BackgroundOptions { id, .. } => out.controls.iter()
                .find(|control| matches!(control.target, Target::Background(index) if state.background_id(index) == Some(id.as_str())))
                .map(|control| Rect::new(control.rect.x, control.rect.y, control.rect.w, 202.5)),
            Overlay::Options { id, .. } => out
                .controls
                .iter()
                .find(|control| control.target == Target::App(id.clone()) || control.target == Target::DockApp(id.clone()))
                .map(|control| control.rect),
            _ => None,
        };
        out.controls.clear();
        let start = out.draw.len();
        out.shape(Rect::new(0., 0., 1920., 1080.), 0., c(0x080b12, 0.70));
        if matches!(
            overlay,
            Overlay::Options { .. } | Overlay::BackgroundOptions { .. }
        ) && let Some(opened) = state.panel_started
        {
            // The lifted card stays opaque while the backdrop and popup fade.
            // Fading it over its dimmed parent copy causes a brightness dip.
            out.fade(start, (opened.elapsed().as_secs_f32() / 0.12).min(1.), 1.);
        }
        match overlay {
            Overlay::UpdateConfirmation { .. } => update_confirmation(&mut out, state, assets),
            Overlay::MapperReset { .. } => destructive_confirmation(
                &mut out,
                state,
                assets,
                state.preferences.language.t("mapperResetHint"),
                "",
                "webWidgetReset",
                false,
            ),
            Overlay::LuaDetail { widget, selection } => {
                widget_layout::detail(&mut out, state, assets, *widget, selection)
            }
            Overlay::WidgetOptions { cell } => widget_menu(&mut out, state, assets, *cell, false),
            Overlay::WidgetCatalog { cell, .. } => {
                widget_menu(&mut out, state, assets, *cell, true)
            }
            Overlay::Options { id, .. } | Overlay::BackgroundOptions { id, .. } => {
                options(&mut out, state, assets, id, anchor)
            }
            Overlay::Delete { id, .. } | Overlay::BackgroundDelete { id, .. } => {
                delete_confirmation(&mut out, state, assets, id)
            }
            Overlay::Keyboard => keyboard(&mut out, state, assets),
            Overlay::WallpaperUpload => wallpaper_upload(&mut out, state, assets),
            Overlay::TileEditor => tile_editor(&mut out, state, assets),
            Overlay::WebAccessPair => web_access_pair(&mut out, state, assets),
            Overlay::JellyfinSignOut | Overlay::JellyfinChangeServer => {
                jellyfin_confirmation(&mut out, state, assets)
            }
            Overlay::JellyfinHttpConsent => jellyfin_http_consent(&mut out, state, assets),
            Overlay::GuestWifi { session } => companion(
                &mut out,
                state,
                assets,
                Some(&Ok(session.clone())),
                None,
                Companion {
                    title: "guestWifi",
                    keep_open: "guestWifiShareHint",
                    private: "",
                    error: "guestWifiInvalid",
                    starting: "guestWifiInvalid",
                },
            ),
            Overlay::WhatsNew { .. }
            | Overlay::SystemKeyboard
            | Overlay::HardwareKeyboard
            | Overlay::Discover
            | Overlay::ContentDetails
            | Overlay::Inputs
            | Overlay::Settings => {}
        }
        if !matches!(
            overlay,
            Overlay::Options { .. } | Overlay::BackgroundOptions { .. }
        ) && let Some(opened) = state.panel_started
        {
            out.fade(start, (opened.elapsed().as_secs_f32() / 0.12).min(1.), 1.);
        }
    }
    // Discovery owns input until the helper reports a key, cancellation or timeout.
    if state.overlay.is_none() && state.remote_page() && state.buttons.listening() {
        mapper_prompt(&mut out, state, assets);
    }
    if let Some((notice, _)) = &state.notice {
        toast(&mut out, state, assets, notice);
    }
    out
}

fn header(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    let language = state.preferences.language;
    let clock = language.clock(now, state.hour_24_clock(), state.preferences.show_seconds);
    // An exact-width box can wrap the last digit onto a hidden second line
    // after padding subtraction or tiny font-metric rounding differences.
    let clock_width = assets.width(&clock, text(24., 550, -0.02)).ceil() + 1. + 48.;
    let inputs: Vec<_> = state
        .inventory
        .inputs
        .iter()
        .filter(|input| state.preferences.input_visible(input))
        .collect();
    let available = 1836. - clock_width - 32. - 84.;
    let max_width = ((available - inputs.len().saturating_sub(1) as f32 * 10.)
        / inputs.len().max(1) as f32)
        .min(240.);
    let mut x = 84.;
    for input in inputs {
        let target = Target::Input(input.id.clone());
        let title = state.preferences.input_title(input);
        let icon = input_icon_asset(state, input);
        let icon_width = input_icon_width(&icon, 24.);
        let progress = state.input_status_progress(&input.id);
        // Keep label fitting independent of the animated status slot.
        let label_width = assets
            .width(title, text(20.8, 550, -0.02))
            .min(max_width - icon_width - 56.);
        let width = label_width + icon_width + 38. + 18. * progress;
        let rect = Rect::new(x, 56., width, 48.);
        let focused = state.focus == target;
        out.pill(rect, focused, false);
        let foreground = if focused { c(0x242424, 1.) } else { WHITE };
        out.icon(
            assets,
            &icon,
            Rect::new(x + 14. + (icon_width - 24.) / 2., 68., 24., 24.),
            foreground,
        );
        let (label, style) = assets.fit_line(title, text(20.8, 550, -0.02), label_width, 14.);
        let label_height = style.size * style.line_height;
        out.text(
            label,
            Rect::new(
                x + 24. + icon_width,
                rect.y + (rect.h - label_height) / 2.,
                label_width,
                label_height,
            ),
            style,
            foreground,
            false,
        );
        if progress > 0.55 {
            out.shape(
                Rect::new(x + 34. + icon_width + label_width, 76., 8., 8.),
                4.,
                c(input_status_color(input), (progress - 0.55) / 0.45),
            );
        }
        out.control(target, rect, false);
        x += width + 10.;
    }
    let (target, rect, label) = (
        Target::SettingsMenu,
        Rect::new(1836. - clock_width, 48., clock_width, 64.),
        clock,
    );
    out.glass(rect, 32.);
    if state.focus == target {
        out.border(rect.inset(-4.), 36., 2., WHITE);
    }
    if !state.hide_header_clock() {
        out.text(
            label,
            Rect::new(
                rect.x + 24.,
                rect.y + (rect.h - 28.8) / 2.,
                rect.w - 48.,
                28.8,
            ),
            text(24., 550, -0.02),
            WHITE,
            true,
        );
    }
    out.control(target, rect, false);
}

fn corner_menu(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    if matches!(state.overlay, Some(Overlay::Settings)) {
        // Independent floating controls, not nested glass inside a glass panel.
        let shortcuts = state.control_center_targets();
        let columns = crate::state::CONTROL_CENTER_COLUMNS;
        let tile_columns = crate::state::CONTROL_CENTER_TILE_COLUMNS;
        let cell = crate::state::CONTROL_CENTER_CELL;
        let gap = crate::state::CONTROL_CENTER_GAP;
        let pitch = cell + gap;
        let width = columns as f32 * pitch - gap;
        let count = shortcuts.len();
        let rows = count.div_ceil(tile_columns);
        let panel = Rect::new(1836. - width, 132., width, rows as f32 * pitch - gap);
        out.controls.clear();
        out.modal = Some(panel);
        for (index, target) in shortcuts.into_iter().enumerate() {
            let row_items = (count - index / tile_columns * tile_columns).min(tile_columns);
            let column = columns - row_items + index % tile_columns;
            let rect = Rect::new(
                panel.x + column as f32 * pitch,
                panel.y + (index / tile_columns) as f32 * pitch,
                cell,
                cell,
            );
            let focused = state.focus == target;
            out.shadow(rect, cell / 2., 24., 8., 0.24);
            out.draw.push(Draw::Glass(
                rect,
                cell / 2.,
                c(if focused { 0xe5ebf0 } else { 0x202020 }, 0.96),
            ));
            let foreground = if focused { c(0x000000, 1.) } else { WHITE };
            let (icon, size) = match target {
                // The Luma source has more optical padding than the line icons.
                Target::LumaSettings => ("luma-mono", 56.),
                Target::TvSettings => ("settings", 40.),
                Target::PairingShortcut => ("link", 40.),
                Target::GuestWifiShortcut => ("guest-wifi", 40.),
                _ => unreachable!(),
            };
            out.icon(
                assets,
                icon,
                Rect::new(
                    rect.x + (cell - size) / 2.,
                    rect.y + (cell - size) / 2.,
                    size,
                    size,
                ),
                foreground,
            );
            out.control(target, rect, false);
        }
        return;
    }
    let entries: Vec<_> = state
        .inventory
        .inputs
        .iter()
        .filter(|input| state.preferences.input_visible(input))
        .map(|input| {
            (
                Target::Input(input.id.clone()),
                state.preferences.input_title(input).to_owned(),
                input_icon_asset(state, input),
                input_status_color(input),
            )
        })
        .collect();
    let panel = Rect::new(
        84.,
        128.,
        480.,
        (entries.len().max(1) as f32 * 76. + 24.).min(900.),
    );
    out.controls.clear();
    out.modal = Some(panel);
    out.shadow(panel, 28., 36., 14., 0.3);
    out.glass(panel, 28.);
    out.draw.push(Draw::Clip(Some(panel)));
    if entries.is_empty() {
        out.text(
            language.t("noInputs"),
            Rect::new(panel.x + 24., panel.y + 30., panel.w - 48., 36.),
            text(22., 500, 0.),
            WHITE,
            true,
        );
    }
    for (index, (target, label, icon, status_color)) in entries.into_iter().enumerate() {
        let rect = Rect::new(
            panel.x + 12.,
            panel.y + 12. + index as f32 * 76.,
            panel.w - 24.,
            68.,
        );
        if state.focus == target {
            out.shape(rect, 18., c(0xffffff, 0.20));
            out.border(rect, 18., 2., c(0xffffff, 0.7));
        }
        out.icon(
            assets,
            &icon,
            Rect::new(rect.x + 18., rect.y + 16., 36., 36.),
            WHITE,
        );
        let (label, style) = assets.fit_line(&label, text(23., 550, -0.02), rect.w - 112., 18.);
        out.text(
            label,
            Rect::new(rect.x + 72., rect.y + 20., rect.w - 112., 32.),
            style,
            WHITE,
            false,
        );
        out.shape(
            Rect::new(rect.x + rect.w - 28., rect.y + 29., 10., 10.),
            5.,
            c(status_color, 1.),
        );
        out.control(target, rect, false);
    }
    out.draw.push(Draw::Clip(None));
}

fn drawer_label(assets: &Assets, app: &App, rect: Rect) -> Draw {
    let (label, style) = assets.fit_line(&app.title, text(22., 550, -0.02), rect.w, 22.);
    Draw::Text(
        label,
        Rect::new(
            rect.x,
            rect.y + rect.h + DRAWER_NAME_TOP,
            rect.w,
            DRAWER_NAME_HEIGHT,
        ),
        style,
        WHITE,
        true,
    )
}

/// Names are only visible on focus. Prepare the first four rows without changing focus.
pub fn initial_drawer_labels(state: &State, assets: &Assets) -> Vec<Draw> {
    if !state.preferences.show_drawer_app_names {
        return Vec::new();
    }
    state
        .drawer_apps()
        .into_iter()
        .take(4 * APPS_COLUMNS)
        .map(|app| {
            drawer_label(
                assets,
                app,
                Rect::new(0., 0., HOME_TILE_WIDTH, HOME_TILE_HEIGHT),
            )
        })
        .collect()
}

/// The app options menu's labels and icons, for idle preparation. Text runs are cached by
/// layout size, not position, so these serve the menu beside any card.
pub fn options_menu_draws(state: &State, assets: &Assets) -> Vec<Draw> {
    let language = state.preferences.language;
    let mut out = Scene::new();
    let label_style = text(20.8, 600, -0.02);
    let label_height = label_style.size * label_style.line_height;
    for key in [
        "open",
        "removeFavorite",
        "addFavorite",
        "showApp",
        "hideApp",
        "move",
        "deleteApp",
    ] {
        out.text(
            language.t(key),
            Rect::new(0., 0., 520. - 32. - 88., label_height),
            label_style,
            WHITE,
            false,
        );
    }
    for icon in [
        "arrow",
        "heart",
        "heart-filled",
        "eye",
        "eye-off",
        "left",
        "circle-minus",
    ] {
        out.icon(assets, icon, Rect::new(0., 0., 21.6, 21.6), WHITE);
    }
    out.draw
}

/// Returns whether the card is focused (see batch_cards).
fn tile(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    app: &App,
    rect: Rect,
    dock: Option<Rect>,
) -> bool {
    let target = if dock.is_some() && state.page == Page::Apps {
        Target::DockApp(app.id.clone())
    } else {
        Target::App(app.id.clone())
    };
    out.control(target.clone(), rect, true);
    let viewport = dock.unwrap_or_else(|| state.content_viewport());
    let top = if state.page == Page::Apps {
        0.
    } else {
        MAIN_TOP
    };
    if rect.y + rect.h < top
        || rect.y > viewport.y + viewport.h
        || rect.x + rect.w + 40. < viewport.x
        || rect.x - 40. > viewport.x + viewport.w
    {
        return false;
    }
    let start = out.draw.len();
    let focused = state.focus == target;
    out.shadow(
        rect,
        APP_CARD_RADIUS,
        if focused { 34. } else { 22. },
        if focused { 14. } else { 9. },
        if focused { 0.4 } else { 0.165 },
    );
    let favorite_color = app_face(
        out,
        assets,
        app,
        rect,
        state.preferences.language,
        APP_CARD_RADIUS,
    );
    if dock.is_none()
        && state
            .preferences
            .favorites(&state.inventory.apps)
            .contains(&app.id)
    {
        favorite_badge(out, assets, rect, favorite_color);
    }
    if state.moving.as_ref() == Some(&app.id) {
        let indicator = Rect::new(
            rect.x + rect.w / 2. - 37.6,
            rect.y + rect.h - 33.6,
            75.2,
            24.,
        );
        out.shape(indicator, 16., c(0x101318, 0.79));
        let arrow_size = 16.;
        let arrow_padding = 14.;
        out.icon(
            assets,
            "left",
            Rect::new(
                indicator.x + arrow_padding,
                indicator.y + (indicator.h - arrow_size) / 2.,
                arrow_size,
                arrow_size,
            ),
            c(0xededed, 1.),
        );
        out.icon(
            assets,
            "arrow",
            Rect::new(
                indicator.x + indicator.w - arrow_padding - arrow_size,
                indicator.y + (indicator.h - arrow_size) / 2.,
                arrow_size,
                arrow_size,
            ),
            c(0xededed, 1.),
        );
    }
    if focused {
        out.ring(rect, APP_CARD_RADIUS);
        if dock.is_none() && state.page == Page::Apps && state.preferences.show_drawer_app_names {
            out.draw.push(drawer_label(assets, app, rect));
        }
    }
    if state.pressed.as_ref() == Some(&target) {
        out.fade(start, 1., 0.85);
    }
    if state.moving.is_some() && state.moving.as_ref() != Some(&app.id) {
        out.fade(start, 0.48, 1.);
    }
    focused
}

/// Reorders consecutive cards' draws (start, end, focused) so equal draws become one GPU
/// batch: unfocused cards' shadows first, then everything else in order, then their 1-px
/// edge borders, then their logos and text (another GPU program; switching costs more
/// than drawing on TV drivers). Logos and text lie inside their own card. An unfocused shadow reaches 22 px past its card and the 1-px border stays
/// inside it, while cards are 26.4 px apart: neither touches another card, so only the
/// order of overlapping shadows in the gaps changes. A focused card stays as it is.
fn batch_cards(draw: &mut Vec<Draw>, cards: &[(usize, usize, bool)]) {
    let (Some(first), Some(last)) = (cards.first(), cards.last()) else {
        return;
    };
    let (begin, end) = (first.0, last.1);
    if cards.windows(2).any(|pair| pair[0].1 != pair[1].0) {
        return;
    }
    let mut items = draw.drain(begin..end);
    let mut shadows = Vec::new();
    let mut body = Vec::new();
    let mut borders = Vec::new();
    let mut overlays = Vec::new();
    for &(start, stop, focused) in cards {
        let mut border_taken = focused;
        for (offset, command) in items.by_ref().take(stop - start).enumerate() {
            match &command {
                Draw::Shadow(..) if !focused && offset == 0 => shadows.push(command),
                Draw::Shape(_, _, width, _) if !border_taken && *width == 1. => {
                    border_taken = true;
                    borders.push(command);
                }
                Draw::Image(path, ..) | Draw::TintedImage(path, ..)
                    if !focused && path.ends_with(".lvec") =>
                {
                    overlays.push(command);
                }
                Draw::Text(..) if !focused => overlays.push(command),
                _ => body.push(command),
            }
        }
    }
    drop(items);
    draw.splice(
        begin..begin,
        shadows
            .into_iter()
            .chain(body)
            .chain(borders)
            .chain(overlays),
    );
}

fn favorite_badge(out: &mut Scene, assets: &Assets, card: Rect, color: Color) {
    let icon = Rect::new(card.x + card.w - 27.2, card.y + 11.2, 16., 16.);
    out.icon(assets, "heart-filled", icon, color);
}

/// Shared card artwork for Home, Apps and Recents. Curated vectors always take
/// precedence over installed artwork, with the same relative logo proportions.
/// App tiles per companion page sheet, laid out on the authored 1920×1080 surface.
pub const SHEET_COLUMNS: usize = 5;
pub const SHEET_TILES: usize = 25;
pub const SHEET_TILE: (f32, f32) = (360., 202.5);
const SHEET_ORIGIN: (f32, f32) = (24., 24.);
const SHEET_PITCH: (f32, f32) = (376., 210.);

pub fn sheet_rect(index: usize) -> Rect {
    let (column, row) = (index % SHEET_COLUMNS, index / SHEET_COLUMNS);
    Rect::new(
        SHEET_ORIGIN.0 + column as f32 * SHEET_PITCH.0,
        SHEET_ORIGIN.1 + row as f32 * SHEET_PITCH.1,
        SHEET_TILE.0,
        SHEET_TILE.1,
    )
}

/// App faces exactly as the TV draws them, in one picture the companion page cuts tiles from.
pub fn app_sheet(state: &State, assets: &Assets, apps: &[&App]) -> Scene {
    let mut out = Scene::new();
    out.shape(Rect::new(0., 0., 1920., 1080.), 0., c(0x1c1f22, 1.));
    for (index, app) in apps.iter().take(SHEET_TILES).enumerate() {
        app_face(
            &mut out,
            assets,
            app,
            sheet_rect(index),
            state.preferences.language,
            APP_CARD_RADIUS,
        );
    }
    out
}

pub(crate) fn app_face(
    out: &mut Scene,
    assets: &Assets,
    app: &App,
    rect: Rect,
    language: Language,
    radius: f32,
) -> Color {
    app_face_inset(out, assets, app, rect, language, radius, rect)
}

/// The card surface extends under its neighbor. Center its artwork on the exposed part.
pub(crate) fn app_face_inset(
    out: &mut Scene,
    assets: &Assets,
    app: &App,
    rect: Rect,
    language: Language,
    radius: f32,
    visible: Rect,
) -> Color {
    let logo = crate::branding::for_key(&app.brand);
    let artwork = logo
        .is_none()
        .then(|| {
            app.icon
                .as_ref()
                .and_then(|source| assets.artwork.get(source))
        })
        .flatten();
    // The heart's centre is 19.2px below the top, outside the inset installed icon.
    // Bundled and generic surfaces are dark, so their badge remains white.
    let favorite_color = if artwork
        .as_ref()
        .is_some_and(|image| image.dark_badge(19.2 / rect.h))
    {
        c(0x000000, 1.)
    } else {
        c(0xffffff, 1.)
    };
    let installed = artwork.is_some();
    if let Some(image) = artwork {
        out.draw.push(Draw::AppImage(image, rect, radius, [1.; 4]));
    } else {
        out.image(
            assets.path(format!("surfaces/{}.png", app.brand)),
            rect,
            radius,
            false,
        );
        // Calm bright brand surfaces while keeping the logo drawn above intact.
        out.shape(rect, radius, c(0x0b0f14, 0.18));
    }
    if let Some(brand) = logo {
        let (ratio, height) = brand.artwork_size();
        let height = height * rect.h / HOME_TILE_HEIGHT;
        let mut logo_rect = Rect::new(
            rect.x + rect.w * (1. - ratio) / 2.,
            rect.y + (rect.h - height) / 2.,
            rect.w * ratio,
            height,
        );
        if visible.w < rect.w {
            // Ease into the full logo inset as the next card covers 8% of this face.
            let overlap = ((rect.w - visible.w) / (rect.w * 0.08)).min(1.);
            logo_rect.w = logo_rect.w.min(visible.w * (1. - 0.26 * overlap));
            logo_rect.x = visible.center().0 - logo_rect.w / 2.;
        }
        out.image(
            assets.path(format!("logos/{}.lvec", app.brand)),
            logo_rect,
            0.,
            true,
        );
    } else if !installed {
        brand_mark(out, assets, app, visible, language);
    }
    favorite_color
}

fn brand_mark(out: &mut Scene, assets: &Assets, app: &App, rect: Rect, language: Language) {
    let scale = rect.h / HOME_TILE_HEIGHT;
    let rect = Rect::new(
        rect.x / scale,
        rect.y / scale,
        rect.w / scale,
        rect.h / scale,
    );
    let start = out.draw.len();
    let (cx, cy) = rect.center();
    match app.brand.as_str() {
        "plex" => {
            out.text(
                "ple",
                Rect::new(cx - 63., cy - 35.2, 130., 70.4),
                text(70.4, 650, -0.08).leading(1.),
                WHITE,
                false,
            );
            out.text(
                "x",
                Rect::new(cx + 20., cy - 35.2, 60., 70.4),
                text(70.4, 800, -0.08).leading(1.),
                c(0xe6aa25, 1.),
                false,
            );
        }
        "spotify" => {
            out.icon(
                assets,
                "spotify",
                Rect::new(cx - 77., cy - 20., 40., 40.),
                c(0x5ae08c, 1.),
            );
            out.text(
                "Spotify",
                Rect::new(cx - 29., cy - 14.4, 120., 36.),
                text(28.8, 650, -0.04).leading(1.),
                c(0x5ae08c, 1.),
                false,
            );
        }
        "kodi" => {
            out.icon(
                assets,
                "kodi",
                Rect::new(cx - 76., cy - 22.5, 45., 45.),
                WHITE,
            );
            out.text(
                "kodi",
                Rect::new(cx - 18., cy - 24.8, 130., 60.),
                text(49.6, 350, -0.04).leading(1.),
                WHITE,
                false,
            );
        }
        brand => {
            let (icon, label) = match brand {
                "live-tv" => ("tv", language.t("liveTV")),
                "homebrew" => ("coffee", language.t("homebrew")),
                "browser" => ("globe", language.t("browser")),
                "moonlight" => ("moonlight", "Moonlight"),
                "gaming" => ("gaming", app.title.as_str()),
                _ => ("generic", app.title.as_str()),
            };
            let font = if brand == "generic" {
                text(18.4, 500, -0.035).leading(1.35)
            } else {
                text(24., 500, -0.035).leading(1.2)
            };
            let w = (assets.width(label, font) + 54.4).min(rect.w - 32.);
            let label_w = rect.w - 54.4 - 32.;
            let label_h =
                (assets.lines(label, font, label_w) as f32 * font.size * font.line_height)
                    .min(rect.h - 32.);
            out.icon(
                assets,
                icon,
                Rect::new(cx - w / 2., cy - 20.8, 41.6, 41.6),
                WHITE,
            );
            out.text(
                label,
                Rect::new(cx - w / 2. + 54.4, cy - label_h / 2., label_w, label_h),
                font,
                WHITE,
                false,
            );
        }
    }
    if scale != 1. {
        for draw in &mut out.draw[start..] {
            let rect = match draw {
                Draw::Text(_, rect, style, _, _) => {
                    style.size *= scale;
                    rect
                }
                Draw::TintedImage(_, rect, _, _, _) => rect,
                _ => continue,
            };
            *rect = Rect::new(
                rect.x * scale,
                rect.y * scale,
                rect.w * scale,
                rect.h * scale,
            );
        }
    }
}

fn home(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    home_widgets(out, state, assets, now);
    let peek = state.preferences.app_drawer_style == crate::model::AppDrawerStyle::Tvos;
    if peek || state.drawer_visibility > 0. {
        let controls = out.controls.len();
        let start = out.draw.len();
        library_grid(out, state, assets);
        if !peek {
            out.fade(start, state.drawer_content_alpha(), 1.);
        }
        // The Home peek is decorative, including while the drawer settles closed.
        out.controls.truncate(controls);
    }
    favorites_dock(out, state, assets);
}

fn home_grid_cell_rect(position: WidgetPosition) -> Rect {
    let width = (1752. - (HOME_GRID_COLUMNS - 1) as f32 * 24.) / HOME_GRID_COLUMNS as f32;
    let height = (584. - (HOME_GRID_ROWS - 1) as f32 * 24.) / HOME_GRID_ROWS as f32;
    Rect::new(
        84. + f32::from(position.column) * (width + 24.),
        188. + f32::from(position.row) * (height + 24.),
        width,
        height,
    )
}

fn home_widget_rect(widget: HomeWidget, position: WidgetPosition) -> Rect {
    let (width, height) = widget.span();
    let cell = home_grid_cell_rect(position);
    Rect::new(
        cell.x,
        cell.y,
        f32::from(width) * (cell.w + 24.) - 24.,
        f32::from(height) * (cell.h + 24.) - 24.,
    )
}

fn configured_widget_rect(state: &State, widget: HomeWidget, position: WidgetPosition) -> Rect {
    if !widget.is_weather() && !matches!(widget, HomeWidget::Lua(_)) {
        return home_widget_rect(widget, position);
    }
    let (width, height) = state.preferences.widget_span(widget);
    let cell = home_grid_cell_rect(position);
    Rect::new(
        cell.x,
        cell.y,
        f32::from(width) * (cell.w + 24.) - 24.,
        f32::from(height) * (cell.h + 24.) - 24.,
    )
}

mod widget_layout;
use widget_layout::home_widgets;

fn favorites_dock(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let dock = state.favorites_dock_rect();
    let dock_y = state.dock_y();
    let apps = state.dock_apps();
    let card = state.dock_viewport_for(apps.len());
    let left = card.x + HOME_DOCK_PADDING;
    let scroll = if apps.len() > HOME_DOCK_SLOTS {
        state.home_scroll
    } else {
        0.
    };
    // The card extends beyond the content viewport; clip only its scrolling contents.
    out.draw.push(Draw::Clip(None));
    out.shadow(dock, 40., 38., 12., 0.22);
    out.glass(dock, 40.);
    if state.loading && state.inventory.apps.is_empty() {
        for index in 0..6 {
            out.shape(
                Rect::new(
                    84. + index as f32 * HOME_TILE_PITCH,
                    dock_y,
                    HOME_TILE_WIDTH,
                    HOME_TILE_HEIGHT,
                ),
                APP_CARD_RADIUS,
                c(0xffffff, 0.06),
            );
        }
    } else if apps.is_empty() {
        let error = state.error.is_some() && state.inventory.apps.is_empty();
        let favorite_hint = format!("Luma {} → {}", language.t("settings"), language.t("apps"));
        empty(
            out,
            state,
            assets,
            EmptyState {
                rect: Rect::new(84., dock_y - 70., 1752., 258.7),
                icon: if error { "alert" } else { "heart" },
                title: if error {
                    language.t("aLittleHelp")
                } else {
                    language.t("makeFavorites")
                },
                hint: if error {
                    state.error.as_deref().unwrap_or("")
                } else {
                    &favorite_hint
                },
                action: error.then_some(Target::Retry),
            },
        );
    }
    // The favourites scroll inside their glass card and slide under its edges.
    out.draw.push(Draw::Clip(Some(card)));
    let mut cards = Vec::new();
    for (index, app) in apps.iter().enumerate() {
        let start = out.draw.len();
        let focused = tile(
            out,
            state,
            assets,
            app,
            Rect::new(
                left + index as f32 * HOME_TILE_PITCH - scroll,
                dock_y,
                HOME_TILE_WIDTH,
                HOME_TILE_HEIGHT,
            ),
            Some(card),
        );
        cards.push((start, out.draw.len(), focused));
    }
    batch_cards(&mut out.draw, &cards);
    out.draw.push(Draw::Clip(Some(state.content_viewport())));
}

fn paint_weather_icon(
    out: &mut Scene,
    assets: &Assets,
    style: WeatherIconStyle,
    condition: &str,
    rect: Rect,
) {
    if style == WeatherIconStyle::None {
        return;
    }
    let path = assets.path(style.asset(condition));
    if style.monochrome() {
        out.draw
            .push(Draw::TintedImage(path, rect, 0., true, WHITE));
    } else {
        out.image(path, rect, 0., true);
    }
}

fn library(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    if state.drawer_visibility < 1. {
        let controls = out.controls.len();
        home_widgets(out, state, assets, now);
        out.controls.truncate(controls);
    }
    let start = out.draw.len();
    library_grid(out, state, assets);
    if state.preferences.app_drawer_style == crate::model::AppDrawerStyle::Minimal {
        out.fade(start, state.drawer_content_alpha(), 1.);
    }
    // The scrolling grid continues underneath the floating glass and pinned cards.
    favorites_dock(out, state, assets);
}

fn library_grid(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let s = state.scroll;
    let apps = state.drawer_apps();
    let grid_top = if state.page == Page::Apps {
        state.apps_grid_top()
    } else {
        state.drawer_grid_top()
    };
    if state.page == Page::Apps && apps.is_empty() && state.dock_apps().is_empty() {
        let title = if state.loading {
            language.t("findingApps")
        } else {
            language.t("roomForNew")
        };
        let hint = state.error.clone().unwrap_or_default();
        empty(
            out,
            state,
            assets,
            EmptyState {
                rect: Rect::new(84., grid_top + 8. - s, 1752., 304.),
                icon: "grid",
                title,
                hint: &hint,
                action: state.error.as_ref().map(|_| Target::Retry),
            },
        );
    }
    out.draw.push(Draw::Clip(Some(state.apps_viewport())));
    // Show just 24px of the next row on tvOS Home. Ease the extra inset away
    // with the dock lift so the fully opened grid keeps its existing geometry.
    let offset = state.home_grid_peek_offset();
    if state.page == Page::Apps {
        discovery_view::home_rows(out, state, assets, state.home_row_transition_offset());
    }
    let content_peek = state.page == Page::Home
        && state.preferences.app_drawer_style == crate::model::AppDrawerStyle::Tvos
        && {
            let previews = state.content_row_previews();
            discovery_view::home_content_peek(
                out,
                state,
                assets,
                &previews,
                state.home_peek_card_y(),
            )
        };
    if !content_peek {
        let mut y = grid_top;
        // A settled Home only needs the first preview row, not offscreen app artwork.
        let rows = if state.page == Page::Home && state.drawer_visibility == 0. {
            1
        } else {
            usize::MAX
        };
        let mut cards = Vec::new();
        for row in apps.chunks(APPS_COLUMNS).take(rows) {
            let row_height = HOME_TILE_HEIGHT;
            for (column, app) in row.iter().enumerate() {
                let start = out.draw.len();
                let focused = tile(
                    out,
                    state,
                    assets,
                    app,
                    Rect::new(
                        84. + column as f32 * HOME_TILE_PITCH,
                        y - s + offset,
                        HOME_TILE_WIDTH,
                        HOME_TILE_HEIGHT,
                    ),
                    None,
                );
                cards.push((start, out.draw.len(), focused));
                // Reveal/scroll against the final layout, not the moving presentation.
                if let Some(control) = out.controls.last_mut() {
                    control.rect.y = y - s;
                }
            }
            y += row_height
                + if state.preferences.show_drawer_app_names {
                    64.
                } else {
                    38.4
                };
        }
        batch_cards(&mut out.draw, &cards);
    }
    out.draw.push(Draw::Clip(None));
}

/// The update card's title key in Settings › System.
pub fn update_title(state: &State) -> &'static str {
    if matches!(state.update, crate::update::InstallStatus::Failed(_)) {
        "updateError"
    } else if state.available_update.is_some() {
        "updateAvailable"
    } else {
        match state.update_status {
            crate::update::Status::Unchecked => "checkForUpdates",
            crate::update::Status::Checking => "checkingUpdates",
            crate::update::Status::Checked => "latestVersionInstalled",
            crate::update::Status::Failed => "updateCheckFailed",
        }
    }
}

/// The installed version, and the newest one when an update is available.
pub fn update_detail(state: &State, assets: &Assets) -> String {
    let language = state.preferences.language;
    if let Some(latest) = &state.available_update {
        language.format(
            "updateVersions",
            &[("current", assets.version.trim()), ("latest", latest)],
        )
    } else {
        language.format("currentVersion", &[("current", assets.version.trim())])
    }
}

/// The update action's label: check again, install, or the running step.
pub fn update_value(state: &State) -> String {
    use crate::update::{InstallStatus, Status};
    let language = state.preferences.language;
    match &state.update {
        InstallStatus::Idle => {
            if let Some(version) = &state.available_update {
                language.format("installUpdate", &[("version", version)])
            } else {
                language
                    .t(if state.update_status == Status::Checking {
                        "checkingUpdates"
                    } else {
                        "checkAgain"
                    })
                    .to_owned()
            }
        }
        InstallStatus::Downloading(percent) => {
            language.format("updateDownloading", &[("percent", &percent.to_string())])
        }
        InstallStatus::Installing(_) => language.t("updateInstalling").to_owned(),
        InstallStatus::Failed(_) => language.t("updateFailed").to_owned(),
    }
}

struct Row<'a> {
    target: Target,
    rect: Rect,
    title: &'a str,
    icon: Option<&'a str>,
    app: Option<&'a App>,
    value: Option<&'a str>,
    description: Option<&'a str>,
    selected: bool,
    chevron: bool,
}
/// The gradient: on, subtle (uploaded photos only) or off.
fn gradient_value(preferences: &crate::model::Preferences) -> &'static str {
    match (
        preferences.wallpaper_gradient,
        preferences.subtle_photo_gradient,
    ) {
        (false, _) => "stateOff",
        (true, true) => "gradientSubtle",
        (true, false) => "stateOn",
    }
}

fn gradient_value_width(assets: &Assets, language: Language) -> f32 {
    ["stateOn", "gradientSubtle", "stateOff"]
        .into_iter()
        .map(|key| assets.width(language.t(key), text(18.4, 450, 0.)))
        .fold(0., f32::max)
        .ceil()
}

fn rotation_value_width(assets: &Assets, language: Language) -> f32 {
    let style = text(18.4, 450, 0.);
    crate::wallpaper_cycle::Interval::ALL
        .into_iter()
        .map(|interval| assets.width(&interval.label(language), style))
        .fold(assets.width(language.t("stateOff"), style), f32::max)
        .ceil()
}

fn toggle_value_width(assets: &Assets, language: Language) -> f32 {
    ["stateOn", "stateOff"]
        .into_iter()
        .map(|key| assets.width(language.t(key), text(18.4, 450, 0.)))
        .fold(0., f32::max)
        .ceil()
}

impl<'a> Row<'a> {
    fn setting(target: Target, y: f32, title: &'a str) -> Self {
        Self::new(target, Rect::settings_row(y, 72.), title)
    }

    fn new(target: Target, rect: Rect, title: &'a str) -> Self {
        Self {
            target,
            rect,
            title,
            icon: None,
            app: None,
            value: None,
            description: None,
            selected: false,
            chevron: false,
        }
    }

    fn icon(self, icon: Option<&'a str>) -> Self {
        Self { icon, ..self }
    }
    fn value(self, value: Option<&'a str>) -> Self {
        Self { value, ..self }
    }
    fn description(self, description: Option<&'a str>) -> Self {
        Self {
            description,
            ..self
        }
    }
    fn selected(self, selected: bool) -> Self {
        Self { selected, ..self }
    }
    fn chevron(self, chevron: bool) -> Self {
        Self { chevron, ..self }
    }

    fn draw(self, out: &mut Scene, state: &State, assets: &Assets) {
        let focused = state.focus == self.target;
        let capability = (self.target == Target::JellyfinPlayback
            && !state.jellyfin_playback_missing())
        .then(|| state.jellyfin_playback_app().map(|app| app.handoff))
        .flatten();
        let chip_space = capability
            .map(|handoff| capability_chip_width(assets, state.preferences.language, handoff) + 12.)
            .unwrap_or(0.);
        let radius = if self.description.is_some() { 20. } else { 48. };
        if focused {
            out.draw
                .push(Draw::Glass(self.rect, radius, c(0xe5ebf0, 1.)));
            out.border(self.rect, radius, 1.5, c(0xffffff, 0.7));
        } else {
            settings_surface(out, self.rect, radius);
        }
        let color = if focused {
            c(0x2c2c2c, 1.)
        } else {
            c(0xeeeeee, 0.73)
        };
        let mut x = self.rect.x + 24.2;
        if let Some(app) = self.app {
            app_face(
                out,
                assets,
                app,
                Rect::new(x, self.rect.y + 12., 64., 36.),
                state.preferences.language,
                5.,
            );
            x += 80.;
        }
        if let Some(icon) = self.icon {
            out.icon(
                assets,
                icon,
                Rect::new(x, self.rect.y + (self.rect.h - 23.2) / 2., 23.2, 23.2),
                if focused {
                    c(0x444444, 1.)
                } else {
                    c(0xe4e4e4, 0.61)
                },
            );
            x += 39.2;
        }
        let title_y = self.rect.y
            + if self.description.is_some() {
                17.
            } else {
                (self.rect.h - 29.12) / 2.
            };
        let compact_value_width = if matches!(self.target, Target::ConnectionField(_)) {
            Some(400.)
        } else if self.target == Target::WallpaperCycle {
            Some(rotation_value_width(assets, state.preferences.language))
        } else if state.remote_page() && self.value.is_some() && self.icon.is_none() {
            Some(
                mapper_detail_width(assets, self.title) - if self.app.is_some() { 80. } else { 0. },
            )
        } else {
            matches!(
                self.target,
                Target::WallpaperGradient | Target::UpdateNotifications
            )
            .then(|| toggle_value_width(assets, state.preferences.language))
        };
        let right_inset = if let Some(width) = compact_value_width {
            width + 24.2 + 24. + chip_space
        } else if self.value.is_some() {
            210. + chip_space
        } else if matches!(
            self.target,
            Target::UploadWallpaper
                | Target::WallpaperCycle
                | Target::WidgetAdd
                | Target::WidgetReset
        ) {
            24.2
        } else {
            64.
        };
        let title_width = self.rect.w - (x - self.rect.x) - right_inset;
        let title_height = if self.description.is_some() {
            assets.lines(self.title, text(20.8, 550, -0.02), title_width) as f32 * 29.12
        } else {
            29.12
        };
        out.text(
            self.title,
            Rect::new(x, title_y, title_width, title_height),
            text(20.8, 550, -0.02).leading(1.4),
            color,
            false,
        );
        if let Some(description) = self.description {
            let description_width = if capability.is_some() {
                (self.rect.w - (x - self.rect.x) - right_inset).max(80.)
            } else {
                self.rect.w - 100.
            };
            out.text(
                description,
                Rect::new(
                    x,
                    title_y + title_height + 4.8,
                    description_width,
                    (self.rect.h - 34. - title_height - 4.8).max(22.8),
                ),
                text(15.2, 400, 0.).leading(1.5),
                if focused {
                    c(0x555555, 1.)
                } else {
                    c(0xf5f5f5, 0.56)
                },
                false,
            );
        }
        if let Some(value) = self.value {
            let value_width = compact_value_width.unwrap_or(170.);
            let emphasized = matches!(self.target, Target::JellyfinHomeRow(_));
            let value_height = if emphasized { 26. } else { 24. };
            out.text(
                value,
                Rect::new(
                    self.rect.x + self.rect.w
                        - value_width
                        - 24.2
                        - chip_space
                        - if self.chevron { 34.4 } else { 0. },
                    self.rect.y + (self.rect.h - value_height) / 2.,
                    value_width,
                    value_height,
                ),
                if emphasized {
                    text(19.5, 600, 0.).right()
                } else {
                    text(18.4, 450, 0.).right()
                },
                if focused {
                    c(0x444444, 1.)
                } else {
                    c(0xeeeeee, 0.73)
                },
                false,
            );
        }
        if let Some(handoff) = capability {
            let right = self.rect.x + self.rect.w - 24.2 - if self.chevron { 34.4 } else { 0. };
            let _ = draw_capability_chip(
                out,
                assets,
                state.preferences.language,
                handoff,
                right,
                self.rect.y + (self.rect.h - CAPABILITY_CHIP_HEIGHT) / 2.,
                focused,
            );
        }
        if self.chevron || self.selected {
            out.icon(
                assets,
                if self.selected { "check" } else { "right" },
                Rect::new(
                    self.rect.x + self.rect.w - 42.6,
                    self.rect.y + (self.rect.h - 18.4) / 2.,
                    18.4,
                    18.4,
                ),
                if focused {
                    c(0x444444, 1.)
                } else {
                    c(0xe4e4e4, 0.61)
                },
            );
        }
        let scrollable = !matches!(
            self.target,
            Target::UploadWallpaper
                | Target::WallpaperCycle
                | Target::WallpaperGradient
                | Target::WidgetAdd
                | Target::WidgetReset
        );
        out.control(self.target, self.rect, scrollable);
    }
}

fn row(out: &mut Scene, state: &State, assets: &Assets, row: Row<'_>) {
    row.draw(out, state, assets);
}

fn weather_settings(out: &mut Scene, state: &State, assets: &Assets) {
    let config = state.preferences.weather_settings(state.active_weather);
    let language = state.preferences.language;
    let s = state.scroll;
    let city = config.location.as_ref().map(|place| place.name.as_str());
    let style = text(18.4, 450, 0.).leading(1.4);
    let city_lines = city.map_or(1, |city| assets.lines(city, style, 450.));
    let height = (34. + city_lines as f32 * 25.76).max(72.);
    let rect = Rect::settings_row(164.8 - s, height);
    Row::new(Target::WeatherLocation, rect, language.t("location"))
        .icon(Some("location"))
        .chevron(true)
        .draw(out, state, assets);
    if let Some(city) = city {
        out.text(
            city,
            Rect::new(
                rect.x + rect.w - 508.6,
                rect.y + (height - city_lines as f32 * 25.76) / 2.,
                450.,
                city_lines as f32 * 25.76,
            ),
            style.right(),
            if state.focus == Target::WeatherLocation {
                c(0x444444, 1.)
            } else {
                c(0xeeeeee, 0.73)
            },
            false,
        );
    }
    let y = rect.y + height + 12.;
    Row::setting(Target::WeatherTemperature, y, language.t("temperature"))
        .icon(Some("thermometer"))
        .value(Some(config.unit.symbol()))
        .chevron(true)
        .draw(out, state, assets);
    let size_y = if state.active_weather == HomeWidget::WeatherForecast {
        weather_icon_rows(out, state, assets, y + 84.);
        y + 252.
    } else {
        Row::setting(Target::WeatherStyle, y + 84., language.t("weatherStyle"))
            .icon(Some("grid"))
            .value(Some(language.t(config.style.label_key())))
            .chevron(true)
            .draw(out, state, assets);
        y + 168.
    };
    Row::setting(Target::WeatherSize, size_y, language.t("widgetSize"))
        .icon(Some("grid"))
        .value(Some(state.active_weather.weather_size_label(config.small)))
        .draw(out, state, assets);
}

fn weather_preview_checkmark(out: &mut Scene, assets: &Assets, row: Rect) {
    // The preview is inset 20px; keep the check 24px from its top/right edges.
    let badge = Rect::new(row.x + row.w - 80., row.y + 36., 44., 44.);
    out.shape(badge, 22., c(0xffffff, 0.10));
    out.border(badge, 22., 1., c(0xffffff, 0.18));
    out.icon(assets, "check", badge.inset(8.), WHITE);
}

fn weather_icon_settings(out: &mut Scene, state: &State, assets: &Assets) {
    let config = state.preferences.weather_settings(state.active_weather);
    for (index, style) in WeatherIconStyle::ALL.into_iter().enumerate() {
        let rect = Rect::settings_row(164.8 + index as f32 * 216. - state.scroll, 200.);
        Row::new(
            Target::Choice(index),
            rect,
            if style == WeatherIconStyle::None {
                state.preferences.language.t("weatherStyleNoIcon")
            } else {
                style.label()
            },
        )
        .draw(out, state, assets);
        out.shape(
            Rect::new(rect.x + rect.w - 720., rect.y + 20., 700., rect.h - 40.),
            28.,
            c(0x192129, 1.),
        );
        for (position, condition) in ["sun", "partly-cloudy", "rain", "snow", "moon"]
            .into_iter()
            .enumerate()
        {
            paint_weather_icon(
                out,
                assets,
                style,
                condition,
                Rect::new(
                    rect.x + rect.w - 676. + position as f32 * 128.,
                    rect.y + 68.,
                    64.,
                    64.,
                ),
            );
        }
        if style == config.icons {
            weather_preview_checkmark(out, assets, rect);
        }
    }
}

fn weather_icon_rows(out: &mut Scene, state: &State, assets: &Assets, y: f32) {
    let language = state.preferences.language;
    let config = state.preferences.weather_settings(state.active_weather);
    for (index, (target, title, icon, value, chevron)) in [
        (
            Target::WeatherShowIcon,
            "weatherShowIcon",
            "grid",
            language.t(if config.show_icon {
                "stateOn"
            } else {
                "stateOff"
            }),
            false,
        ),
        (
            Target::WeatherIcons,
            "weatherIconStyle",
            "grid",
            if config.icons == WeatherIconStyle::None {
                language.t("weatherStyleNoIcon")
            } else {
                config.icons.label()
            },
            true,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        Row::setting(target, y + index as f32 * 84., language.t(title))
            .icon(Some(icon))
            .value(Some(value))
            .chevron(chevron)
            .draw(out, state, assets);
    }
}

fn weather_style_settings(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let config = state.preferences.weather_settings(state.active_weather);
    let y = 164.8 - state.scroll;
    Row::setting(
        Target::WeatherShowLocation,
        y,
        language.t("weatherShowLocation"),
    )
    .icon(Some("location"))
    .value(Some(language.t(if config.show_location {
        "stateOn"
    } else {
        "stateOff"
    })))
    .draw(out, state, assets);
    weather_icon_rows(out, state, assets, y + 84.);
    for (index, style) in crate::model::WeatherStyle::ALL.into_iter().enumerate() {
        let rect = Rect::settings_row(432.8 + index as f32 * 216. - state.scroll, 200.);
        Row::new(Target::Choice(index), rect, language.t(style.label_key()))
            .draw(out, state, assets);
        // A dark inset keeps the weather preview separate from the row's focus treatment.
        // Match the outer 48px corners with a 20px inset: 48 - 20 = 28.
        let preview = Rect::new(rect.x + rect.w - 720., rect.y + 20., 700., rect.h - 40.);
        out.shape(preview, 28., c(0x192129, 1.));
        widget_layout::preview(out, state, assets, style, preview);
        if style == config.style {
            weather_preview_checkmark(out, assets, rect);
        }
    }
}

fn location_settings(out: &mut Scene, state: &State, assets: &Assets) {
    let config = state.preferences.weather_settings(state.active_weather);
    let language = state.preferences.language;
    let mut y = 164.8 - state.scroll;
    if let Some(place) = &config.location {
        let rect = Rect::settings_row(y, 76.2);
        out.glass(rect, 20.);
        out.border(rect, 20., 1., c(0xffffff, 0.04));
        out.icon(
            assets,
            "location",
            Rect::new(rect.x + 24.2, y + 29.1, 18., 18.),
            c(0xcccccc, 1.),
        );
        out.text(
            &place.name,
            Rect::new(rect.x + 58.2, y + 17., 920., 25.),
            text(18.4, 500, 0.),
            WHITE,
            false,
        );
        out.text(
            place.detail(),
            Rect::new(rect.x + 58.2, y + 42.3, 920., 22.),
            text(14.4, 400, 0.),
            c(0xf5f5f5, 0.56),
            false,
        );
        let clear = Rect::new(rect.x + rect.w - 64.2, y + 18.1, 40., 40.);
        out.shape(clear, 20., c(0x23282c, 0.5));
        out.border(clear, 20., 1., c(0xffffff, 0.07));
        out.icon(assets, "close", clear.inset(12.), WHITE);
        if state.focus == Target::WeatherClear {
            out.border(clear.inset(-2.), 22., 2., c(0xf0f0f0, 0.95));
        }
        out.control(Target::WeatherClear, clear, true);
        y += 96.2;
    }
    let query = Rect::new(SETTINGS_X, y, SETTINGS_WIDTH - 76., 64.);
    let focused = state.focus == Target::WeatherQuery;
    out.glass(query, 48.);
    out.border(
        query,
        48.,
        1.,
        c(0xffffff, if focused { 0.70 } else { 0.07 }),
    );
    if focused {
        out.border(query.inset(-3.), 51., 3., c(0xffffff, 0.063));
    }
    out.icon(
        assets,
        "search",
        Rect::new(query.x + 24.2, y + 21.2, 21.6, 21.6),
        c(0xeeeeee, 0.73),
    );
    let query_text = if state.hardware_editing() && state.keyboard_field == TextField::Location {
        state.editing_display()
    } else {
        state.weather.query.clone()
    };
    out.text(
        if query_text.is_empty() {
            language.t("cityPostcode")
        } else {
            &query_text
        },
        Rect::new(query.x + 59.4, y + 20.9, 950., 24.),
        text(18.4, 400, -0.02),
        c(0xeeeeee, 0.73),
        false,
    );
    out.control(Target::WeatherQuery, query, true);
    let search = Rect::new(SETTINGS_RIGHT - 64., y, 64., 64.);
    out.glass(search, 32.);
    out.border(search, 32., 1., c(0xffffff, 0.07));
    out.icon(
        assets,
        if state.weather.searching {
            "refresh"
        } else {
            "search"
        },
        search.inset(20.8),
        WHITE,
    );
    if state.focus == Target::WeatherSearch {
        out.border(search.inset(-7.), 39., 2., c(0xf0f0f0, 0.95));
    }
    out.control(Target::WeatherSearch, search, true);
    y += 84.;
    if state.weather.searching || state.weather.message.is_some() {
        out.text(
            if state.weather.searching {
                language.t("searching")
            } else {
                language.t(state.weather.message.as_deref().unwrap_or(""))
            },
            Rect::new(SETTINGS_X + 24.2, y, SETTINGS_WIDTH - 48.4, 58.),
            text(16., 400, 0.).leading(1.5),
            c(0xe0e0e0, 0.68),
            false,
        );
    }
    for (index, place) in state.weather.results.iter().enumerate() {
        let detail = place.detail();
        let height = (34.
            + assets.lines(&place.name, text(20.8, 550, -0.02), 992.6) as f32 * 29.12
            + 4.8
            + assets.lines(&detail, text(15.2, 400, 0.), 1020.) as f32 * 22.8)
            .max(90.7);
        let rect = Rect::settings_row(y, height);
        Row::new(Target::WeatherResult(index), rect, &place.name)
            .icon(Some("location"))
            .description(Some(&detail))
            .draw(out, state, assets);
        if state
            .preferences
            .weather_location
            .as_ref()
            .is_some_and(|saved| saved.key() == place.key())
        {
            out.icon(
                assets,
                "check",
                Rect::new(rect.x + rect.w - 42.6, y + (height - 18.4) / 2., 18.4, 18.4),
                if state.focus == Target::WeatherResult(index) {
                    c(0x444444, 1.)
                } else {
                    c(0xe4e4e4, 0.61)
                },
            );
        }
        y += height + 12.;
    }
}

fn attributions(out: &mut Scene, state: &State, assets: &Assets) {
    let field = state.attributions_viewport();
    out.shape(field, 16., c(0x192129, 1.));
    out.border(
        field,
        16.,
        if state.focus == Target::AttributionText && !state.pointer {
            2.
        } else {
            1.
        },
        c(0xffffff, 0.3),
    );
    let viewport = Rect::new(field.x + 28., field.y + 24., field.w - 72., field.h - 48.);
    out.draw.push(Draw::Clip(Some(viewport)));
    let style = text(22., 400, 0.).leading(1.4);
    let mut offset = 24.;
    for line in include_str!("../assets/attributions.txt").lines() {
        let height =
            assets.lines(line, style, viewport.w).max(1) as f32 * style.size * style.line_height;
        let rect = Rect::new(
            viewport.x,
            field.y + offset - state.scroll,
            viewport.w,
            height,
        );
        if !line.is_empty() && rect.y + rect.h > viewport.y && rect.y < viewport.y + viewport.h {
            out.text(line, rect, style, c(0xf5f5f5, 0.9), false);
        }
        offset += height;
    }
    out.draw.push(Draw::Clip(None));
    let height = offset + 24.;
    out.control(
        Target::AttributionText,
        Rect::new(field.x, field.y - state.scroll, field.w, height),
        true,
    );
    if height > field.h {
        let track = Rect::new(field.x + field.w - 16., viewport.y, 4., viewport.h);
        out.shape(track, 2., c(0xffffff, 0.1));
        let thumb = (viewport.h * field.h / height).max(24.);
        let progress = (state.scroll / (height - field.h)).clamp(0., 1.);
        out.shape(
            Rect::new(
                track.x,
                track.y + progress * (track.h - thumb),
                track.w,
                thumb,
            ),
            2.,
            c(0xffffff, 0.65),
        );
    }
}

fn settings(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    settings_content(out, state, assets, now);
    settings_sidebar(out, state, assets);
}

fn settings_sidebar(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    for (position, index) in crate::state::SETTINGS_ORDER.into_iter().enumerate() {
        let key = [
            "interface",
            "background",
            "widgets",
            "system",
            "apps",
            "inputs",
            "controlCenter",
            "webRemote",
            "content",
        ][index];
        let label = language.t(key);
        let rect = Rect::new(
            SETTINGS_MARGIN,
            164.8 + position as f32 * 84.,
            SIDEBAR_WIDTH,
            72.,
        );
        let focused = state.focus == Target::Sidebar(index);
        out.pill(rect, focused, state.section == index);
        let color = if focused {
            c(0x2c2c2c, 1.)
        } else if state.section == index {
            WHITE
        } else {
            c(0xeeeeee, 0.73)
        };
        if state.section == index && state.subpage.is_some() {
            let nested_path = match &state.subpage {
                Some(Subpage::AppDrawerStyle | Subpage::AppSorting) => Some(vec![
                    language.t("appDrawer"),
                    language.t(if state.subpage == Some(Subpage::AppDrawerStyle) {
                        "style"
                    } else {
                        "sorting"
                    }),
                ]),
                Some(Subpage::SwitcherStyle) => Some(vec![
                    language.t("appSwitcher"),
                    language.t("switcherAnimation"),
                ]),
                Some(Subpage::DateFormat) => {
                    Some(vec![language.t("greeting"), language.t("dateFormat")])
                }
                Some(Subpage::ClockFormat) => {
                    Some(vec![language.t("clock"), language.t("clockFormat")])
                }
                Some(Subpage::TimeFormat) => {
                    Some(vec![language.t("clock"), language.t("timeFormat")])
                }
                Some(Subpage::WeatherLocation | Subpage::Temperature | Subpage::WeatherStyle) => {
                    Some(vec![
                        language.t(state.active_weather.key()),
                        language.t(if state.subpage == Some(Subpage::WeatherLocation) {
                            "location"
                        } else if state.subpage == Some(Subpage::Temperature) {
                            "temperature"
                        } else {
                            "weatherStyle"
                        }),
                    ])
                }
                Some(Subpage::WeatherIcons)
                    if state.active_weather == HomeWidget::WeatherForecast =>
                {
                    Some(vec![
                        language.t("weatherForecast"),
                        language.t("weatherIconStyle"),
                    ])
                }
                Some(Subpage::WeatherIcons) => Some(vec![
                    language.t("weather"),
                    language.t("weatherStyle"),
                    language.t("weatherIconStyle"),
                ]),
                Some(Subpage::InputIcons(id)) => Some(vec![
                    state
                        .inventory
                        .inputs
                        .iter()
                        .find(|input| &input.id == id)
                        .map_or(language.t("inputs"), |input| {
                            state.preferences.input_title(input)
                        }),
                    language.t("inputIcon"),
                ]),
                Some(Subpage::WidgetPosition(widget)) => {
                    Some(vec![language.t(widget.key()), language.t("widgetPosition")])
                }
                Some(Subpage::Input(id)) => Some(vec![
                    state
                        .inventory
                        .inputs
                        .iter()
                        .find(|input| &input.id == id)
                        .map_or(language.t("inputs"), |input| {
                            state.preferences.input_title(input)
                        }),
                ]),
                _ => None,
            };
            let sub = match &state.subpage {
                Some(Subpage::Connection(_)) if !state.connections.choices().is_empty() => {
                    language.t("connectionAccount")
                }
                Some(Subpage::Connection(_)) => language.t("advConnection"),
                Some(Subpage::Lua(id)) => state
                    .preferences
                    .lua_widgets
                    .get(id)
                    .map_or(language.t("luaWidgets"), |w| w.manifest.name.as_str()),
                Some(Subpage::Market(kind)) => language.t(kind.key()),
                Some(Subpage::Greeting) => language.t("greeting"),
                Some(Subpage::Weather) => language.t(state.active_weather.key()),
                Some(Subpage::ShortcutEdit { .. }) => language.t("invokeEndpoint"),
                Some(Subpage::Clock) => language.t("clock"),
                Some(Subpage::RemoteShortcut) => language.t("remoteShortcut"),
                Some(Subpage::SwitcherShortcut) => language.t("remoteSwitcher"),
                Some(Subpage::QuickShortcut) => language.t("remoteQuick"),
                Some(Subpage::AdvancedShortcut) => language.t("remoteAdvanced"),
                Some(Subpage::Language) => language.t("language"),
                Some(Subpage::AppSorting) => language.t("sorting"),
                Some(Subpage::AppDrawerStyle) => language.t("style"),
                Some(Subpage::AppDrawer) => language.t("appDrawer"),
                Some(Subpage::AppSwitcher) => language.t("appSwitcher"),
                Some(Subpage::TextRendering) => language.t("textRendering"),
                Some(Subpage::WallpaperRotation) => language.t("wallpaperCycle"),
                Some(Subpage::WebAccess) => language.t("webAccess"),
                Some(Subpage::GuestWifi) => language.t("guestWifi"),
                Some(Subpage::Attributions) => language.t("attributions"),
                Some(Subpage::Jellyfin) => language.t("jellyfin"),
                _ => "",
            };
            let mut path = vec![label];
            path.extend(nested_path.unwrap_or_else(|| vec![sub]));
            // Preserve the current page and its nearest parents instead of
            // shrinking an arbitrarily deep breadcrumb into the sidebar pill.
            let path = &path[path.len().saturating_sub(3)..];
            let gap = 6.;
            let chevron_size = 17.;
            let separators_width = (path.len() - 1) as f32 * (gap * 2. + chevron_size);
            let leaf = text(20.8, 650, -0.02);
            let parent = text(17.4, 500, -0.005);
            let text_width: f32 = path
                .iter()
                .enumerate()
                .map(|(position, part)| {
                    assets.width(
                        part,
                        if position == path.len() - 1 {
                            leaf
                        } else {
                            parent
                        },
                    )
                })
                .sum();
            let scale = ((rect.w - 48.4 - separators_width) / text_width).min(1.);
            let leaf = text(leaf.size * scale, leaf.weight, leaf.tracking);
            let parent = text(parent.size * scale, parent.weight, parent.tracking);
            let muted = if focused {
                c(0x2c2c2c, 0.7)
            } else {
                c(0xeeeeee, 0.73)
            };
            let mut x = rect.x + 24.2;
            for (position, &part) in path.iter().enumerate() {
                if position > 0 {
                    out.icon(
                        assets,
                        "right",
                        Rect::new(x + gap, rect.y + 27., chevron_size, chevron_size),
                        muted,
                    );
                    x += gap * 2. + chevron_size;
                }
                let is_leaf = position == path.len() - 1;
                let style = if is_leaf { leaf } else { parent };
                let width = assets.width(part, style);
                out.text(
                    part,
                    Rect::new(x, rect.y + 23.5, width + 2., 25.),
                    style,
                    if is_leaf { color } else { muted },
                    false,
                );
                x += width;
            }
        } else {
            out.text(
                label,
                Rect::new(rect.x + 24.2, rect.y + 23.5, rect.w - 48.4 - 24.4, 25.),
                text(20.8, 550, -0.02),
                color,
                false,
            );
            if state.section == index {
                out.icon(
                    assets,
                    "right",
                    Rect::new(rect.x + rect.w - 42.6, rect.y + 26.8, 18.4, 18.4),
                    if focused {
                        c(0x2c2c2c, 0.6)
                    } else {
                        c(0xeeeeee, 0.5)
                    },
                );
            }
        }
        out.control(Target::Sidebar(index), rect, false);
    }
}

fn mapper_prompt(out: &mut Scene, state: &State, assets: &Assets) {
    let panel = Rect::new(650., 400., 620., 280.);
    out.controls.clear();
    out.modal = Some(panel);
    out.shape(Rect::new(0., 0., 1920., 1080.), 0., c(0x080b12, 0.70));
    out.shadow(panel, 28., 100., 24., 0.47);
    out.modal_surface(panel, 28.);
    out.border(panel, 28., 1., c(0xffffff, 0.12));
    let badge = Rect::new(916., panel.y + 40., 88., 88.);
    out.shape(badge, 44., c(0xffffff, 0.08));
    out.border(badge, 44., 1., c(0xffffff, 0.10));
    out.icon(assets, "remote-control", badge.inset(18.), WHITE);
    let language = state.preferences.language;
    let hint = crate::button_mapper::discovery_hint(language);
    out.text(
        &hint,
        Rect::new(panel.x, panel.y + 211., panel.w, 32.),
        assets.fit_text(&hint, text(22., 500, 0.), panel.w - 72.),
        c(0xffffff, 0.75),
        true,
    );
    let prompt = language.t("mapperPressButton");
    let style = assets.fit_text(prompt, text(32., 550, -0.02), panel.w - 72.);
    out.text(
        prompt,
        Rect::new(panel.x, panel.y + 154., panel.w, 48.),
        style,
        WHITE,
        true,
    );
}

fn button_mapper(out: &mut Scene, state: &State, assets: &Assets) {
    use crate::button_mapper::{chevron, heading, label, show_rows};
    use magic_mapper_runtime::editor::{HOME_ROWS, PANEL_ROWS};
    let language = state.preferences.language;
    // Leave the Remote rows in place behind the capture modal.
    let listening = state.buttons.listening();
    let root = listening || !state.buttons.nested();
    let Some(m) = &state.buttons.model else {
        return;
    };
    let (title, hint) = heading(m, language);
    let line = |out: &mut Scene, value: &str, y: f32, size: f32| {
        let value: String = value.chars().take(200).collect();
        let (value, style) = assets.fit_line(
            &value.replace(['\n', '\r'], " "),
            text(size, 500, 0.),
            SETTINGS_WIDTH,
            17.,
        );
        out.text(value, Rect::settings_row(y, 40.), style, WHITE, false);
    };
    if !listening && !title.is_empty() {
        line(out, &title, 164., 26.);
    }
    if !listening && !hint.is_empty() {
        line(out, &hint, 201., 20.);
    }
    if !listening && !show_rows(m) {
        if root {
            // Reserve the first row without making a pending action focusable.
            let rect = Rect::settings_row(164.8, 60.);
            settings_surface(out, rect, 48.);
            out.shape(
                Rect::new(rect.x + 24., rect.y + 22., 156., 16.),
                8.,
                c(0xeeeeee, 0.16),
            );
        }
        return;
    }
    if let Some(k) = &m.keyboard {
        line(out, &label(language, &m.error), 253., 19.);
        line(
            out,
            &label(language, k.field["label"].as_str().unwrap_or_default()),
            310.,
            22.,
        );
        let offset = k.value.chars().count().saturating_sub(84);
        line(
            out,
            &format!("{}▏", k.value.chars().skip(offset).collect::<String>()),
            362.,
            22.,
        );
        for (index, key) in k.keys().iter().enumerate() {
            let rect = Rect::new(
                SETTINGS_X + (index % 10) as f32 * 113.,
                435. + (index / 10) as f32 * 76.,
                103.,
                62.,
            );
            let target = Target::Choice(index);
            let focused = state.focus == target;
            out.pill(rect, focused, false);
            let key = label(language, key);
            let style = assets.fit_text(&key, text(20., 550, 0.), 91.);
            out.text(
                key,
                Rect::new(rect.x, rect.y + 18., rect.w, 28.),
                style,
                if focused { c(0x2c2c2c, 1.) } else { WHITE },
                true,
            );
            out.control(target, rect, false);
        }
        return;
    }

    let (pinned, start, count) = m
        .panels
        .last()
        .map_or((2, m.start, HOME_ROWS), |p| (0, p.start, PANEL_ROWS));
    // Fit four shortcuts, the mapper's full scrolling window and both pinned rows.
    let pitch = if root && m.main.len() >= HOME_ROWS + 2 {
        68.
    } else {
        72.
    };
    let mut y = if listening || (title.is_empty() && hint.is_empty()) {
        164.8
    } else if hint.is_empty() {
        230.
    } else {
        270.
    };
    if listening || state.buttons.shortcut_visible() {
        let shortcut = match state.shortcut.as_str() {
            "unknown" if listening => None,
            "unknown" | "busy" => Some(language.t("pleaseWait")),
            key => crate::web_settings::SHORTCUT_OPTIONS
                .iter()
                .find(|&&(v, _)| v == key)
                .map(|&(_, label)| language.t(label)),
        };
        Row::new(
            Target::Setting(crate::state::REMOTE_SHORTCUT_ROW),
            Rect::settings_row(y, 60.),
            language.t("remoteShortcut"),
        )
        .value(shortcut)
        .chevron(true)
        .draw(out, state, assets);
        y += pitch;
        let options = crate::web_settings::switcher_options(language);
        for (row, label, current) in [
            (
                crate::state::SWITCHER_ROW,
                "remoteSwitcher",
                &state.switcher_shortcut,
            ),
            (
                crate::state::QUICK_ROW,
                "remoteQuick",
                &state.quick_shortcut,
            ),
            (
                crate::state::ADVANCED_ROW,
                "remoteAdvanced",
                &state.advanced_shortcut,
            ),
        ] {
            let value = options
                .iter()
                .find(|(key, _)| key == current)
                .map(|(_, label)| label.as_str())
                .unwrap_or_else(|| language.t("shortcutConflict"));
            Row::new(
                Target::Setting(row),
                Rect::settings_row(y, 60.),
                language.t(label),
            )
            .value(Some(value))
            .chevron(true)
            .draw(out, state, assets);
            y += pitch;
        }
    }
    if state.buttons.picking_app() {
        let query = if state.text_input_active() && state.keyboard_field == TextField::MapperSearch
        {
            state.editing_display()
        } else {
            state.buttons.query().to_owned()
        };
        let mut title = language.t("mapperSearch").to_owned();
        if !query.is_empty() {
            title.push_str(" · ");
            title.push_str(&query);
        }
        let (title, _) = assets.fit_line(&title, text(20.8, 550, -0.02), 960., 20.8);
        Row::new(Target::MapperSearch, Rect::settings_row(y, 60.), &title)
            .icon(Some("search"))
            .chevron(true)
            .draw(out, state, assets);
        y += pitch;
        if !state.buttons.has_results() {
            line(out, language.t("mapperNoMatches"), y, 20.);
        }
    }
    // The runtime scrolls back to the first key when selecting Settings (index 0).
    // Keep the last keys in view when navigating down to the footer instead.
    let start = if root
        && m.focus == 0
        && matches!(m.main[0].op, magic_mapper_runtime::editor::Op::Settings)
    {
        m.main.len().saturating_sub(pinned + count)
    } else {
        start
    };
    let window = pinned + start..pinned + start + count;
    for index in
        crate::button_mapper::visible_rows(m).filter(|&i| i < pinned || window.contains(&i))
    {
        let item = &m.rows()[index];
        if (root || index > start) && crate::button_mapper::group_start(m, index) {
            y += 16.;
        }
        let title = crate::button_mapper::row_title(language, &state.inventory, item);
        let detail = match item.op {
            _ if listening => item.detail.clone(),
            magic_mapper_runtime::editor::Op::AddRule(_)
            | magic_mapper_runtime::editor::Op::App(_) => String::new(),
            _ => state.buttons.detail(m, index, language),
        };
        mapper_row(
            out,
            state,
            assets,
            Target::Choice(index),
            y,
            crate::button_mapper::app_id(item),
            &title,
            &detail,
            chevron(m, item),
        );
        y += pitch;
    }
}

fn mapper_detail_width(assets: &Assets, title: &str) -> f32 {
    1010. - assets.width(title, text(20.8, 550, -0.02)).ceil()
}

#[allow(clippy::too_many_arguments)]
fn mapper_row(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    target: Target,
    y: f32,
    app_id: Option<&str>,
    title: &str,
    detail: &str,
    chevron: bool,
) {
    let app = app_id.and_then(|id| state.inventory.apps.iter().find(|app| app.id == id));
    let icon = (app_id == Some(crate::platform::APP_ID)).then_some("luma-mark");
    let offset = if app.is_some() {
        80.
    } else if icon.is_some() {
        40.
    } else {
        0.
    };
    let title = title
        .chars()
        .take(140)
        .collect::<String>()
        .replace(['\n', '\r'], " ");
    let detail = detail
        .chars()
        .take(160)
        .collect::<String>()
        .replace(['\n', '\r'], " ");
    let (title, _) = assets.fit_line(
        &title,
        text(20.8, 550, -0.02),
        if detail.is_empty() {
            1010. - offset
        } else {
            490.
        },
        20.8,
    );
    let (detail, _) = assets.fit_line(
        &detail,
        text(18.4, 450, 0.),
        mapper_detail_width(assets, &title) - offset - 2.,
        18.4,
    );
    let mut row = Row::new(target, Rect::settings_row(y, 60.), &title);
    row.app = app;
    row.icon(icon)
        .value((!detail.is_empty()).then_some(detail.as_str()))
        .chevron(chevron)
        .draw(out, state, assets);
}

fn settings_content(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    let language = state.preferences.language;
    let s = state.scroll;
    if let Some(subpage) = &state.subpage {
        let start = out.draw.len();
        if matches!(
            subpage,
            Subpage::WeatherLocation
                | Subpage::Market(_)
                | Subpage::Weather
                | Subpage::WeatherStyle
                | Subpage::WeatherIcons
                | Subpage::Attributions
                | Subpage::ShortcutEdit { .. }
                | Subpage::Greeting
                | Subpage::Lua(_)
                | Subpage::Connection(_)
                | Subpage::Clock
                | Subpage::WebAccess
                | Subpage::GuestWifi
                | Subpage::AppDrawer
                | Subpage::AppSwitcher
                | Subpage::WidgetPosition(_)
                | Subpage::Jellyfin
        ) {
            match subpage {
                Subpage::Market(kind) => market_settings(out, state, assets, *kind),
                Subpage::WeatherLocation => location_settings(out, state, assets),
                Subpage::Weather => weather_settings(out, state, assets),
                Subpage::WeatherStyle => weather_style_settings(out, state, assets),
                Subpage::WeatherIcons => weather_icon_settings(out, state, assets),
                Subpage::Attributions => attributions(out, state, assets),
                Subpage::ShortcutEdit { draft, .. } => endpoint_settings(out, state, assets, draft),
                Subpage::Greeting => greeting_settings(out, state, assets),
                Subpage::Lua(id) => lua_settings(out, state, assets, *id),
                Subpage::Connection(id) => connection_settings(out, state, assets, *id),
                Subpage::Clock => clock_settings(out, state, assets),
                Subpage::WebAccess => web_access_settings(out, state, assets, now),
                Subpage::GuestWifi => guest_wifi_settings(out, state, assets),
                Subpage::Jellyfin => jellyfin_settings(out, state, assets),
                Subpage::AppSwitcher => {
                    let preferences = &state.preferences;
                    let y = 164.8 - s;
                    Row::setting(Target::SwitcherStyle, y, language.t("switcherAnimation"))
                        .icon(Some("slide-card"))
                        .value(Some(language.t(preferences.switcher_style.label_key())))
                        .chevron(true)
                        .draw(out, state, assets);
                    Row::setting(Target::SwitcherClock, y + 84., language.t("switcherClock"))
                        .icon(Some("clock"))
                        .value(Some(language.t(if preferences.switcher_clock {
                            "stateOn"
                        } else {
                            "stateOff"
                        })))
                        .draw(out, state, assets);
                }
                Subpage::AppDrawer => {
                    for (position, (index, key, icon, value, chevron)) in [
                        (
                            15,
                            "style",
                            "panels-top-left",
                            language.t(state.preferences.app_drawer_style.label_key()),
                            true,
                        ),
                        (
                            10,
                            "sorting",
                            "arrow-up-down",
                            language.t(state.preferences.app_sorting.label_key()),
                            true,
                        ),
                        (
                            14,
                            "showAppNames",
                            "text-cursor-input",
                            language.t(if state.preferences.show_drawer_app_names {
                                "stateOn"
                            } else {
                                "stateOff"
                            }),
                            false,
                        ),
                        (
                            crate::state::SMOOTH_DRAWER_FADE_SETTING,
                            "smoothDrawerFade",
                            "motion",
                            language.t(if state.preferences.smooth_drawer_fade {
                                "stateOn"
                            } else {
                                "stateOff"
                            }),
                            false,
                        ),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        Row::setting(
                            Target::Setting(index),
                            164.8 + position as f32 * 84. - s,
                            language.t(key),
                        )
                        .icon(Some(icon))
                        .value(Some(value))
                        .chevron(chevron)
                        .draw(out, state, assets);
                    }
                }
                Subpage::WidgetPosition(widget) => {
                    widget_position_settings(out, state, assets, *widget)
                }
                _ => unreachable!(),
            }
            if let Some(opened) = state.panel_started {
                out.fade(start, (opened.elapsed().as_secs_f32() / 0.15).min(1.), 1.);
            }
            return;
        }
        let switcher_options;
        let rotation_labels;
        let options: Vec<(&str, Option<&str>, bool)> = match subpage {
            Subpage::WallpaperRotation => {
                rotation_labels = crate::wallpaper_cycle::Interval::ALL.map(|i| i.label(language));
                let selected = state
                    .preferences
                    .wallpaper_cycle
                    .then_some(state.preferences.wallpaper_interval_minutes);
                std::iter::once(language.t("stateOff"))
                    .chain(rotation_labels.iter().map(String::as_str))
                    .zip(crate::wallpaper_cycle::Interval::choices())
                    .map(|(label, interval)| (label, None, interval == selected))
                    .collect()
            }
            Subpage::SwitcherShortcut | Subpage::QuickShortcut | Subpage::AdvancedShortcut => {
                let current = match state.subpage {
                    Some(Subpage::AdvancedShortcut) => &state.advanced_shortcut,
                    Some(Subpage::QuickShortcut) => &state.quick_shortcut,
                    _ => &state.switcher_shortcut,
                };
                switcher_options = crate::web_settings::switcher_options(language);
                switcher_options
                    .iter()
                    .map(|(key, label)| (label.as_str(), None, key == current))
                    .collect()
            }
            Subpage::DateFormat => crate::model::DateFormat::ALL
                .iter()
                .map(|format| {
                    (
                        format.label(language),
                        None,
                        *format == state.preferences.date_format,
                    )
                })
                .collect(),
            Subpage::ClockFormat => crate::model::CLOCK_FORMATS
                .into_iter()
                .map(|(value, key)| {
                    (
                        language.t(key),
                        None,
                        state.preferences.clock_hour_24 == value,
                    )
                })
                .collect(),
            Subpage::TimeFormat => vec![
                ("HH:MM", None, !state.preferences.show_seconds),
                ("HH:MM:SS", None, state.preferences.show_seconds),
            ],
            Subpage::InputIcons(id) => {
                let current = state.preferences.input_icon(id);
                std::iter::once((language.t("inputIconAutomatic"), None, current.is_none()))
                    .chain(
                        crate::model::INPUT_ICONS
                            .iter()
                            .map(|(icon, key)| (language.t(key), None, current == Some(*icon))),
                    )
                    .collect()
            }
            Subpage::Input(id) => {
                let current = state
                    .preferences
                    .input_modes
                    .get(id)
                    .copied()
                    .unwrap_or_default();
                vec![
                    (
                        language.t("stateOn"),
                        Some(language.t("inputAlways")),
                        current == InputMode::On,
                    ),
                    (
                        language.t("stateOff"),
                        Some(language.t("inputNever")),
                        current == InputMode::Off,
                    ),
                    (
                        language.t("stateAuto"),
                        Some(language.t("inputWhenConnected")),
                        current == InputMode::Auto,
                    ),
                ]
            }
            Subpage::Temperature => vec![
                (
                    language.t("celsius"),
                    None,
                    state
                        .preferences
                        .weather_settings(state.active_weather)
                        .unit
                        == Unit::Celsius,
                ),
                (
                    language.t("fahrenheit"),
                    None,
                    state
                        .preferences
                        .weather_settings(state.active_weather)
                        .unit
                        == Unit::Fahrenheit,
                ),
            ],
            Subpage::WeatherLocation
            | Subpage::Weather
            | Subpage::WeatherStyle
            | Subpage::WeatherIcons
            | Subpage::Attributions
            | Subpage::ShortcutEdit { .. }
            | Subpage::Greeting
            | Subpage::Lua(_)
            | Subpage::Connection(_)
            | Subpage::Clock
            | Subpage::WebAccess
            | Subpage::GuestWifi
            | Subpage::AppDrawer
            | Subpage::AppSwitcher
            | Subpage::Market(_)
            | Subpage::Jellyfin => {
                unreachable!()
            }
            Subpage::WidgetPosition(_) => unreachable!(),
            Subpage::RemoteShortcut => crate::web_settings::SHORTCUT_OPTIONS
                .iter()
                .map(|&(key, label)| (language.t(label), None, state.shortcut == key))
                .collect(),
            Subpage::Language => Language::ALL
                .into_iter()
                .map(|option| (option.name(), None, option == language))
                .collect(),
            Subpage::AppDrawerStyle => crate::model::AppDrawerStyle::ALL
                .into_iter()
                .map(|style| {
                    (
                        language.t(style.label_key()),
                        None,
                        style == state.preferences.app_drawer_style,
                    )
                })
                .collect(),
            Subpage::SwitcherStyle => crate::model::SwitcherStyle::ALL
                .into_iter()
                .map(|style| {
                    (
                        language.t(style.label_key()),
                        None,
                        style == state.preferences.switcher_style,
                    )
                })
                .collect(),
            Subpage::AppSorting => crate::model::AppSorting::ALL
                .into_iter()
                .map(|mode| {
                    (
                        language.t(mode.label_key()),
                        None,
                        mode == state.preferences.app_sorting,
                    )
                })
                .collect(),
            Subpage::TextRendering => crate::text_rendering::TextRendering::ALL
                .into_iter()
                .map(|mode| {
                    (
                        language.t(mode.label_key()),
                        Some(language.t("textRenderingRestart")),
                        mode == state.preferences.text_rendering,
                    )
                })
                .collect(),
        };
        let mut top = 164.8;
        if *subpage == Subpage::RemoteShortcut {
            let help = match state.shortcut.as_str() {
                "inactive" => language.t("shortcutInactive"),
                "blocked" => language.t("shortcutBlocked"),
                "conflict" => language.t("shortcutConflict"),
                "unavailable" => language.t("shortcutUnavailable"),
                _ => language.t("remoteShortcutHelp"),
            };
            out.text(
                help,
                Rect::settings_row(top - s, 60.),
                text(20.8, 450, -0.02).leading(1.4),
                c(0xeeeeee, 0.8),
                false,
            );
            top += 68.;
        }
        for (index, (title, description, selected)) in options.into_iter().enumerate() {
            let h = if *subpage == Subpage::RemoteShortcut {
                60.
            } else if description.is_some() {
                90.7
            } else {
                72.
            };
            let icon = if matches!(subpage, Subpage::InputIcons(_)) && index > 0 {
                Some(format!("input-{}", crate::model::INPUT_ICONS[index - 1].0))
            } else {
                None
            };
            Row::new(
                Target::Choice(index),
                Rect::settings_row(top + index as f32 * (h + 12.) - s, h),
                title,
            )
            .icon(icon.as_deref())
            .description(description)
            .selected(selected)
            .draw(out, state, assets);
        }
        if let Subpage::Input(id) = subpage {
            input_name_rows(out, state, assets, id, 164.8 + 3. * 102.7 + 16. - s);
        }
        if let Some(opened) = state.panel_started {
            out.fade(start, (opened.elapsed().as_secs_f32() / 0.15).min(1.), 1.);
        }
        return;
    }
    match state.section {
        APPS_SECTION => {
            out.draw
                .push(Draw::Clip(Some(state.app_settings_viewport())));
            let apps = state.apps();
            let mut y = 164.8;
            let mut cards = Vec::new();
            for row in apps.chunks(3) {
                for (column, app) in row.iter().enumerate() {
                    let rect = Rect::new(SETTINGS_X + column as f32 * 380., y - s, 360., 202.5);
                    let start = out.draw.len();
                    let focused = tile(out, state, assets, app, rect, None);
                    if state.preferences.hidden.contains(&app.id) {
                        let badge = Rect::new(rect.x + 12., rect.y + 12., 30., 30.);
                        out.shape(badge, 15., c(0x202020, 0.85));
                        out.icon(assets, "eye-off", badge.inset(6.), WHITE);
                    }
                    cards.push((start, out.draw.len(), focused));
                }
                y += 226.5;
            }
            // As in the drawer: shadows, faces, borders, then logos, in fewer program switches.
            batch_cards(&mut out.draw, &cards);
            out.draw.push(Draw::Clip(None));
        }
        0 => {
            for (position, (index, key, icon, value, chevron)) in [
                (1, "clock", "clock", None, true),
                (4, "language", "language", Some(language.name()), true),
                (
                    11,
                    "uiSounds",
                    "volume",
                    Some(language.t(if state.preferences.ui_sounds {
                        "stateOn"
                    } else {
                        "stateOff"
                    })),
                    false,
                ),
                (13, "appDrawer", "grid", None, true),
                (
                    crate::state::APP_SWITCHER_SETTING,
                    "appSwitcher",
                    "recent",
                    None,
                    true,
                ),
                (
                    2,
                    "reducedMotion",
                    "motion",
                    Some(if state.preferences.reduced_motion {
                        language.t("stateOn")
                    } else {
                        language.t("stateOff")
                    }),
                    false,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                Row::setting(
                    Target::Setting(index),
                    164.8 + position as f32 * 84. - s,
                    language.t(key),
                )
                .icon(Some(icon))
                .value(value)
                .chevron(chevron)
                .draw(out, state, assets);
            }
        }
        1 => {
            let actions_start = out.draw.len();
            let upload_label = language.t("uploadWallpaper");
            let upload_width = (assets.width(upload_label, text(20.8, 550, -0.02)) + 88.)
                .ceil()
                .min(520.);
            let cycle_label = language.t("wallpaperCycle");
            let interval_label = state.preferences.wallpaper_interval_minutes.label(language);
            let gradient_label = language.t("wallpaperGradient");
            let label_style = text(20.8, 550, -0.02);
            let gradient =
                assets.width(gradient_label, label_style) + gradient_value_width(assets, language);
            let cycle =
                assets.width(cycle_label, label_style) + rotation_value_width(assets, language);
            // Share the remaining toolbar space after the upload button and two gaps.
            let width = (gradient.max(cycle) + 111.6)
                .ceil()
                .min((SETTINGS_WIDTH - upload_width - 40.) / 2.);
            Row::new(
                Target::WallpaperCycle,
                Rect::new(SETTINGS_RIGHT - width, 164.8, width, 64.),
                cycle_label,
            )
            .icon(Some(if state.preferences.wallpaper_cycle {
                "refresh"
            } else {
                "refresh-off"
            }))
            .value(Some(if state.preferences.wallpaper_cycle {
                &interval_label
            } else {
                language.t("stateOff")
            }))
            .draw(out, state, assets);
            Row::new(
                Target::WallpaperGradient,
                Rect::new(SETTINGS_RIGHT - 2. * width - 20., 164.8, width, 64.),
                gradient_label,
            )
            .icon(Some(if state.preferences.wallpaper_gradient {
                "eye"
            } else {
                "eye-off"
            }))
            .value(Some(language.t(gradient_value(&state.preferences))))
            .draw(out, state, assets);
            Row::new(
                Target::UploadWallpaper,
                Rect::new(
                    SETTINGS_RIGHT - 2. * width - 40. - upload_width,
                    164.8,
                    upload_width,
                    64.,
                ),
                upload_label,
            )
            .icon(Some("upload"))
            .draw(out, state, assets);
            // Fixed actions sit above the gallery, without cutting off scrolling cards.
            let actions = out.draw.split_off(actions_start);
            for index in 0..state.background_count() {
                let id = state.background_id(index).unwrap();
                let custom = state.wallpapers.iter().find(|item| item.id == id);
                let rect = Rect::new(
                    SETTINGS_X + (index % 3) as f32 * 380.,
                    252.8 + (index / 3) as f32 * 226.5 - s,
                    360.,
                    202.5,
                );
                out.shadow(rect, 16., 15., 3., 0.13);
                out.image(
                    custom.map_or_else(
                        || assets.path(format!("thumbnails/{id}.jpg")),
                        |item| item.thumbnail(),
                    ),
                    rect,
                    16.,
                    false,
                );
                out.border(rect, 16., 1., c(0xffffff, 0.086));
                if state.preferences.background == id {
                    out.border(rect.inset(-2.), 18., 2., c(0xdedede, 1.));
                    out.border(rect.inset(-7.), 23., 3., c(0xdedede, 0.10));
                    let check = Rect::new(rect.x + rect.w - 28., rect.y + rect.h - 28., 21.6, 21.6);
                    out.shape(check, 10.8, c(0xf3f3f3, 1.));
                    out.icon(assets, "check", check.inset(3.6), c(0x333333, 1.));
                }
                if state.focus == Target::Background(index) {
                    out.ring(rect, 16.);
                }
                out.control(Target::Background(index), rect, true);
            }
            out.draw.extend(actions);
        }
        crate::state::CONTENT_SECTION => {
            let status_key = match state.jellyfin_status() {
                crate::state::JellyfinStatus::Connected => "connected",
                crate::state::JellyfinStatus::NotConnected => "jellyfinNotConnected",
                crate::state::JellyfinStatus::SessionExpired => "jellyfinSessionExpired",
            };
            let description = if state.jellyfin_connected() {
                format!(
                    "{} · {}",
                    state.jellyfin_server_name(),
                    state.jellyfin_account_name()
                )
            } else {
                let hint_key =
                    if state.jellyfin_status() == crate::state::JellyfinStatus::SessionExpired {
                        "jellyfinSignInAgainHint"
                    } else {
                        "jellyfinConnectHint"
                    };
                language.t(hint_key).to_owned()
            };
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::ContentJellyfin,
                    rect: Rect::new(640., 164.8 - s, 1120., 90.7),
                    title: language.t("jellyfin"),
                    icon: Some("tv"),
                    value: Some(language.t(status_key)),
                    description: Some(&description),
                    selected: false,
                    chevron: true,
                },
            );
        }
        INPUTS_SECTION => inputs_settings(out, state, assets),
        WIDGETS_SECTION => {
            widget_grid(out, state, assets, None);
            let actions = [
                (Target::WidgetReset, "resetWidgets", "refresh"),
                (Target::WidgetAdd, "addWidget", "grid"),
            ]
            .map(|(target, key, icon)| {
                let width = (assets.width(language.t(key), text(20.8, 550, -0.02)) + 88.)
                    .ceil()
                    .min(500.);
                (target, key, icon, width)
            });
            let mut x =
                SETTINGS_RIGHT - actions.iter().map(|(_, _, _, width)| width).sum::<f32>() - 20.;
            for (target, key, icon, width) in actions {
                Row::new(target, Rect::new(x, 164.8, width, 64.), language.t(key))
                    .icon(Some(icon))
                    .draw(out, state, assets);
                x += width + 20.;
            }
        }
        CONTROL_CENTER_SECTION => {
            for (position, (target, key, icon, enabled)) in [
                (
                    Target::Setting(crate::state::WEB_ACCESS_SETTING),
                    "webAccess",
                    "link",
                    state.preferences.web_access,
                ),
                (
                    Target::GuestWifiSettings,
                    "guestWifi",
                    "wifi",
                    state.preferences.guest_wifi,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                Row::setting(target, 164.8 + position as f32 * 84. - s, language.t(key))
                    .icon(Some(icon))
                    .value(Some(language.t(if enabled {
                        "stateOn"
                    } else {
                        "stateOff"
                    })))
                    .chevron(true)
                    .draw(out, state, assets);
            }
        }
        crate::state::REMOTE_SECTION => button_mapper(out, state, assets),
        SYSTEM_SECTION => {
            let start = out.draw.len();
            let rect = Rect::settings_row(164.8 - s, 220.);
            let title = update_title(state);
            settings_surface(out, rect, 20.);
            out.text(
                language.t(title),
                Rect::new(rect.x + 24.2, rect.y + 24., rect.w - 48.4, 34.),
                text(24., 550, -0.02).leading(1.4),
                WHITE,
                false,
            );
            out.text(
                update_detail(state, assets),
                Rect::new(rect.x + 24.2, rect.y + 74., rect.w - 48.4, 32.),
                text(20.8, 450, -0.02).leading(1.4),
                c(0xeeeeee, 0.73),
                false,
            );
            let notifications_label = language.t("updateNotifications");
            // Match Row's side padding, icon slot and gap before the On/Off value.
            let notifications_width = (assets.width(notifications_label, text(20.8, 550, -0.02))
                + toggle_value_width(assets, language)
                + 111.6)
                .ceil();
            let action_width = rect.w - 48. - 16. - notifications_width;
            Row::new(
                state.update_target(),
                Rect::new(rect.x + 24., rect.y + 132., action_width, 64.),
                &update_value(state),
            )
            .icon(Some(if state.available_update.is_some() {
                "arrow"
            } else {
                "refresh"
            }))
            .draw(out, state, assets);
            Row::new(
                Target::UpdateNotifications,
                Rect::new(
                    rect.x + rect.w - 24. - notifications_width,
                    rect.y + 132.,
                    notifications_width,
                    64.,
                ),
                notifications_label,
            )
            .icon(Some("bell"))
            .value(Some(language.t(
                if state.preferences.update_notifications {
                    "stateOn"
                } else {
                    "stateOff"
                },
            )))
            .draw(out, state, assets);
            let mut y = rect.y + rect.h + 24.;
            for (target, title, icon, value, chevron) in [
                (
                    Target::WhatsNew,
                    language.t("whatsNew"),
                    "sparkles",
                    None,
                    true,
                ),
                (
                    Target::WhatsNewAutomatic,
                    language.t("whatsNewAutomatic"),
                    "bell",
                    Some(language.t(if state.preferences.show_whats_new {
                        "stateOn"
                    } else {
                        "stateOff"
                    })),
                    false,
                ),
                (
                    Target::Setting(7),
                    language.t("textRendering"),
                    "type",
                    Some(language.t(state.preferences.text_rendering.label_key())),
                    true,
                ),
                (
                    Target::Setting(3),
                    language.t(if state.loading {
                        "refreshNotice"
                    } else {
                        "refreshApps"
                    }),
                    "refresh",
                    None,
                    false,
                ),
                (
                    Target::Setting(9),
                    language.t("resetIconCache"),
                    "refresh",
                    None,
                    false,
                ),
                (
                    Target::Setting(TV_INPUT_ROW),
                    language.t("tvInput"),
                    "tv-input",
                    match state.tv_input {
                        TvInput::Known(true) => Some(language.t("stateOn")),
                        TvInput::Known(false) => Some(language.t("stateOff")),
                        TvInput::Unknown | TvInput::Busy => Some("…"),
                        TvInput::Unavailable => None,
                    },
                    false,
                ),
                (
                    Target::Setting(5),
                    language.t("quitApp"),
                    "power",
                    None,
                    false,
                ),
                (
                    Target::Attributions,
                    language.t("attributions"),
                    "copyright",
                    None,
                    false,
                ),
            ] {
                // Start a new group for text rendering, maintenance and quitting.
                if matches!(target, Target::Setting(7 | 3 | 5)) {
                    y += 16.;
                }
                Row::new(target, Rect::new(rect.x, y, rect.w, 60.), title)
                    .icon(Some(icon))
                    .value(value)
                    .chevron(chevron)
                    .draw(out, state, assets);
                y += 72.;
            }
            group_row_surfaces(&mut out.draw[start..]);
        }
        _ => {}
    }
}

/// System rows are painted top to bottom. If every glass surface is below all
/// preceding labels and decorations, all glass can share a draw before the labels.
fn group_row_surfaces(commands: &mut [Draw]) {
    let mut bottom: f32 = f32::NEG_INFINITY;
    for command in commands.iter() {
        let Some(bounds) = crate::damage::bounds(command) else {
            return;
        };
        if matches!(command, Draw::Glass(..)) {
            if bounds.y < bottom + 4. {
                return;
            }
        } else {
            bottom = bottom.max(bounds.y + bounds.h);
        }
    }
    commands.sort_by_key(|command| !matches!(command, Draw::Glass(..)));
}

fn inputs_settings(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let s = state.scroll;
    for (index, input) in state.inventory.inputs.iter().enumerate() {
        let mode = state
            .preferences
            .input_modes
            .get(&input.id)
            .copied()
            .unwrap_or_default();
        Row::new(
            Target::InputMode(input.id.clone()),
            Rect::settings_row(164.8 + index as f32 * 102.7 - s, 90.7),
            state.preferences.input_title(input),
        )
        .icon(Some(&input_icon_asset(state, input)))
        .value(Some(language.t(match mode {
            InputMode::On => "stateOn",
            InputMode::Off => "stateOff",
            InputMode::Auto => "stateAuto",
        })))
        .description(Some(&input_status(
            input,
            state.preferences.input_name(input).is_some(),
            language,
        )))
        .chevron(true)
        .draw(out, state, assets);
    }
    let mut y = 164.8 + state.inventory.inputs.len() as f32 * 102.7 + 16. - s;
    if state.inventory.inputs.is_empty() {
        out.text(
            language.t("noInputs"),
            Rect::new(SETTINGS_X + 24., 165. - s, 1000., 26.),
            text(16.8, 400, 0.).leading(1.5),
            c(0xf5f5f5, 0.72),
            false,
        );
        y += 36.;
    }
    Row::setting(
        Target::Setting(3),
        y,
        if state.loading {
            language.t("refreshNotice")
        } else {
            language.t("refreshInputs")
        },
    )
    .icon(Some("refresh"))
    .draw(out, state, assets);
}

fn widget_position_settings(out: &mut Scene, state: &State, assets: &Assets, widget: HomeWidget) {
    widget_grid(out, state, assets, Some(widget));
    let language = state.preferences.language;
    let style = text(20.8, 500, -0.02);
    let mut x = SETTINGS_X;
    for (key, action) in [("← ↑ → ↓", "move"), ("OK", "confirm"), ("", "cancel")] {
        let key_width = if key.is_empty() {
            out.icon(assets, "backspace", Rect::new(x, 184., 28., 28.), WHITE);
            28.
        } else {
            let width = assets.width(key, style);
            out.text(key, Rect::new(x, 184., width, 28.), style, WHITE, false);
            width
        };
        let label = format!("— {}", language.t(action));
        let width = assets.width(&label, style);
        out.text(
            &label,
            Rect::new(x + key_width + 10., 184., width, 28.),
            style,
            c(0xf5f5f5, 0.72),
            false,
        );
        x += key_width + 10. + width + 40.;
    }
}

fn widget_preview_top(_state: &State) -> f32 {
    252.8
}

fn widget_label(state: &State, widget: HomeWidget) -> String {
    let detail = match widget.kind() {
        HomeWidget::Shortcut(i) => state.preferences.shortcut(i).map(|t| t.title.clone()),
        HomeWidget::Lua(i) => state
            .preferences
            .lua_widgets
            .get(&i)
            .map(|w| w.manifest.name.clone()),
        HomeWidget::Weather => state
            .preferences
            .weather_settings(widget)
            .location
            .map(|place| place.name),
        HomeWidget::Crypto | HomeWidget::Stocks => Some(
            crate::markets::settings(&state.preferences, widget)
                .symbol
                .clone(),
        )
        .filter(|symbol| !symbol.is_empty()),
        _ => None,
    };
    detail.unwrap_or_else(|| state.preferences.language.t(widget.key()).to_owned())
}

fn widget_grid(out: &mut Scene, state: &State, assets: &Assets, moving: Option<HomeWidget>) {
    // A scaled Home canvas: cell anchors remain separate hit targets even when
    // the preview widget spans multiple cells. Browsing never changes saved positions.
    let preview = Rect::settings_row(widget_preview_top(state) - state.scroll, 630.);
    let background = state
        .wallpapers
        .iter()
        .find(|item| item.id == state.preferences.background)
        .map_or_else(
            || assets.path(format!("wallpapers/{}.jpg", state.preferences.background)),
            |item| item.image(),
        );
    out.image(background, preview, 20., false);
    out.shape(preview, 20., c(0x111519, 0.35));
    let scale = preview.w / 1920.;
    let map = |rect: Rect| {
        Rect::new(
            preview.x + rect.x * scale,
            preview.y + rect.y * scale,
            rect.w * scale,
            rect.h * scale,
        )
    };
    for cell in 0..HOME_GRID_CELLS {
        let position = WidgetPosition::from_cell(cell).unwrap();
        let rect = map(home_grid_cell_rect(position));
        out.border(rect, 8., 1., c(0xffffff, 0.24));
        out.control(
            if moving.is_some() {
                Target::Choice(cell)
            } else {
                Target::WidgetCell(cell)
            },
            rect,
            false,
        );
    }
    for other in state
        .preferences
        .widgets()
        .into_iter()
        .filter(|other| Some(*other) != moving && state.preferences.has_widget(*other))
    {
        let rect = map(configured_widget_rect(
            state,
            other,
            state.preferences.widget_position(other),
        ));
        out.shape(rect, 8., c(0x69737c, 0.65));
        let (label, style) = assets.fit_line(
            &widget_label(state, other),
            text(22., 500, 0.),
            rect.w - 24.,
            16.,
        );
        out.text(label, rect.inset(12.), style, WHITE, true);
    }
    let Some(widget) = moving else {
        if let Target::WidgetCell(cell) = state.focus
            && let Some(position) = WidgetPosition::from_cell(cell)
        {
            let rect = state.preferences.widget_at(position).map_or_else(
                || map(home_grid_cell_rect(position)),
                |widget| {
                    map(configured_widget_rect(
                        state,
                        widget,
                        state.preferences.widget_position(widget),
                    ))
                },
            );
            out.ring(rect, 8.);
            if state.preferences.widget_at(position).is_none()
                && !state.widget_choices(false).is_empty()
            {
                let (x, y) = rect.center();
                out.shape(Rect::new(x - 9., y - 1.5, 18., 3.), 1.5, WHITE);
                out.shape(Rect::new(x - 1.5, y - 9., 3., 18.), 1.5, WHITE);
            }
        }
        return;
    };
    let saved = state.preferences.widget_position(widget);
    if state.preferences.has_widget(widget) {
        out.border(
            map(configured_widget_rect(state, widget, saved)),
            8.,
            2.,
            c(0xffffff, 0.4),
        );
    }
    let cell = if let Target::Choice(cell) = state.focus {
        cell
    } else {
        state.widget_position_cell
    };
    if let Some(position) = WidgetPosition::from_cell(cell) {
        let valid = state.preferences.can_place_widget(widget, position);
        let rect = if state.preferences.widget_fits(widget, position) {
            map(configured_widget_rect(state, widget, position))
        } else {
            map(home_grid_cell_rect(position))
        };
        out.shape(
            rect,
            8.,
            if valid {
                c(0xdef1ff, 0.25)
            } else {
                c(0xcf5555, 0.45)
            },
        );
        out.border(rect, 8., 3., if valid { WHITE } else { c(0xffa3a3, 1.) });
        let (w, h) = state.preferences.widget_span(widget);
        let (label, style) = assets.fit_line(
            &format!("{}  {w} × {h}", widget_label(state, widget)),
            text(24., 550, 0.),
            rect.w - 24.,
            16.,
        );
        out.text(label, rect.inset(12.), style, WHITE, true);
    }
}

fn market_settings(out: &mut Scene, state: &State, assets: &Assets, kind: HomeWidget) {
    let language = state.preferences.language;
    let config = crate::markets::settings(&state.preferences, kind);
    let editing = state.text_input_active() && state.keyboard_field == TextField::Market(kind);
    let draft = if editing {
        state.editing_display()
    } else {
        config.symbol.clone()
    };
    let (symbol, _) = assets.fit_line(&draft, text(18.4, 450, 0.), 170., 18.4);
    Row::setting(
        Target::MarketSymbol(kind),
        164.8 - state.scroll,
        language.t("marketSymbol"),
    )
    .icon(Some("type"))
    .value(Some(&symbol))
    .chevron(true)
    .draw(out, state, assets);
    if kind.kind() == HomeWidget::Crypto {
        Row::setting(
            Target::MarketCurrency,
            248.8 - state.scroll,
            language.t("marketCurrency"),
        )
        .icon(Some("grid"))
        .value(Some(&config.currency))
        .draw(out, state, assets);
    }
    let crypto = kind.kind() == HomeWidget::Crypto;
    let top = 352.8 - state.scroll;
    if !crypto {
        let search = &state.stock_search;
        let editing = state.text_input_active() && state.keyboard_field == TextField::StockSearch;
        let query = if editing {
            state.editing_display()
        } else {
            search.query.clone()
        };
        let title = if query.is_empty() {
            language.t("stockSearch").to_owned()
        } else {
            format!("{} · {query}", language.t("stockSearch"))
        };
        let (title, _) = assets.fit_line(&title, text(20.8, 550, -0.02), 980., 20.8);
        Row::setting(Target::StockSearch, 248.8 - state.scroll, &title)
            .icon(Some("search"))
            .chevron(true)
            .draw(out, state, assets);
        if !search.query.is_empty() && !editing {
            if search.results.is_empty() {
                let key = if search.searching {
                    "searching"
                } else if search.failed {
                    "stockSearchFailed"
                } else {
                    "stockNoResults"
                };
                out.text(
                    language.t(key),
                    Rect::new(SETTINGS_X + 24., top, 1072., 110.),
                    text(20., 450, 0.),
                    WHITE,
                    false,
                );
            }
            for (i, item) in search.results.iter().enumerate() {
                let style = text(20.8, 550, -0.02);
                let free =
                    1020. - assets.width(&item.symbol, style) - 2. * assets.width(" · ", style);
                let (exchange, _) = assets.fit_line(&item.exchange, style, free.min(350.), 20.8);
                let (name, _) = assets.fit_line(
                    &item.name,
                    style,
                    free - assets.width(&exchange, style),
                    20.8,
                );
                let title = [item.symbol.as_str(), &name, &exchange]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                Row::setting(
                    Target::StockResult(item.symbol.clone()),
                    top + i as f32 * 84.,
                    &title,
                )
                .selected(config.symbol == item.symbol)
                .draw(out, state, assets);
            }
            return;
        }
    }
    let style = text(18., 400, 0.).leading(1.45);
    let notes = [
        ("refresh", language.t("marketRefreshHelp")),
        (
            "clock",
            language.t(if crypto {
                "cryptoDailyBasis"
            } else {
                "stocksDailyBasis"
            }),
        ),
    ];
    let heights = notes.map(|(_, label)| {
        assets.lines(label, style, 1000.) as f32 * style.size * style.line_height
    });
    let panel = Rect::settings_row(top, 96. + heights.iter().sum::<f32>() + 16.);
    out.glass(panel, 20.);
    out.border(panel, 20., 1., c(0xffffff, 0.07));
    out.text(
        if crypto {
            "Coinbase · BTC, ETH"
        } else {
            "Yahoo Finance · AAPL, SAP.DE"
        },
        Rect::new(SETTINGS_X + 24., top + 24., 1072., 28.),
        text(20., 550, -0.02),
        WHITE,
        false,
    );
    let mut y = top + 72.;
    for ((icon, label), height) in notes.into_iter().zip(heights) {
        out.icon(
            assets,
            icon,
            Rect::new(SETTINGS_X + 24., y + 3., 20., 20.),
            c(0xffffff, 0.55),
        );
        out.text(
            label,
            Rect::new(panel.x + 60., y, 1000., height),
            style,
            c(0xf5f5f5, 0.72),
            false,
        );
        y += height + 16.;
    }
}

fn lua_settings(out: &mut Scene, state: &State, assets: &Assets, id: u32) {
    let Some(w) = state.preferences.lua_widgets.get(&id) else {
        return;
    };
    let l = state.preferences.language;
    let mut y = 164.8 - state.scroll;
    if w.manifest.sizes.len() > 1 {
        let value = format!("{} × {}", w.manifest.width, w.manifest.height);
        Row::setting(Target::LuaSize(id), y, l.t("widgetSize"))
            .value(Some(&value))
            .chevron(true)
            .draw(out, state, assets);
        y += 84.;
    }
    let settings = w.values();
    for (i, field) in w.manifest.settings.iter().enumerate() {
        let value = if state.text_input_active() && state.keyboard_field == TextField::Lua(id, i) {
            state.editing_display()
        } else if let Some(on) = field.value(&settings).as_bool() {
            l.t(if on { "stateOn" } else { "stateOff" }).to_owned()
        } else {
            w.value_text(i)
        };
        let (value, _) = assets.fit_line(&value, text(18.4, 450, 0.), 170., 18.4);
        Row::setting(Target::LuaField(id, i), y, &field.label)
            .value(Some(&value))
            .chevron(field.editable())
            .draw(out, state, assets);
        y += 84.;
    }
    if w.manifest.connection.is_some() {
        let ready = state.connections.status(id) == Status::Ready;
        Row::setting(Target::Connection(id), y, l.t("advConnection"))
            .value(Some(l.t(if ready {
                "connected"
            } else {
                "webNotConnected"
            })))
            .chevron(true)
            .draw(out, state, assets);
    }
}

fn connection_settings(out: &mut Scene, state: &State, assets: &Assets, id: u32) {
    use luma_widget_runtime::Server;
    let Some(connection) = state
        .preferences
        .lua_widgets
        .get(&id)
        .and_then(|w| w.manifest.connection.as_ref())
    else {
        return;
    };
    let language = state.preferences.language;
    let account = &state.connections;
    let status = account.status(id);
    let mut y = 164.8 - state.scroll;
    let mut row = |target, label: &str, value: Option<&str>| {
        Row::setting(target, y, label)
            .value(value)
            .chevron(value.is_some())
            .draw(out, state, assets);
        y += 84.;
    };
    if !account.choices().is_empty() {
        for (index, choice) in account.choices().iter().enumerate() {
            row(Target::ConnectionAccount(index), &choice.name, None);
        }
        return;
    }
    let editing = matches!(status, Status::Missing | Status::Expired);
    if editing {
        for field in state.connection_fields(id) {
            let editing =
                state.text_input_active() && state.keyboard_field == TextField::Connection(field);
            let value = if editing {
                state.editing_display()
            } else if state.connection_secret(field) && !account.field(field).is_empty() {
                "••••••••".into()
            } else {
                account.field(field).to_owned()
            };
            let (value, _) = assets.fit_line(&value, text(18.4, 450, 0.), 320., 16.);
            row(
                Target::ConnectionField(field),
                state.connection_label(id, field),
                Some(&value),
            );
        }
        let label = match &connection.login {
            _ if account.busy() => "connectionChecking",
            Some(_) => "connectionSignIn",
            None => "connectionConnect",
        };
        row(Target::ConnectionConnect, language.t(label), None);
    } else {
        if status == Status::Changed {
            row(Target::ConnectionAllow, language.t("connectionAllow"), None);
        }
        row(
            Target::ConnectionDisconnect,
            language.t("connectionDisconnect"),
            None,
        );
    }
    let note = account.error.unwrap_or(match (status, &connection.server) {
        (Status::Changed, _) if connection.mqtt() || connection.login.is_some() => {
            "connectionLoginChanged"
        }
        (Status::Changed, _) => "connectionChanged",
        (Status::Expired, _) => "connectionExpired",
        (Status::Missing, _) if connection.mqtt() => "connectionMqttInfo",
        (Status::Missing, Server::Lan) => "connectionLanInfo",
        (Status::Missing, _) if connection.login.is_some() => "connectionLoginInfo",
        _ => "connectionInfo",
    });
    let server = account.server(id).unwrap_or(match &connection.server {
        Server::Fixed(server) => server,
        Server::Lan => "",
    });
    let mut note = language.t(note).replace("{server}", server);
    if account.error.is_some()
        && let Some(reason) = &account.reason
    {
        note = format!("{note} ({reason})");
    }
    out.text(
        note,
        Rect::new(SETTINGS_X + 24., y + 24., 1040., 180.),
        text(21., 450, -0.02).leading(1.5),
        c(0xffffff, 0.73),
        false,
    );
}

fn greeting_settings(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let editing = state.text_input_active() && state.keyboard_field == TextField::GreetingName;
    let value = if editing {
        state.editing_display()
    } else {
        state.preferences.greeting_name.clone()
    };
    let (name, _) = assets.fit_line(&value, text(18.4, 450, 0.), 170., 18.4);
    for (index, (target, title, value, chevron)) in [
        (
            Target::DateToggle,
            "date",
            language.t(if state.preferences.show_date {
                "stateOn"
            } else {
                "stateOff"
            }),
            false,
        ),
        (
            Target::DateFormat,
            "dateFormat",
            state.preferences.date_format.label(language),
            true,
        ),
        (Target::GreetingName, "name", name.as_str(), true),
        (Target::GreetingNameReset, "clearName", "", false),
    ]
    .into_iter()
    .enumerate()
    {
        Row::setting(
            target,
            164.8 + index as f32 * 84. - state.scroll,
            language.t(title),
        )
        .value(Some(value))
        .chevron(chevron)
        .draw(out, state, assets);
    }
}

fn clock_settings(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    for (index, (target, key, value)) in [
        (
            Target::ClockFormat,
            "clockFormat",
            language.t(match state.preferences.clock_hour_24 {
                None => "stateAuto",
                Some(true) => "hour24",
                Some(false) => "hour12",
            }),
        ),
        (
            Target::ClockTimeFormat,
            "timeFormat",
            if state.preferences.show_seconds {
                "HH:MM:SS"
            } else {
                "HH:MM"
            },
        ),
    ]
    .into_iter()
    .enumerate()
    {
        Row::setting(
            target,
            164.8 + index as f32 * 84. - state.scroll,
            language.t(key),
        )
        .value(Some(value))
        .chevron(true)
        .draw(out, state, assets);
    }
}

fn input_name_rows(out: &mut Scene, state: &State, assets: &Assets, id: &str, y: f32) {
    let language = state.preferences.language;
    let custom = state.preferences.input_names.get(id);
    let editing = state.text_input_active() && state.keyboard_field == TextField::InputName;
    let description = if editing {
        state.editing_display()
    } else {
        custom
            .cloned()
            .unwrap_or_else(|| language.t("inputNameHint").into())
    };
    Row::new(
        Target::InputRename,
        Rect::settings_row(y, 90.7),
        language.t("renameInput"),
    )
    .icon(Some("type"))
    .description(Some(&description))
    .draw(out, state, assets);
    if custom.is_some() {
        Row::setting(Target::InputNameReset, y + 102.7, language.t("clearName"))
            .icon(Some("refresh"))
            .draw(out, state, assets);
    }
    let icon = state.preferences.input_icon(id);
    let label = icon
        .and_then(|icon| {
            crate::model::INPUT_ICONS
                .iter()
                .find(|(known, _)| *known == icon)
        })
        .map_or("inputIconAutomatic", |(_, key)| *key);
    let preview = icon
        .or_else(|| {
            state
                .inventory
                .inputs
                .iter()
                .find(|input| input.id == id)
                .map(|input| input_icon(input, state.preferences.input_name(input)))
        })
        .unwrap_or("hdmi");
    Row::setting(
        Target::InputIcon,
        y + if custom.is_some() { 186.7 } else { 102.7 },
        language.t("inputIcon"),
    )
    .icon(Some(&format!("input-{preview}")))
    .value(Some(language.t(label)))
    .chevron(true)
    .draw(out, state, assets);
}

fn settings_surface(out: &mut Scene, rect: Rect, radius: f32) {
    out.glass(rect, radius);
}

fn jellyfin_settings(out: &mut Scene, state: &State, assets: &Assets) {
    use crate::state::JellyfinAuthStage;
    let language = state.preferences.language;
    let s = state.scroll;
    let status = state.jellyfin_status();
    let connected = status == crate::state::JellyfinStatus::Connected;
    let info = Rect::new(640., 164.8 - s, 1120., 124.);
    out.glass(info, 24.);
    out.border(info, 24., 1., c(0xffffff, 0.10));
    out.icon(
        assets,
        "tv",
        Rect::new(664., info.y + 24., 40., 40.),
        c(0xffffff, 0.92),
    );
    out.text(
        language.t("jellyfin"),
        Rect::new(724., info.y + 16., 560., 38.),
        text(28., 600, -0.02),
        WHITE,
        false,
    );
    let status_key = match status {
        crate::state::JellyfinStatus::Connected => "connected",
        crate::state::JellyfinStatus::NotConnected => "jellyfinNotConnected",
        crate::state::JellyfinStatus::SessionExpired => "jellyfinSessionExpired",
    };
    out.text(
        language.t(status_key),
        Rect::new(info.x + info.w - 260., info.y + 21., 236., 28.),
        text(18.5, 550, 0.).right(),
        if connected {
            c(0xa6e8bd, 1.)
        } else {
            c(0xffffff, 0.74)
        },
        false,
    );
    if connected {
        let server = language.format(
            "jellyfinServerDetail",
            &[
                ("server", &state.jellyfin_server_name()),
                ("url", &state.jellyfin_server_url()),
            ],
        );
        let (server, server_style) =
            assets.fit_line(&server, text(17.5, 500, 0.), info.w - 240., 12.);
        out.text(
            server,
            Rect::new(724., info.y + 58., info.w - 240., 24.),
            server_style,
            c(0xffffff, 0.88),
            false,
        );
        let account = language.format(
            "jellyfinAccountLine",
            &[("account", &state.jellyfin_account_name())],
        );
        let (account, account_style) =
            assets.fit_line(&account, text(16.5, 450, 0.), info.w - 240., 12.);
        out.text(
            account,
            Rect::new(724., info.y + 86., info.w - 240., 22.),
            account_style,
            c(0xffffff, 0.70),
            false,
        );
    } else {
        let hint_key = if status == crate::state::JellyfinStatus::SessionExpired {
            "jellyfinSignInAgainHint"
        } else {
            "jellyfinConnectHint"
        };
        let hint = language.t(hint_key);
        let (hint, hint_style) = assets.fit_line(hint, text(16.5, 450, 0.), info.w - 240., 12.);
        out.text(
            hint,
            Rect::new(724., info.y + 62., info.w - 240., 44.),
            hint_style,
            c(0xffffff, 0.72),
            false,
        );
    }

    if connected {
        let apps = state.jellyfin_playback_apps();
        let app = state.jellyfin_playback_app();
        let playback_missing = state.jellyfin_playback_missing();
        let app_label = if playback_missing {
            language.t("jellyfinNotInstalled").to_owned()
        } else {
            app.map_or_else(
                || language.t("jellyfinNoCompatibleApp").to_owned(),
                |app| app.app_name.to_owned(),
            )
        };
        let handoff = if playback_missing && !apps.is_empty() {
            language.t("jellyfinChooseAnother").to_owned()
        } else {
            app.map_or_else(
                || language.t("jellyfinNoCompatibleApp").to_owned(),
                |app| {
                    language
                        .t(match app.handoff {
                            crate::discovery::playback::Handoff::Item => "jellyfinOpensItem",
                            crate::discovery::playback::Handoff::AppOnly => {
                                "jellyfinOpensAppOnlyNoHandoff"
                            }
                        })
                        .to_owned()
                },
            )
        };
        row(
            out,
            state,
            assets,
            Row {
                app: None,
                target: Target::JellyfinPlayback,
                rect: Rect::new(640., 302.8 - s, 1120., 90.7),
                title: language.t("jellyfinPlaybackApp"),
                icon: Some("tv"),
                value: Some(&app_label),
                description: Some(&handoff),
                selected: false,
                chevron: false,
            },
        );
        out.text(
            language.t("jellyfinHomeRows"),
            Rect::new(640., 412.8 - s, 1120., 32.),
            text(23., 600, -0.02),
            c(0xffffff, 0.88),
            false,
        );
        for (index, (kind, icon)) in [
            (
                crate::discovery::home::JellyfinHomeRow::ContinueWatching,
                "clock",
            ),
            (crate::discovery::home::JellyfinHomeRow::NextUp, "right"),
            (
                crate::discovery::home::JellyfinHomeRow::RecentlyAdded,
                "sparkles",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let enabled = kind.enabled(&state.preferences.jellyfin_home_rows);
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinHomeRow(kind),
                    rect: Rect::new(640., 452.8 + index as f32 * 84. - s, 1120., 72.),
                    title: language.t(kind.label_key()),
                    icon: Some(icon),
                    value: Some(language.t(if enabled { "stateOn" } else { "stateOff" })),
                    description: None,
                    selected: false,
                    chevron: false,
                },
            );
        }
        out.shape(Rect::new(664., 710.8 - s, 1072., 1.), 0., c(0xffffff, 0.14));
        row(
            out,
            state,
            assets,
            Row {
                app: None,
                target: Target::JellyfinSignOut,
                rect: Rect::new(640., 728.8 - s, 1120., 72.),
                title: language.t("jellyfinSignOut"),
                icon: Some("left"),
                value: None,
                description: None,
                selected: false,
                chevron: false,
            },
        );
        row(
            out,
            state,
            assets,
            Row {
                app: None,
                target: Target::JellyfinChangeServer,
                rect: Rect::new(640., 812.8 - s, 1120., 72.),
                title: language.t("jellyfinChangeServer"),
                icon: Some("settings"),
                value: None,
                description: None,
                selected: false,
                chevron: true,
            },
        );
        return;
    }

    let mut y = 302.8;
    let draw_error = |out: &mut Scene, y: &mut f32| {
        if let Some(key) = state.jellyfin_error_key() {
            let value = language.t(key);
            let style = text(17., 500, 0.).leading(1.4);
            let lines = assets.lines(value, style, 1080.).max(1) as f32;
            out.icon(
                assets,
                "alert",
                Rect::new(640., *y + 2., 20., 20.),
                c(0xffc9b8, 0.95),
            );
            out.text(
                value,
                Rect::new(672., *y, 1088., lines * 23.8),
                style,
                c(0xffc9b8, 0.95),
                false,
            );
            *y += lines * 23.8 + 18.;
        }
    };

    match state.jellyfin_stage {
        JellyfinAuthStage::Closed | JellyfinAuthStage::Server | JellyfinAuthStage::Validating => {
            let editing = state.text_input_active()
                && state.keyboard_field == crate::state::TextField::JellyfinServer;
            let display = if editing {
                state.editing_display()
            } else if state.jellyfin_server_input.trim().is_empty() {
                language.t("jellyfinServerAddressHint").to_owned()
            } else {
                state.jellyfin_server_input.clone()
            };
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinServer,
                    rect: Rect::new(640., y - s, 1120., 90.7),
                    title: language.t("jellyfinServerAddress"),
                    icon: Some("link"),
                    value: None,
                    description: Some(&display),
                    selected: false,
                    chevron: false,
                },
            );
            y += 102.7;
            let connect_label = if status == crate::state::JellyfinStatus::SessionExpired {
                language.t("jellyfinSignInAgain")
            } else {
                language.t("jellyfinConnect")
            };
            let validating = language.t("jellyfinValidating");
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinConnect,
                    rect: Rect::new(640., y - s, 1120., 72.),
                    title: connect_label,
                    icon: Some("link"),
                    value: (state.jellyfin_stage == JellyfinAuthStage::Validating)
                        .then_some(validating),
                    description: None,
                    selected: false,
                    chevron: true,
                },
            );
            y += 84.;
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinUsePassword,
                    rect: Rect::new(640., y - s, 1120., 72.),
                    title: language.t("jellyfinUsePasswordInstead"),
                    icon: Some("type"),
                    value: None,
                    description: None,
                    selected: false,
                    chevron: true,
                },
            );
            y += 84.;
            draw_error(out, &mut y);
            let label_style = text(14.5, 600, 0.04);
            if state.jellyfin_discovering {
                out.text(
                    language.t("jellyfinSearchingNetwork"),
                    Rect::new(640., y - s, 1120., 26.),
                    label_style,
                    c(0xffffff, 0.68),
                    false,
                );
            } else {
                if state.jellyfin_discovery_failed {
                    out.text(
                        language.t("jellyfinDiscoveryFailed"),
                        Rect::new(640., y - s, 1120., 26.),
                        label_style,
                        c(0xffc9b8, 0.95),
                        false,
                    );
                    y += 38.;
                } else if state.jellyfin_discovered.is_empty() {
                    out.text(
                        language.t("jellyfinNoServersFound"),
                        Rect::new(640., y - s, 1120., 26.),
                        label_style,
                        c(0xffffff, 0.58),
                        false,
                    );
                    y += 38.;
                } else {
                    out.text(
                        language.t("jellyfinFoundServers"),
                        Rect::new(640., y - s, 1120., 26.),
                        label_style,
                        c(0xffffff, 0.68),
                        false,
                    );
                    y += 40.;
                    for (index, server) in state.jellyfin_discovered.iter().enumerate() {
                        row(
                            out,
                            state,
                            assets,
                            Row {
                                app: None,
                                target: Target::JellyfinDiscovered(index),
                                rect: Rect::new(640., y - s, 1120., 78.),
                                title: &server.server_name,
                                icon: Some("tv"),
                                value: None,
                                description: Some(&server.server_url),
                                selected: false,
                                chevron: true,
                            },
                        );
                        y += 90.;
                    }
                }
                row(
                    out,
                    state,
                    assets,
                    Row {
                        app: None,
                        target: Target::JellyfinRefreshServers,
                        rect: Rect::new(640., y - s, 1120., 68.),
                        title: language.t("jellyfinRefreshServers"),
                        icon: Some("refresh"),
                        value: None,
                        description: None,
                        selected: false,
                        chevron: true,
                    },
                );
            }
        }
        JellyfinAuthStage::QuickConnectStarting
        | JellyfinAuthStage::QuickConnect
        | JellyfinAuthStage::QuickConnectExpired => {
            let expired = state.jellyfin_stage == JellyfinAuthStage::QuickConnectExpired;
            let has_code = !state.jellyfin_quick_code.is_empty();
            let card_height = if has_code { 250. } else { 170. };
            let card = Rect::new(640., y - s, 1120., card_height);
            out.glass(card, 24.);
            out.border(card, 24., 1., c(0xffffff, 0.07));
            if has_code {
                out.text(
                    language.t("jellyfinQuickConnectCode"),
                    Rect::new(card.x + 36., card.y + 22., card.w - 72., 24.),
                    text(18.4, 500, -0.01),
                    c(0xffffff, 0.68),
                    false,
                );
                out.text(
                    &state.jellyfin_quick_code,
                    Rect::new(card.x + 36., card.y + 48., card.w - 72., 62.),
                    text(48., 650, 0.08),
                    WHITE,
                    false,
                );
                let server = language.format(
                    "jellyfinServerDetail",
                    &[
                        ("server", &state.jellyfin_auth_server_name()),
                        ("url", &state.jellyfin_auth_server_url()),
                    ],
                );
                let (server, server_style) =
                    assets.fit_line(&server, text(16., 450, 0.), card.w - 72., 11.);
                out.text(
                    server,
                    Rect::new(card.x + 36., card.y + 124., card.w - 72., 24.),
                    server_style,
                    c(0xffffff, 0.68),
                    false,
                );
                let (instruction, instruction_style) = assets.fit_line(
                    language.t("jellyfinQuickConnectInstructions"),
                    text(16., 450, 0.),
                    card.w - 72.,
                    11.,
                );
                out.text(
                    instruction,
                    Rect::new(card.x + 36., card.y + 156., card.w - 72., 28.),
                    instruction_style,
                    c(0xffffff, 0.68),
                    false,
                );
                out.text(
                    language.t("jellyfinQuickConnectWaiting"),
                    Rect::new(card.x + 36., card.y + 200., card.w - 72., 26.),
                    text(18.4, 500, 0.),
                    c(0x9fe0b5, 1.),
                    false,
                );
            } else {
                let message = language.t(if expired {
                    "jellyfinQuickConnectExpired"
                } else if state.jellyfin_error_key().is_some() {
                    "jellyfinQuickConnectTitle"
                } else {
                    "jellyfinQuickConnectStarting"
                });
                let (message, style) =
                    assets.fit_line(message, text(20.8, 550, -0.01), card.w - 72., 11.);
                out.text(
                    message,
                    Rect::new(card.x + 36., card.y + 62., card.w - 72., 34.),
                    style,
                    if state.jellyfin_error_key().is_some() {
                        WHITE
                    } else {
                        c(0xffffff, 0.78)
                    },
                    false,
                );
                if state.jellyfin_error_key().is_none() {
                    out.text(
                        language.t("jellyfinQuickConnectWaiting"),
                        Rect::new(card.x + 36., card.y + 108., card.w - 72., 26.),
                        text(17.4, 450, 0.),
                        c(0xffffff, 0.56),
                        false,
                    );
                }
            }
            y += card_height + 20.;
            draw_error(out, &mut y);
            if expired || state.jellyfin_error_key().is_some() {
                row(
                    out,
                    state,
                    assets,
                    Row {
                        app: None,
                        target: Target::JellyfinNewCode,
                        rect: Rect::new(640., y - s, 1120., 72.),
                        title: language.t(if expired {
                            "jellyfinNewCode"
                        } else {
                            "jellyfinRetry"
                        }),
                        icon: Some("refresh"),
                        value: None,
                        description: None,
                        selected: false,
                        chevron: true,
                    },
                );
                y += 84.;
            }
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinUsePassword,
                    rect: Rect::new(640., y - s, 1120., 72.),
                    title: language.t("jellyfinUsePasswordInstead"),
                    icon: Some("type"),
                    value: None,
                    description: None,
                    selected: false,
                    chevron: true,
                },
            );
        }
        JellyfinAuthStage::Password | JellyfinAuthStage::PasswordPending => {
            let pending = state.jellyfin_stage == JellyfinAuthStage::PasswordPending;
            let editing_user = state.text_input_active()
                && state.keyboard_field == crate::state::TextField::JellyfinUsername;
            let user_display = if editing_user {
                state.editing_display()
            } else if state.jellyfin_username.trim().is_empty() {
                language.t("jellyfinUsernameHint").to_owned()
            } else {
                state.jellyfin_username.clone()
            };
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinUsername,
                    rect: Rect::new(640., y - s, 1120., 90.7),
                    title: language.t("jellyfinUsername"),
                    icon: Some("type"),
                    value: None,
                    description: Some(&user_display),
                    selected: false,
                    chevron: false,
                },
            );
            y += 102.7;
            let editing_password = state.text_input_active()
                && state.keyboard_field == crate::state::TextField::JellyfinPassword;
            let password_display = if editing_password {
                state.editing_display()
            } else if state.jellyfin_password_mask().is_empty() {
                language.t("jellyfinPasswordHint").to_owned()
            } else {
                state.jellyfin_password_mask()
            };
            let signing_in = language.t("jellyfinSigningIn");
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinPassword,
                    rect: Rect::new(640., y - s, 1120., 90.7),
                    title: language.t("jellyfinPassword"),
                    icon: Some("type"),
                    value: pending.then_some(signing_in),
                    description: Some(&password_display),
                    selected: false,
                    chevron: false,
                },
            );
            y += 102.7;
            row(
                out,
                state,
                assets,
                Row {
                    app: None,
                    target: Target::JellyfinSignIn,
                    rect: Rect::new(640., y - s, 1120., 72.),
                    title: language.t("jellyfinSignIn"),
                    icon: Some("link"),
                    value: None,
                    description: None,
                    selected: false,
                    chevron: true,
                },
            );
            y += 84.;
            draw_error(out, &mut y);
        }
    }
}

fn web_access_settings(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    let language = state.preferences.language;
    let s = state.scroll;
    Row::setting(
        Target::WebAccessPair,
        164.8 - s,
        language.t("webAccessPair"),
    )
    .icon(Some("arrow"))
    .draw(out, state, assets);
    Row::new(
        Target::WebAccessToggle,
        Rect::settings_row(248.8 - s, 90.7),
        language.t("webAccessToggle"),
    )
    .icon(Some("globe"))
    .value(Some(language.t(if state.preferences.web_access {
        "stateOn"
    } else {
        "stateOff"
    })))
    .description(Some(language.t("webAccessToggleHint")))
    .draw(out, state, assets);
    Row::new(
        Target::TvRemoteToggle,
        Rect::settings_row(351.5 - s, 90.7),
        language.t("webTvRemote"),
    )
    .icon(Some("remote-control"))
    .value(Some(language.t(if state.preferences.tv_remote {
        match state.tv_remote {
            crate::tv_remote::Status::Confirm => "webTvRemoteConfirm",
            crate::tv_remote::Status::Denied => "webTvRemoteDenied",
            crate::tv_remote::Status::Unavailable => "webTvRemoteUnavailable",
            _ => "stateOn",
        }
    } else {
        "stateOff"
    })))
    .description(Some(language.t("webTvRemoteHint")))
    .draw(out, state, assets);
    let timestamp = |seconds: u64| {
        let Ok(at) = OffsetDateTime::from_unix_timestamp(seconds as i64) else {
            return "?".to_owned();
        };
        let at = at.to_offset(now.offset());
        format!("{} {:02}:{:02}", at.date(), at.hour(), at.minute())
    };
    for (index, device) in state.web_devices.iter().enumerate() {
        let seen = device.last_seen.max(device.paired);
        let details = language.format(
            if device.verified {
                "webDeviceDetails"
            } else {
                "webDeviceSaved"
            },
            &[
                ("paired", &timestamp(device.paired)),
                ("seen", &timestamp(seen)),
                (
                    "ip",
                    &device
                        .last_ip
                        .map_or_else(|| "-".to_owned(), |ip| ip.to_string()),
                ),
            ],
        );
        Row::new(
            Target::WebAccessDevice(device.id.clone()),
            Rect::settings_row(474.2 + index as f32 * 102.7 - s, 90.7),
            &device.name,
        )
        .icon(Some("circle-minus"))
        .value(Some(language.t("webRemove")))
        .description(Some(&details))
        .draw(out, state, assets);
    }
    if !state.web_devices.is_empty() {
        Row::setting(
            Target::WebAccessRevokeAll,
            486.2 + state.web_devices.len() as f32 * 102.7 - s,
            language.t("webRevokeAll"),
        )
        .icon(Some("circle-minus"))
        .draw(out, state, assets);
    }
}

fn endpoint_settings(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    draft: &crate::model::CustomTile,
) {
    let lang = state.preferences.language;
    let icon = draft.icon();
    let icon_key = crate::model::TILE_ICONS
        .iter()
        .find(|(id, _)| *id == icon)
        .unwrap()
        .1;
    for (index, (target, label, value)) in [
        (Target::ShortcutName, "tileName", draft.title.as_str()),
        (Target::ShortcutUrl, "tileUrl", draft.url.as_str()),
        (
            Target::ShortcutMethod,
            "requestMethod",
            draft.method.label(),
        ),
        (Target::ShortcutIcon, "icon", lang.t(icon_key)),
        (Target::SaveShortcut, "webSave", ""),
    ]
    .into_iter()
    .enumerate()
    {
        let value = if state.text_input_active() && state.keyboard_field.target() == target {
            state.editing_display()
        } else {
            value.to_string()
        };
        let (value, _) = assets.fit_line(&value, text(18.4, 450, 0.), 520., 18.4);
        let mark = (target == Target::ShortcutIcon).then_some(icon);
        Row::setting(
            target,
            164.8 + index as f32 * 84. - state.scroll,
            lang.t(label),
        )
        .value(Some(&value))
        .icon(mark)
        .chevron(index < 4)
        .draw(out, state, assets);
    }
    Row::setting(
        Target::TileEditor,
        164.8 + 5. * 84. - state.scroll,
        lang.t("editTilesElsewhere"),
    )
    .icon(Some("settings"))
    .draw(out, state, assets);
    if let Some(saved) = state.preferences.custom_tile(&draft.id) {
        Row::setting(
            Target::Tile(saved.id.clone()),
            164.8 + 6. * 84. - state.scroll,
            &format!("{} / {}", lang.t("testShortcut"), lang.t("removeTile")),
        )
        .chevron(true)
        .draw(out, state, assets);
    }
}

fn input_icon_asset(state: &State, input: &Input) -> String {
    let prefs = &state.preferences;
    let icon = prefs
        .input_icon(&input.id)
        .unwrap_or_else(|| input_icon(input, prefs.input_name(input)));
    format!("input-{icon}")
}

/// A custom name such as "PS5" can choose the icon; otherwise the TV's label.
pub fn input_icon(input: &Input, custom: Option<&str>) -> &'static str {
    if input.is_usb_storage() {
        return "usb";
    }
    custom
        .map(device_icon)
        .filter(|icon| *icon != "hdmi")
        .unwrap_or_else(|| device_icon(&input.title))
}

fn device_icon(name: &str) -> &'static str {
    // TV labels can append a device category, e.g. "PS5 Game Console".
    // Match short aliases as words so unrelated names do not acquire branding.
    let playstation_alias = name.split(|ch: char| !ch.is_alphanumeric()).any(|word| {
        ["ps1", "ps2", "ps3", "ps4", "ps5"]
            .iter()
            .any(|alias| word.eq_ignore_ascii_case(alias))
    });
    let steam_alias = name
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case("steam"));
    let name = name.to_lowercase().replace(' ', "");
    if playstation_alias
        || name.contains("playstation")
        || ["ps1", "ps2", "ps3", "ps4", "ps5"].contains(&name.as_str())
    {
        "playstation"
    } else if steam_alias {
        "steam"
    } else if name.contains("appletv") {
        "apple-tv"
    } else if name.contains("usb") {
        "usb"
    } else if name.contains("switch2") {
        "switch2"
    } else if name.contains("switch") {
        "switch"
    } else if name.contains("shield") {
        "shield"
    } else if name.contains("xbox") {
        "xbox"
    } else if name.contains("blu-ray") || name.contains("bluray") {
        "blu-ray"
    } else if name.contains("dvd") {
        "dvd"
    } else if name.contains("disk") || name.contains("disc") || name.contains("cdplayer") {
        "disk"
    } else if name.contains("sony") {
        "sony"
    } else if name.contains("console") {
        "console"
    } else if ["pc", "computer", "laptop"]
        .iter()
        .any(|part| name.contains(part))
    {
        "computer"
    } else if ["stream", "fire", "roku"]
        .iter()
        .any(|part| name.contains(part))
    {
        "streamer"
    } else {
        "hdmi"
    }
}
pub(crate) fn input_status_color(input: &Input) -> u32 {
    match (input.connected, input.signal) {
        (Some(true), Some(false)) => 0xf5b84b,
        (Some(true), _) => 0x60e6a0,
        _ => 0x8c949c,
    }
}

/// Detail under an input title: the TV's own label (when connected and not just
/// the port), the port when a custom name replaces it, then the status.
pub fn input_status(input: &Input, renamed: bool, language: Language) -> String {
    let mut parts = vec![];
    if input.connected == Some(true)
        && input.title != input.port
        && (!input.is_usb_storage() || renamed)
    {
        parts.push(input.title.as_str());
    }
    if renamed {
        parts.push(input.port.as_str());
    }
    parts.push(match input.connected {
        Some(false) => language.t("noDevice"),
        None => language.t("externalInput"),
        Some(true) if input.signal == Some(false) => language.t("noSignal"),
        Some(true) => language.t("connected"),
    });
    parts.join(" · ")
}

struct EmptyState<'a> {
    rect: Rect,
    icon: &'a str,
    title: &'a str,
    hint: &'a str,
    action: Option<Target>,
}
fn empty(out: &mut Scene, state: &State, assets: &Assets, content: EmptyState<'_>) {
    let EmptyState {
        rect,
        icon,
        title,
        hint,
        action,
    } = content;
    out.shape(rect, 17.6, c(0xffffff, 0.02));
    out.border(rect, 17.6, 1., c(0xffffff, 0.05));
    let center = rect.x + rect.w / 2.;
    let top = rect.y
        + if action.is_some() {
            33.
        } else {
            (rect.h - 123.2) / 2.
        };
    out.icon(
        assets,
        icon,
        Rect::new(center - 17.6, top, 35.2, 35.2),
        c(0xd8d8d8, 0.60),
    );
    out.text(
        title,
        Rect::new(rect.x + 32., top + 52., rect.w - 64., 31.),
        text(24., 550, -0.035),
        WHITE,
        true,
    );
    out.text(
        hint,
        Rect::new(center - 352., top + 97.6, 704., 64.),
        text(16., 400, 0.).leading(1.6),
        c(0xf5f5f5, 0.72),
        true,
    );
    if let Some(target) = action {
        let label = state.preferences.language.t(if target == Target::Retry {
            "retry"
        } else {
            "exploreApps"
        });
        let width = assets.width(label, text(15.2, 600, 0.)) + 72.;
        let button = Rect::new(center - width / 2., top + 144.8, width, 46.8);
        out.shape(button, 11.2, c(0xededed, 1.));
        if state.focus == target {
            out.border(button.inset(-7.), 18.2, 2., WHITE);
        }
        out.text(
            label,
            Rect::new(button.x + 20.8, button.y + 14.4, button.w - 72., 18.4),
            text(15.2, 600, 0.),
            c(0x242424, 1.),
            false,
        );
        out.icon(
            assets,
            "arrow",
            Rect::new(button.x + button.w - 38.4, button.y + 14.6, 17.6, 17.6),
            c(0x242424, 1.),
        );
        out.control(target, button, true);
    }
}

fn widget_menu(out: &mut Scene, state: &State, assets: &Assets, cell: usize, catalog: bool) {
    // Leave room for both navigation rows on intermediate pages.
    use crate::state::WIDGET_PAGE as PAGE;
    let language = state.preferences.language;
    let widget =
        WidgetPosition::from_cell(cell).and_then(|position| state.preferences.widget_at(position));
    let mut actions = Vec::new();
    let (offset, shortcuts) = match state.overlay {
        Some(Overlay::WidgetCatalog {
            offset, shortcuts, ..
        }) => (offset, shortcuts),
        _ => (0, false),
    };
    let mut total = 0;
    if catalog {
        let available = state.widget_choices(shortcuts);
        total = available.len();
        if offset > 0 {
            actions.push((Target::WidgetPage(offset.saturating_sub(PAGE)), "", "left"));
        }
        for target in available.iter().skip(offset).take(PAGE) {
            let key = match target {
                Target::AddWidget(widget) => widget.key(),
                Target::NewShortcut => "newTile",
                _ => "invokeEndpoint",
            };
            actions.push((target.clone(), key, "grid"));
        }
        if available.len() > offset + PAGE {
            actions.push((Target::WidgetPage(offset + PAGE), "", "right"));
        }
    } else if let Some(widget) = widget {
        if crate::widgets::configurable(&state.preferences, widget) {
            actions.push((Target::ConfigureWidget(widget), "configure", "settings"));
        }
        actions.push((Target::MoveWidget(widget), "move", "left"));
        if widget.is_weather() {
            actions.push((Target::WeatherSize, "widgetSize", "grid"));
        }
        actions.push((Target::RemoveWidget(widget), "removeWidget", "circle-minus"));
    }
    let empty = actions.is_empty();
    if empty {
        actions.push((Target::CloseDialog, "close", "left"));
    }
    let position = WidgetPosition::from_cell(cell).unwrap_or_default();
    let logical = widget.map_or_else(
        || home_grid_cell_rect(position),
        |widget| configured_widget_rect(state, widget, state.preferences.widget_position(widget)),
    );
    let scale = SETTINGS_WIDTH / 1920.;
    let card = Rect::new(
        SETTINGS_X + logical.x * scale,
        widget_preview_top(state) - state.scroll + logical.y * scale,
        logical.w * scale,
        logical.h * scale,
    );
    if !catalog {
        out.shape(card, 8., c(0x69737c, 1.));
        out.border(card, 8., 2., WHITE);
        if let Some(widget) = widget {
            out.text(
                widget_label(state, widget),
                card.inset(12.),
                text(22., 500, 0.),
                WHITE,
                true,
            );
        }
    }
    let height = 92. + actions.len() as f32 * 76.8;
    let x = if card.x + card.w + 552. <= 1836. {
        card.x + card.w + 32.
    } else {
        (card.x - 552.).max(84.)
    };
    let panel = Rect::new(x, card.y.clamp(164., 974. - height), 520., height);
    out.modal = Some(panel);
    out.shadow(panel, 27.2, 120., 25., 0.47);
    out.modal_surface(panel, 27.2);
    out.border(panel, 27.2, 1., c(0xffffff, 0.12));
    let title = language.t(if empty {
        "allWidgetsAdded"
    } else if shortcuts {
        "invokeEndpoint"
    } else if catalog {
        "addWidget"
    } else {
        widget.map_or("widgets", HomeWidget::key)
    });
    let (title, title_style) = assets.fit_line(title, text(24., 600, -0.02), panel.w - 48., 16.);
    out.text(
        title,
        Rect::new(panel.x + 24., panel.y + 24., panel.w - 48., 32.),
        title_style,
        WHITE,
        false,
    );
    for (index, (target, key, icon)) in actions.into_iter().enumerate() {
        let rect = Rect::new(
            panel.x + 16.,
            panel.y + 76. + index as f32 * 76.8,
            panel.w - 32.,
            67.2,
        );
        let focused = state.focus == target;
        let destructive = matches!(target, Target::RemoveWidget(_));
        let color = if focused && !destructive {
            c(0x242424, 1.)
        } else {
            WHITE
        };
        out.shape(
            rect,
            12.,
            if destructive {
                c(0xd63b35, if focused { 1. } else { 0.25 })
            } else {
                c(0xffffff, if focused { 0.96 } else { 0.10 })
            },
        );
        let label = if let Target::WidgetPage(offset) = target {
            format!("{} – {}", offset + 1, (offset + PAGE).min(total))
        } else if let Target::AddWidget(widget @ (HomeWidget::Lua(_) | HomeWidget::Shortcut(_))) =
            &target
        {
            widget_label(state, *widget)
        } else if target == Target::WeatherSize {
            let widget = widget.unwrap();
            let small = state.preferences.weather_settings(widget).small;
            format!("{} · {}", language.t(key), widget.weather_size_label(small))
        } else {
            language.t(key).to_owned()
        };
        let (label, style) = assets.fit_line(&label, text(20.8, 600, -0.02), rect.w - 88., 16.);
        out.text(
            label,
            Rect::new(rect.x + 24., rect.y + 20., rect.w - 88., 28.),
            style,
            color,
            false,
        );
        out.icon(
            assets,
            icon,
            Rect::new(rect.x + rect.w - 45.6, rect.y + 22.8, 21.6, 21.6),
            color,
        );
        out.control(target, rect, false);
    }
}

fn options(out: &mut Scene, state: &State, assets: &Assets, id: &str, anchor: Option<Rect>) {
    let language = state.preferences.language;
    let shortcut = matches!(
        &state.overlay,
        Some(Overlay::Options {
            restore: Target::Tile(_),
            ..
        })
    );
    let background = matches!(state.overlay, Some(Overlay::BackgroundOptions { .. }));
    let app = state.inventory.apps.iter().find(|app| app.id == id);
    let favorite = state
        .preferences
        .favorites(&state.inventory.apps)
        .iter()
        .any(|item| item == id);
    let deletable = if background {
        state.can_delete_background(id) && state.deleting_wallpaper.is_none()
    } else {
        crate::platform::can_uninstall(id)
    };
    let movable = !shortcut
        && !background
        && state.can_move_app()
        && favorite
        && !state.preferences.hidden.iter().any(|item| item == id);
    let height = if shortcut {
        176.
    } else if background {
        if deletable { 176. } else { 99.2 }
    } else if deletable {
        329.6
    } else {
        252.8
    } + if movable { 76.8 } else { 0. };
    let card = anchor.unwrap_or(Rect::new(460., 380., 256., 153.6));
    let x = if card.x + card.w + 32. + 520. <= 1836. {
        card.x + card.w + 32.
    } else {
        (card.x - 552.).max(84.)
    };
    let panel = Rect::new(x, card.y.clamp(164., 974. - height), 520., height);
    // Lift the selected card out of the dimmed grid without moving its hit region.
    if background {
        let path = state
            .wallpapers
            .iter()
            .find(|item| item.id == id)
            .map_or_else(
                || assets.path(format!("thumbnails/{id}.jpg")),
                |item| item.thumbnail(),
            );
        out.image(path, card, 16., false);
        out.border(card, 16., 1., c(0xffffff, 0.086));
    } else if let Some(app) = app.filter(|_| !shortcut) {
        let favorite_color = app_face(out, assets, app, card, language, APP_CARD_RADIUS);
        if favorite {
            favorite_badge(out, assets, card, favorite_color);
        }
    }
    let panel_start = out.draw.len();
    out.modal = Some(panel);
    out.shadow(panel, 27.2, 120., 25., 0.47);
    out.modal_surface(panel, 27.2);
    out.border(panel, 27.2, 1., c(0xffffff, 0.12));
    let hidden = state.preferences.hidden.iter().any(|item| item == id);
    let actions = if shortcut {
        vec![
            (Target::TileTest(id.into()), language.t("testShortcut")),
            (Target::TileRemove(id.into()), language.t("removeTile")),
        ]
    } else if background {
        let mut actions = vec![(Target::UseBackground, language.t("useBackground"))];
        if deletable {
            actions.push((Target::DeleteBackground, language.t("deleteBackground")));
        }
        actions
    } else {
        let mut actions: Vec<_> = vec![
            (Target::OpenApp, language.t("open")),
            (
                Target::Option(0),
                if favorite {
                    language.t("removeFavorite")
                } else {
                    language.t("addFavorite")
                },
            ),
            (
                Target::Option(1),
                language.t(if hidden { "showApp" } else { "hideApp" }),
            ),
            (Target::Option(2), language.t("deleteApp")),
        ]
        .into_iter()
        .take(if deletable { 4 } else { 3 })
        .collect();
        if movable {
            actions.insert(2, (Target::MoveApp, language.t("move")));
        }
        actions
    };
    for (row, (target, label)) in actions.into_iter().enumerate() {
        let rect = Rect::new(
            panel.x + 16.,
            panel.y + 16. + row as f32 * 76.8,
            panel.w - 32.,
            67.2,
        );
        let focused = state.focus == target;
        let destructive = matches!(
            target,
            Target::Option(2) | Target::DeleteBackground | Target::TileRemove(_)
        );
        let label_style = text(20.8, 600, -0.02);
        let label_height = label_style.size * label_style.line_height;
        let label_color = if destructive || !focused {
            WHITE
        } else {
            c(0x242424, 1.)
        };
        out.shape(
            rect,
            12.,
            if destructive {
                c(0xd63b35, if focused { 1. } else { 0.25 })
            } else {
                c(0xffffff, if focused { 0.96 } else { 0.10 })
            },
        );
        out.text(
            label,
            Rect::new(
                rect.x + 24.,
                rect.y + (rect.h - label_height) / 2.,
                rect.w - 88.,
                label_height,
            ),
            label_style,
            label_color,
            false,
        );
        out.icon(
            assets,
            match &target {
                Target::OpenApp | Target::TileTest(_) => "arrow",
                Target::UseBackground => "check",
                Target::MoveApp => "left",
                Target::Option(0) => {
                    if favorite {
                        "heart-filled"
                    } else {
                        "heart"
                    }
                }
                Target::Option(1) => {
                    if hidden {
                        "eye"
                    } else {
                        "eye-off"
                    }
                }
                _ => "circle-minus",
            },
            Rect::new(rect.x + rect.w - 45.6, rect.y + 22.8, 21.6, 21.6),
            label_color,
        );
        out.control(target, rect, false);
    }
    if let Some(opened) = state.panel_started {
        out.fade(
            panel_start,
            (opened.elapsed().as_secs_f32() / 0.12).min(1.),
            1.,
        );
    }
}

fn jellyfin_confirmation(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let sign_out = matches!(state.overlay, Some(Overlay::JellyfinSignOut));
    let title = if sign_out {
        language.t("jellyfinSignOutTitle")
    } else {
        language.t("jellyfinChangeServer")
    };
    let mut body = if sign_out {
        language.t("jellyfinSignOutBody").to_owned()
    } else {
        language.t("jellyfinChangeServerBody").to_owned()
    };
    let error = state.jellyfin_error_key();
    if let Some(key) = error {
        body.push_str("\n\n");
        body.push_str(language.t(key));
    } else if state.jellyfin_signout_pending() {
        body.push_str("\n\n");
        body.push_str(language.t("jellyfinSigningOut"));
    }
    let width = 760.;
    let body_style = text(20.8, 500, -0.02).leading(1.5);
    let body_height = assets.lines(&body, body_style, width - 72.).max(1) as f32 * 31.2;
    let height = 220. + body_height;
    let panel = Rect::new((1920. - width) / 2., (1080. - height) / 2., width, height);
    out.modal = Some(panel);
    out.shadow(panel, 28., 100., 24., 0.47);
    out.modal_surface(panel, 28.);
    out.border(panel, 28., 1., c(0xffffff, 0.12));
    out.text(
        title,
        Rect::new(panel.x + 36., panel.y + 32., width - 72., 44.),
        text(30., 600, -0.025),
        WHITE,
        false,
    );
    out.text(
        &body,
        Rect::new(panel.x + 36., panel.y + 92., width - 72., body_height),
        body_style,
        c(0xf5f5f5, 0.78),
        false,
    );
    for (index, (target, label, destructive)) in [
        (Target::CancelDelete, "cancel", false),
        (
            Target::ConfirmDelete,
            if error.is_some() {
                "jellyfinRetry"
            } else if sign_out {
                "jellyfinSignOut"
            } else {
                "jellyfinChangeServer"
            },
            sign_out,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::new(
            panel.x + 28. + index as f32 * (width / 2. - 4.),
            panel.y + panel.h - 92.,
            width / 2. - 54.,
            64.,
        );
        let focused = state.focus == target;
        out.shape(
            rect,
            14.,
            if destructive {
                c(0xd63b35, if focused { 1. } else { 0.28 })
            } else if focused {
                c(0xe5ebf0, 1.)
            } else {
                c(0xffffff, 0.10)
            },
        );
        if focused && !destructive {
            out.border(rect, 14., 1.5, c(0xffffff, 0.72));
        }
        let label_style = text(20.8, 600, -0.02);
        let label_height = label_style.size * label_style.line_height;
        out.text(
            language.t(label),
            Rect::new(
                rect.x + 16.,
                rect.y + (rect.h - label_height) / 2.,
                rect.w - 32.,
                label_height,
            ),
            label_style,
            if focused && !destructive {
                c(0x242424, 1.)
            } else {
                WHITE
            },
            true,
        );
        out.control(target, rect, false);
    }
}

fn jellyfin_http_consent(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let width = 760.;
    let url = state.jellyfin_auth_server_url();
    let body_style = text(20.8, 500, -0.02).leading(1.5);
    // A 2048-char valid URL otherwise wraps into a modal taller than the TV.
    let (display_url, _) = assets.fit_line(&url, body_style, (width - 72.) * 0.46, body_style.size);
    let body = language.format("jellyfinHttpWarningBody", &[("url", &display_url)]);
    let body_lines = assets.lines(&body, body_style, width - 72.).clamp(1, 6);
    let body_height = body_lines as f32 * 31.2;
    let height = 220. + body_height;
    let panel = Rect::new((1920. - width) / 2., (1080. - height) / 2., width, height);
    out.modal = Some(panel);
    out.shadow(panel, 28., 100., 24., 0.47);
    out.modal_surface(panel, 28.);
    out.border(panel, 28., 1., c(0xffffff, 0.12));
    out.text(
        language.t("jellyfinHttpWarningTitle"),
        Rect::new(panel.x + 36., panel.y + 32., width - 72., 44.),
        text(30., 600, -0.025),
        WHITE,
        false,
    );
    out.text(
        &body,
        Rect::new(panel.x + 36., panel.y + 92., width - 72., body_height),
        body_style,
        c(0xf5f5f5, 0.78),
        false,
    );
    for (index, (target, label)) in [
        (Target::CancelDelete, language.t("cancel")),
        (Target::ConfirmDelete, language.t("jellyfinContinue")),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::new(
            panel.x + 28. + index as f32 * (width / 2. - 4.),
            panel.y + panel.h - 92.,
            width / 2. - 54.,
            64.,
        );
        let focused = state.focus == target;
        out.shape(
            rect,
            14.,
            if focused {
                c(0xe5ebf0, 1.)
            } else {
                c(0xffffff, 0.10)
            },
        );
        if focused {
            out.border(rect, 14., 1.5, c(0xffffff, 0.72));
        }
        let label_style = text(20.8, 600, -0.02);
        let label_height = label_style.size * label_style.line_height;
        out.text(
            label,
            Rect::new(
                rect.x + 16.,
                rect.y + (rect.h - label_height) / 2.,
                rect.w - 32.,
                label_height,
            ),
            label_style,
            if focused { c(0x242424, 1.) } else { WHITE },
            true,
        );
        out.control(target, rect, false);
    }
}

fn update_confirmation(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let width = 880.;
    let style = text(24., 500, -0.02).leading(1.5);
    let keys = [
        "homeChooserUpgradeDefault",
        "homeChooserUpgradeDisable",
        "homeChooserUpgradeInstall",
        "homeChooserUpgradeSelect",
    ];
    let heights =
        keys.map(|key| assets.lines(language.t(key), style, width - 80.).max(1) as f32 * 36.);
    let height = 240. + heights.iter().sum::<f32>() + 60.;
    let panel = Rect::new((1920. - width) / 2., (1080. - height) / 2., width, height);
    out.modal = Some(panel);
    out.shadow(panel, 28., 100., 24., 0.47);
    out.modal_surface(panel, 28.);
    out.border(panel, 28., 1., c(0xffffff, 0.12));
    out.text(
        language.t("homeChooserUpgradeTitle"),
        Rect::new(panel.x + 40., panel.y + 32., width - 80., 48.),
        text(34., 600, -0.03),
        WHITE,
        true,
    );
    let mut y = panel.y + 100.;
    for (key, height) in keys.into_iter().zip(heights) {
        out.text(
            language.t(key),
            Rect::new(panel.x + 40., y, width - 80., height),
            style,
            c(0xf5f5f5, 0.85),
            true,
        );
        y += height + 20.;
    }
    confirmation_actions(
        out,
        state,
        panel,
        [
            (Target::CloseDialog, "close"),
            (Target::ConfirmUpdate, "homeChooserUpgradeConfirm"),
        ],
    );
}

fn confirmation_actions<const N: usize>(
    out: &mut Scene,
    state: &State,
    panel: Rect,
    actions: [(impl Into<Option<Target>>, &str); N],
) {
    let language = state.preferences.language;
    let pitch = (panel.w - 48.) / N as f32;
    for (index, (target, key)) in actions.into_iter().enumerate() {
        let rect = Rect::new(
            panel.x + 32. + index as f32 * pitch,
            panel.y + panel.h - 96.,
            pitch - 16.,
            64.,
        );
        let target = target.into();
        let focused = target.as_ref() == Some(&state.focus);
        out.pill(rect, focused, false);
        let label_style = text(21., 600, -0.02);
        let label_height = label_style.size * label_style.line_height;
        out.text(
            language.t(key),
            Rect::new(
                rect.x + 16.,
                rect.y + (rect.h - label_height) / 2.,
                rect.w - 32.,
                label_height,
            ),
            label_style,
            if target.is_none() {
                c(0xffffff, 0.45)
            } else if focused {
                c(0x242424, 1.)
            } else {
                WHITE
            },
            true,
        );
        if let Some(target) = target {
            out.control(target, rect, false);
        }
    }
}

fn delete_confirmation(out: &mut Scene, state: &State, assets: &Assets, id: &str) {
    let language = state.preferences.language;
    let background = matches!(state.overlay, Some(Overlay::BackgroundDelete { .. }));
    let deleting = if background {
        state.deleting_wallpaper.as_deref() == Some(id)
    } else {
        state.uninstalling.as_deref() == Some(id)
    };
    let warning_key = if background {
        "deleteBackgroundWarning"
    } else {
        "deleteAppWarning"
    };
    let deleting_key = if background {
        "deletingBackground"
    } else {
        "deletingApp"
    };
    let delete_key = if background {
        "deleteBackground"
    } else {
        "deleteApp"
    };
    let title = state
        .inventory
        .apps
        .iter()
        .find(|app| app.id == id)
        .map_or(id, |app| app.title.as_str());
    let warning = language.format(warning_key, &[("app", title)]);
    destructive_confirmation(
        out,
        state,
        assets,
        &warning,
        language.t(deleting_key),
        delete_key,
        deleting,
    );
}

fn destructive_confirmation(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    warning: &str,
    progress: &str,
    confirm_key: &str,
    busy: bool,
) {
    let language = state.preferences.language;
    let body_style = text(20.8, 600, -0.02).leading(1.5);
    // Status changes must not move the confirmation buttons under the pointer.
    let body_height = assets
        .lines(warning, body_style, 568.)
        .max(assets.lines(progress, body_style, 568.))
        .max(1) as f32
        * 31.2;
    let height = 244. + body_height;
    let panel = Rect::new(640., (1080. - height) / 2., 640., height);
    out.modal = Some(panel);
    out.shadow(panel, 28., 100., 24., 0.47);
    out.modal_surface(panel, 28.);
    out.border(panel, 28., 1., c(0xffffff, 0.12));
    out.text(
        if busy { progress } else { warning },
        Rect::new(panel.x + 36., panel.y + 36., 568., body_height),
        body_style,
        c(0xf5f5f5, 0.75),
        true,
    );
    for (index, (target, label)) in [
        (Target::ConfirmDelete, confirm_key),
        (Target::CancelDelete, "cancel"),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = Rect::new(
            panel.x + 28.,
            panel.y + panel.h - 184. + index as f32 * 80.,
            panel.w - 56.,
            68.,
        );
        let focused = state.focus == target;
        let disabled = target == Target::ConfirmDelete && busy;
        let label_style = text(20.8, 600, -0.02);
        let label_height = label_style.size * label_style.line_height;
        out.shape(
            rect,
            14.,
            if index == 0 {
                c(
                    0xd63b35,
                    if disabled {
                        0.15
                    } else if focused {
                        1.
                    } else {
                        0.25
                    },
                )
            } else {
                c(0xffffff, if focused { 0.96 } else { 0.10 })
            },
        );
        out.text(
            language.t(label),
            Rect::new(
                rect.x + 20.,
                rect.y + (rect.h - label_height) / 2.,
                rect.w - 40.,
                label_height,
            ),
            label_style,
            if index == 1 && focused {
                c(0x242424, 1.)
            } else {
                WHITE
            },
            true,
        );
        if !disabled {
            out.control(target, rect, false);
        }
    }
}

fn keyboard(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let panel = Rect::new(350., 290., 1220., 530.);
    out.modal = Some(panel);
    out.shadow(panel, 27.2, 90., 20., 0.45);
    out.modal_surface(panel, 27.2);
    out.border(panel, 27.2, 1., c(0xffffff, 0.12));
    out.text(
        match state.keyboard_field {
            TextField::Lua(id, i) => state
                .preferences
                .lua_widgets
                .get(&id)
                .and_then(|w| w.manifest.settings.get(i))
                .map_or(language.t("luaWidgets"), |f| f.label.as_str()),
            TextField::Location => language.t("cityPostcode"),
            TextField::InputName => language.t("inputName"),
            TextField::GreetingName => language.t("name"),
            TextField::ShortcutName => language.t("tileName"),
            TextField::ShortcutUrl => language.t("tileUrl"),
            TextField::GuestWifiSsid => language.t("guestWifiSsid"),
            TextField::GuestWifiPassword => language.t("guestWifiPassword"),
            TextField::Connection(field) => match state.subpage {
                Some(Subpage::Connection(id)) => state.connection_label(id, field),
                _ => "",
            },
            TextField::Market(_) => language.t("marketSymbol"),
            TextField::JellyfinServer => language.t("jellyfinServerAddress"),
            TextField::JellyfinUsername => language.t("jellyfinUsername"),
            TextField::JellyfinPassword => language.t("jellyfinPassword"),
            TextField::StockSearch => language.t("stockSearch"),
            TextField::MapperSearch => language.t("mapperSearch"),
        },
        Rect::new(389., 324., 1000., 44.),
        text(37.6, 500, -0.055).leading(1.1),
        WHITE,
        false,
    );
    let close = Rect::new(1497., 328., 33.6, 33.6);
    out.icon(assets, "close", close.inset(7.6), WHITE);
    out.control(Target::CloseDialog, close, false);
    if state.focus == Target::CloseDialog {
        out.border(close, 16.8, 2., WHITE);
    }
    // The Latin entry field and keys stay left to right in a mirrored layout.
    let (ltr_draw, ltr_controls) = (out.draw.len(), out.controls.len());
    out.glass(Rect::new(389., 390., 1142., 56.), 28.);
    out.icon(
        assets,
        "search",
        Rect::new(409., 408., 20., 20.),
        c(0xeeeeee, 0.73),
    );
    out.text(
        state.editing_display(),
        Rect::new(446., 406., 1058., 25.),
        text(20.8, 400, -0.02),
        WHITE,
        false,
    );
    for index in 0..KEYS.len() {
        let key = state.keyboard_key(index);
        let label = match key {
            "Space" => language.t("space"),
            "Delete" => language.t("delete"),
            "Clear" => language.t("clear"),
            "Done" => language.t("done"),
            _ => key,
        };
        let rect = Rect::new(
            389. + (index % 10) as f32 * 115.6,
            474. + (index / 10) as f32 * 74.,
            101.6,
            60.,
        );
        let focused = state.focus == Target::Key(index);
        out.pill(rect, focused, false);
        let mut style = text(18.4, 550, -0.02);
        let width = assets.width(label, style);
        if width > rect.w - 12. {
            style.size *= (rect.w - 12.) / width;
        }
        out.text(
            label,
            Rect::new(rect.x, rect.y + 18., rect.w, 25.),
            style,
            if focused { c(0x2c2c2c, 1.) } else { WHITE },
            true,
        );
        out.control(Target::Key(index), rect, false);
    }
    out.keep_ltr(ltr_draw, ltr_controls);
}

fn toast(out: &mut Scene, state: &State, assets: &Assets, notice: &str) {
    let start = out.draw.len();
    let notice = notice.trim_end_matches(['.', '。']);
    let style = text(20.8, 550, -0.02);
    let width = (assets.width(notice, style).ceil() + 42.).clamp(42., 1856.);
    let text_height =
        assets.lines(notice, style, width - 40.) as f32 * style.size * style.line_height;
    let height = 20. + text_height;
    let rect = Rect::new(960. - width / 2., 1080. - 51.2 - height, width, height);
    out.shadow(rect, 16., 18., 4., 0.06);
    out.glass(rect, 16.);
    out.text(
        notice,
        Rect::new(rect.x + 20., rect.y + 10., width - 40., text_height),
        style,
        WHITE,
        true,
    );
    if state.focus == Target::DismissNotice {
        out.border(rect, 16., 2., WHITE);
    }
    if state.overlay.is_none() {
        out.control(Target::DismissNotice, rect, false);
    }
    if !state.preferences.reduced_motion
        && let Some((_, opened)) = &state.notice
    {
        out.fade(start, (opened.elapsed().as_secs_f32() / 0.12).min(1.), 1.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Input, InputMode, Preferences, demo_inventory};

    #[test]
    fn move_arrows_are_centered_in_the_badge_and_app_card() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        state.set_inventory(demo_inventory(), None);
        let app = &state.inventory.apps[0];
        state.moving = Some(app.id.clone());
        for page in [Page::Home, Page::Apps] {
            state.page = page;
            for rect in [
                Rect::new(84., 700., 240., 140.),
                Rect::new(827.4, 400., 280., 160.),
            ] {
                let mut scene = Scene::new();
                tile(&mut scene, &state, &assets, app, rect, Some(rect));
                let indicator = scene
                    .draw
                    .iter()
                    .find_map(|draw| match draw {
                        Draw::Shape(rect, _, _, color) if *color == c(0x101318, 0.79) => {
                            Some(*rect)
                        }
                        _ => None,
                    })
                    .unwrap();
                let arrow = |name: &str| {
                    scene
                        .draw
                        .iter()
                        .find_map(|draw| match draw {
                            Draw::TintedImage(path, rect, ..)
                                if path == &assets.path(format!("ui-icons/{name}.lvec")) =>
                            {
                                Some(*rect)
                            }
                            _ => None,
                        })
                        .unwrap()
                };
                let left = arrow("left");
                let right = arrow("arrow");
                let center = (left.x + right.x + right.w) / 2.;
                assert!((center - indicator.x - indicator.w / 2.).abs() < 0.001);
                assert!((center - rect.x - rect.w / 2.).abs() < 0.001);
                assert!((left.x - indicator.x - 14.).abs() < 0.001);
                assert!(left.x + left.w < right.x);
                for arrow in [left, right] {
                    assert!(
                        (arrow.y + arrow.h / 2. - indicator.y - indicator.h / 2.).abs() < 0.001
                    );
                }
            }
        }
    }

    #[test]
    fn hungarian_home_renders_localized_date_and_honors_date_toggle() {
        let assets = assets();
        let mut state = State::new(Preferences {
            language: Language::Hu,
            ..Default::default()
        });
        state.set_inventory(demo_inventory(), None);
        let now = OffsetDateTime::parse(
            "2026-10-21T20:41:00+02:00",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        assert!(state.preferences.show_date);
        for visible in [true, false] {
            state.preferences.show_date = visible;
            let rendered = scene(&state, &assets, now);
            assert_eq!(
                rendered.draw.iter().any(|draw| matches!(draw,
                    Draw::Text(label, ..) if label == "2026. OKTÓBER 21., SZERDA"
                )),
                visible
            );
        }
    }

    #[test]
    fn header_clock_keeps_every_digit_on_one_line() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        for language in Language::ALL {
            state.preferences.language = language;
            for hour_24 in [false, true] {
                state.preferences.clock_hour_24 = Some(hour_24);
                for seconds in [false, true] {
                    state.preferences.show_seconds = seconds;
                    for (hour, minute, second) in [
                        (0, 0, 0),
                        (1, 11, 1),
                        (11, 31, 0),
                        (12, 0, 0),
                        (20, 41, 38),
                        (23, 59, 59),
                    ] {
                        let now = OffsetDateTime::UNIX_EPOCH
                            .replace_time(time::Time::from_hms(hour, minute, second).unwrap());
                        let expected = language.clock(now, hour_24, seconds);
                        let mut scene = Scene::new();
                        header(&mut scene, &state, &assets, now);
                        let (rect, style) = scene
                            .draw
                            .iter()
                            .find_map(|draw| match draw {
                                Draw::Text(label, rect, style, ..) if label == &expected => {
                                    Some((*rect, *style))
                                }
                                _ => None,
                            })
                            .unwrap();
                        let measured = assets.width(&expected, style);
                        assert!(
                            rect.w >= measured,
                            "{language:?}: {expected} wraps at {}px (needs {measured}px)",
                            rect.w
                        );
                        assert_eq!(style.size, 24.);
                        let button = scene.controls.last().unwrap().rect;
                        assert_eq!(button.x + button.w, 1836.);
                        assert_eq!(button.h, 64.);
                    }
                }
            }
        }
    }

    #[test]
    fn input_dropdown_rows_and_names_fit_every_language() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        let mut inventory = demo_inventory();
        // The longest status per card: renamed, no signal, no device, unknown cable.
        inventory.inputs[0].signal = Some(false);
        inventory.inputs.push(Input {
            id: "com.webos.app.hdmi4".into(),
            title: "HDMI 4".into(),
            port: "HDMI 4".into(),
            connected: None,
            signal: None,
        });
        state.set_inventory(inventory, None);
        state
            .preferences
            .set_input_name("com.webos.app.hdmi1", "PS5");
        // The widest custom name allowed (W is the widest test glyph) must ellipsize.
        let widest = "W".repeat(crate::model::INPUT_NAME_LIMIT);
        state
            .preferences
            .set_input_name("com.webos.app.hdmi2", &widest);
        for id in ["com.webos.app.hdmi3", "com.webos.app.hdmi4"] {
            state
                .preferences
                .input_modes
                .insert(id.into(), InputMode::On);
        }
        for language in Language::ALL {
            state.preferences.language = language;
            let mut scene = Scene::new();
            state.overlay = Some(Overlay::Inputs);
            corner_menu(&mut scene, &state, &assets);
            let cards: Vec<_> = scene
                .controls
                .iter()
                .filter(|control| matches!(control.target, Target::Input(_)))
                .map(|control| control.rect)
                .collect();
            assert_eq!(cards.len(), 4);
            assert!(cards.iter().all(|card| card.x == cards[0].x));
            assert!(
                cards
                    .windows(2)
                    .all(|pair| pair[0].y + pair[0].h < pair[1].y)
            );
            assert!(scene.draw.iter().any(|draw| matches!(
                draw,
                Draw::Text(value, _, style, ..) if value.starts_with('W') && value.ends_with('…')
                    && style.size == 18.
            )));
            for draw in &scene.draw {
                let Draw::Text(value, rect, style, ..) = draw else {
                    continue;
                };
                if !cards.iter().any(|card| {
                    rect.x >= card.x
                        && rect.x + rect.w <= card.x + card.w
                        && rect.y > card.y
                        && rect.y < card.y + card.h
                }) {
                    continue;
                }
                // One line, still readable from the couch.
                assert!(
                    assets.width(value, *style) <= rect.w,
                    "{language:?}: {value}"
                );
                assert!(
                    style.size >= 14.,
                    "{language:?}: {value} at {}px",
                    style.size
                );
            }
        }
    }

    #[test]
    fn playstation_input_aliases_allow_device_categories() {
        for label in [
            "PS5 Game Console",
            "ps4 game console",
            "Sony PS5 (Game Console)",
            "PS3 - Console",
            "PS2",
            "PS1",
            "PS 5",
            "PlayStation 5 Game Console",
        ] {
            assert_eq!(device_icon(label), "playstation", "{label}");
        }
        assert_eq!(device_icon("Game Console"), "console");
        assert_eq!(device_icon("PS50 Game Console"), "console");
        assert_eq!(device_icon("UPS5"), "hdmi");

        let mut input = demo_inventory().inputs.remove(0);
        input.title = "PS5 Game Console".into();
        assert_eq!(input_icon(&input, None), "playstation");
        assert_eq!(input_icon(&input, Some("Living room")), "playstation");
        input.title = "Game Console".into();
        assert_eq!(input_icon(&input, Some("PS5 Game Console")), "playstation");
        assert_eq!(input_icon(&input, Some("Xbox")), "xbox");
    }

    fn assets() -> Assets {
        Assets {
            root: PathBuf::new(),
            version: "test".into(),
            metrics: BTreeMap::from([
                (
                    "display-500".into(),
                    crate::font_metrics::Advances::Individual(BTreeMap::from([('W', 1.)])),
                ),
                (
                    "500".into(),
                    crate::font_metrics::Advances::Individual(BTreeMap::from([('W', 1.2)])),
                ),
                (
                    "fallback-500".into(),
                    crate::font_metrics::Advances::Individual(BTreeMap::from([
                        ('界', 1.),
                        ('한', 1.),
                    ])),
                ),
            ]),
            artwork: crate::app_artwork::Service::new(false),
        }
    }

    #[test]
    fn home_jellyfin_card_missing_artwork_keeps_labels_and_progress_without_image_paths() {
        let assets = assets();
        let state = State::new(Preferences::default());
        let item = crate::discovery::model::ContentItem {
            id: "jellyfin-missing".into(),
            provider: crate::discovery::model::Provider::Jellyfin,
            kind: crate::discovery::model::ContentKind::Episode,
            title: "The Bear".into(),
            subtitle: "S2 E7 · 26m".into(),
            metadata: "Sci-Fi · Action".into(),
            description: String::new(),
            progress: Some(0.62),
            missing_artwork: true,
            has_thumb: false,
            has_backdrop: false,
            has_primary: false,
            backdrop_id: None,
            thumb_id: None,
            card_backdrop_id: None,
            reference: crate::discovery::model::ContentRef::Jellyfin("mock".into()),
        };
        let mut state = state;
        for (kind, expect_progress) in [
            (
                crate::discovery::home::JellyfinHomeRow::ContinueWatching,
                true,
            ),
            (crate::discovery::home::JellyfinHomeRow::NextUp, false),
        ] {
            state.focus = Target::Nav(0);
            let row = crate::discovery::home::ContentRowPreview::jellyfin(kind, Vec::new(), None);
            let mut scene = Scene::new();
            discovery_view::home_card(
                &mut scene,
                &state,
                &assets,
                &row,
                &item,
                Rect::new(84., 200., 320., 180.),
            );
            let labels: Vec<_> = scene
                .draw
                .iter()
                .filter_map(|draw| match draw {
                    Draw::Text(label, ..) => Some(label.as_str()),
                    _ => None,
                })
                .collect();
            assert!(labels.contains(&"The Bear"));
            assert!(labels.contains(&"S2 E7 · 26m"));
            assert!(
                !labels.iter().any(|label| label.contains("Sci-Fi")),
                "Home cards leave the third metadata line off"
            );
            assert!(
                !labels.iter().any(|label| label.contains("62% watched")),
                "percent text only appears on the focused card"
            );
            let text_style = |expected: &str| {
                scene
                    .draw
                    .iter()
                    .find_map(|draw| match draw {
                        Draw::Text(label, _, style, ..) if label == expected => Some(*style),
                        _ => None,
                    })
                    .unwrap()
            };
            let title = text_style("The Bear");
            assert_eq!((title.size, title.weight), (20., 600));
            let subtitle = text_style("S2 E7 · 26m");
            assert_eq!((subtitle.size, subtitle.weight), (15., 500));
            let bar = Rect::new(84., 390., 320., 6.);
            assert_eq!(
                scene
                    .draw
                    .iter()
                    .any(|draw| matches!(draw, Draw::Shape(rect, 3., 0., _) if *rect == bar)),
                expect_progress,
                "Continue Watching draws its progress bar under the artwork"
            );
            assert!(
                labels
                    .iter()
                    .any(|label| label.contains("Artwork unavailable")),
                "missing artwork keeps an explicit placeholder"
            );
            assert!(scene.draw.iter().any(|draw| matches!(
                draw,
                Draw::TintedImage(path, ..) if path.ends_with("ui-icons/alert.lvec")
            )));
            assert!(
                !scene
                    .draw
                    .iter()
                    .any(|draw| matches!(draw, Draw::Image(path, ..) if path.contains("missing"))),
                "missing artwork never references an image path"
            );
            assert!(scene.controls.iter().any(
                |control| control.target == Target::HomeRowItem(kind.index(), item.id.clone())
            ));

            state.focus = Target::HomeRowItem(kind.index(), item.id.clone());
            let mut focused = Scene::new();
            discovery_view::home_card(
                &mut focused,
                &state,
                &assets,
                &row,
                &item,
                Rect::new(84., 200., 320., 180.),
            );
            let focused_labels: Vec<_> = focused
                .draw
                .iter()
                .filter_map(|draw| match draw {
                    Draw::Text(label, ..) => Some(label.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(
                focused_labels
                    .iter()
                    .any(|label| label.contains("62% watched")),
                expect_progress,
                "focused Continue Watching card keeps its watched percent"
            );
            if expect_progress {
                let percent = focused
                    .draw
                    .iter()
                    .find_map(|draw| match draw {
                        Draw::Text(label, _, style, ..) if label.contains("62% watched") => {
                            Some(*style)
                        }
                        _ => None,
                    })
                    .unwrap();
                assert_eq!((percent.size, percent.weight), (14.5, 550));
            }
        }
    }

    #[test]
    fn home_card_real_art_removes_constant_border_and_softens_shadow() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        state
            .content_primary_art
            .insert("jellyfin-art".into(), "/tmp/poster.jpg".into());
        state.focus = Target::Nav(0);
        let item = crate::discovery::model::ContentItem {
            id: "jellyfin-art".into(),
            provider: crate::discovery::model::Provider::Jellyfin,
            kind: crate::discovery::model::ContentKind::Movie,
            title: "The Matrix".into(),
            subtitle: "1999 · 2h 16m".into(),
            metadata: "Sci-Fi · Action".into(),
            description: String::new(),
            progress: None,
            missing_artwork: false,
            has_thumb: false,
            has_backdrop: true,
            has_primary: true,
            backdrop_id: None,
            thumb_id: None,
            card_backdrop_id: None,
            reference: crate::discovery::model::ContentRef::Jellyfin("movie".into()),
        };
        let rect = Rect::new(84., 200., 320., 180.);
        let row = crate::discovery::home::ContentRowPreview::jellyfin(
            crate::discovery::home::JellyfinHomeRow::RecentlyAdded,
            Vec::new(),
            None,
        );
        let mut scene = Scene::new();
        discovery_view::home_card(&mut scene, &state, &assets, &row, &item, rect);
        assert!(!scene.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(shape, r, width, _)
                if *shape == rect && *r == 18. && *width == 1.
        )));
        assert!(scene.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shadow(shape, radius, blur, color)
                if shape.x == rect.x
                    && shape.y == rect.y + 4.
                    && shape.w == rect.w
                    && shape.h == rect.h
                    && *radius == 18.
                    && *blur == 16.
                    && (color[3] - 0.10).abs() < 1e-6
        )));
        assert!(scene.draw.iter().all(|draw| !matches!(
            draw,
            Draw::Text(label, ..) if label.contains("Sci-Fi")
        )));
        let image_index = scene
            .draw
            .iter()
            .position(|draw| {
                matches!(draw, Draw::Image(path, shape, 18., true)
                    if path == "/tmp/poster.jpg" && *shape == rect)
            })
            .expect("cached card art image");
        let placeholder_index = scene.draw[..image_index]
            .iter()
            .position(|draw| {
                matches!(draw, Draw::RoundedGradient(shape, 18., top, bottom)
                    if *shape == rect
                        && !(color_near(*top, c(0x273243, 1.))
                            && color_near(*bottom, c(0x121821, 1.))))
            })
            .expect("deterministic per-item placeholder under cached card art");
        assert!(
            placeholder_index < image_index,
            "placeholder base is drawn before real art overlays it"
        );
        let visible_titles = scene
            .draw
            .iter()
            .filter_map(|draw| match draw {
                Draw::Text(label, ..) if label.contains("Matrix") => Some(label.as_str()),
                _ => None,
            })
            .count();
        assert_eq!(
            visible_titles, 1,
            "contained portrait gutters must not expose a duplicate placeholder title"
        );
        let badge = Rect::new(rect.x + rect.w - 52., rect.y + 14., 36., 36.);
        assert!(
            !scene.draw.iter().any(|draw| matches!(
                draw,
                Draw::Shape(shape, 10., 0., _) if *shape == badge
            )),
            "ready-art quiet underlay must omit the placeholder kind badge"
        );
        assert!(scene.draw.iter().all(|draw| !matches!(
            draw,
            Draw::TintedImage(path, ..) if path.ends_with("ui-icons/tv.lvec")
        )));

        state.focus = Target::HomeRowItem(2, "jellyfin-art".into());
        let mut focused = Scene::new();
        discovery_view::home_card(&mut focused, &state, &assets, &row, &item, rect);
        assert!(focused.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(shape, _, width, color)
                if shape.x < rect.x && *width >= 3. && color[0] > 0.9 && color[3] > 0.9
        )));
    }

    #[test]
    fn home_jellyfin_mock_cards_have_distinct_deterministic_procedural_artwork() {
        let assets = assets();
        let state = State::new(Preferences::default());
        let item = |id: &str, title: &str, kind: crate::discovery::model::ContentKind| {
            crate::discovery::model::ContentItem {
                id: id.into(),
                provider: crate::discovery::model::Provider::Jellyfin,
                kind,
                title: title.into(),
                subtitle: String::new(),
                metadata: String::new(),
                description: String::new(),
                progress: None,
                missing_artwork: false,
                has_thumb: true,
                has_backdrop: true,
                has_primary: true,
                backdrop_id: None,
                thumb_id: None,
                card_backdrop_id: None,
                reference: crate::discovery::model::ContentRef::Jellyfin(id.into()),
            }
        };
        let row = crate::discovery::home::ContentRowPreview::jellyfin(
            crate::discovery::home::JellyfinHomeRow::RecentlyAdded,
            Vec::new(),
            None,
        );
        let render = |item: &crate::discovery::model::ContentItem| {
            let mut scene = Scene::new();
            discovery_view::home_card(
                &mut scene,
                &state,
                &assets,
                &row,
                item,
                Rect::new(84., 200., 320., 180.),
            );
            scene
        };
        let movie = item(
            "jellyfin-movie",
            "The Matrix",
            crate::discovery::model::ContentKind::Movie,
        );
        let episode = item(
            "jellyfin-episode",
            "The Bear",
            crate::discovery::model::ContentKind::Episode,
        );
        let movie_scene = render(&movie);
        let episode_scene = render(&episode);
        let gradient = |scene: &Scene| {
            scene.draw.iter().find_map(|draw| match draw {
                Draw::RoundedGradient(_, _, top, bottom) => Some((*top, *bottom)),
                _ => None,
            })
        };
        assert_ne!(gradient(&movie_scene), gradient(&episode_scene));
        assert_eq!(
            gradient(&movie_scene),
            gradient(&render(&movie)),
            "procedural mock artwork must be deterministic"
        );
        let labels = |scene: &Scene| -> Vec<String> {
            scene
                .draw
                .iter()
                .filter_map(|draw| match draw {
                    Draw::Text(label, ..) => Some(label.clone()),
                    _ => None,
                })
                .collect()
        };
        assert!(
            labels(&movie_scene)
                .iter()
                .any(|label| label.contains("Matrix"))
        );
        assert!(
            labels(&episode_scene)
                .iter()
                .any(|label| label.contains("Bear"))
        );
        let badge = Rect::new(84. + 320. - 52., 200. + 14., 36., 36.);
        assert!(movie_scene.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(shape, 10., 0., _) if *shape == badge
        )));
        assert!(movie_scene.draw.iter().any(|draw| matches!(
            draw,
            Draw::TintedImage(path, ..) if path.ends_with("ui-icons/tv.lvec")
        )));
        assert!(
            !labels(&movie_scene)
                .iter()
                .any(|label| label.contains("Jellyfin ·"))
        );
    }

    #[test]
    fn settings_breadcrumbs_use_equal_gaps_and_only_highlight_the_leaf() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        state.open(2);
        state.section = 2;
        state.subpage = Some(Subpage::DateFormat);
        for language in Language::ALL {
            state.preferences.language = language;
            for focused in [false, true] {
                state.focus = if focused {
                    Target::Sidebar(2)
                } else {
                    Target::Setting(1)
                };
                let mut scene = Scene::new();
                settings_sidebar(&mut scene, &state, &assets);
                let parts: Vec<_> = scene
                    .draw
                    .iter()
                    .filter_map(|draw| match draw {
                        Draw::Text(label, rect, style, color, _)
                            if (rect.y - 692.3).abs() < 0.001 =>
                        {
                            Some((label, rect, style, color))
                        }
                        _ => None,
                    })
                    .collect();
                assert_eq!(parts.len(), 3);
                assert_eq!(parts[0].0, language.t("widgets"));
                assert_eq!(parts[1].0, language.t("greeting"));
                assert_eq!(parts[2].0, language.t("dateFormat"));
                assert_eq!(parts[0].3, parts[1].3);
                assert!(parts[2].3[3] > parts[1].3[3]);
                assert!(parts[0].2.size < parts[2].2.size);
                assert!(parts[0].2.weight < parts[2].2.weight);
                let chevrons: Vec<_> = scene
                    .draw
                    .iter()
                    .filter_map(|draw| match draw {
                        Draw::TintedImage(_, rect, _, _, color)
                            if (rect.y - 695.8).abs() < 0.001 =>
                        {
                            assert_eq!(color, parts[0].3);
                            Some(rect)
                        }
                        _ => None,
                    })
                    .collect();
                assert_eq!(chevrons.len(), 2);
                for (index, chevron) in chevrons.iter().enumerate() {
                    let (label, rect, style, _) = parts[index];
                    let left_gap = chevron.x - rect.x - assets.width(label, *style);
                    let right_gap = parts[index + 1].1.x - chevron.x - chevron.w;
                    assert!((left_gap - 6.).abs() < 0.001);
                    assert!((right_gap - 6.).abs() < 0.001);
                }
            }
        }
    }

    #[test]
    fn upload_button_padding_tracks_the_label_in_every_language() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        state.open(2);
        state.section = 1;
        for language in Language::ALL {
            state.preferences.language = language;
            let label = language.t("uploadWallpaper");
            let label_width = assets.width(label, text(20.8, 550, -0.02));
            let mut scene = Scene::new();
            settings(&mut scene, &state, &assets, OffsetDateTime::UNIX_EPOCH);
            let button = scene
                .controls
                .iter()
                .find(|control| control.target == Target::UploadWallpaper)
                .unwrap()
                .rect;
            let title = scene
                .draw
                .iter()
                .find_map(|draw| match draw {
                    Draw::Text(value, rect, ..) if value == label => Some(rect),
                    _ => None,
                })
                .unwrap();
            let right_padding = button.x + button.w - title.x - label_width;
            assert!((24.2..25.6).contains(&right_padding));
        }
    }

    #[test]
    fn auto_rotation_matches_gradient_width_and_keeps_right_aligned_state() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        state.open(2);
        state.section = 1;
        let label = state.preferences.language.t("wallpaperCycle");
        let label_width = assets.width(label, text(20.8, 550, -0.02));
        for enabled in [false, true] {
            state.preferences.wallpaper_cycle = enabled;
            let mut scene = Scene::new();
            settings(&mut scene, &state, &assets, OffsetDateTime::UNIX_EPOCH);
            let button = scene
                .controls
                .iter()
                .find(|control| control.target == Target::WallpaperCycle)
                .unwrap()
                .rect;
            let title = scene
                .draw
                .iter()
                .find_map(|draw| match draw {
                    Draw::Text(value, rect, ..) if value == label => Some(rect),
                    _ => None,
                })
                .unwrap();
            let state_label = if enabled { "15 min" } else { "Off" };
            let (value, style) = scene
                .draw
                .iter()
                .find_map(|draw| match draw {
                    Draw::Text(label, rect, style, ..) if label == state_label => {
                        Some((rect, style))
                    }
                    _ => None,
                })
                .unwrap();
            assert!(style.align_right);
            assert!((button.x + button.w - value.x - value.w - 24.2).abs() < 0.001);
            assert!(value.x - title.x - label_width >= 24.);
            let gradient = scene
                .controls
                .iter()
                .find(|c| c.target == Target::WallpaperGradient)
                .unwrap();
            assert_eq!(button.w, gradient.rect.w);
        }
    }

    #[test]
    fn greeting_widget_restores_legacy_names_on_home() {
        let assets = assets();
        for name in ["", "Ana"] {
            let preferences = serde_json::from_value(
                serde_json::json!({"greeting_name":name,"show_weather":false}),
            )
            .unwrap();
            let state = State::new(preferences);
            let mut scene = Scene::new();
            home(&mut scene, &state, &assets, OffsetDateTime::UNIX_EPOCH);
            let greeting = state.preferences.language.greeting(0, name);
            assert!(
                scene
                    .draw
                    .iter()
                    .any(|draw| matches!(draw, Draw::Text(value, ..) if value == &greeting))
            );
        }
    }

    #[test]
    fn long_localized_greetings_fit_on_one_line_without_changing_the_name() {
        let assets = assets();
        let base = text(90.4, 500, -0.065).leading(1.05);
        for language in Language::ALL {
            for hour in [2, 9, 15, 20] {
                for name in [
                    "W".repeat(40),
                    "界".repeat(40),
                    "한".repeat(40),
                    "Alexandra Catherine Elizabeth Montgomery".into(),
                ] {
                    let greeting = language.greeting(hour, &name);
                    let fitted = assets.fit_text(&greeting, base, 1500.);
                    assert!(fitted.size > 0. && fitted.size < base.size);
                    assert!(assets.width(&greeting, fitted) < 1500.);
                    assert_eq!(assets.lines(&greeting, fitted, 1500.), 1);
                    assert!(greeting.contains(&name));
                }
            }
        }
    }

    #[test]
    fn fitting_remeasures_when_shrinking_changes_the_optical_font() {
        let assets = assets();
        let greeting = "W".repeat(100);
        let fitted = assets.fit_text(&greeting, text(90.4, 500, -0.065), 1500.);
        assert!(fitted.size < 32.);
        assert!(assets.width(&greeting, fitted) < 1500.);
        assert_eq!(assets.lines(&greeting, fitted, 1500.), 1);
    }

    #[test]
    fn time_based_greeting_changes_preserve_weather_favorites_and_control_positions() {
        let assets = assets();
        for show_weather in [false, true] {
            let mut state = State::new(Preferences {
                show_weather,
                ..Preferences::default()
            });
            state.set_inventory(demo_inventory(), None);
            let mut original = Scene::new();
            home(&mut original, &state, &assets, OffsetDateTime::UNIX_EPOCH);
            let mut fitted = Scene::new();
            home(
                &mut fitted,
                &state,
                &assets,
                OffsetDateTime::UNIX_EPOCH + time::Duration::hours(15),
            );
            for (before, after) in original.draw.iter().zip(&fitted.draw) {
                if let (
                    Draw::Text(old, rect, old_style, ..),
                    Draw::Text(new, fitted_rect, style, ..),
                ) = (before, after)
                {
                    if old == new {
                        assert_eq!(
                            (rect.x, rect.y, rect.w, rect.h),
                            (fitted_rect.x, fitted_rect.y, fitted_rect.w, fitted_rect.h)
                        );
                        assert_eq!(old_style.size, style.size);
                    } else {
                        assert_eq!(new, &state.preferences.language.greeting(15, ""));
                        assert!(
                            (rect.y + rect.h / 2. - fitted_rect.y - fitted_rect.h / 2.).abs()
                                < 0.001
                        );
                        assert!(style.size * style.line_height <= fitted_rect.h);
                    }
                }
            }
            assert_eq!(original.controls.len(), fitted.controls.len());
            for (before, after) in original.controls.iter().zip(&fitted.controls) {
                assert_eq!(before.target, after.target);
                assert_eq!(
                    (before.rect.x, before.rect.y, before.rect.w, before.rect.h),
                    (after.rect.x, after.rect.y, after.rect.w, after.rect.h)
                );
            }
        }
    }

    #[test]
    fn legacy_widget_preferences_cannot_move_weather_or_favorites() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        state.set_inventory(demo_inventory(), None);
        let mut original = Scene::new();
        home(&mut original, &state, &assets, OffsetDateTime::UNIX_EPOCH);
        let weather_y = |scene: &Scene| {
            scene
                .controls
                .iter()
                .find(|control| control.target == Target::WeatherConfigure)
                .unwrap()
                .rect
                .y
        };
        let original_y = weather_y(&original);
        for show_date in [false, true] {
            for show_greeting in [false, true] {
                state.preferences.show_date = show_date;
                state.preferences.show_greeting = show_greeting;
                let mut rendered = Scene::new();
                home(&mut rendered, &state, &assets, OffsetDateTime::UNIX_EPOCH);
                assert_eq!(weather_y(&rendered), original_y);
                for control in original
                    .controls
                    .iter()
                    .filter(|control| matches!(control.target, Target::App(_) | Target::Input(_)))
                {
                    let other = rendered
                        .controls
                        .iter()
                        .find(|other| other.target == control.target)
                        .unwrap();
                    assert_eq!(
                        (control.rect.x, control.rect.y),
                        (other.rect.x, other.rect.y)
                    );
                }
                assert_eq!(rendered.draw.iter().any(|draw| matches!(draw, Draw::Text(label, ..) if label == &state.preferences.language.date(OffsetDateTime::UNIX_EPOCH))), show_date && show_greeting);
            }
        }
    }

    #[test]
    fn original_greeting_and_date_typography_fit_inside_four_column_footprint_in_every_language() {
        let assets = assets();
        for language in Language::ALL {
            for hour in [0, 9, 15, 20] {
                let state = State::new(Preferences {
                    language,
                    show_weather: false,
                    ..Preferences::default()
                });
                let now = OffsetDateTime::UNIX_EPOCH + time::Duration::hours(hour);
                let mut rendered = Scene::new();
                home_widgets(&mut rendered, &state, &assets, now);
                for is_date in [true, false] {
                    let label = if is_date {
                        language.date(now)
                    } else {
                        language.greeting(now.hour(), "")
                    };
                    let (rect, style) = rendered
                        .draw
                        .iter()
                        .find_map(|draw| match draw {
                            Draw::Text(text, rect, style, ..) if text == &label => {
                                Some((*rect, *style))
                            }
                            _ => None,
                        })
                        .expect("The full localized widget label should fit without truncation");
                    let cell =
                        home_widget_rect(HomeWidget::Greeting, state.preferences.greeting_position);
                    assert!(rect.x >= cell.x && rect.y >= cell.y);
                    assert!(
                        rect.x + rect.w <= cell.x + cell.w && rect.y + rect.h <= cell.y + cell.h
                    );
                    assert_eq!(assets.lines(&label, style, rect.w), 1);
                    assert!(rect.h + 0.001 >= style.size * style.line_height);
                    if is_date {
                        assert_eq!(style.size, 18.4);
                        assert_eq!(style.weight, 600);
                        assert_eq!(style.tracking, 0.12);
                    } else {
                        assert_eq!(style.weight, 500);
                        assert_eq!(style.tracking, -0.065);
                        assert_eq!(style.line_height, 1.05);
                        if language == Language::En {
                            assert_eq!(style.size, 90.4);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn fixed_widget_spans_fit_above_dock_in_every_legal_position() {
        for widget in HomeWidget::ALL {
            for cell in 0..HOME_GRID_CELLS {
                let position = WidgetPosition::from_cell(cell).unwrap();
                if !position.fits(widget) {
                    continue;
                }
                let rect = home_widget_rect(widget, position);
                assert!(rect.x >= 84. && rect.x + rect.w <= 1836.);
                assert!(rect.y >= 164.8 && rect.y + rect.h <= 796.);
                assert_eq!(
                    rect.w,
                    match widget {
                        HomeWidget::Greeting | HomeWidget::WeatherForecast => 1160.,
                        HomeWidget::Weather => 568.,
                        _ => 272.,
                    }
                );
            }
        }
    }

    #[test]
    fn widget_previews_do_not_draw_a_placeholder_dock() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        state.open(2);
        state.section = WIDGETS_SECTION;
        for moving in [None, Some(HomeWidget::Greeting), Some(HomeWidget::Weather)] {
            state.subpage = moving.map(Subpage::WidgetPosition);
            state.focus = moving.map_or(Target::WidgetAdd, |widget| {
                Target::Choice(widget.default_position().cell())
            });
            let mut scene = Scene::new();
            widget_grid(&mut scene, &state, &assets, moving);
            let dock_top = widget_preview_top(&state) + 860. * SETTINGS_WIDTH / 1920.;
            assert!(
                !scene
                    .draw
                    .iter()
                    .any(|draw| matches!(draw, Draw::Shape(rect, ..) if rect.y >= dock_top))
            );
            assert!(
                !scene
                    .controls
                    .iter()
                    .any(|control| matches!(control.target, Target::App(_) | Target::DockApp(_)))
            );
        }
    }

    #[test]
    fn translated_weather_setup_actions_fit_without_truncation_in_every_style() {
        let assets = assets();
        for language in Language::ALL {
            for weather_style in crate::model::WeatherStyle::ALL {
                let state = State::new(Preferences {
                    language,
                    weather_style,
                    ..Preferences::default()
                });
                let mut scene = Scene::new();
                home_widgets(&mut scene, &state, &assets, OffsetDateTime::UNIX_EPOCH);
                let label = language.t("setWeatherLocation");
                let (rect, style) = scene
                    .draw
                    .iter()
                    .find_map(|draw| match draw {
                        Draw::Text(text, rect, style, ..) if text == label => Some((rect, style)),
                        _ => None,
                    })
                    .expect("The full localized setup action must remain visible");
                let cell =
                    home_widget_rect(HomeWidget::Weather, state.preferences.weather_position);
                assert!(rect.x >= cell.x && rect.y >= cell.y);
                assert!(rect.x + rect.w <= cell.x + cell.w && rect.y + rect.h <= cell.y + cell.h);
                assert!(style.size >= 24.);
                assert!(
                    rect.h
                        >= assets.lines(label, *style, rect.w) as f32
                            * style.size
                            * style.line_height
                );
                assert!(
                    scene
                        .controls
                        .iter()
                        .any(|control| control.target == Target::WeatherConfigure)
                );
            }
        }
    }

    #[test]
    fn settings_content_row_uses_status_hints_without_mock_gate() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        state.open(2);
        state.section = crate::state::CONTENT_SECTION;
        state.focus = Target::ContentJellyfin;
        let labels_of = |state: &State| -> Vec<String> {
            scene(state, &assets, OffsetDateTime::UNIX_EPOCH)
                .draw
                .into_iter()
                .filter_map(|draw| match draw {
                    Draw::Text(label, ..) => Some(label),
                    _ => None,
                })
                .collect()
        };
        let labels = labels_of(&state);
        assert!(labels.iter().any(|line| line == "Not connected"));
        assert!(labels.iter().any(|line| {
            line == "Connect Jellyfin to see Continue Watching, Next Up and Recently Added on Home."
        }));
        assert!(
            !labels
                .iter()
                .any(|line| line.contains("not available in this build"))
        );
        state.jellyfin_session_expired = true;
        let labels = labels_of(&state);
        assert!(labels.iter().any(|line| line == "Session expired"));
        assert!(labels.iter().any(|line| {
            line == "Session expired. Sign in again to see Jellyfin rows on Home."
        }));
        assert!(
            !labels
                .iter()
                .any(|line| line.contains("not available in this build"))
        );
    }

    #[test]
    fn jellyfin_http_consent_elides_long_urls_and_keeps_buttons_on_screen() {
        let assets = assets();
        for language in Language::ALL {
            let mut state = State::new(Preferences {
                language,
                ..Preferences::default()
            });
            state.set_inventory(demo_inventory(), None);
            let long_url = format!("http://{}/{}", "a".repeat(120), "b".repeat(1900));
            state.preferences.jellyfin_server_url = long_url.clone();
            state.overlay = Some(Overlay::JellyfinHttpConsent);
            state.focus = Target::CancelDelete;
            let rendered = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
            let panel = rendered.modal.expect("consent modal");
            assert!(
                panel.y >= 0. && panel.y + panel.h <= 1080.,
                "{language:?} consent panel leaves the screen: {panel:?}"
            );
            assert!(
                panel.h <= 420.,
                "{language:?} consent panel grew with the URL: {panel:?}"
            );
            let buttons: Vec<_> = rendered
                .controls
                .iter()
                .filter(|control| {
                    matches!(control.target, Target::CancelDelete | Target::ConfirmDelete)
                })
                .collect();
            assert_eq!(buttons.len(), 2);
            for button in buttons {
                assert!(
                    button.rect.y >= panel.y
                        && button.rect.y + button.rect.h <= panel.y + panel.h
                        && button.rect.y + button.rect.h <= 1080.,
                    "{language:?} consent button offscreen: {:?}",
                    button.rect
                );
            }
            let labels: Vec<_> = rendered
                .draw
                .iter()
                .filter_map(|draw| match draw {
                    Draw::Text(label, ..) => Some(label),
                    _ => None,
                })
                .collect();
            assert!(
                labels.iter().any(|line| line.contains('…')),
                "{language:?} long URL was not elided"
            );
            assert!(
                !labels.iter().any(|line| line.as_str() == long_url),
                "{language:?} modal rendered the full long URL"
            );
        }
    }

    #[test]
    fn widget_layouts_preserve_dock_and_weather_hit_targets() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        state.set_inventory(demo_inventory(), None);
        for style in crate::model::WeatherStyle::ALL {
            state.preferences.weather_style = style;
            for slot in 0..HOME_GRID_CELLS {
                let position = WidgetPosition::from_cell(slot).unwrap();
                if !position.fits(HomeWidget::Weather) {
                    continue;
                }
                state.preferences.weather_position = position;
                let mut rendered = Scene::new();
                home(&mut rendered, &state, &assets, OffsetDateTime::UNIX_EPOCH);
                let cell = home_widget_rect(HomeWidget::Weather, position);
                let control = rendered
                    .controls
                    .iter()
                    .find(|control| control.target == Target::WeatherConfigure)
                    .unwrap();
                if style == crate::model::WeatherStyle::OneLine {
                    // One-line setup is compact: its focus target hugs the used content.
                    assert!(control.rect.x >= cell.x - 11.01);
                    assert!(control.rect.y >= cell.y - 11.01);
                    assert!(control.rect.w <= cell.w + 22.01);
                    assert!(control.rect.h < cell.h);
                    assert!(control.rect.y + control.rect.h <= state.dock_y() - HOME_DOCK_PADDING);
                } else {
                    assert_eq!(control.rect.x, cell.x);
                    assert_eq!(control.rect.y, cell.y);
                    assert!(
                        control.rect.y >= cell.y
                            && control.rect.y + control.rect.h <= cell.y + cell.h
                    );
                    assert_eq!(control.rect.w, cell.w);
                }
                assert!(
                    rendered
                        .controls
                        .iter()
                        .filter(|control| matches!(control.target, Target::App(_)))
                        .all(|control| control.rect.y == state.dock_y())
                );
            }
        }
    }

    #[test]
    fn tvos_home_peek_skips_empty_inventory_panels_until_apps_page() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        state.preferences.app_drawer_style = crate::model::AppDrawerStyle::Tvos;
        state.preferences.reduced_motion = true;
        state.inventory.apps.clear();
        state.loading = true;
        state.open(0);
        let labels = |scene: &Scene| -> Vec<String> {
            scene
                .draw
                .iter()
                .filter_map(|draw| match draw {
                    Draw::Text(label, ..) => Some(label.clone()),
                    _ => None,
                })
                .collect()
        };
        let language = state.preferences.language;
        let loading_title = language.t("findingApps");
        let empty_title = language.t("roomForNew");
        let home = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(
            !labels(&home).iter().any(|label| label == loading_title),
            "resting Home peek must not draw the Apps loading panel over widgets"
        );
        state.loading = false;
        state.error = Some("Jellyfin offline".into());
        let home_error = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(
            !labels(&home_error).iter().any(|label| label == empty_title),
            "resting Home peek must not draw the Apps empty/error panel over widgets"
        );
        state.open(1);
        let apps = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let apps_labels = labels(&apps);
        assert!(apps_labels.iter().any(|label| label == empty_title));
        assert!(apps_labels.iter().any(|label| label == "Jellyfin offline"));
        state.error = None;
        state.loading = true;
        let apps_loading = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(
            labels(&apps_loading)
                .iter()
                .any(|label| label == loading_title)
        );
    }

    fn capability_test_item(
        id: &str,
        provider: crate::discovery::model::Provider,
    ) -> crate::discovery::model::ContentItem {
        crate::discovery::model::ContentItem {
            id: id.into(),
            provider,
            kind: crate::discovery::model::ContentKind::Movie,
            title: "Capability Item".into(),
            subtitle: "Jellyfin · Movies".into(),
            metadata: "2024 · 1h 50m".into(),
            description: String::new(),
            progress: None,
            missing_artwork: false,
            has_thumb: false,
            has_backdrop: true,
            has_primary: false,
            backdrop_id: None,
            thumb_id: None,
            card_backdrop_id: None,
            reference: crate::discovery::model::ContentRef::Jellyfin(id.into()),
        }
    }

    fn color_near(actual: crate::renderer::Color, expected: crate::renderer::Color) -> bool {
        actual
            .iter()
            .zip(expected)
            .all(|(actual, expected)| (actual - expected).abs() < 0.002)
    }

    fn content_chooser_state(language: Language) -> State {
        let preferences = Preferences {
            jellyfin_server_url: "http://jellyfin.local".into(),
            jellyfin_server_name: "Home Jellyfin".into(),
            jellyfin_account_id: "test-account".into(),
            jellyfin_account_name: "Alex".into(),
            language,
            ..Preferences::default()
        };
        let mut inventory = demo_inventory();
        inventory
            .apps
            .retain(|app| app.id == "org.jellyfin.webos" || app.id == "netflix");
        inventory
            .apps
            .push(crate::model::App::new("org.litefin.app", "Litefin"));
        let mut state = State::new(preferences);
        state.set_inventory(inventory, None);
        state.content_library_active = true;
        let item = capability_test_item("choice-item", crate::discovery::model::Provider::Jellyfin);
        state.content_row_items[0] = vec![item.clone()];
        state.open(1);
        state.focus = Target::HomeRowItem(0, item.id);
        state.activate();
        assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
        assert_eq!(state.focus, Target::ContentApp("org.litefin.app".into()));
        state
    }

    fn eight_app_chooser_state() -> State {
        let preferences = Preferences {
            jellyfin_server_url: "http://jellyfin.local".into(),
            jellyfin_server_name: "Home Jellyfin".into(),
            jellyfin_account_id: "test-account".into(),
            jellyfin_account_name: "Alex".into(),
            ..Preferences::default()
        };
        let mut inventory = demo_inventory();
        inventory.apps = [
            "org.litefin.app",
            "com.breezyfin.app",
            "org.jellyfin.webos",
            "nl.timsas.jellyfin.multiuser",
            "org.moonfin.webos",
            "com.sostk.nativejelly",
            "com.ocenfin.app",
            "app.pelagica.pelagica",
        ]
        .into_iter()
        .map(|id| crate::model::App::new(id, id))
        .collect();
        let mut state = State::new(preferences);
        state.set_inventory(inventory, None);
        state.content_library_active = true;
        let item = capability_test_item(
            "eight-app-item",
            crate::discovery::model::Provider::Jellyfin,
        );
        state.content_row_items[0] = vec![item.clone()];
        state.open(1);
        state.focus = Target::HomeRowItem(0, item.id);
        state.activate();
        assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
        assert_eq!(state.content_detail_choices().len(), 8);
        state
    }

    #[test]
    fn content_chooser_removes_half_overlay_and_uses_neutral_veil_and_chips() {
        let assets = assets();
        let mut state = content_chooser_state(Language::En);
        state.preferences.jellyfin_playback_app = "org.litefin.app".into();
        let rendered = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(
            !rendered.draw.iter().any(|draw| matches!(
                draw,
                Draw::Shape(rect, 0., 0., _) if *rect == Rect::new(0., 0., 900., 1080.)
            )),
            "the hard half-screen overlay seam must be removed"
        );
        let veil = c(0x0b1017, 0.66);
        let panel_glass = rendered
            .draw
            .iter()
            .position(|draw| {
                matches!(draw, Draw::Glass(rect, 24., fill)
                    if rect.x == 1240. && rect.y == 212. && color_near(*fill, veil))
            })
            .expect("neutral glass underlay");
        let panel_rect = Rect::new(1240., 212., 596., 258.);
        assert!(
            matches!(
                &rendered.draw[panel_glass + 1],
                Draw::Shape(rect, 24., 0., fill)
                    if *rect == panel_rect && color_near(*fill, veil)
            ),
            "the always-present neutral veil must follow the optional glass underlay on the same rect"
        );
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 24., 1., fill)
                if *rect == panel_rect && color_near(*fill, c(0xffffff, 0.20))
        )));
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 0.5, 0., fill)
                if rect.y == panel_rect.y + 1. && color_near(*fill, c(0xffffff, 0.14))
        )));
        let row_one = Rect::new(1266., 274., 544., 80.);
        let row_two = Rect::new(1266., 364., 544., 80.);
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 18., 0., fill)
                if *rect == row_one && color_near(*fill, c(0xe5ebf0, 1.))
        )));
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 18., 0., fill)
                if *rect == row_two && color_near(*fill, c(0x1c232d, 0.98))
        )));
        assert!(
            rendered.draw.iter().any(|draw| matches!(
                draw,
                Draw::Shape(rect, 14., 2.5, fill)
                    if *rect == row_one.inset(4.) && color_near(*fill, c(0x171c20, 0.66))
            )),
            "focused ring stays inside its row"
        );
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, _, 0., fill)
                if rect.h == CAPABILITY_CHIP_HEIGHT && color_near(*fill, c(0x1b4275, 1.))
        )));
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, _, 0., fill)
                if rect.h == CAPABILITY_CHIP_HEIGHT && color_near(*fill, c(0xffffff, 0.08))
        )));
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 12., 0., fill)
                if rect.h == PREFERRED_BADGE_HEIGHT && color_near(*fill, c(0x171c20, 0.08))
        )));
        let labels: Vec<_> = rendered
            .draw
            .iter()
            .filter_map(|draw| match draw {
                Draw::Text(label, ..) => Some(label.as_str()),
                _ => None,
            })
            .collect();
        for expected in [
            "Direct play",
            "App only",
            "Preferred",
            "Opens selected item",
            "Opens app only (no item handoff)",
        ] {
            assert!(
                labels.contains(&expected),
                "missing chooser label {expected}"
            );
        }
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::TintedImage(path, rect, ..)
                if path.ends_with("ui-icons/play.lvec")
                    && rect.w >= 18. && rect.h >= 18.
        )));
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::TintedImage(path, rect, ..)
                if path.ends_with("ui-icons/app-window.lvec")
                    && rect.w >= 18. && rect.h >= 18.
        )));
        assert!(!rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::TintedImage(path, ..) if path.ends_with("ui-icons/grid.lvec")
        )));
        assert_eq!(
            rendered
                .controls
                .iter()
                .filter(|control| matches!(control.target, Target::ContentApp(_)))
                .count(),
            2,
            "chips stay inside the existing one-control-per-row targets"
        );
        assert_eq!(
            rendered
                .controls
                .iter()
                .filter(|control| control.target == Target::ContentClose)
                .count(),
            1
        );

        // Focus the AppOnly row to verify focused/unfocused chip and row tokens.
        state.focus = Target::ContentApp("org.jellyfin.webos".into());
        let app_only_scene = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(app_only_scene.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 18., 0., fill)
                if *rect == row_two && color_near(*fill, c(0xe5ebf0, 1.))
        )));
        assert!(app_only_scene.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, _, 0., fill)
                if rect.h == CAPABILITY_CHIP_HEIGHT && color_near(*fill, c(0x171c20, 0.07))
        )));
        assert!(app_only_scene.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, _, 0., fill)
                if rect.h == CAPABILITY_CHIP_HEIGHT && color_near(*fill, c(0x255b9e, 1.))
        )));
        assert!(app_only_scene.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 12., 0., fill)
                if rect.h == PREFERRED_BADGE_HEIGHT && color_near(*fill, c(0xffffff, 0.12))
        )));

        // The no-compatible panel uses the same neutral frosted surface.
        let mut none = state;
        let mut inventory = demo_inventory();
        inventory.apps.retain(|app| app.id == "netflix");
        none.set_inventory(inventory, None);
        let none_rect = Rect::new(1240., 212., 596., 210.);
        let no_choices = scene(&none, &assets, OffsetDateTime::UNIX_EPOCH);
        let no_choices_glass = no_choices
            .draw
            .iter()
            .position(|draw| {
                matches!(draw, Draw::Glass(rect, 24., fill)
                    if *rect == none_rect && color_near(*fill, veil))
            })
            .expect("no-compatible glass underlay");
        assert!(matches!(
            &no_choices.draw[no_choices_glass + 1],
            Draw::Shape(rect, 24., 0., fill)
                if *rect == none_rect && color_near(*fill, veil)
        ));
        assert!(no_choices.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 24., 1., fill)
                if *rect == none_rect && color_near(*fill, c(0xffffff, 0.20))
        )));
        assert!(!no_choices.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 18., 0., _) if rect.h == 80.
        )));
    }

    #[test]
    fn chosen_details_panel_fits_eight_apps_and_keeps_ring_clearance() {
        let assets = assets();
        let state = eight_app_chooser_state();
        let rendered = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let panel = Rect::new(1240., 212., 596., 8. * 90. + 78.);
        assert!((panel.y - 212.) <= 8.);
        assert!(
            panel.y + panel.h <= 1020.,
            "8-app panel {}..{}",
            panel.y,
            panel.y + panel.h
        );
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::Glass(rect, 24., _) if *rect == panel
        )));
        let header = rendered
            .draw
            .iter()
            .find_map(|draw| match draw {
                Draw::Text(label, _, style, ..) if label == "Open with" => Some(*style),
                _ => None,
            })
            .expect("chooser header");
        assert!((21. ..=22.).contains(&header.size));
        assert_eq!(header.weight, 600);
        let rows: Vec<_> = rendered
            .controls
            .iter()
            .filter(|control| matches!(control.target, Target::ContentApp(_)))
            .map(|control| control.rect)
            .collect();
        assert_eq!(rows.len(), 8);
        for pair in rows.windows(2) {
            assert_eq!(pair[0].h, 80.);
            assert!((pair[1].y - pair[0].y - 90.).abs() < 0.001);
            assert!((pair[1].y - (pair[0].y + pair[0].h) - 10.).abs() < 0.001);
        }
        let focused_row = rows[0];
        let ring = focused_row.inset(4.);
        assert!(ring.y >= focused_row.y && ring.y + ring.h <= focused_row.y + focused_row.h);
        let gap_to_next = rows[1].y - (ring.y + ring.h);
        assert!(gap_to_next >= 10., "ring clearance {gap_to_next}");
        assert!(rows[7].y + rows[7].h + 26. <= panel.y + panel.h);
    }

    #[test]
    fn details_close_pill_is_fixed_neutral_and_focus_inverts() {
        let assets = assets();
        let mut state = content_chooser_state(Language::En);
        state.preferences.jellyfin_playback_app = "org.litefin.app".into();
        let close = Rect::new(1692., 54., 144., 52.);
        let unfocused = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(
            !unfocused.draw.iter().any(|draw| matches!(
                draw,
                Draw::Glass(rect, 26., _) if *rect == close
            )),
            "details Close must not use an adaptive glass pill"
        );
        assert!(unfocused.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 26., 0., fill)
                if *rect == close && color_near(*fill, c(0x10151c, 0.96))
        )));
        assert!(unfocused.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 26., 1., fill)
                if *rect == close && color_near(*fill, c(0xffffff, 0.30))
        )));
        assert!(unfocused.draw.iter().any(|draw| matches!(
            draw,
            Draw::Text(label, _, style, color, true)
                if label == "Close" && style.size >= 18. && color_near(*color, WHITE)
        )));

        state.focus = Target::ContentClose;
        let focused = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(focused.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 26., 0., fill)
                if *rect == close && color_near(*fill, c(0xe5ebf0, 1.))
        )));
        assert!(focused.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, 29., 2.5, fill)
                if *rect == close.inset(-3.) && color_near(*fill, c(0xf0f0f0, 0.95))
        )));
        assert!(focused.draw.iter().any(|draw| matches!(
            draw,
            Draw::Text(label, _, _, color, true)
                if label == "Close" && color_near(*color, c(0x171c20, 1.))
        )));
    }

    #[test]
    fn details_backdrop_uses_smooth_full_width_reading_shades_without_seam() {
        let assets = assets();
        let state = content_chooser_state(Language::En);
        let rendered = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(
            !rendered.draw.iter().any(|draw| matches!(
                draw,
                Draw::Shape(rect, 0., 0., _) if rect.h == 1080. && rect.w < 1920.
            )),
            "no hard vertical seam shade may return"
        );
        let full_width_gradients: Vec<_> = rendered
            .draw
            .iter()
            .filter(|draw| matches!(draw, Draw::RoundedGradient(rect, ..) if rect.x == 0. && rect.w == 1920.))
            .collect();
        assert!(
            full_width_gradients.iter().any(|draw| matches!(
                draw,
                Draw::RoundedGradient(rect, _, top, bottom)
                    if rect.y == 0. && rect.h <= 240. && top[3] >= 0.6 && bottom[3] <= 0.001
            )),
            "top chrome reading shade"
        );
        assert!(
            full_width_gradients.iter().any(|draw| matches!(
                draw,
                Draw::RoundedGradient(rect, _, top, bottom)
                    if rect.y > 0. && rect.y <= 450. && rect.y + rect.h >= 1080.
                        && top[3] <= 0.001 && bottom[3] >= 0.6
            )),
            "lower-third reading shade covers the information column"
        );
        assert!(
            full_width_gradients.iter().any(|draw| matches!(
                draw,
                Draw::RoundedGradient(rect, _, _, _) if rect.h >= 1080.
            )),
            "full-height base reading gradient"
        );
    }

    #[test]
    fn capability_chips_localize_fit_and_mirror_in_rtl() {
        let assets = assets();
        for language in Language::ALL {
            let mut state = content_chooser_state(language);
            state.preferences.jellyfin_playback_app = "org.litefin.app".into();
            let rendered = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
            let direct = language.t("contentDirectPlay");
            let app_only = language.t("contentAppOnly");
            let preferred = language.t("contentPreferred");
            let labels: Vec<_> = rendered
                .draw
                .iter()
                .filter_map(|draw| match draw {
                    Draw::Text(label, rect, style, ..) => Some((label.as_str(), *rect, *style)),
                    _ => None,
                })
                .collect();
            for expected in [direct, app_only, preferred] {
                assert!(
                    labels.iter().any(|(label, ..)| *label == expected),
                    "{language:?} missing chip/badge label {expected}"
                );
                assert!(!expected.contains('…'));
            }
            let chip_shapes: Vec<_> = rendered
                .draw
                .iter()
                .filter_map(|draw| match draw {
                    Draw::Shape(rect, _, 0., _) if rect.h == CAPABILITY_CHIP_HEIGHT => Some(*rect),
                    _ => None,
                })
                .collect();
            assert_eq!(chip_shapes.len(), 2, "one chip per chooser row");
            assert!(chip_shapes.iter().all(|chip| chip.h >= 32.));
            for key in ["contentDirectPlay", "contentAppOnly"] {
                let label = language.t(key);
                let (_, text_rect, text_style) = labels
                    .iter()
                    .find(|(candidate, ..)| *candidate == label)
                    .unwrap();
                assert!(
                    text_style.size >= 15.,
                    "{language:?} chip label {label:?} too small: {}",
                    text_style.size
                );
                assert!(
                    chip_shapes.iter().any(|chip| {
                        chip.x <= text_rect.x + 0.01
                            && chip.x + chip.w >= text_rect.x + text_rect.w - 0.01
                            && chip.y <= text_rect.y + 0.01
                            && chip.y + chip.h >= text_rect.y + text_rect.h - 0.01
                    }),
                    "{language:?} chip text {label:?} must fit inside its chip without truncation"
                );
            }
            let preferred_shape = rendered
                .draw
                .iter()
                .find_map(|draw| match draw {
                    Draw::Shape(rect, 12., 0., _) if rect.h == PREFERRED_BADGE_HEIGHT => {
                        Some(*rect)
                    }
                    _ => None,
                })
                .expect("preferred badge");
            assert!(preferred_shape.h >= 24.);
            let (_, pref_rect, pref_style) = labels
                .iter()
                .find(|(label, ..)| *label == preferred)
                .unwrap();
            assert!(pref_style.size >= 12.5);
            assert!(
                preferred_shape.x <= pref_rect.x
                    && preferred_shape.x + preferred_shape.w >= pref_rect.x + pref_rect.w
            );

            // App names/subtitles keep readable minimum sizes and stay clear of
            // trailing chips/badges in every locale.
            let rows: Vec<_> = rendered
                .controls
                .iter()
                .filter(|control| matches!(control.target, Target::ContentApp(_)))
                .map(|control| control.rect)
                .collect();
            assert_eq!(rows.len(), 2);
            for (name, subtitle, row) in [
                ("Litefin", language.t("jellyfinOpensItem"), rows[0]),
                (
                    "Jellyfin for webOS",
                    language.t("jellyfinOpensAppOnlyNoHandoff"),
                    rows[1],
                ),
            ] {
                let (name_label, name_rect, name_style) = labels
                    .iter()
                    .find(|(candidate, _, _)| *candidate == name)
                    .unwrap_or_else(|| panic!("{language:?} missing app name {name}"));
                assert_eq!(*name_label, name);
                assert!(
                    name_style.size >= 18.,
                    "{language:?} app name {name:?} shrank to {}",
                    name_style.size
                );
                let (_, sub_rect, sub_style) = labels
                    .iter()
                    .find(|(candidate, _, _)| *candidate == subtitle)
                    .unwrap_or_else(|| {
                        panic!("{language:?} subtitle did not fit without clipping: {subtitle}")
                    });
                assert!(
                    sub_style.size >= 13.,
                    "{language:?} subtitle shrank to {}",
                    sub_style.size
                );
                let chip = chip_shapes
                    .iter()
                    .find(|chip| {
                        chip.y >= row.y && chip.y + chip.h <= row.y + row.h && chip.x >= row.x
                    })
                    .expect("row chip");
                let preferred_shapes: Vec<_> = rendered
                    .draw
                    .iter()
                    .filter_map(|draw| match draw {
                        Draw::Shape(rect, 12., 0., _)
                            if rect.y >= row.y
                                && rect.y + rect.h <= row.y + row.h
                                && rect.x >= row.x =>
                        {
                            Some(*rect)
                        }
                        _ => None,
                    })
                    .collect();
                let overlaps = |a: Rect, b: Rect| {
                    a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
                };
                assert!(
                    !overlaps(*name_rect, *chip),
                    "{language:?} app name overlaps chip"
                );
                assert!(
                    !overlaps(*sub_rect, *chip),
                    "{language:?} subtitle overlaps chip"
                );
                for badge in preferred_shapes {
                    assert!(!overlaps(*name_rect, badge));
                    assert!(!overlaps(*sub_rect, badge));
                }
                assert!(!name.contains('…') && !subtitle.contains('…'));
            }

            let direct_chip = rendered
                .draw
                .iter()
                .find_map(|draw| match draw {
                    Draw::Shape(rect, _, 0., fill)
                        if rect.h == CAPABILITY_CHIP_HEIGHT
                            && color_near(*fill, c(0x1b4275, 1.)) =>
                    {
                        Some(*rect)
                    }
                    _ => None,
                })
                .expect("focused Direct play chip");
            let play_rect = rendered
                .draw
                .iter()
                .find_map(|draw| match draw {
                    Draw::TintedImage(path, rect, ..) if path.ends_with("ui-icons/play.lvec") => {
                        Some(*rect)
                    }
                    _ => None,
                })
                .expect("Direct play chip has the play icon");
            assert!(play_rect.w >= 18. && play_rect.h >= 18.);
            let window_rect = rendered
                .draw
                .iter()
                .find_map(|draw| match draw {
                    Draw::TintedImage(path, rect, ..)
                        if path.ends_with("ui-icons/app-window.lvec") =>
                    {
                        Some(*rect)
                    }
                    _ => None,
                })
                .expect("App only chip has the app-window icon");
            assert!(window_rect.w >= 18. && window_rect.h >= 18.);
            if language.is_rtl() {
                assert!(
                    (play_rect.x + play_rect.w - (direct_chip.x + direct_chip.w - 11.)).abs()
                        < 0.01,
                    "RTL mirrors the icon to the logical leading edge inside the chip"
                );
            } else {
                assert!(
                    (play_rect.x - (direct_chip.x + 11.)).abs() < 0.01,
                    "LTR places the icon at the leading edge inside the chip"
                );
            }
        }
    }

    #[test]
    fn settings_playback_and_legacy_discover_rows_show_capability_chips() {
        let assets = assets();
        let mut state = content_chooser_state(Language::En);
        state.overlay = None;
        state.preferences.jellyfin_playback_app = "org.jellyfin.webos".into();
        state.open(2);
        state.section = crate::state::CONTENT_SECTION;
        state.subpage = Some(Subpage::Jellyfin);
        let settings = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let labels: Vec<_> = settings
            .draw
            .iter()
            .filter_map(|draw| match draw {
                Draw::Text(label, ..) => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"App only"));
        assert!(labels.contains(&"Playback app"));
        assert!(labels.contains(&"Opens app only (no item handoff)"));
        assert!(settings.draw.iter().any(|draw| matches!(
            draw,
            Draw::Shape(rect, _, 0., fill)
                if rect.h == CAPABILITY_CHIP_HEIGHT && color_near(*fill, c(0xffffff, 0.08))
        )));
        assert!(settings.draw.iter().any(|draw| matches!(
            draw,
            Draw::TintedImage(path, ..) if path.ends_with("ui-icons/app-window.lvec")
        )));

        state.preferences.jellyfin_playback_app = "org.litefin.app".into();
        let direct = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let labels: Vec<_> = direct
            .draw
            .iter()
            .filter_map(|draw| match draw {
                Draw::Text(label, ..) => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"Direct play"));
        assert!(labels.contains(&"Opens selected item"));
        assert!(direct.draw.iter().any(|draw| matches!(
            draw,
            Draw::TintedImage(path, ..) if path.ends_with("ui-icons/play.lvec")
        )));

        let mut legacy = State::new(Preferences::default());
        legacy.set_inventory(demo_inventory(), None);
        legacy.open_discovery();
        legacy.activate();
        let rendered = scene(&legacy, &assets, OffsetDateTime::UNIX_EPOCH);
        let labels: Vec<_> = rendered
            .draw
            .iter()
            .filter_map(|draw| match draw {
                Draw::Text(label, ..) => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"Direct play"));
        assert!(labels.contains(&"App only"));
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::TintedImage(path, ..) if path.ends_with("ui-icons/play.lvec")
        )));
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::TintedImage(path, ..) if path.ends_with("ui-icons/app-window.lvec")
        )));
        assert!(
            !rendered
                .controls
                .iter()
                .any(|control| matches!(control.target, Target::ContentApp(_)))
        );
    }

    #[test]
    fn home_content_peek_accepts_non_jellyfin_provider_descriptor_without_controls() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        state.preferences.app_drawer_style = crate::model::AppDrawerStyle::Tvos;
        state
            .content_thumb_art
            .insert("yt-peek".into(), "/tmp/yt-peek.jpg".into());
        let item = capability_test_item("yt-peek", crate::discovery::model::Provider::YouTube);
        let geometry = crate::discovery::home::ContentRowGeometry {
            card_width: 300.,
            art_height: 160.,
            card_gap: 20.,
            meta_height: 70.,
            header_height: 48.,
            section_gap: 28.,
            visible_cards: 4,
            radius: 14.,
        };
        let rows = vec![crate::discovery::home::ContentRowPreview {
            provider: crate::discovery::model::Provider::YouTube,
            title: "YouTube suggestions",
            title_key: None,
            items: vec![item],
            kind: None,
            row_index: 100,
            error: None,
            geometry,
        }];
        let y = state.home_peek_card_y();
        let mut peek = Scene::new();
        assert!(discovery_view::home_content_peek(
            &mut peek, &state, &assets, &rows, y,
        ));
        assert!(peek.controls.is_empty());
        assert!(!peek.draw.iter().any(|draw| matches!(draw, Draw::Text(..))));
        let expected = Rect::new(84., y, 300., 160.);
        let image_index = peek
            .draw
            .iter()
            .position(|draw| {
                matches!(draw, Draw::Image(path, rect, 14., true)
                    if path == "/tmp/yt-peek.jpg" && *rect == expected)
            })
            .expect("peek cached art image");
        assert!(
            peek.draw[..image_index].iter().any(|draw| matches!(
                draw,
                Draw::RoundedGradient(rect, 14., top, bottom)
                    if *rect == expected
                        && !(color_near(*top, c(0x273243, 1.))
                            && color_near(*bottom, c(0x121821, 1.)))
            )),
            "peek draws deterministic placeholder art before overlaying cached art"
        );
        assert!(
            peek.draw
                .iter()
                .all(|draw| !matches!(draw, Draw::TintedImage(..))),
            "peek quiet placeholder omits the kind badge and icons"
        );

        // No cached art path returns false so library_grid keeps the app-grid
        // peek; revoked paths are omitted rather than drawing placeholder slabs.
        state.content_thumb_art.clear();
        let mut pending = Scene::new();
        assert!(!discovery_view::home_content_peek(
            &mut pending,
            &state,
            &assets,
            &rows,
            y,
        ));
        assert!(pending.controls.is_empty());
        assert!(pending.draw.is_empty());

        // Pending first non-empty row never searches later non-empty rows.
        let later_ready = crate::discovery::home::ContentRowPreview {
            items: vec![capability_test_item(
                "yt-later",
                crate::discovery::model::Provider::YouTube,
            )],
            geometry: crate::discovery::home::ContentRowGeometry {
                card_width: 280.,
                art_height: 150.,
                card_gap: 16.,
                ..geometry
            },
            ..rows[0].clone()
        };
        state
            .content_thumb_art
            .insert("yt-later".into(), "/tmp/yt-later.jpg".into());
        let mut later = Scene::new();
        assert!(!discovery_view::home_content_peek(
            &mut later,
            &state,
            &assets,
            &[rows[0].clone(), later_ready.clone()],
            y,
        ));
        assert!(later.draw.is_empty());

        // Empty/error-only leading rows are skipped to the first non-empty row.
        let error_first = crate::discovery::home::ContentRowPreview {
            items: Vec::new(),
            error: Some("contentRowError"),
            ..rows[0].clone()
        };
        let mut skipped = Scene::new();
        assert!(discovery_view::home_content_peek(
            &mut skipped,
            &state,
            &assets,
            &[error_first.clone(), later_ready.clone()],
            y,
        ));
        assert!(skipped.controls.is_empty());
        assert!(
            !skipped
                .draw
                .iter()
                .any(|draw| matches!(draw, Draw::Text(..)))
        );
        assert!(
            skipped
                .draw
                .iter()
                .all(|draw| !matches!(draw, Draw::TintedImage(..))),
            "peek quiet placeholder omits the kind badge and icons"
        );
        assert!(skipped.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, rect, 14., true)
                if path == "/tmp/yt-later.jpg"
                    && *rect == Rect::new(84., y, 280., 150.)
        )));

        // With no non-empty row at all, fall back without drawing.
        let mut fallback = Scene::new();
        assert!(!discovery_view::home_content_peek(
            &mut fallback,
            &state,
            &assets,
            &[error_first],
            y,
        ));
        assert!(fallback.draw.is_empty());
        assert!(fallback.controls.is_empty());
    }

    #[test]
    fn tvos_home_peek_swaps_to_content_art_quietly_and_aligns_with_apps() {
        let assets = assets();
        let preferences = Preferences {
            jellyfin_server_url: "http://jellyfin.local".into(),
            jellyfin_server_name: "Home Jellyfin".into(),
            jellyfin_account_id: "test-account".into(),
            jellyfin_account_name: "Alex".into(),
            ..Preferences::default()
        };
        let mut state = State::new(preferences);
        state.set_inventory(demo_inventory(), None);
        state.preferences.app_drawer_style = crate::model::AppDrawerStyle::Tvos;
        state.preferences.reduced_motion = true;
        state.content_library_active = true;
        state.content_row_items[0] = vec![capability_test_item(
            "peek-row",
            crate::discovery::model::Provider::Jellyfin,
        )];
        state.open(0);
        state.content_thumb_art.clear();
        let fallback = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let peek_y = state.home_peek_card_y();
        assert!((peek_y - 1056.).abs() < 0.001);
        assert!(fallback.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, rect, ..) if path.starts_with("surfaces/") && rect.y > 1000.
        )));
        assert!(!fallback.draw.iter().any(|draw| matches!(
            draw,
            Draw::RoundedGradient(rect, 18., _, _)
                if *rect == Rect::new(84., peek_y, 320., 180.)
        )));
        let focus = state.focus.clone();
        let home_scroll = state.home_scroll;
        state
            .content_thumb_art
            .insert("peek-row".into(), "/tmp/peek-row.jpg".into());
        let rendered = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!((peek_y - 1056.).abs() < 0.001);
        assert!(rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, rect, 18., true)
                if path == "/tmp/peek-row.jpg"
                    && rect.x == 84.
                    && rect.y == peek_y
                    && rect.w == 320.
                    && rect.h == 180.
        )));
        assert!(!rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, rect, ..) if path.starts_with("surfaces/") && rect.y > 1000.
        )));
        assert!(!rendered.draw.iter().any(|draw| matches!(
            draw,
            Draw::Text(label, ..) if label == "Capability Item" || label.contains("Continue Watching")
        )));
        assert!(rendered.controls.iter().all(|control| !matches!(
            control.target,
            Target::HomeRowItem(..) | Target::HomeRowRetry(_)
        )));
        assert_eq!(state.focus, focus);
        assert_eq!(state.home_scroll, home_scroll);
        assert!(state.overlay.is_none());
        assert!(state.home_backdrop_path().is_none());
        assert!(!matches!(
            state.home_background,
            Some(HomeBackgroundLayer::Backdrop(_))
        ));
        assert!(state.hit_test(&rendered.controls, 120., 1068.).is_none());

        // A pending first non-empty row falls back to app peek and never jumps
        // to a later non-empty row, even when that later row has ready art.
        state.content_thumb_art.clear();
        state.content_row_items[1] = vec![capability_test_item(
            "peek-next",
            crate::discovery::model::Provider::Jellyfin,
        )];
        state
            .content_thumb_art
            .insert("peek-next".into(), "/tmp/peek-next.jpg".into());
        let next_row = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(!next_row.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, ..) if path == "/tmp/peek-next.jpg"
        )));
        assert!(next_row.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, rect, ..) if path.starts_with("surfaces/") && rect.y > 1000.
        )));
        assert!(!next_row.draw.iter().any(|draw| matches!(
            draw,
            Draw::RoundedGradient(rect, 18., _, _)
                if *rect == Rect::new(84., peek_y, 320., 180.)
        )));
        state.content_thumb_art.clear();
        state.content_row_items[1].clear();
        state
            .content_thumb_art
            .insert("peek-row".into(), "/tmp/peek-row.jpg".into());
        state.preferences.jellyfin_home_rows.continue_watching = false;
        let disabled = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(!disabled.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, ..) if path == "/tmp/peek-row.jpg"
        )));
        assert!(disabled.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, rect, ..) if path.starts_with("surfaces/") && rect.y > 1000.
        )));
        assert_eq!(state.focus, focus);
        assert_eq!(state.home_scroll, home_scroll);
        state.preferences.jellyfin_home_rows.continue_watching = true;

        // An empty/error-only first row is skipped to the first non-empty row;
        // that row's ready art drives the content peek.
        state.content_row_items[0].clear();
        state.content_row_errors[0] = Some("contentRowError");
        state.content_row_items[1] = vec![capability_test_item(
            "peek-next",
            crate::discovery::model::Provider::Jellyfin,
        )];
        state
            .content_thumb_art
            .insert("peek-next".into(), "/tmp/peek-next.jpg".into());
        let error_first = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(error_first.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, rect, 18., true)
                if path == "/tmp/peek-next.jpg"
                    && *rect == Rect::new(84., peek_y, 320., 180.)
        )));
        assert!(!error_first.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, rect, ..) if path.starts_with("surfaces/") && rect.y > 1000.
        )));
        // The skipped-row peek card continues at the same y when the Apps
        // drawer opens, then settles to the second row's layout position.
        state.open(1);
        state.drawer_visibility = 0.;
        state.scroll = 0.;
        let opening = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let opening_second = opening
            .draw
            .iter()
            .find_map(|draw| match draw {
                Draw::Image(path, rect, ..) if path == "/tmp/peek-next.jpg" => Some(*rect),
                _ => None,
            })
            .expect("second-row art during opening");
        assert_eq!(opening_second, Rect::new(84., peek_y, 320., 180.));
        state.drawer_visibility = 1.;
        let settled = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let settled_second = settled
            .draw
            .iter()
            .find_map(|draw| match draw {
                Draw::Image(path, rect, ..) if path == "/tmp/peek-next.jpg" => Some(*rect),
                _ => None,
            })
            .expect("second-row art settled");
        let second_row_y = state.drawer_grid_top()
            + 2. * crate::state::HOME_FEED_ROW_HEADER
            + crate::state::HOME_FEED_ERROR_HEIGHT
            + crate::state::HOME_FEED_SECTION_GAP;
        assert_eq!(settled_second, Rect::new(84., second_row_y, 320., 180.));
        state.open(0);
        state.drawer_visibility = 0.;
        state.scroll = 0.;
        state.content_row_errors[0] = None;
        state.content_row_items[0] = vec![capability_test_item(
            "peek-row",
            crate::discovery::model::Provider::Jellyfin,
        )];
        state.content_row_items[1].clear();
        state.content_thumb_art.clear();
        state
            .content_thumb_art
            .insert("peek-row".into(), "/tmp/peek-row.jpg".into());

        // Seamless start at progress 0 and settled Page::Apps layout at progress 1.
        state.open(1);
        state.drawer_visibility = 0.;
        state.scroll = 0.;
        let opening = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let opening_art = opening
            .draw
            .iter()
            .find_map(|draw| match draw {
                Draw::Image(path, rect, ..) if path == "/tmp/peek-row.jpg" => Some(*rect),
                _ => None,
            })
            .expect("row art during opening");
        assert!((opening_art.y - peek_y).abs() < 0.001);
        state.drawer_visibility = 0.5;
        let mid = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let mid_art = mid
            .draw
            .iter()
            .find_map(|draw| match draw {
                Draw::Image(path, rect, ..) if path == "/tmp/peek-row.jpg" => Some(*rect),
                _ => None,
            })
            .expect("row art mid-transition");
        assert!((mid_art.y - state.home_peek_card_y()).abs() < 0.001);
        let settled_y = state.drawer_grid_top() + 42.;
        assert!(mid_art.y < peek_y && mid_art.y > settled_y);
        state.drawer_visibility = 1.;
        let opened = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let opening_art = opened
            .draw
            .iter()
            .find_map(|draw| match draw {
                Draw::Image(path, rect, ..) if path == "/tmp/peek-row.jpg" => Some(*rect),
                _ => None,
            })
            .expect("settled row art");
        assert!(
            (opening_art.y - state.drawer_grid_top() - crate::state::HOME_FEED_ROW_HEADER).abs()
                < 0.001
        );
        let first_app = opened
            .controls
            .iter()
            .find(|control| matches!(control.target, Target::App(_)))
            .expect("app grid follows content rows");
        assert!((first_app.rect.y - state.apps_grid_top()).abs() < 0.001);
    }

    #[test]
    fn production_ordered_rows_drive_fake_provider_peek_and_drawer_geometry() {
        let assets = assets();
        let preferences = Preferences {
            jellyfin_server_url: "http://jellyfin.local".into(),
            jellyfin_server_name: "Home Jellyfin".into(),
            jellyfin_account_id: "test-account".into(),
            jellyfin_account_name: "Alex".into(),
            ..Preferences::default()
        };
        let mut state = State::new(preferences);
        state.set_inventory(demo_inventory(), None);
        state.preferences.app_drawer_style = crate::model::AppDrawerStyle::Tvos;
        state.preferences.reduced_motion = true;
        state.content_library_active = true;
        state.content_row_items[0] = vec![capability_test_item(
            "jellyfin-peek",
            crate::discovery::model::Provider::Jellyfin,
        )];
        state
            .content_thumb_art
            .insert("jellyfin-peek".into(), "/tmp/jellyfin-peek.jpg".into());
        state
            .content_thumb_art
            .insert("yt-fake".into(), "/tmp/yt-fake.jpg".into());
        let geometry = crate::discovery::home::ContentRowGeometry {
            card_width: 300.,
            art_height: 160.,
            card_gap: 20.,
            meta_height: 70.,
            header_height: 48.,
            section_gap: 28.,
            visible_cards: 4,
            radius: 14.,
        };
        let fake = crate::discovery::home::ContentRowPreview {
            provider: crate::discovery::model::Provider::YouTube,
            title: "Suggestions",
            title_key: None,
            items: vec![capability_test_item(
                "yt-fake",
                crate::discovery::model::Provider::YouTube,
            )],
            kind: None,
            row_index: 100,
            error: None,
            geometry,
        };
        state.inject_content_row_preview(fake);
        let ordered = state.content_row_previews();
        assert_eq!(ordered.len(), 2);
        assert_eq!(
            ordered[0].provider,
            crate::discovery::model::Provider::YouTube
        );
        assert_eq!(
            ordered[1].provider,
            crate::discovery::model::Provider::Jellyfin
        );
        let layouts = state.home_row_layouts();
        assert_eq!(layouts[0].row.geometry, geometry);
        let jellyfin_header = state.drawer_grid_top()
            + geometry.header_height
            + geometry.art_height
            + geometry.meta_height
            + geometry.section_gap;
        assert!((layouts[1].header_y - jellyfin_header).abs() < 0.001);
        assert!(
            (state.apps_grid_top()
                - (jellyfin_header
                    + crate::discovery::home::JELLYFIN_ROW_GEOMETRY.header_height
                    + crate::discovery::home::JELLYFIN_ROW_GEOMETRY.art_height
                    + crate::discovery::home::JELLYFIN_ROW_GEOMETRY.meta_height
                    + crate::discovery::home::JELLYFIN_ROW_GEOMETRY.section_gap))
                .abs()
                < 0.001
        );

        // Home peek uses the injected provider's geometry/art ahead of Jellyfin.
        state.open(0);
        let peek_y = state.home_peek_card_y();
        assert!((peek_y - 1056.).abs() < 0.001);
        let home = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(home.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, rect, 14., true)
                if path == "/tmp/yt-fake.jpg"
                    && *rect == Rect::new(84., peek_y, 300., 160.)
        )));
        assert!(!home.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, ..) if path == "/tmp/jellyfin-peek.jpg"
        )));
        assert!(!home.controls.iter().any(|control| matches!(
            control.target,
            Target::HomeRowItem(..) | Target::HomeRowRetry(_)
        )));

        // Expanded drawer consumes the same ordered descriptors/geometry.
        state.open(1);
        state.drawer_visibility = 1.;
        let drawer = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let labels: Vec<_> = drawer
            .draw
            .iter()
            .filter_map(|draw| match draw {
                Draw::Text(label, ..) => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&"YouTube · Suggestions"));
        assert!(labels.contains(&"Jellyfin · Continue Watching"));
        assert!(drawer.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, rect, 14., true)
                if path == "/tmp/yt-fake.jpg"
                    && *rect
                        == Rect::new(
                            84.,
                            state.drawer_grid_top() + geometry.header_height,
                            300.,
                            160.
                        )
        )));
        assert!(drawer.draw.iter().any(|draw| matches!(
            draw,
            Draw::Image(path, rect, 18., true)
                if path == "/tmp/jellyfin-peek.jpg"
                    && *rect
                        == Rect::new(
                            84.,
                            jellyfin_header
                                + crate::discovery::home::JELLYFIN_ROW_GEOMETRY.header_height,
                            320.,
                            180.
                        )
        )));

        // The injected provider row can be focused/revealed and opened through
        // the generic ordered-row lookup (detail/activation path, no indexing panic).
        let fake_target = Target::HomeRowItem(100, "yt-fake".into());
        let fake_control = drawer
            .controls
            .iter()
            .find(|control| control.target == fake_target)
            .expect("fake provider card control");
        assert!(
            state.hit_test(
                &drawer.controls,
                fake_control.rect.x + 10.,
                fake_control.rect.y + 10.
            ) == Some(fake_target.clone())
        );
        state.focus(fake_target.clone(), &drawer.controls);
        assert_eq!(state.focus, fake_target);
        state.reveal_focus(&drawer.controls);
        state.activate();
        assert!(matches!(state.overlay, Some(Overlay::ContentDetails)));
        assert_eq!(
            state.content_detail_item().map(|item| item.id.as_str()),
            Some("yt-fake")
        );
        assert_eq!(
            state.content_detail.as_ref().map(|detail| detail.row),
            Some(100)
        );
        state.back();
        assert_eq!(state.focus, fake_target);
        assert!(state.overlay.is_none());

        // Mid-transition offsets share the first descriptor geometry too.
        state.drawer_visibility = 0.5;
        let mid = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let mid_art = mid
            .draw
            .iter()
            .find_map(|draw| match draw {
                Draw::Image(path, rect, 14., true) if path == "/tmp/yt-fake.jpg" => Some(*rect),
                _ => None,
            })
            .expect("mid-transition fake provider art");
        assert!((mid_art.y - state.home_peek_card_y()).abs() < 0.001);
        assert!(mid_art.y < peek_y && mid_art.y > state.drawer_grid_top() + geometry.header_height);
    }

    #[test]
    fn arbitrary_provider_row_anchor_and_reveal_do_not_panic() {
        let assets = assets();
        let mut state = State::new(Preferences::default());
        state.set_inventory(demo_inventory(), None);
        state.preferences.app_drawer_style = crate::model::AppDrawerStyle::Tvos;
        state.preferences.reduced_motion = true;
        state.content_library_active = true;
        let geometry = crate::discovery::home::ContentRowGeometry {
            card_width: 260.,
            art_height: 150.,
            card_gap: 18.,
            meta_height: 66.,
            header_height: 46.,
            section_gap: 26.,
            visible_cards: 4,
            radius: 12.,
        };
        let items = (0..6)
            .map(|index| {
                capability_test_item(
                    &format!("yt-{index}"),
                    crate::discovery::model::Provider::YouTube,
                )
            })
            .collect();
        state.inject_content_row_preview(crate::discovery::home::ContentRowPreview {
            provider: crate::discovery::model::Provider::YouTube,
            title: "Suggestions",
            title_key: None,
            items,
            kind: None,
            row_index: 100,
            error: None,
            geometry,
        });
        state.open(1);
        state.drawer_visibility = 1.;
        let before = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        let target = Target::HomeRowItem(100, "yt-5".into());
        assert!(
            before
                .controls
                .iter()
                .all(|control| control.target != target)
        );
        state.focus(target.clone(), &before.controls);
        assert_eq!(state.home_row_start(100), 2);
        assert_eq!(state.focus, target);
        let after = scene(&state, &assets, OffsetDateTime::UNIX_EPOCH);
        assert!(
            after
                .controls
                .iter()
                .any(|control| control.target == target)
        );
        let _ = state.reveal_focus(&after.controls);
        assert_eq!(state.home_row_start(100), 2);
    }
}
