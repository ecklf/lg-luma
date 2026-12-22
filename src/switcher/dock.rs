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
const SCALE: f32 = 1.26;
const MID: f32 = 1080. - 159.;
const FRONT: f32 = 298.;
const RING: f32 = 4.;
// Keep the available shelf centred at x=834 regardless of the clock text.
// Optional shortcuts move only its left boundary.
const STRIP_START: f32 = 58.;
const STRIP_END: f32 = 1610.;
// Leave room for the 22px shadow without forcing a five-card row to scroll.
const GUTTER: f32 = 23.;
const CLOCK_SCALE: f32 = 1.13;
const CLOCK_WIDTH: f32 = 196. * CLOCK_SCALE;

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

    // Fade clipped cards as a unit. A fully exposed face, including a tilted
    // one, keeps the original artwork and avoids any extra rendering work.
    fn opacity(&self, strip: Rect) -> f32 {
        let r = self.exposed();
        let cx = self.rect.center().0;
        let project = |x: f32| cx + (x - cx) / (1. + (x - cx) * self.tilt);
        let (left, right) = (project(r.x), project(r.x + r.w));
        let visible = right.min(strip.x + strip.w) - left.max(strip.x);
        let t = (visible / (right - left)).clamp(0., 1.);
        t * t * (3. - 2. * t)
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
    fn shelf_mid(&self) -> f32 {
        MID + 70. * SCALE * (1. - self.reveal)
    }

    // Only the incoming row moves. The backdrop and both clock lines stay put.
    fn row_delta(&self) -> f32 {
        if self.inputs().is_some() {
            1. - self.row_progress
        } else {
            -self.row_progress
        }
    }

    fn row_mid(&self) -> f32 {
        self.shelf_mid() + 20. * SCALE * self.row_delta()
    }

    fn shortcut(&self, index: usize) -> Rect {
        let size = 74. * SCALE;
        let x = (59. + index as f32 * 87.) * SCALE;
        Rect::new(x, self.row_mid() - size / 2., size, size)
    }

    fn divider(&self) -> f32 {
        (81. + 87. * self.shortcuts().len() as f32) * SCALE
    }

    fn strip(&self) -> Rect {
        // Leave the top open for the upward dismissal, but never draw over
        // shortcuts or the clock, even on very long rows.
        let left = if self.shortcuts().is_empty() {
            STRIP_START
        } else {
            self.divider() + 39. * SCALE - GUTTER
        };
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
        // Positions of the focus if the projected stack were flush left or right.
        let left = strip.x + GUTTER + style.extent(row.position);
        let right = STRIP_END - GUTTER - style.extent(remaining);
        let anchor = if left <= right {
            // Split spare room equally, including while the cards change size.
            left.midpoint(right)
        } else {
            // A longer row scrolls under the focus until it reaches either end.
            strip.center().0.clamp(right, left)
        };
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
            // Omit near-invisible slivers from both drawing and pointer hits.
            if card.opacity(strip) > 0.03 {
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
                Rect::new(self.divider(), mid - 41. * SCALE, SCALE, 82. * SCALE),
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
                r.inset(SCALE * if name == "luma-mono" { 11. } else { 20. }),
                if selected { INK } else { WHITE },
            ));
        }
        let strip = self.strip();
        draw.push(Draw::Clip(Some(strip)));
        for card in self.covers() {
            let start = scene.draw.len();
            self.paint_card(scene, assets, &card);
            let opacity = card.opacity(strip);
            if opacity < 1. {
                scene.fade(start, opacity, 1.);
            }
        }
        if !self.row().status.is_empty() {
            let width = strip.w - 2. * GUTTER;
            let (label, style) = assets.fit_line(
                self.row().status,
                TextStyle::new(25. * SCALE).weight(500).tracking(-0.02),
                width,
                19. * SCALE,
            );
            scene
                .draw
                .push(line(label, style, strip.x + GUTTER, mid, width, 0.74));
        }
        scene.draw.push(Draw::Clip(None));
    }

    pub(super) fn scene(&self, assets: &Assets, clock: &str, date: &str) -> Vec<Draw> {
        let mut scene = Scene::new();
        let mid = self.shelf_mid();
        // Two soft falloffs keep the TV picture visible above the shelf without
        // sampling the underlying frame or introducing a horizontal seam.
        for (height, strength) in [(410., 0.83), (374., 0.52)] {
            scene.draw.push(Draw::RoundedGradient(
                Rect::new(0., 1080. - height, 1920., height),
                0.,
                [0.022, 0.032, 0.056, 0.],
                [0.022, 0.032, 0.056, strength],
            ));
        }
        let start = scene.draw.len();
        self.paint_row(&mut scene, assets);
        if self.row_delta() != 0. {
            scene.fade(start, 1. - self.row_delta().abs(), 1.);
        }
        for (value, dy, size, weight, alpha) in
            [(clock, -17., 38., 550, 0.99), (date, 23., 24., 500, 0.80)]
        {
            let (label, style) = assets.fit_line(
                value,
                TextStyle::new(size * CLOCK_SCALE)
                    .weight(weight)
                    .tracking(-0.025)
                    .right(),
                CLOCK_WIDTH,
                18.,
            );
            scene.draw.push(line(
                label,
                style,
                1846. - CLOCK_WIDTH,
                mid + dy * CLOCK_SCALE,
                CLOCK_WIDTH,
                alpha,
            ));
        }
        if let Some(message) = self.launch_status {
            let top = mid - FRONT * SCALE * 9. / 32. - RING;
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
        TextStyle::new(24. * SCALE).weight(550).tracking(-0.02),
        720. * SCALE,
        19. * SCALE,
    );
    let width = (assets.width(&label, style).ceil() + 56. * SCALE).max(260. * SCALE);
    let r = Rect::new(960. - width / 2., top - 80. * SCALE, width, 58. * SCALE);
    let radius = r.h / 2.;
    draw.push(Draw::Shadow(
        Rect::new(r.x, r.y + 10., r.w, r.h),
        radius,
        32.,
        [0., 0., 0., 0.38],
    ));
    draw.push(Draw::RoundedGradient(
        r,
        radius,
        [0.19, 0.22, 0.26, 0.96],
        [0.075, 0.085, 0.11, 0.98],
    ));
    draw.push(Draw::Shape(r, radius, 1.5, [1., 1., 1., 0.18]));
    draw.push(Draw::Text(label, r.inset(14. * SCALE), style, WHITE, true));
}
