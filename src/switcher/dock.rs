use super::Dock;
use crate::{
    renderer::{Color, Draw, TextStyle},
    state::Rect,
    view::{self, Assets, Scene},
};

mod inputs;
#[path = "styles.rs"]
mod styles;
pub(super) use styles::Style;
#[cfg(test)]
mod tests;

const WHITE: Color = [1.; 4];
const INK: Color = [0.06, 0.08, 0.11, 1.];
const BAND_HEIGHT: f32 = 210.;
const FALLOFF: f32 = 120.;
const TOP: f32 = 1080. - BAND_HEIGHT;
const MID: f32 = (TOP + 1080.) / 2.;
const STRIP_END: f32 = 1665.;
const FRONT: f32 = 298.;
const RING: f32 = 4.;
const GUTTER: f32 = 23.;

struct Cover {
    index: usize,
    rect: Rect,
    depth: f32,
    tilt: f32,
    // Positive on the right wing (the left side of the card is hidden).
    covered: f32,
}

impl Cover {
    fn exposed(&self) -> Rect {
        Rect::new(
            self.rect.x + self.covered.max(0.),
            self.rect.y,
            self.rect.w - self.covered.abs(),
            self.rect.h,
        )
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        // Invert projectCard in shaders/perspective.glsl before testing the face.
        let (cx, cy) = self.rect.center();
        let w = 1. - (x - cx) * self.tilt;
        w > 0. && self.rect.contains(cx + (x - cx) / w, cy + (y - cy) / w)
    }
}

fn icon(assets: &Assets, name: &str, r: Rect, tint: Color) -> Draw {
    Draw::TintedImage(
        assets
            .root
            .join(format!("ui-icons/{name}.lvec"))
            .to_string_lossy()
            .into_owned(),
        r,
        0.,
        true,
        tint,
    )
}

fn line(label: String, style: TextStyle, x: f32, cy: f32, width: f32, alpha: f32) -> Draw {
    Draw::Text(
        label,
        Rect::new(x, cy - 0.6 * style.size, width, 1.2 * style.size),
        style,
        [1., 1., 1., alpha],
        false,
    )
}

impl Dock<'_> {
    fn band_mid(&self) -> f32 {
        MID + 70. * (1. - self.reveal)
    }

    // Only the incoming row moves. The band and both clock lines stay put.
    fn row_delta(&self) -> f32 {
        if self.inputs().is_some() {
            1. - self.row_progress
        } else {
            -self.row_progress
        }
    }

    fn row_mid(&self) -> f32 {
        self.band_mid() + 20. * self.row_delta()
    }

    fn shortcut(&self, index: usize) -> Rect {
        Rect::new(59. + index as f32 * 87., self.row_mid() - 37., 74., 74.)
    }

    fn divider(&self) -> f32 {
        81. + 87. * self.shortcuts().len() as f32
    }

    fn strip(&self) -> Rect {
        let first = if self.shortcuts().is_empty() {
            68.
        } else {
            self.divider() + 39.
        };
        // Leave the top open for the upward dismissal, but never draw over
        // shortcuts or the clock, even on very long rows.
        let left = first - GUTTER;
        Rect::new(left, 0., STRIP_END - left, 1080.)
    }

    fn covers(&self) -> Vec<Cover> {
        let row = self.row();
        let strip = self.strip();
        let shortcuts = self.shortcuts().len();
        let count = self.inputs().map_or(self.apps.len(), <[_]>::len);
        let style = self.active_style();
        let closing = self.dismissal.map(|_| row.selected - shortcuts);
        let shift = self.dismissal.map_or(0., |t| 1. - (1. - t).powi(3));
        let remaining = (count.saturating_sub(1) as f32 - shift - row.position).max(0.);
        // Short rows keep their left edge. Scroll under a central focus only
        // while there are enough cards on both sides to fill the strip.
        let left = strip.x + GUTTER + style.extent(row.position);
        let right = STRIP_END - GUTTER - style.extent(remaining);
        let anchor = left.min(right.max(strip.center().0));
        let mid = self.row_mid();
        // Even the tightest pitch is 125px. Bound work by the viewport, not
        // history length, including a spare slot for the closing animation.
        let center = row.position as usize;
        let mut cards = Vec::with_capacity(16);
        for index in center.saturating_sub(16)..(center + 16).min(count) {
            let mut offset = index as f32 - row.position;
            if closing.is_some_and(|i| index > i) {
                offset -= shift;
            }
            let mut card = style.card(index, offset, anchor, mid);
            if closing == Some(index)
                && let Some(t) = self.dismissal
            {
                card.rect.y -= 1100. * t * t;
            }
            // Allow for both the projected edge and its shadow.
            if card.rect.x + card.rect.w > strip.x - 48. && card.rect.x < STRIP_END + 48. {
                cards.push(card);
            }
        }
        cards.sort_by(|a, b| {
            (closing == Some(a.index))
                .cmp(&(closing == Some(b.index)))
                .then_with(|| b.depth.total_cmp(&a.depth))
        });
        cards
    }

    pub(super) fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let shortcuts = self.shortcuts().len();
        if let Some(i) = (0..shortcuts).find(|&i| self.shortcut(i).contains(x, y)) {
            return Some(i);
        }
        if !self.strip().contains(x, y) {
            return None;
        }
        self.covers()
            .iter()
            .rev()
            .find(|c| c.contains(x, y))
            .map(|c| c.index + shortcuts)
    }

    fn paint_card(&self, scene: &mut Scene, assets: &Assets, card: &Cover) {
        let r = card.rect;
        let selected = card.index + self.shortcuts().len() == self.row().selected;
        let radius = 20. * r.w / FRONT;
        if card.tilt != 0. {
            let (x, y) = r.center();
            scene.draw.push(Draw::Perspective([x, y, card.tilt]));
        }
        scene.draw.push(Draw::Shadow(
            Rect::new(r.x, r.y + 6., r.w, r.h),
            radius,
            22.,
            [0., 0., 0., 0.55],
        ));
        let dot = if let Some(inputs) = self.inputs() {
            Some(self.input_face(&mut scene.draw, assets, &inputs[card.index], card, radius))
        } else {
            view::app_face_inset(
                scene,
                assets,
                &self.apps[card.index],
                r,
                self.prefs.language,
                radius,
                card.exposed(),
            );
            None
        };
        if selected {
            scene
                .draw
                .push(Draw::Shape(r.inset(-RING), radius + RING, 3., WHITE));
        } else {
            if card.depth > 0. {
                scene.draw.push(Draw::Shape(
                    r,
                    radius,
                    0.,
                    [0.01, 0.015, 0.03, 0.14 * card.depth.min(3.)],
                ));
            }
            scene
                .draw
                .push(Draw::Shape(r, radius, 1.5, [1., 1., 1., 0.2]));
        }
        // Status colours must survive depth shading, including on the rear cards.
        if let Some(dot) = dot {
            scene.draw.push(dot);
        }
        if card.tilt != 0. {
            scene.draw.push(Draw::Perspective([0.; 3]));
        }
    }

    fn paint_row(&self, scene: &mut Scene, assets: &Assets) {
        let draw = &mut scene.draw;
        let mid = self.row_mid();
        if !self.shortcuts().is_empty() {
            draw.push(Draw::Shape(
                Rect::new(self.divider(), mid - 41., 1., 82.),
                0.,
                0.,
                [1., 1., 1., 0.24],
            ));
        }
        for (i, shortcut) in self.shortcuts().iter().enumerate() {
            let selected = self.row().selected == i;
            let r = self.shortcut(i);
            let radius = r.w / 2.;
            draw.push(Draw::Shape(
                r,
                radius,
                0.,
                if selected { WHITE } else { [1., 1., 1., 0.11] },
            ));
            draw.push(Draw::Shape(r, radius, 1.5, [1., 1., 1., 0.16]));
            let name = shortcut.icon();
            draw.push(icon(
                assets,
                name,
                r.inset(if name == "luma-mono" { 11. } else { 20. }),
                if selected { INK } else { WHITE },
            ));
        }
        let strip = self.strip();
        draw.push(Draw::Clip(Some(strip)));
        for card in self.covers() {
            self.paint_card(scene, assets, &card);
        }
        if !self.row().status.is_empty() {
            let width = strip.w - 2. * GUTTER;
            let (label, style) = assets.fit_line(
                self.row().status,
                TextStyle::new(25.).weight(500).tracking(-0.02),
                width,
                19.,
            );
            scene
                .draw
                .push(line(label, style, strip.x + GUTTER, mid, width, 0.74));
        }
        scene.draw.push(Draw::Clip(None));
    }

    pub(super) fn scene(&self, assets: &Assets, clock: &str, date: &str) -> Vec<Draw> {
        let mut scene = Scene::new();
        let mid = self.band_mid();
        let top = TOP + (mid - MID);
        // The TV owns the picture behind us. A transparent falloff keeps it
        // visible without sampling or copying the underlying application's frame.
        scene.draw.push(Draw::RoundedGradient(
            Rect::new(0., top - FALLOFF, 1920., BAND_HEIGHT + FALLOFF),
            0.,
            [0.025, 0.035, 0.055, 0.],
            [0.025, 0.035, 0.055, 0.94],
        ));
        scene.draw.push(Draw::RoundedGradient(
            Rect::new(0., top, 1920., BAND_HEIGHT),
            0.,
            [0.095, 0.115, 0.145, 0.74],
            [0.05, 0.06, 0.08, 0.95],
        ));
        scene.draw.push(Draw::Shape(
            Rect::new(0., top, 1920., 1.),
            0.,
            0.,
            [1., 1., 1., 0.14],
        ));
        let start = scene.draw.len();
        self.paint_row(&mut scene, assets);
        if self.row_delta() != 0. {
            scene.fade(start, 1. - self.row_delta().abs(), 1.);
        }
        for (value, cy, size, weight, alpha) in [
            (clock, mid - 17., 38., 550, 0.98),
            (date, mid + 23., 24., 500, 0.75),
        ] {
            let x = STRIP_END + 12.;
            let width = 1853. - x;
            let (label, style) = assets.fit_line(
                value,
                TextStyle::new(size).weight(weight).tracking(-0.025).right(),
                width,
                18.,
            );
            scene.draw.push(line(label, style, x, cy, width, alpha));
        }
        if let Some(message) = self.launch_status {
            launch_message(&mut scene.draw, assets, message, top);
        }
        if self.reveal < 1. {
            scene.fade(0, self.reveal, 1.);
        }
        scene.draw
    }
}

fn launch_message(draw: &mut Vec<Draw>, assets: &Assets, message: &str, top: f32) {
    let (label, style) = assets.fit_line(
        message,
        TextStyle::new(24.).weight(550).tracking(-0.02),
        720.,
        19.,
    );
    let width = (assets.width(&label, style).ceil() + 56.).max(260.);
    let r = Rect::new(960. - width / 2., top - 80., width, 58.);
    draw.push(Draw::Shadow(
        Rect::new(r.x, r.y + 10., r.w, r.h),
        29.,
        32.,
        [0., 0., 0., 0.38],
    ));
    draw.push(Draw::RoundedGradient(
        r,
        29.,
        [0.19, 0.22, 0.26, 0.96],
        [0.075, 0.085, 0.11, 0.98],
    ));
    draw.push(Draw::Shape(r, 29., 1.5, [1., 1., 1., 0.18]));
    draw.push(Draw::Text(label, r.inset(14.), style, WHITE, true));
}
