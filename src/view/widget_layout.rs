use super::*;
use luma_widget_runtime::{Line, Row as LayoutRow, Series, Span};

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

pub(super) fn home_widgets(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    let start = out.draw.len();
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
                    None,
                    None,
                );
            } else {
                let interactive = rows.iter().any(|line| matches!(line, Line::Item(_)));
                let chart = matches!(rows, [Line::History(_)]);
                if chart {
                    out.shadow(cell, 31., 20., 6., 0.2);
                }
                // History replaces its current reading with the error status so the
                // chart controls never move when the feed becomes unavailable.
                let has_status =
                    !chart && card.is_some_and(|c| c.failed || c.action_failed || c.pending);
                // Reserve status space even when idle. A request or error must
                // never move the row under a pointer between down and up.
                let content = Rect {
                    h: cell.h - if interactive || has_status { 20. } else { 0. },
                    ..cell
                };
                out.draw.push(Draw::Clip(Some(content)));
                paint_lines(
                    out,
                    assets,
                    content,
                    rows,
                    card.map(|c| &c.images),
                    (interactive || chart).then_some((state, i)),
                );
                if has_status {
                    let footer = Rect::new(cell.x, cell.y + cell.h - 19., cell.w, 19.);
                    out.draw.push(Draw::Clip(Some(footer)));
                    status(out, state, assets, i, footer);
                }
                out.draw.push(Draw::Clip(None));
            }
            continue;
        }
        let rows = state.builtin_cards.rows(state, widget, now, None);
        let first = out.draw.len();
        let forecast = widget == HomeWidget::WeatherForecast;
        if forecast {
            out.draw.push(Draw::Clip(Some(cell)));
        }
        paint_lines(out, assets, cell, &rows, None, None);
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
        None,
        None,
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

fn paint_tile(
    out: &mut Scene,
    assets: &Assets,
    rect: Rect,
    item: &luma_widget_runtime::Item,
    tile: luma_widget_runtime::TileState,
    ready: bool,
) {
    use luma_widget_runtime::TileState;
    let (icon, background, ink) = match tile {
        TileState::On => ("weather-sun", c(0xffd58a, 1.), 0x3d2810),
        TileState::Off => ("weather-moon", c(0x16202c, 0.9), 0xe1ecfa),
        TileState::Unknown => ("circle-minus", c(0x151515, 0.55), 0xa8a8a8),
    };
    let ink = c(ink, if ready { 1. } else { 0.55 });
    out.shape(rect, 22., background);
    if item.action.is_none() && item.detail.is_none() && tile != TileState::Unknown {
        // A state without a switch.
        let corner = Rect::new(rect.x + rect.w - 30., rect.y + 12., 18., 18.);
        out.icon(assets, "eye", corner, ink);
    }
    let (x, y) = rect.center();
    out.icon(assets, icon, Rect::new(x - 19., y - 36., 38., 38.), ink);
    let (label, style) = assets.fit_line(&item.label, text(19., 600, 0.), rect.w - 20., 14.);
    let line = Rect::new(rect.x, y + 9., rect.w, 28.);
    out.text(label, line, style, ink, true);
}

fn item_row(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    slot: Rect,
    widget: u32,
    item: &luma_widget_runtime::Item,
) {
    let Some(selection) = state.lua_selection(widget, Some(&item.id)) else {
        return;
    };
    let enabled = selection.actionable || item.detail.is_some();
    let target = Target::LuaItem(widget, selection);
    let focused = state.focus == target && state.overlay.is_none();
    let pressed = state.pressed.as_ref() == Some(&target);
    if let Some(tile) = item.tile {
        let size = slot.w.min(slot.h);
        let square = Rect::new(
            slot.x + (slot.w - size) / 2.,
            slot.y + (slot.h - size) / 2.,
            size,
            size,
        );
        // Dimmed while a press is on its way or the state may be old.
        let ready = enabled || item.action.is_none();
        paint_tile(out, assets, square, item, tile, ready);
        if pressed && enabled {
            out.shape(square, 22., c(0xffffff, 0.22));
        }
        if focused {
            out.border(square.inset(3.), 19., 4., c(0x0c1118, 0.94));
            out.border(square, 22., 4., WHITE);
        }
        out.control(target, square, true);
        return;
    }
    let rect = Rect::new(slot.x, slot.y + 2., slot.w, slot.h - 4.);
    let radius = 14_f32.min(rect.h / 2.);
    out.shape(rect, radius, c(0x151515, if focused { 0.72 } else { 0.44 }));
    if focused {
        out.border(rect, radius, 2., WHITE);
    }
    if pressed {
        out.shape(rect, radius, c(0xffffff, 0.18));
    }
    let width = rect.w - 32. - if enabled { 24. } else { 0. };
    let (label, style) = assets.fit_line(&item.label, text(22., 600, -0.02), width, 16.);
    let height = style.size * style.line_height;
    out.text(
        label,
        Rect::new(rect.x + 16., rect.y + (rect.h - height) / 2., width, height),
        style,
        c(0xffffff, if enabled { 1. } else { 0.55 }),
        false,
    );
    if enabled {
        out.icon(
            assets,
            if item.detail.is_some() {
                "right"
            } else {
                "arrow"
            },
            Rect::new(rect.x + rect.w - 32., rect.y + rect.h / 2. - 9., 18., 18.),
            WHITE,
        );
    }
    out.control(target, slot, true);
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
        let top = y + s.offset;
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

fn paint_lines(
    out: &mut Scene,
    assets: &Assets,
    mut cell: Rect,
    mut rows: &[Line],
    images: Option<&crate::widgets::Images>,
    interactive: Option<(&State, u32)>,
) {
    let mut spacing = 0.;
    if let [Line::Side { width, items }, rest @ ..] = rows {
        const GAP: f32 = 16.;
        let count = rest.len() as f32;
        let tiles = rest
            .iter()
            .all(|line| matches!(line, Line::Item(item) if item.tile.is_some()));
        // Tiles are square, so what is beside them gets all they leave.
        let share = if tiles {
            spacing = 12.;
            cell.w - GAP - ((cell.h + spacing) / count - spacing).min(140.)
        } else {
            (cell.w - GAP) * width
        };
        let side = Rect { w: share, ..cell };
        out.draw.push(Draw::Clip(Some(side)));
        paint_lines(out, assets, side, items, images, None);
        out.draw.push(Draw::Clip(Some(cell)));
        cell.x += side.w + GAP;
        cell.w -= side.w + GAP;
        rows = rest;
    }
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
    let height = (cell.h + spacing) / rows.len() as f32 - spacing;
    for (n, line) in rows.iter().enumerate() {
        let y = cell.y + n as f32 * (height + spacing);
        let slot = Rect::new(cell.x, y, cell.w, height);
        if interactive.is_some() {
            // Neither text nor images in other rows may cover a control.
            out.draw.push(Draw::Clip(Some(slot)));
        }
        match line {
            Line::History(_) => {
                if let Some((state, widget)) = interactive
                    && let Some(page) = state.history_page(widget)
                {
                    history::paint(out, assets, state, widget, slot, page);
                }
            }
            Line::Item(item) => {
                if let Some((state, widget)) = interactive {
                    item_row(out, state, assets, slot, widget, item);
                }
            }
            Line::Side { .. } => {}
            Line::Divider(color) => out.shape(
                Rect::new(cell.x, y + height / 2., cell.w, 1.),
                0.,
                widget_color(color, 1.),
            ),
            Line::Layout {
                kind,
                columns,
                gap,
                items,
            } => {
                let count = if kind == "stack" {
                    1
                } else {
                    items.len().div_ceil(*columns)
                };
                let width = (cell.w + gap) / *columns as f32 - gap;
                let h = (height + gap) / count as f32 - gap;
                if width < 4. || h < 4. {
                    continue;
                }
                for (i, item) in items.iter().enumerate() {
                    let index = if kind == "stack" { 0 } else { i };
                    let child = Rect::new(
                        cell.x + (index % columns) as f32 * (width + gap),
                        y + (index / columns) as f32 * (h + gap),
                        width,
                        h,
                    );
                    out.draw.push(Draw::Clip(Some(child)));
                    paint_lines(out, assets, child, std::slice::from_ref(item), images, None);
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
                paint_row(out, assets, cell, row, top, images);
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
                        let step = cell.w / values.len() as f32;
                        for (i, value) in values.iter().enumerate() {
                            let h = ((height - 8.) * value).max(1.);
                            out.shape(
                                Rect::new(
                                    cell.x + i as f32 * step,
                                    y + height - 4. - h,
                                    (step - 4.).max(1.),
                                    h,
                                ),
                                2.,
                                color,
                            );
                        }
                    }
                }
            }
            Line::Headline(label) | Line::Caption(label) | Line::Text(label) => {
                let (size, weight, alpha) = match line {
                    Line::Headline(_) => (48_f32.min(height * 0.78), 600, 1.),
                    Line::Caption(_) => (18., 400, 0.75),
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
