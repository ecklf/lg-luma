use super::Dock;
use crate::{
    renderer::{Color, Draw, TextStyle},
    state::{HOME_TILE_HEIGHT, HOME_TILE_WIDTH, Rect},
    view::{self, Assets, Scene},
};
use std::time::Instant;

mod inputs;
mod quick;
#[path = "styles.rs"]
mod styles;
pub(super) use styles::Style;
#[cfg(test)]
mod tests;

const WHITE: Color = [1.; 4];
// Stack spacing and perspective are authored for a 298px-wide front card.
const FRONT: f32 = 298.;
const SCALE: f32 = HOME_TILE_WIDTH / FRONT;
const FRONT_HALF_HEIGHT: f32 = HOME_TILE_HEIGHT / 2.;
const STATUS_SCALE: f32 = 1.10;
const RING: f32 = 4.;
// Keep the bottom of the focus ring 50px above the screen edge in every style.
const MID: f32 = 1080. - 50. - RING - FRONT_HALF_HEIGHT;
// Reserve equal space on both sides so the clock never shifts the row off center.
const STRIP_MARGIN: f32 = 58.;
const CLOCK_MARGIN: f32 = 310.;
const CLOCK_INSET: f32 = 74.;
// Leave room for the 22px shadow without forcing a five-card row to scroll.
const GUTTER: f32 = 23.;
const CLOCK_SCALE: f32 = 1.13;
const CLOCK_WIDTH: f32 = 196. * CLOCK_SCALE;

fn smoothstep(t: f32, start: f32, end: f32) -> f32 {
    let x = ((t - start) / (end - start)).clamp(0., 1.);
    x * x * (3. - 2. * x)
}

// Let the departing card clear its neighbours before they slide over it.
pub(super) fn close_gap(t: f32) -> f32 {
    smoothstep(t, 0.29, 1.)
}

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
        smoothstep(visible / (right - left), 0., 1.)
    }

    fn tuck(&mut self, t: f32) {
        // Pull back quickly, then recede more slowly as the gap closes.
        let scale = 1. - 0.31 * smoothstep(t, 0., 0.37) - 0.13 * smoothstep(t, 0.36, 0.94);
        let (cx, cy) = self.rect.center();
        let (w, h) = (self.rect.w * scale, self.rect.h * scale);
        self.rect = Rect::new(cx - w / 2., cy - h / 2., w, h);
        self.covered *= scale;
        self.tilt /= scale;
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

fn line(label: String, style: TextStyle, x: f32, cy: f32, width: f32, color: Color) -> Draw {
    Draw::Text(
        label,
        Rect::new(x, cy - 0.6 * style.size, width, 1.2 * style.size),
        style,
        color,
        false,
    )
}

impl Dock<'_> {
    fn shelf_mid(&self) -> f32 {
        MID + 70. * SCALE * (1. - self.reveal)
    }

    fn card_top(&self) -> f32 {
        self.shelf_mid() - FRONT_HALF_HEIGHT - RING
    }

    fn strip(&self) -> Rect {
        let margin = if self.settings.clock {
            CLOCK_MARGIN
        } else {
            STRIP_MARGIN
        };
        Rect::new(margin, 0., 1920. - 2. * margin, 1080.)
    }

    fn covers(&self) -> Vec<Cover> {
        let row = &self.recents;
        let strip = self.strip();
        let count = self.apps.len();
        let style = self.style;
        let shift = self.dismissal.map_or(0., close_gap);
        let last = count.saturating_sub(1) as f32;
        let anchor = style.anchor(strip, row.position, last - shift);
        let mid = self.shelf_mid();
        // Even the tightest pitch is over 110px. Bound work by the viewport, not
        // history length, including a spare slot for the closing animation.
        let center = row.position as usize;
        let mut cards = Vec::with_capacity(16);
        for index in center.saturating_sub(16)..(center + 16).min(count) {
            let card = if let Some(t) = self.dismissal.filter(|_| index == row.selected) {
                // Keep the original projection even as a short row recentres or a long row scrolls.
                let origin = style.anchor(strip, row.from, last);
                let mut card = style.card(index, index as f32 - row.from, origin, mid);
                card.tuck(t);
                card
            } else {
                let offset =
                    index as f32 - row.position - if index > row.selected { shift } else { 0. };
                style.card(index, offset, anchor, mid)
            };
            // Omit near-invisible slivers from both drawing and pointer hits.
            if card.opacity(strip) > 0.03 {
                cards.push(card);
            }
        }
        let behind = shift > 0.;
        cards.sort_by(|a, b| {
            (behind && b.index == row.selected)
                .cmp(&(behind && a.index == row.selected))
                .then_with(|| b.depth.total_cmp(&a.depth))
        });
        cards
    }

    pub(super) fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if let Some(picker) = &self.picker {
            if self.menu.panel.is_some() || self.menu.choice.is_some() {
                return None;
            }
            return picker.hit(self.input_panel(picker), x, y);
        }
        if !self.strip().contains(x, y) {
            return None;
        }
        self.covers()
            .iter()
            .rev()
            .find(|c| c.contains(x, y))
            .map(|c| c.index)
    }

    fn paint_card(&self, scene: &mut Scene, assets: &Assets, card: &Cover) {
        let r = card.rect;
        let selected = card.index == self.recents.selected;
        let radius = view::APP_CARD_RADIUS * (r.w / HOME_TILE_WIDTH);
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
        view::app_face_inset(
            scene,
            assets,
            &self.apps[card.index],
            r,
            self.prefs.language,
            radius,
            card.exposed(),
        );
        if !selected {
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
        let ring = if selected {
            1. - self.picker_progress
        } else if let Some(t) = self.dismissal
            && self.successor() == Some(card.index)
        {
            smoothstep(t, 0.62, 1.)
        } else {
            0.
        };
        if ring > 0. {
            scene.draw.push(Draw::Shape(
                r.inset(-RING),
                radius + RING,
                3.,
                [1., 1., 1., ring],
            ));
        }
        if card.tilt != 0. {
            scene.draw.push(Draw::Perspective([0.; 3]));
        }
    }

    // Let a fast history read join the shelf's existing entrance without flashing the loader.
    const LOADER_DELAY: f32 = 0.10;

    fn history_opacity(&self, now: Instant) -> f32 {
        let Some(ready) = self.history_ready else {
            return 0.;
        };
        if self.settings.reduced_motion
            || ready.duration_since(self.opened).as_secs_f32() < Self::LOADER_DELAY
        {
            return 1.;
        }
        smoothstep(now.duration_since(ready).as_secs_f32(), 0., 0.16)
    }

    pub(super) fn history_animating(&self, now: Instant) -> bool {
        self.picker_progress < 1. && !self.settings.reduced_motion && self.history_opacity(now) < 1.
    }

    fn paint_loading(&self, scene: &mut Scene, elapsed: f32) {
        let time = elapsed - Self::LOADER_DELAY;
        let opacity = if self.settings.reduced_motion {
            1.
        } else {
            smoothstep(time, 0., 0.14)
        };
        let center = self.strip().center().0;
        for i in [0., 1., 2.] {
            // Overlap the three pulses, with a short rest before the next wave.
            let pulse = if self.settings.reduced_motion {
                0.5
            } else {
                let phase = (time - i * 0.16).rem_euclid(1.08);
                (std::f32::consts::PI * (phase / 0.66).min(1.))
                    .sin()
                    .powi(2)
            };
            let x = center + (i - 1.) * 42.;
            scene.draw.push(Draw::Shape(
                Rect::new(x - 16., self.shelf_mid() - 5., 32., 10.),
                4.,
                0.,
                [1., 1., 1., opacity * (0.36 + 0.64 * pulse)],
            ));
        }
    }

    fn paint_row(&self, scene: &mut Scene, assets: &Assets) {
        let now = Instant::now();
        if self.history_ready.is_none() {
            self.paint_loading(scene, now.duration_since(self.opened).as_secs_f32());
            return;
        }
        let row_start = scene.draw.len();
        let strip = self.strip();
        scene.draw.push(Draw::Clip(Some(strip)));
        for card in self.covers() {
            let start = scene.draw.len();
            self.paint_card(scene, assets, &card);
            let opacity = card.opacity(strip);
            if let Some(t) = self
                .dismissal
                .filter(|_| card.index == self.recents.selected)
            {
                let brightness = 1. - 0.66 * smoothstep(t, 0., 0.70);
                // At either end of the row a neighbour may not fully cover the face.
                scene.fade(
                    start,
                    opacity * (1. - smoothstep(t, 0.74, 0.97)),
                    brightness,
                );
            } else if opacity < 1. {
                scene.fade(start, opacity, 1.);
            }
        }
        if !self.recents.status.is_empty() {
            let width = strip.w - 2. * GUTTER;
            let (label, style) = assets.fit_line(
                self.recents.status,
                TextStyle::new(25. * STATUS_SCALE)
                    .weight(500)
                    .tracking(-0.02),
                width,
                19. * STATUS_SCALE,
            );
            scene.draw.push(line(
                label,
                style,
                strip.x + GUTTER,
                self.shelf_mid(),
                width,
                [1., 1., 1., 0.74],
            ));
        }
        scene.draw.push(Draw::Clip(None));
        let opacity = self.history_opacity(now);
        if opacity < 1. {
            scene.fade(row_start, opacity, 1.);
        }
    }

    pub(super) fn scene(&self, assets: &Assets, clock: &str, date: &str) -> Vec<Draw> {
        let mut scene = Scene::new();
        if self.picker_progress < 1. {
            self.paint_shelf(&mut scene, assets, clock, date);
        }
        if let Some(picker) = self.visible_picker()
            && self.picker_progress > 0.
        {
            scene.fade(0, 1. - self.picker_progress, 1.);
            self.paint_quick(&mut scene, assets, picker);
        }
        if self.reveal < 1. {
            scene.fade(0, self.reveal, 1.);
        }
        scene.draw
    }

    fn paint_clock(&self, scene: &mut Scene, assets: &Assets, clock: &str, date: &str) {
        let x = 1920. - CLOCK_INSET - CLOCK_WIDTH;
        for (value, dy, size, weight, alpha) in
            [(clock, -17., 38., 550, 0.99), (date, 23., 24., 500, 0.80)]
        {
            let style = TextStyle::new(size * CLOCK_SCALE)
                .weight(weight)
                .tracking(-0.025)
                .right();
            let (label, style) = assets.fit_line(value, style, CLOCK_WIDTH, 18.);
            scene.draw.push(line(
                label,
                style,
                x,
                self.shelf_mid() + dy * CLOCK_SCALE,
                CLOCK_WIDTH,
                [1., 1., 1., alpha],
            ));
        }
    }

    fn paint_shelf(&self, scene: &mut Scene, assets: &Assets, clock: &str, date: &str) {
        // Two soft falloffs keep the TV picture visible above the shelf without
        // sampling the underlying frame or introducing a horizontal seam.
        for (height, strength) in [(300., 0.83), (274., 0.52)] {
            scene.draw.push(Draw::RoundedGradient(
                Rect::new(0., 1080. - height, 1920., height),
                0.,
                [0.022, 0.032, 0.056, 0.],
                [0.022, 0.032, 0.056, strength],
            ));
        }
        self.paint_row(scene, assets);
        if self.settings.clock {
            self.paint_clock(scene, assets, clock, date);
        }
        if self.picker.is_none()
            && let Some(message) = self.launch_status
        {
            launch_message(&mut scene.draw, assets, message, self.card_top());
        }
    }
}

fn launch_message(draw: &mut Vec<Draw>, assets: &Assets, message: &str, top: f32) {
    let (label, style) = assets.fit_line(
        message,
        TextStyle::new(24. * STATUS_SCALE)
            .weight(550)
            .tracking(-0.02),
        720. * STATUS_SCALE,
        19. * STATUS_SCALE,
    );
    let width = (assets.width(&label, style).ceil() + 56. * STATUS_SCALE).max(260. * STATUS_SCALE);
    let r = Rect::new(
        960. - width / 2.,
        top - 80. * STATUS_SCALE,
        width,
        58. * STATUS_SCALE,
    );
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
    draw.push(Draw::Text(
        label,
        r.inset(14. * STATUS_SCALE),
        style,
        WHITE,
        true,
    ));
}
