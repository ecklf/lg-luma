//! Buttons of widget cards. A script says what a button is: its name, icon and state. The
//! shape follows the room it gets, and focus looks the same as everywhere else in Luma.
use super::*;
use crate::app_artwork::Artwork;
use luma_widget_runtime::{Button, ButtonState};
use std::sync::Arc;

const AMBER: u32 = 0xffbd49;

enum Shape {
    /// Icon above the text, for places about as wide as they are high.
    Tile,
    /// Icon beside two lines of text.
    Wide,
    /// Everything in one line.
    Line,
}

/// The diameter nearest to `room` whose half and quarter are whole pixels.
fn circle(room: f32) -> f32 {
    (room / 4.).round().clamp(5., 12.) * 4.
}

fn line(out: &mut Scene, assets: &Assets, value: &str, rect: Rect, style: TextStyle, ink: Color) {
    let (value, style) = assets.fit_line(value, style, rect.w, 13.);
    let height = style.size * style.line_height;
    let rect = Rect::new(rect.x, rect.y + (rect.h - height) / 2., rect.w, height);
    out.text(value, rect, style, ink, false);
}

struct Look {
    focused: bool,
    down: bool,
    dim: bool,
    /// The color of an "on" button.
    edge: Option<Color>,
}

/// A button whose image is the button. It says its state, and its name while it has the focus and
/// the picture is large enough to stay visible behind it.
fn cover(
    out: &mut Scene,
    assets: &Assets,
    rect: Rect,
    image: &Arc<Artwork>,
    look: Look,
    label: Option<&str>,
    value: Option<&str>,
) {
    const FRAME: f32 = 4.;
    const NAMED: f32 = 150.;
    let radius = 18_f32.min(rect.w.min(rect.h) * 0.12);
    // The frame lies inside the button, where no neighbor or clip can cut it off.
    let (inner, corner) = if look.focused {
        let opacity = if look.down { 0.74 } else { 0.99 };
        out.shape(rect, radius, c(0xf5f7fa, opacity));
        (rect.inset(FRAME), (radius - FRAME).max(0.))
    } else {
        (rect, radius)
    };
    let mut tint = WHITE;
    tint[3] = if look.dim { 0.45 } else { 1. };
    out.draw
        .push(Draw::AppImage(image.clone(), inner, corner, tint));
    let size = (inner.h * 0.12).clamp(15., 20.);
    let pad = (inner.w * 0.07).clamp(7., 14.);
    // A script that keeps the name in sight has already put it in the value.
    let named = look.focused && value != label && rect.w.min(rect.h) >= NAMED;
    let lines: Vec<_> = [
        label.filter(|_| named).map(|v| (v, 600, 1.)),
        value.map(|v| (v, 550, 0.86)),
    ]
    .into_iter()
    .flatten()
    .collect();
    if inner.h >= 84. && !lines.is_empty() {
        let height = size * 1.25;
        let mut y = inner.y + inner.h - pad - height * lines.len() as f32;
        // Only behind the words. The band is transparent where its upper corners are round.
        let top = (y - 2. * height).max(inner.y);
        let band = Rect::new(inner.x, top, inner.w, inner.y + inner.h - top);
        let (clear, dark) = (c(0x000000, 0.), c(0x000000, 0.9));
        out.draw
            .push(Draw::RoundedGradient(band, corner, clear, dark));
        for (words, weight, opacity) in lines {
            let place = Rect::new(inner.x + pad, y, inner.w - 2. * pad, height);
            let style = text(size, weight, -0.01);
            line(out, assets, words, place, style, c(0xffffff, opacity));
            y += height;
        }
    }
    if look.down && !look.focused {
        out.shape(inner, corner, c(0xffffff, 0.18));
    }
    match look.edge {
        Some(color) => out.border(inner, corner, 3., color),
        None if !look.focused => out.border(inner, corner, 1., c(0xffffff, 0.16)),
        None => {}
    }
}

pub(super) fn paint(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    rect: Rect,
    widget: u32,
    button: &Button,
) {
    let (Some(selection), Some(card)) = (
        state.lua_selection(widget, Some(&button.id)),
        state.lua_cards.get(&widget),
    ) else {
        return;
    };
    // Waiting for a reply or a routine refresh must not make a card flicker.
    let waiting = card.pending || card.refreshing;
    let usable =
        selection.actionable || waiting || button.action.is_none() || button.detail.is_some();
    let dim = !usable || button.state == Some(ButtonState::Unknown);
    let target = Target::LuaItem(widget, selection);
    let focused = state.focus == target && state.overlay.is_none();
    let down =
        state.pressed.as_ref() == Some(&target) || (card.pending && card.pressed == button.id);
    let on = button.state == Some(ButtonState::On);
    let accent = |opacity| match &button.color {
        Some(color) => widget_color(color, opacity),
        None => c(AMBER, opacity),
    };
    let ink = |opacity: f32| {
        c(
            if focused { 0x10161d } else { 0xffffff },
            opacity * if dim { 0.45 } else { 1. },
        )
    };
    let language = state.preferences.language;
    let value = button
        .value
        .as_deref()
        .or(button.state.map(|state| match state {
            ButtonState::On => language.t("stateOn"),
            ButtonState::Off => language.t("stateOff"),
            ButtonState::Unknown => language.t("advUnavailable"),
        }));
    // Until its image arrives, or without a connection, it is a button like any other.
    if let Some(image) = button.image.as_ref().and_then(|name| card.images.get(name)) {
        // Fit only the artwork so loading it cannot shrink the target under the pointer.
        let picture = fitted(rect, image);
        let look = Look {
            focused,
            down,
            dim,
            edge: on.then(|| accent(1.)),
        };
        let label = button.caption.then_some(button.label.as_str());
        cover(out, assets, picture, image, look, label, value);
        out.control(target, rect, true);
        return;
    }
    let shape = if rect.h >= 84. && rect.w < rect.h * 1.9 {
        Shape::Tile
    } else if rect.h >= 64. {
        Shape::Wide
    } else {
        Shape::Line
    };
    let radius = match shape {
        Shape::Line => rect.h / 2.,
        _ => 18.,
    };
    if focused {
        out.shape(rect, radius, c(0xf5f7fa, if down { 0.74 } else { 0.99 }));
    } else {
        let lift = if down { 0.1 } else { 0. };
        let (top, bottom, edge) = if on {
            (accent(0.3), accent(0.15), accent(0.42))
        } else {
            (
                c(0xffffff, 0.125 + lift),
                c(0xffffff, 0.075 + lift),
                c(0xffffff, 0.16),
            )
        };
        out.draw
            .push(Draw::RoundedGradient(rect, radius, top, bottom));
        if on && down {
            out.shape(rect, radius, c(0xffffff, lift));
        }
        out.border(rect, radius, 1., edge);
    }

    // The icon's circle keeps showing the state while the focus covers the rest.
    let icon = |out: &mut Scene, name: &str, x: f32, y: f32, size: f32| {
        // The renderer moves both onto whole pixels. Only a distance in whole pixels keeps the
        // icon in the middle, so the size is a multiple of four and the icon half of it.
        let circle = Rect::new(x.round(), y.round(), size, size);
        let (fill, glyph) = if on {
            (accent(if dim { 0.5 } else { 1. }), c(0x17120a, 1.))
        } else {
            (ink(0.13), ink(1.))
        };
        out.shape(circle, circle.w / 2., fill);
        out.icon(assets, name, circle.inset(size / 4.), glyph);
    };
    let line = |out: &mut Scene, value: &str, rect: Rect, style: TextStyle, ink: Color| {
        line(out, assets, value, rect, style, ink);
    };
    let chevron = button.detail.is_some();
    match shape {
        Shape::Tile => {
            let pad = (rect.h * 0.12).clamp(11., 16.);
            let size = circle(rect.h * 0.36);
            if let Some(name) = &button.icon {
                icon(out, name, rect.x + pad, rect.y + pad, size);
            }
            if chevron {
                let corner = Rect::new(rect.x + rect.w - pad - 16., rect.y + pad, 16., 16.);
                out.icon(assets, "right", corner, ink(0.55));
            }
            let size = (rect.h * 0.165).clamp(17., 21.);
            let (label, small) = (size * 1.25, (size - 3.) * 1.25);
            let width = rect.w - 2. * pad;
            let mut y = rect.y + rect.h - pad + 2. - label;
            if let Some(value) = value {
                y -= small;
                let place = Rect::new(rect.x + pad, y + label, width, small);
                line(out, value, place, text(size - 3., 500, -0.01), ink(0.66));
            }
            let place = Rect::new(rect.x + pad, y, width, label);
            line(out, &button.label, place, text(size, 600, -0.015), ink(1.));
        }
        Shape::Wide | Shape::Line => {
            let stacked = matches!(shape, Shape::Wide);
            let pad = if stacked { 16. } else { 7. };
            let mut left = rect.x
                + if stacked {
                    18.
                } else {
                    (rect.h * 0.45).min(20.)
                };
            let mut right = rect.x + rect.w
                - if stacked {
                    18.
                } else {
                    (rect.h * 0.45).min(20.)
                };
            if let Some(name) = &button.icon {
                let size = circle(rect.h - 2. * pad);
                let x = rect.x + pad;
                icon(out, name, x, rect.y + (rect.h - size) / 2., size);
                left = x + size + if stacked { 14. } else { 11. };
            }
            if chevron {
                let arrow = Rect::new(right - 16., rect.y + rect.h / 2. - 8., 16., 16.);
                out.icon(assets, "right", arrow, ink(0.55));
                right -= 26.;
            }
            let size = if stacked {
                21.
            } else {
                (rect.h * 0.46).clamp(16., 20.)
            };
            let label = text(size, 600, -0.015);
            let small = text(size - 3., 500, -0.01);
            match value {
                Some(value) if stacked => {
                    let middle = rect.y + rect.h / 2.;
                    let width = right - left;
                    let place = Rect::new(left, middle - 25., width, 26.);
                    line(out, &button.label, place, label, ink(1.));
                    let place = Rect::new(left, middle + 2., width, 23.);
                    line(out, value, place, small, ink(0.66));
                }
                value => {
                    let place = |x: f32, end: f32| Rect::new(x, rect.y, (end - x).max(1.), rect.h);
                    if let Some(value) = value {
                        // The value is what changes, so it never gives way entirely.
                        let width =
                            (assets.width(value, small).ceil() + 2.).min((right - left) * 0.5);
                        line(out, value, place(right - width, right), small, ink(0.66));
                        right -= width + 12.;
                    }
                    line(out, &button.label, place(left, right), label, ink(1.));
                }
            }
        }
    }
    out.control(target, rect, true);
}
