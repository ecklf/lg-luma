use super::*;
use luma_widget_runtime::{BUTTON_GAP, Line, Row as LayoutRow, Series, Span, buttons};

mod button;
mod history;

fn widget_color(name: &str, opacity: f32) -> [f32; 4] {
    match name {
        "secondary" => c(0xf5f5f5, opacity),
        "success" => c(0x32d583, opacity),
        "danger" => c(0xf97066, opacity),
        _ => {
            if let Some(hex) = name.strip_prefix('#')
                && let Ok(value) = u32::from_str_radix(hex, 16)
            {
                if hex.len() == 8 {
                    return c(value >> 8, opacity * (value & 255) as f32 / 255.);
                }
                return c(value, opacity);
            }
            [WHITE[0], WHITE[1], WHITE[2], opacity]
        }
    }
}

/// The photo credit of the background in use, between the widget grid and the dock. It
/// crossfades with the picture.
fn wallpaper_credit(out: &mut Scene, state: &State, assets: &Assets) {
    let shown = state.background_alpha();
    let previous = state
        .previous_background
        .as_ref()
        .map(|(id, _)| (id, 1. - shown));
    for (id, alpha) in previous
        .into_iter()
        .chain([(&state.preferences.background, shown)])
    {
        let Some(item) = state.wallpapers.iter().find(|item| item.id == *id) else {
            continue;
        };
        let Some(credit) = &item.credit else { continue };
        // The classic gradient darkens this strip of any photo: only white reads on it.
        let dark = item.credit_dark && assets.background(state, id) != item.image();
        let (label, mut style) = assets.fit_line(credit, text(17., 550, 0.), 900., 17.);
        let height = style.size * style.line_height;
        let mut rect = Rect::new(936., 798. - height / 2., 900., height);
        // Photos are not mirrored, so undo Scene::mirror: `credit_dark` is about this side.
        if state.layout_rtl() {
            rect.mirror();
        } else {
            style.align_right = true;
        }
        let color = c(if dark { 0x16181b } else { 0xf5f5f5 }, alpha);
        out.text(label, rect, style, color, false);
    }
}

pub(super) fn home_widgets(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    let start = out.draw.len();
    wallpaper_credit(out, state, assets);
    let p = &state.preferences;
    for widget in p.widgets().into_iter().filter(|w| p.has_widget(*w)) {
        let cell = configured_widget_rect(state, widget, p.widget_position(widget));
        if let HomeWidget::Shortcut(i) = widget {
            let Some(tile) = p.shortcut(i) else { continue };
            let target = Target::HomeShortcut(tile.id.clone());
            let focused = state.focus == target && state.overlay.is_none();
            out.shape(cell, 20., c(0x151515, if focused { 0.72 } else { 0.44 }));
            if focused {
                out.border(cell, 20., 3., WHITE);
            }
            out.icon(
                assets,
                tile.icon(),
                Rect::new(cell.x + cell.w / 2. - 21., cell.y + 21., 42., 42.),
                WHITE,
            );
            let (label, style) =
                assets.fit_line(&tile.title, text(24., 600, -0.02), cell.w - 32., 16.);
            out.text(
                label,
                Rect::new(cell.x + 16., cell.y + 74., cell.w - 32., 34.),
                style,
                WHITE,
                true,
            );
            out.control(target, cell, true);
            continue;
        }
        if let HomeWidget::Lua(i) = widget {
            let card = state.lua_cards.get(&i);
            let failed = card.is_some_and(|c| c.failed);
            let rows = card.map_or(&[][..], |c| &c.rows);
            if rows.is_empty() {
                paint_lines(
                    out,
                    assets,
                    cell,
                    &[
                        Line::Text(widget_label(state, widget)),
                        Line::Caption(
                            p.language
                                .t(if failed {
                                    "marketUnavailable"
                                } else {
                                    "marketLoading"
                                })
                                .into(),
                        ),
                    ],
                    Context::default(),
                );
            } else {
                let chart = matches!(rows, [Line::History(_)]);
                let glass = chart || on_glass(rows);
                // History replaces its current reading with the error status so the
                // chart controls never move when the feed becomes unavailable.
                let has_status =
                    !chart && card.is_some_and(|c| c.failed || c.action_failed || c.pending);
                let content = if chart {
                    out.shadow(cell, 31., 20., 6., 0.2);
                    cell
                } else if glass {
                    out.shadow(cell, 31., 20., 6., 0.2);
                    panel(out, cell);
                    inside(cell, rows)
                } else {
                    Rect {
                        h: cell.h - if has_status { 20. } else { 0. },
                        ..cell
                    }
                };
                out.draw.push(Draw::Clip(Some(content)));
                let context = Context {
                    images: card.map(|c| &c.images),
                    host: glass.then_some((state, i)),
                    glass: glass && !chart,
                };
                paint_lines(out, assets, content, rows, context);
                if has_status && !glass {
                    let footer = Rect::new(cell.x, cell.y + cell.h - 19., cell.w, 19.);
                    out.draw.push(Draw::Clip(Some(footer)));
                    status(out, state, assets, i, footer);
                }
                out.draw.push(Draw::Clip(None));
                if has_status && glass {
                    notice(out, state, assets, i, cell);
                }
            }
            continue;
        }
        let rows = state.builtin_cards.rows(state, widget, now, None);
        let first = out.draw.len();
        let forecast = widget == HomeWidget::WeatherForecast;
        if forecast {
            out.draw.push(Draw::Clip(Some(cell)));
        }
        paint_lines(out, assets, cell, &rows, Context::default());
        if forecast {
            // Nested daily rows restore the card clip. Don't clip later Home content.
            out.draw.push(Draw::Clip(None));
        }
        // Focus and actions belong to the launcher, never to untrusted code.
        if widget.is_weather() {
            let config = p.weather_settings(widget);
            if config.location.is_none() {
                let target = if widget == HomeWidget::Weather || (forecast && !p.show_weather) {
                    Target::WeatherConfigure
                } else {
                    Target::ConfigureWidget(widget)
                };
                let whole_card =
                    forecast || config.small || config.style == crate::model::WeatherStyle::OneLine;
                let mut hit = cell;
                if !whole_card {
                    hit.h = if config.style == crate::model::WeatherStyle::Compact {
                        168.
                    } else {
                        268.
                    };
                }
                if state.focus == target && !state.pointer {
                    if whole_card {
                        out.border(cell.inset(-5.), 8.6, 2., WHITE);
                    } else if let Some(Draw::Text(_, r, font, ..)) = out.draw[first..].last() {
                        let leading = font.size * (font.line_height - 1.).max(0.);
                        let focus =
                            Rect::new(r.x, r.y + leading / 2., r.w, (r.h - leading).max(font.size));
                        out.border(focus.inset(-5.), 8.6, 2., c(0xf0f0f0, 0.95));
                    }
                }
                out.control(target, hit, true);
            }
        }
    }
    out.fade(start, 1. - state.drawer_progress(), 1.);
}

pub(super) fn preview(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    style: crate::model::WeatherStyle,
    rect: Rect,
) {
    use crate::model::WeatherStyle;
    let rows = state.builtin_cards.rows(
        state,
        state.active_weather,
        OffsetDateTime::UNIX_EPOCH,
        Some(style),
    );
    let h = match style {
        WeatherStyle::OneLine => 36.,
        WeatherStyle::Compact => 164.,
        _ => 222.,
    };
    let first = out.draw.len();
    paint_lines(
        out,
        assets,
        Rect::new(0., 0., 1000., 280.),
        &rows,
        Context::default(),
    );
    for item in &mut out.draw[first..] {
        let r = match item {
            Draw::Text(_, r, font, ..) => {
                font.size *= 0.5;
                r
            }
            Draw::Image(_, r, ..) | Draw::TintedImage(_, r, ..) => r,
            _ => continue,
        };
        *r = Rect::new(
            rect.x + 32. + r.x * 0.5,
            rect.y + (rect.h - h * 0.5) / 2. + r.y * 0.5,
            r.w * 0.5,
            r.h * 0.5,
        );
    }
}

#[derive(Clone, Copy, Default)]
struct Context<'a> {
    images: Option<&'a crate::widgets::Images>,
    /// Whose buttons these are. Built-in cards have none.
    host: Option<(&'a State, u32)>,
    glass: bool,
}

fn contains(line: &Line, test: fn(&Line) -> bool) -> bool {
    test(line)
        || matches!(line, Line::Layout { items, .. } if items.iter().any(|l| contains(l, test)))
}

/// Buttons and charts sit on the glass of a history card. Text stays on the wallpaper, like
/// the greeting. So does a card whose script placed every row itself.
fn on_glass(rows: &[Line]) -> bool {
    !rows
        .iter()
        .any(|line| matches!(line, Line::Row(row) if row.top.is_some()))
        && rows
            .iter()
            .any(|line| contains(line, |l| matches!(l, Line::Button(_) | Line::Chart { .. })))
}

fn panel(out: &mut Scene, cell: Rect) {
    out.glass(cell, 31.);
    out.shape(cell.inset(1.), 30., c(0x0c2040, 0.19));
    out.draw.push(Draw::RoundedGradient(
        cell.inset(1.),
        30.,
        c(0xecf7ff, 0.066),
        c(0x0a1432, 0.13),
    ));
    out.border(cell, 31., 1., c(0xffffff, 0.145));
}

/// The room for a card's rows on its glass.
fn inside(cell: Rect, rows: &[Line]) -> Rect {
    // Corners of buttons and pictures run parallel to the panel's. Text needs more distance.
    let text =
        |line: &Line| !matches!(line, Line::Button(_) | Line::Image(_) | Line::Layout { .. });
    let side = if rows.iter().any(|line| contains(line, text)) {
        24.
    } else {
        13.
    };
    // Three lines in one grid row need every pixel.
    let top = if cell.h / (rows.len() as f32) < 50. {
        9.
    } else {
        13.
    };
    Rect::new(
        cell.x + side,
        cell.y + top,
        cell.w - 2. * side,
        cell.h - 2. * top,
    )
}

/// What went wrong, on the edge of the glass, where it covers and moves nothing.
fn notice(out: &mut Scene, state: &State, assets: &Assets, widget: u32, cell: Rect) {
    let card = &state.lua_cards[&widget];
    let lang = state.preferences.language;
    let (message, ink) = if card.action_failed {
        let label = buttons(&card.rows)
            .into_iter()
            .find(|button| button.id == card.pressed)
            .map_or_else(
                || widget_label(state, HomeWidget::Lua(widget)),
                |button| button.label.clone(),
            );
        (
            lang.format("tileFailed", &[("tile", &label)]),
            c(0xffc1b8, 1.),
        )
    } else if card.failed {
        (lang.t("lastReading").to_owned(), c(0xffffff, 0.85))
    } else {
        // The pressed button already shows that it is waiting.
        return;
    };
    let (label, style) = assets.fit_line(&message, text(15., 550, 0.), cell.w - 90., 12.);
    let width = assets.width(&label, style).ceil() + 2.;
    let pill = Rect::new(
        cell.x + (cell.w - width - 48.) / 2.,
        cell.y + cell.h - 14.,
        width + 48.,
        28.,
    );
    out.shadow(pill, 14., 10., 3., 0.3);
    out.shape(pill, 14., c(0x2b3138, 0.98));
    out.border(pill, 14., 1., c(0xffffff, 0.16));
    let icon = Rect::new(pill.x + 13., pill.y + 6., 16., 16.);
    out.icon(assets, "alert", icon, ink);
    let place = Rect::new(pill.x + 35., pill.y + 14. - style.size * 0.6, width, 20.);
    out.text(label, place, style, ink, false);
}

/// The largest place for the picture in `slot`, with its own proportions.
fn picture(
    out: &mut Scene,
    assets: &Assets,
    slot: Rect,
    image: Option<&std::sync::Arc<crate::app_artwork::Artwork>>,
) {
    let Some(image) = image else {
        out.shape(slot, 18., c(0xffffff, 0.07));
        let (x, y) = slot.center();
        let size = 40_f32.min(slot.h * 0.5);
        let icon = Rect::new(x - size / 2., y - size / 2., size, size);
        out.icon(assets, "picture", icon, c(0xffffff, 0.35));
        return;
    };
    let rect = fitted(slot, image);
    out.draw.push(Draw::AppImage(
        image.clone(),
        rect,
        18_f32.min(rect.w * 0.12).min(rect.h * 0.12),
        WHITE,
    ));
}

/// The largest place in the middle of `slot` with the shape of `image`.
fn fitted(slot: Rect, image: &crate::app_artwork::Artwork) -> Rect {
    let (w, h) = image.pixels.dimensions();
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let scale = (slot.w / w).min(slot.h / h);
    let (w, h) = (w * scale, h * scale);
    let (x, y) = slot.center();
    Rect::new(x - w / 2., y - h / 2., w, h)
}

/// Rows share the height equally. On glass, text takes only what it needs and leaves the rest
/// to buttons, charts and pictures.
fn heights(assets: &Assets, rows: &[Line], cell: Rect, spacing: f32, glass: bool) -> Vec<f32> {
    let gaps = spacing * (rows.len() - 1) as f32;
    let equal = vec![(cell.h - gaps) / rows.len() as f32; rows.len()];
    if !glass {
        return equal;
    }
    let natural: Vec<_> = rows
        .iter()
        .map(|line| match line {
            Line::Text(_) => Some(30.),
            Line::Caption(_) => Some(24.),
            Line::Headline(_) => Some(50.),
            Line::Divider(_) => Some(11.),
            Line::Row(row) => Some(centered_height(assets, row, cell.w) + 4.),
            Line::Chart {
                series: Series::Progress(_),
                ..
            } => Some(20.),
            _ => None,
        })
        .collect();
    let open = natural.iter().filter(|height| height.is_none()).count();
    let rest = cell.h - gaps - natural.iter().flatten().sum::<f32>();
    if rest < 28. * open as f32 {
        return equal;
    }
    // Without anything that grows, the lines spread out instead of leaving the end empty.
    let extra = if open == 0 {
        rest / rows.len() as f32
    } else {
        0.
    };
    let rest = rest / open.max(1) as f32;
    natural
        .into_iter()
        .map(|height| height.map_or(rest, |height| height + extra))
        .collect()
}

fn status(out: &mut Scene, state: &State, assets: &Assets, widget: u32, mut rect: Rect) {
    let Some(card) = state.lua_cards.get(&widget) else {
        return;
    };
    let lang = state.preferences.language;
    let message = if card.action_failed || card.pending {
        let label = widget_label(state, HomeWidget::Lua(widget));
        lang.format(
            if card.action_failed {
                "tileFailed"
            } else {
                "tileSending"
            },
            &[("tile", &label)],
        )
    } else if card.failed {
        lang.t("lastReading").to_owned()
    } else {
        return;
    };
    let color = if card.action_failed {
        let color = c(0xffc1b8, 1.);
        out.icon(
            assets,
            "alert",
            Rect::new(rect.x, rect.y + 1., 16., 16.),
            color,
        );
        rect.x += 21.;
        rect.w -= 21.;
        color
    } else {
        WHITE
    };
    let (label, style) = assets.fit_line(&message, text(14., 400, 0.), rect.w, 13.);
    out.text(label, rect, style, color, false);
}

pub(super) fn detail(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    widget: u32,
    selection: &crate::state::LuaSelection,
) {
    let item = &selection.item;
    let description = item.detail.as_deref().unwrap_or_default();
    let inner = 800.;
    let body = text(24., 400, -0.01).leading(1.3);
    // Size the panel for the longest detail, including a permanent status
    // slot. Neither browsing nor a refresh should move the pointer controls.
    let details = state.lua_details(widget);
    let paged = details.len() > 1;
    let lines = details
        .iter()
        .filter_map(|i| i.detail.as_deref())
        .map(|detail| assets.lines(detail, body, inner))
        .max()
        .unwrap_or(1);
    let body_height = (lines as f32 * body.size * body.line_height).ceil();
    let height = (body_height + 228.).max(if paged { 312. } else { 0. });
    let width = inner + if paged { 168. } else { 80. };
    let panel = Rect::new((1920. - width) / 2., (1080. - height) / 2., width, height);
    out.modal = Some(panel);
    out.shadow(panel, 28., 100., 24., 0.47);
    out.modal_surface(panel, 28.);
    out.border(panel, 28., 1., c(0xffffff, 0.12));
    let (title, style) = assets.fit_line(&item.label, text(34., 600, -0.03), inner, 22.);
    out.text(
        title,
        Rect::new(panel.x + 40., panel.y + 32., inner, 48.),
        style,
        WHITE,
        true,
    );
    out.text(
        description,
        Rect::new(panel.x + 40., panel.y + 90., inner, body_height),
        body,
        c(0xf5f5f5, 0.85),
        true,
    );
    status(
        out,
        state,
        assets,
        widget,
        Rect::new(panel.x + 40., panel.y + 98. + body_height, inner, 19.),
    );
    if paged && let Some(index) = details.iter().position(|i| i.id == item.id) {
        let x = panel.x + panel.w - 96.;
        let middle = panel.y + (panel.h - 96.) / 2.;
        for (target, icon, y) in [
            (Target::LuaPrevious, "market-up", middle - 84.),
            (Target::LuaNext, "market-down", middle + 24.),
        ] {
            let button = Rect::new(x, y, 60., 60.);
            let focused = state.focus == target;
            out.pill(button, focused, false);
            out.icon(
                assets,
                icon,
                button.inset(16.),
                if focused { c(0x242424, 1.) } else { WHITE },
            );
            out.control(target, button, false);
        }
        out.text(
            format!("{} / {}", index + 1, details.len()),
            Rect::new(x - 10., middle - 12., 80., 24.),
            text(19., 500, 0.),
            WHITE,
            true,
        );
    }
    if item.action.is_some() {
        confirmation_actions(
            out,
            state,
            panel,
            [
                (Some(Target::CloseDialog), "close"),
                (selection.confirm(widget), "confirm"),
            ],
        );
    } else {
        confirmation_actions(out, state, panel, [(Target::CloseDialog, "close")]);
    }
}

fn font(span: &Span, size: f32) -> TextStyle {
    text(size, span.weight, span.tracking).leading(span.leading)
}

fn centered_height(assets: &Assets, row: &LayoutRow, width: f32) -> f32 {
    row.items
        .iter()
        .map(|s| {
            s.height.unwrap_or_else(|| {
                let style = assets.fit_text(&s.value, font(s, s.size), width);
                style.size.max(s.min) * s.leading
            })
        })
        .fold(0., f32::max)
}

fn paint_band(out: &mut Scene, bounds: Rect, span: &Span, band: &luma_widget_runtime::Band) {
    let rect = Rect {
        h: span.height.unwrap_or(span.size).min(bounds.h),
        ..bounds
    };
    let tile = Rect {
        h: (rect.h + band.footer).min(bounds.h),
        ..rect
    };
    let radius = 10_f32.min(rect.w * 0.5).min(rect.h * 0.5);
    let color = widget_color(&span.color, span.opacity);
    out.shape(tile, radius, c(0x090e16, 0.36));
    out.shape(rect, radius, c(0xffffff, 0.08));
    if band.highlight {
        out.shape(tile, radius, c(0x919dff, 0.14));
    }
    for (value, offset, tint) in [
        (band.upper, 0., c(0xffbd49, 0.35)),
        (band.lower, 1. - band.lower, c(0x55aaff, 0.75)),
    ] {
        if value > 0. {
            let fill = Rect {
                y: rect.y + rect.h * offset,
                h: rect.h * value,
                ..rect
            };
            out.shape(fill, radius.min(fill.h * 0.5), tint);
        }
    }
    if band.highlight {
        out.border(tile, radius, 2., color);
    }
    if let Some(point) = band.point {
        let r = 6_f32.min(radius);
        let x = rect.x + rect.w * 0.5;
        let y = rect.y + r + (rect.h - 2. * r) * (1. - point);
        for (radius, tint) in [(r, c(0x101214, 0.5)), (r * 0.67, color)] {
            out.shape(
                Rect::new(x - radius, y - radius, 2. * radius, 2. * radius),
                radius,
                tint,
            );
        }
    }
}

fn paint_row(
    out: &mut Scene,
    assets: &Assets,
    cell: Rect,
    row: &LayoutRow,
    y: f32,
    middle: Option<f32>,
    images: Option<&crate::widgets::Images>,
) {
    let mut x = cell.x + row.left;
    let right = cell.x + cell.w - row.right;
    let column = (right - x + row.gap) / row.items.len() as f32 - row.gap;
    let fixed = |s: &Span| matches!(s.kind.as_str(), "icon" | "weather" | "spacer");
    let mut reserved = 0.;
    let mut shrink = 0.;
    if row.fit {
        // Reserve icons and gaps even when the last label needs an ellipsis.
        reserved = row
            .items
            .iter()
            .filter(|s| fixed(s))
            .map(|s| s.size)
            .sum::<f32>()
            + row.gap * (row.items.len() - 1) as f32;
        let labels = row.items.iter().filter(|s| !fixed(s));
        let limit = labels.clone().map(|s| s.size - s.min).fold(0., f32::max);
        while shrink < limit {
            let width = labels
                .clone()
                .map(|s| assets.width(&s.value, font(s, (s.size - shrink).max(s.min))) + 2.)
                .sum::<f32>();
            if width <= right - x - reserved {
                break;
            }
            shrink += 1.;
        }
    }
    for (i, s) in row.items.iter().enumerate() {
        if row.equal {
            x = cell.x + row.left + i as f32 * (column + row.gap);
        }
        if row.fit && i > 0 {
            reserved -= row.gap;
        }
        let size = if row.fit && fixed(s) {
            reserved -= s.size;
            s.size
        } else {
            (s.size - shrink).max(s.min)
        };
        let own = match s.kind.as_str() {
            "badge" => size * 1.35 + 6.,
            "image" => s.height.unwrap_or(size),
            "icon" | "weather" | "band" | "spacer" => size,
            _ => s.height.unwrap_or(size * s.leading),
        };
        let top = y + s.offset + middle.map_or(0., |height| ((height - own) / 2.).max(0.));
        let space = if row.equal {
            column
        } else {
            right - x - reserved
        };
        if space < 2. || top >= cell.y + cell.h {
            break;
        }
        if let Some(band) = &s.band {
            paint_band(
                out,
                Rect::new(x, top, space, cell.y + cell.h - top),
                s,
                band,
            );
            continue;
        }
        let color = widget_color(&s.color, s.opacity);
        let rect = if row.equal {
            let side = size.min(space);
            Rect::new(x + (space - side) * 0.5, top, side, side)
        } else {
            Rect::new(x, top, size, size)
        };
        let advance = match s.kind.as_str() {
            "spacer" => size,
            "image" => {
                let rect = Rect::new(
                    x,
                    top,
                    s.width.unwrap_or(size).min(space),
                    s.height.unwrap_or(size).min(cell.y + cell.h - top),
                );
                if let Some(image) = images.and_then(|m| m.get(&s.value)) {
                    out.draw.push(Draw::AppImage(
                        image.clone(),
                        rect,
                        8.,
                        [1., 1., 1., s.opacity],
                    ));
                } else {
                    out.shape(rect, 8., c(0xffffff, 0.12));
                }
                rect.w
            }
            "badge" => {
                let width = (assets.width(&s.value, font(s, size)) + 20.).min(space);
                let h = size * 1.35 + 6.;
                let mut fill = color;
                fill[3] *= 0.2;
                out.shape(Rect::new(x, top, width, h), h / 2., fill);
                let (text, style) =
                    assets.fit_line(&s.value, font(s, size), (width - 12.).max(1.), 10.);
                out.text(
                    text,
                    Rect::new(x, top + 3., width, h - 6.),
                    style,
                    color,
                    true,
                );
                width
            }
            "icon" => {
                out.icon(assets, &s.value, rect, color);
                size
            }
            "weather" => {
                let icons = match s.icons.as_str() {
                    "breezy" => WeatherIconStyle::Breezy,
                    "kickstand" => WeatherIconStyle::Kickstand,
                    "lucide" => WeatherIconStyle::Lucide,
                    _ => WeatherIconStyle::Kuankuan,
                };
                paint_weather_icon(out, assets, icons, &s.value, rect);
                size
            }
            _ => {
                let width = s.width.unwrap_or(space).min(space);
                let mut style = font(s, size);
                let (label, style) = if s.wrap {
                    while style.size > s.min && assets.lines(&s.value, style, width) > 2 {
                        style.size = (style.size - 1.).max(s.min);
                    }
                    (s.value.clone(), style)
                } else {
                    assets.fit_line(&s.value, style, width, if row.fit { size } else { s.min })
                };
                let h = s.height.unwrap_or_else(|| {
                    style.size
                        * style.line_height
                        * if s.wrap {
                            assets.lines(&label, style, width) as f32
                        } else {
                            1.
                        }
                });
                if row.equal {
                    out.text(label, Rect::new(x, top, space, h), style, color, true);
                    continue;
                }
                let advance = assets.width(&label, style);
                let advance = if row.fit {
                    (advance + 2.).min(width)
                } else {
                    advance
                };
                let width = if row.fit { advance } else { width };
                out.text(label, Rect::new(x, top, width, h), style, color, false);
                advance
            }
        };
        x += advance + row.gap;
    }
}

fn paint_lines(out: &mut Scene, assets: &Assets, cell: Rect, rows: &[Line], context: Context) {
    let pressable = |line| contains(line, |l| matches!(l, Line::Button(_)));
    let gap = if !rows.iter().any(pressable) {
        0.
    } else if cell.h / (rows.len() as f32) < 44. {
        BUTTON_GAP / 2.
    } else {
        BUTTON_GAP
    };
    paint_rows(out, assets, cell, rows, gap, context);
}

fn paint_rows(
    out: &mut Scene,
    assets: &Assets,
    cell: Rect,
    rows: &[Line],
    spacing: f32,
    context: Context,
) {
    let Context {
        images,
        host,
        glass,
    } = context;
    if rows.is_empty() {
        return;
    }
    let total = rows
        .iter()
        .filter_map(|line| match line {
            Line::Row(row) if row.center => Some(centered_height(assets, row, cell.w)),
            _ => None,
        })
        .sum::<f32>();
    let mut centered = cell.y + ((cell.h - total) * 0.5).max(0.);
    let mut next = cell.y;
    for (line, height) in rows.iter().zip(heights(assets, rows, cell, spacing, glass)) {
        let y = next;
        next += height + spacing;
        let slot = Rect::new(cell.x, y, cell.w, height);
        if host.is_some() {
            // Neither text nor images in other rows may cover a control.
            out.draw.push(Draw::Clip(Some(slot)));
        }
        match line {
            Line::History(_) => {
                if let Some((state, widget)) = host
                    && let Some(page) = state.history_page(widget)
                {
                    history::paint(out, assets, state, widget, slot, page);
                }
            }
            Line::Button(button) => {
                if let Some((state, widget)) = host {
                    button::paint(out, state, assets, slot, widget, button);
                }
            }
            Line::Image(name) => picture(out, assets, slot, images.and_then(|m| m.get(name))),
            Line::Divider(color) => out.shape(
                Rect::new(cell.x, y + height / 2., cell.w, 1.),
                0.,
                widget_color(color, 1.),
            ),
            Line::Layout {
                kind,
                columns,
                widths,
                gap,
                items,
            } => {
                let stack = kind == "stack";
                if glass && kind == "column" {
                    // Its lines share the height the way a card's do.
                    paint_rows(out, assets, slot, items, *gap, context);
                    out.draw.push(Draw::Clip(Some(cell)));
                    continue;
                }
                let count = if stack {
                    1
                } else {
                    items.len().div_ceil(*columns)
                };
                let shares = widths.iter().sum::<f32>();
                let room = cell.w - gap * (*columns - 1) as f32;
                let width = |column: usize| match widths.get(column) {
                    Some(share) => room * share / shares,
                    None => room / *columns as f32,
                };
                let h = (height + gap) / count as f32 - gap;
                for (i, item) in items.iter().enumerate() {
                    let index = if stack { 0 } else { i };
                    let column = index % columns;
                    let before = (0..column).map(|n| width(n) + gap).sum::<f32>();
                    let child = Rect::new(
                        cell.x + before,
                        y + (index / columns) as f32 * (h + gap),
                        width(column),
                        h,
                    );
                    if child.w < 4. || child.h < 4. {
                        continue;
                    }
                    out.draw.push(Draw::Clip(Some(child)));
                    paint_lines(out, assets, child, std::slice::from_ref(item), context);
                    out.draw.push(Draw::Clip(Some(cell)));
                }
            }
            Line::Row(row) => {
                let top = if row.center {
                    let top = centered;
                    centered += centered_height(assets, row, cell.w);
                    top
                } else {
                    row.top.map_or(y, |t| cell.y + t)
                };
                // Beside a button or chart, an icon stands in the middle of its text.
                let middle = (glass && row.top.is_none()).then_some(height);
                paint_row(out, assets, cell, row, top, middle, images);
            }
            Line::Chart { series, color } => {
                let color = widget_color(color, 1.);
                match series {
                    Series::Curve(values) => {
                        let plot = slot.inset(6.);
                        if plot.w > 0.
                            && plot.h > 0.
                            && let Some(value) = values.last()
                        {
                            let x = if values.len() == 1 {
                                plot.center().0
                            } else {
                                out.draw.push(Draw::Curve(plot, values.clone(), color));
                                plot.x + plot.w
                            };
                            let y = plot.y + (1. - value) * plot.h;
                            let mut halo = color;
                            halo[3] *= 0.22;
                            out.shape(Rect::new(x - 6., y - 6., 12., 12.), 6., halo);
                            out.shape(Rect::new(x - 3., y - 3., 6., 6.), 3., color);
                        }
                    }
                    Series::Sparkline(values) => {
                        let step = (cell.w - 4.) / (values.len().saturating_sub(1).max(1) as f32);
                        for (i, &v) in values.iter().enumerate() {
                            let prev = values[i.saturating_sub(1)];
                            let dots = if i == 0 {
                                1
                            } else {
                                (96 / (values.len() - 1)).max(1)
                            };
                            for j in 1..=dots {
                                let t = j as f32 / dots as f32;
                                let x = cell.x + (i as f32 - 1. + t) * step;
                                let y = y + (1. - (prev + (v - prev) * t)) * (height - 4.);
                                out.shape(Rect::new(x, y, 4., 4.), 2., color);
                            }
                        }
                    }
                    Series::Progress(fraction) => {
                        let bar = Rect::new(cell.x, y + height / 2. - 4., cell.w, 8.);
                        out.shape(bar, 4., c(0xffffff, 0.25));
                        if *fraction > 0. {
                            out.shape(Rect::new(bar.x, bar.y, bar.w * fraction, bar.h), 4., color);
                        }
                    }
                    Series::Bars(values) => {
                        // The look of a history card, without its axis and days.
                        let pitch = cell.w / values.len() as f32;
                        let width = (pitch * 0.61).clamp(1., 48.);
                        let bottom = y + height - 3.;
                        out.shape(Rect::new(cell.x, bottom, cell.w, 1.), 0., c(0xffffff, 0.22));
                        let mut base = color;
                        base[3] *= 0.79;
                        for (i, value) in values.iter().enumerate() {
                            let h = ((height - 7.) * value).max(2.);
                            out.draw.push(Draw::RoundedGradient(
                                Rect::new(
                                    cell.x + (i as f32 + 0.5) * pitch - width / 2.,
                                    bottom - h,
                                    width,
                                    h,
                                ),
                                (width * 0.25).min(8.).min(h * 0.5),
                                color,
                                base,
                            ));
                        }
                    }
                }
            }
            Line::Headline(label) | Line::Caption(label) | Line::Text(label) => {
                let (size, weight, alpha) = match line {
                    Line::Headline(_) => (48_f32.min(height * 0.78), 600, 1.),
                    Line::Caption(_) => (18., 400, 0.75),
                    // The title of a history card.
                    _ if glass => (22., 550, 1.),
                    _ => (24., 500, 1.),
                };
                let (label, style) = assets.fit_line(label, text(size, weight, -0.02), cell.w, 14.);
                out.text(
                    label,
                    Rect::new(cell.x, y + (height - size * 1.2) / 2., cell.w, size * 1.2),
                    style,
                    c(0xffffff, alpha),
                    false,
                );
            }
        }
    }
}
