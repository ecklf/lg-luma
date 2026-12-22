use super::{Dock, LUMA, Picker, ROWS, SHORTCUTS};
use crate::{
    i18n::Language,
    renderer::{Color, Draw, TextStyle},
    state::Rect,
    view::{self, Assets, Scene},
};

const WHITE: Color = [1.; 4];
const INK: Color = [0.06, 0.08, 0.11, 1.];
const TOP: f32 = 848.;
const MID: f32 = (TOP + 1080.) / 2.;
const DIVIDER: f32 = 81. + 87. * LUMA as f32;
const STRIP: Rect = Rect::new(DIVIDER + 16., 0., 1920. - DIVIDER - 16., 1080.);
const FIRST_LEFT: f32 = STRIP.x + 23.;
const ROW: f32 = 82.;

#[path = "styles.rs"]
mod styles;
pub(super) use styles::Style;

fn shortcut(i: usize) -> Rect {
    Rect::new(59. + i as f32 * 87., MID - 37., 74., 74.)
}
struct Cover {
    index: usize,
    rect: Rect,
    depth: f32,
    tilt: f32,
}
impl Cover {
    fn contains(&self, x: f32, y: f32) -> bool {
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
fn text(title: &str, r: Rect, size: f32, weight: u16, color: Color, center: bool) -> Draw {
    Draw::Text(
        title.into(),
        r,
        TextStyle::new(size).weight(weight).tracking(-0.02),
        color,
        center,
    )
}
fn panel(draw: &mut Vec<Draw>, r: Rect, radius: f32) {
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
}

impl Dock {
    // Keep the first card beside the shortcuts until enough earlier cards
    // exist to fill the left wing. Then slide the stack under a fixed focus.
    fn covers(&self) -> Vec<Cover> {
        let start = (self.position as usize).saturating_sub(12);
        let end = (self.position as usize + 20).min(self.apps.len());
        let mut cards = Vec::with_capacity(18);
        for index in start..end {
            let shift = if index + LUMA > self.selected {
                self.dismissal.map_or(0., |t| 1. - (1. - t).powi(3))
            } else {
                0.
            };
            let mut card = self.style.card(index, index as f32 - shift, self.position);
            if index + LUMA == self.selected
                && let Some(t) = self.dismissal
            {
                card.rect.y -= 1100. * t * t;
            }
            let r = card.rect;
            if r.x + r.w > STRIP.x - 24. && r.x < 1944. {
                cards.push(card);
            }
        }
        cards.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        if self.dismissal.is_some() {
            cards.sort_by_key(|c| c.index + LUMA == self.selected);
        }
        cards
    }

    pub(super) fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if !(0. ..1920.).contains(&x) {
            return None;
        }
        if let Some(p) = &self.picker {
            return (0..p.inputs.len().min(ROWS))
                .find(|&slot| p.row(slot).contains(x, y))
                .map(|slot| p.first + slot);
        }
        if let Some(i) = (0..LUMA).find(|&i| shortcut(i).contains(x, y)) {
            return Some(i);
        }
        if !STRIP.contains(x, y) {
            return None;
        }
        self.covers()
            .iter()
            .rev()
            .find(|c| c.contains(x, y))
            .map(|c| c.index + LUMA)
    }

    pub(super) fn scene(&self, assets: &Assets) -> Vec<Draw> {
        let mut scene = Scene::new();
        let draw = &mut scene.draw;
        // The TV owns the picture behind us. A transparent falloff keeps it
        // visible without sampling or copying the underlying application's frame.
        draw.push(Draw::RoundedGradient(
            Rect::new(0., 680., 1920., 400.),
            0.,
            [0.025, 0.035, 0.055, 0.],
            [0.025, 0.035, 0.055, 0.94],
        ));
        draw.push(Draw::RoundedGradient(
            Rect::new(0., TOP, 1920., 1080. - TOP),
            0.,
            [0.095, 0.115, 0.145, 0.74],
            [0.05, 0.06, 0.08, 0.95],
        ));
        draw.push(Draw::Shape(
            Rect::new(0., TOP, 1920., 1.),
            0.,
            0.,
            [1., 1., 1., 0.14],
        ));
        draw.push(Draw::Shape(
            Rect::new(DIVIDER, MID - 41., 1., 82.),
            0.,
            0.,
            [1., 1., 1., 0.24],
        ));
        for (i, name) in SHORTCUTS.iter().enumerate() {
            let selected = self.selected == i;
            let r = shortcut(i);
            let radius = r.w / 2.;
            draw.push(Draw::Shape(
                r,
                radius,
                0.,
                if selected { WHITE } else { [1., 1., 1., 0.11] },
            ));
            draw.push(Draw::Shape(r, radius, 1.5, [1., 1., 1., 0.16]));
            draw.push(icon(
                assets,
                name,
                r.inset(20.),
                if selected { INK } else { WHITE },
            ));
        }
        scene.draw.push(Draw::Clip(Some(STRIP)));
        for Cover {
            index,
            rect: r,
            depth,
            tilt,
        } in self.covers()
        {
            let app = &self.apps[index];
            let selected = index + LUMA == self.selected;
            let radius = 20. * r.w / 298.;
            if self.style != Style::TvOs {
                let (x, y) = r.center();
                scene.draw.push(Draw::Perspective([x, y, tilt]));
            }
            scene.draw.push(Draw::Shadow(
                Rect::new(r.x, r.y + 6., r.w, r.h),
                radius,
                22.,
                [0., 0., 0., 0.55],
            ));
            if app.id == crate::platform::APP_ID {
                scene.draw.push(Draw::RoundedGradient(
                    r,
                    radius,
                    [0.17, 0.29, 0.43, 1.],
                    [0.045, 0.07, 0.14, 1.],
                ));
                let (x, y) = r.center();
                let s = r.h * 0.76;
                scene.draw.push(icon(
                    assets,
                    "luma-mark",
                    Rect::new(x - s / 2., y - s / 2., s, s),
                    WHITE,
                ));
            } else {
                view::app_face(&mut scene, assets, app, r, Language::En, radius);
            }
            if depth > 0. && !selected {
                scene.draw.push(Draw::Shape(
                    r,
                    radius,
                    0.,
                    [0.01, 0.015, 0.03, 0.14 * depth.min(3.)],
                ));
            }
            if selected {
                scene
                    .draw
                    .push(Draw::Shape(r.inset(-4.), radius + 4., 3., WHITE));
            } else {
                scene
                    .draw
                    .push(Draw::Shape(r, radius, 1.5, [1., 1., 1., 0.2]));
            }
        }
        let draw = &mut scene.draw;
        if self.style != Style::TvOs {
            draw.push(Draw::Perspective([0.; 3]));
        }
        draw.push(Draw::Clip(None));
        if !self.status.is_empty() {
            draw.push(text(
                self.status,
                Rect::new(FIRST_LEFT + 341., MID - 22., 620., 44.),
                25.,
                500,
                [1., 1., 1., 0.74],
                false,
            ));
        }
        if self.inputs_only {
            // Like LG's own input list: nothing of the dock behind it.
            draw.clear();
        }
        if let Some(p) = &self.picker {
            p.paint(draw, assets, self.launch_status);
        } else if let Some(message) = self.launch_status {
            let r = Rect::new(830., TOP - 80., 260., 58.);
            panel(draw, r, 29.);
            draw.push(text(message, r.inset(14.), 24., 550, WHITE, true));
        }
        if self.reveal < 1. {
            scene.fade(0, self.reveal, 1.);
            let dy = 70. * (1. - self.reveal);
            for cmd in &mut scene.draw {
                match cmd {
                    Draw::Perspective(p) => p[1] += dy,
                    Draw::Clip(Some(r))
                    | Draw::RoundedGradient(r, ..)
                    | Draw::Shape(r, ..)
                    | Draw::Shadow(r, ..)
                    | Draw::Text(_, r, ..)
                    | Draw::TintedImage(_, r, ..)
                    | Draw::AppImage(_, r, ..) => r.y += dy,
                    _ => {}
                }
            }
        }
        scene.draw
    }
}

impl Picker {
    fn panel(&self) -> Rect {
        let h = 24. + ROW * self.inputs.len().clamp(1, ROWS) as f32;
        let bottom = if self.low { 1080. - 54. } else { TOP - 22. };
        Rect::new(54., bottom - h, 490., h)
    }
    fn row(&self, slot: usize) -> Rect {
        let p = self.panel();
        Rect::new(
            p.x + 14.,
            p.y + 14. + slot as f32 * ROW,
            p.w - 28.,
            ROW - 4.,
        )
    }
    fn paint(&self, draw: &mut Vec<Draw>, assets: &Assets, message: Option<&str>) {
        let p = self.panel();
        panel(draw, p, 34.);
        if self.inputs.len() > ROWS {
            let step = (p.h - 56.) / self.inputs.len() as f32;
            draw.push(Draw::Shape(
                Rect::new(
                    p.x + p.w - 9.,
                    p.y + 28. + self.first as f32 * step,
                    4.,
                    ROWS as f32 * step,
                ),
                2.,
                0.,
                [1., 1., 1., 0.55],
            ));
        }
        if self.inputs.is_empty() {
            draw.push(text(
                self.status,
                self.row(0).inset(24.),
                24.,
                500,
                [1., 1., 1., 0.8],
                true,
            ));
        }
        for (slot, input) in self.inputs.iter().skip(self.first).take(ROWS).enumerate() {
            let r = self.row(slot);
            let selected = self.selected == self.first + slot;
            let fg = if selected { INK } else { WHITE };
            if selected {
                draw.push(Draw::Shape(r, 20., 0., WHITE));
            }
            let asset = format!("input-{}", view::input_icon(input, None));
            draw.push(icon(
                assets,
                &asset,
                Rect::new(r.x + 18., r.y + 20., 48., 38.),
                fg,
            ));
            let title = if selected { message } else { None }
                .or_else(|| (input.title != input.port).then_some(input.title.as_str()));
            if let Some(title) = title {
                let (name, style) = assets.fit_line(
                    title,
                    TextStyle::new(24.).weight(600).tracking(-0.02),
                    r.w - 112.,
                    20.,
                );
                draw.push(Draw::Text(
                    name,
                    Rect::new(r.x + 84., r.y + 10., r.w - 112., 32.),
                    style,
                    fg,
                    false,
                ));
            }
            let dot = match (input.connected, input.signal) {
                (Some(true), Some(false)) => [0.92, 0.61, 0.16, 1.],
                (Some(true), _) => [0.1, 0.76, 0.46, 1.],
                _ => [0.54, 0.58, 0.64, 1.],
            };
            let (cy, size, weight, opacity) = if title.is_some() {
                (r.y + 54., 19., 500, 0.72)
            } else {
                (r.center().1, 24., 600, 1.)
            };
            draw.push(Draw::Shape(
                Rect::new(r.x + 85., cy - 5., 10., 10.),
                5.,
                0.,
                dot,
            ));
            let mut secondary = fg;
            secondary[3] = opacity;
            draw.push(text(
                &input.port,
                Rect::new(r.x + 104., cy - size * 0.6, r.w - 125., size * 1.2),
                size,
                weight,
                secondary,
                false,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::demo_inventory, switcher::Action};
    #[test]
    fn shortcuts_start_with_settings_directly_left_of_luma() {
        let mut d = Dock::new();
        assert_eq!(d.style, Style::TvOs);
        d.step(-1);
        assert!(matches!(d.activate(), Some(Action::Settings)));
        d.step(-1);
        assert!(matches!(d.activate(), Some(Action::Network)));
        d.step(-1);
        assert_eq!(d.selected, 0);
        for i in 0..LUMA {
            let r = shortcut(i);
            assert_eq!(r.y - TOP, 1080. - r.y - r.h);
            assert_eq!(d.hit(r.center().0, MID), Some(i));
        }
    }
    #[test]
    fn wings_leave_a_small_gap_outside_the_focus_ring() {
        let front = Style::Wings.card(1, 1., 1.);
        for i in [0, 2] {
            let side = Style::Wings.card(i, i as f32, 1.);
            let half = side.rect.w / 2.;
            let projected = half / (1. + side.tilt.abs() * half);
            let gap = (side.rect.center().0 - front.rect.center().0).abs()
                - projected
                - front.rect.w / 2.
                - 4.;
            assert!((6. ..=12.).contains(&gap));
        }
    }
    #[test]
    fn cover_flow_keeps_centres_level_and_hits_the_front_card_in_each_overlap() {
        let mut d = Dock::new();
        d.apps.extend(demo_inventory().apps);
        d.focus(LUMA + 2, true);
        d.animate(1.);
        d.style = Style::CoverFlow;
        let cards = d.covers();
        let front = cards.last().unwrap();
        assert_eq!(cards.iter().filter(|c| c.depth == 1.).count(), 2);
        for side in cards.iter().filter(|c| c.depth == 1.) {
            assert_eq!(front.rect.center().1, side.rect.center().1);
            let half = side.rect.w / 2.;
            let overlap = front.rect.w / 2. + half / (1. + side.tilt.abs() * half)
                - (side.rect.center().0 - front.rect.center().0).abs();
            assert!((overlap - 12.).abs() < 0.5);
            let x = if side.index < front.index {
                front.rect.x + overlap / 2.
            } else {
                front.rect.x + front.rect.w - overlap / 2.
            };
            let y = side.rect.center().1 - 20.;
            assert!(side.contains(x, y));
            assert_eq!(d.hit(x, y), Some(LUMA + 2));
        }
    }
    #[test]
    fn remote_and_number_keys_choose_the_same_styles() {
        for (i, style) in Style::ALL.into_iter().enumerate() {
            for code in [49 + i as i32, (1 << 30) | (486 + i as i32)] {
                assert_eq!(
                    Style::key(super::super::Keycode::from_i32(code).unwrap()),
                    Some(style)
                );
            }
        }
        for code in [52, 53, (1 << 30) | 489] {
            assert_eq!(
                Style::key(super::super::Keycode::from_i32(code).unwrap()),
                None
            );
        }
    }
    #[test]
    fn each_layout_keeps_focus_visible_and_hit_tests_projected_cards() {
        let mut d = Dock::new();
        d.apps.extend(demo_inventory().apps);
        for style in Style::ALL {
            d.style = style;
            for i in 0..d.apps.len() {
                d.focus(LUMA + i, true);
                d.animate(1.);
                let cards = d.covers();
                let front = cards.last().unwrap();
                assert_eq!(front.index, i);
                let (x, y) = front.rect.center();
                assert_eq!(d.hit(x, y), Some(LUMA + i));
                assert!(STRIP.contains(front.rect.x - 4., y));
                assert!(STRIP.contains(front.rect.x + front.rect.w + 4., y));
                assert!(front.rect.y - 4. >= TOP + 28.);
                for card in &cards {
                    let r = card.rect;
                    assert!(((r.y - TOP) - (1080. - r.y - r.h)).abs() < 0.001);
                }
                for c in cards.iter().filter(|c| c.tilt != 0.) {
                    let (x, y) = c.rect.center();
                    let dx = c.rect.w * 0.49 * c.tilt.signum();
                    let w = 1. + dx * c.tilt;
                    assert!(c.contains(x + dx / w, y + 0.49 * c.rect.h / w));
                    assert!(!c.contains(x + dx / w, y + 0.51 * c.rect.h / w));
                }
            }
        }
    }
    #[test]
    fn up_removes_only_confirmed_recents_and_returns_to_luma() {
        let mut d = Dock::new();
        d.apps.extend(demo_inventory().apps.into_iter().take(2));
        while d.apps.len() > 1 {
            d.focus(LUMA + 1, true);
            d.animate(1.);
            let id = d.apps[1].id.clone();
            assert!(matches!(d.up(),Some(Action::Close(target)) if target==id));
            assert_eq!(d.apps[1].id, id);
            d.dismiss();
            d.animate(0.5);
            assert!(d.covers().last().unwrap().rect.y < TOP);
            d.animate(1.);
            assert!(d.apps.iter().all(|a| a.id != id));
        }
        assert_eq!(d.selected, LUMA);
        assert!(d.up().is_none());
        assert!(d.picker.is_some());
    }
    #[test]
    fn luma_keeps_its_left_margin_through_the_first_transitions() {
        let mut d = Dock::new();
        d.style = Style::TvOs;
        d.apps.extend(demo_inventory().apps);
        for step in 0..=40 {
            d.position = step as f32 / 10.;
            let first = d.covers().into_iter().find(|c| c.index == 0).unwrap();
            assert!(first.rect.x >= STRIP.x + 6.);
            if step <= 30 {
                assert!((first.rect.x - FIRST_LEFT).abs() < 0.01);
            }
        }
    }
    #[test]
    fn overlapping_cards_hit_front_first_and_hover_keeps_depth() {
        let mut d = Dock::new();
        d.style = Style::TvOs;
        assert_eq!(d.hit(1919., MID), None);
        d.apps.extend(demo_inventory().apps);
        assert_eq!(d.hit(FIRST_LEFT + 269., MID), Some(LUMA));
        let next = d.hit(FIRST_LEFT + 349., MID).unwrap();
        assert_eq!(next, LUMA + 1);
        d.focus(next, false);
        d.animate(1.);
        assert_eq!(d.position, 0.);
        assert_eq!(d.hit(FIRST_LEFT + 349., MID), Some(next));
        d.focus(next, true);
        d.animate(0.3);
        let current = d.position;
        assert!(current > 0. && current < 1.);
        d.step(1);
        d.animate(0.);
        assert_eq!(d.position, current);
        for i in 0..d.apps.len() {
            d.focus(LUMA + i, true);
            d.animate(1.);
            let front = d.covers().pop().unwrap();
            assert_eq!(front.index, i);
            assert!(front.rect.y - 4. - TOP >= 28.);
            assert!(front.rect.x > STRIP.x && front.rect.x + front.rect.w < 1920.);
            assert_eq!(d.hit(front.rect.center().0, MID), Some(LUMA + i));
        }
    }
    #[test]
    fn inputs_are_modal_and_back_restores_shortcut() {
        let mut d = Dock::new();
        d.focus(0, true);
        d.picker = Some(Picker::load(Ok(demo_inventory().inputs)));
        assert_eq!(d.hit(480., MID), None);
        let (x, y) = d.picker.as_ref().unwrap().row(1).center();
        assert_eq!(d.hit(x, y), Some(1));
        d.step(1);
        assert!(matches!(d.activate(),Some(Action::Input(i)) if i.id=="com.webos.app.hdmi2"));
        assert!(d.close_picker());
        assert_eq!(d.selected, 0);
        assert!(!d.close_picker());
    }
    fn full_panel(inputs: &[crate::model::Input]) -> Rect {
        Picker::load(Ok(inputs.to_vec())).panel()
    }
    #[test]
    fn inputs_shortcut_shows_only_the_list_and_closing_it_dismisses() {
        let root = std::env::temp_dir().join(format!("luma-inputs-only-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("version.txt"), "test").unwrap();
        std::fs::write(root.join("font-metrics.json"), "{}").unwrap();
        let assets = Assets::load(root, false).unwrap();
        let mut d = Dock::new();
        d.open_inputs_only();
        assert!(d.picker.as_ref().unwrap().low);
        d.show_inputs(Ok(demo_inventory().inputs));
        d.reveal = 1.;
        // Alone on screen, the list moves down into the corner the dock used.
        let (low, high) = (
            d.picker.as_ref().unwrap().panel(),
            full_panel(&demo_inventory().inputs),
        );
        assert_eq!(low.y + low.h, 1080. - 54.);
        assert!(low.y > high.y);
        let (x, y) = d.picker.as_ref().unwrap().row(1).center();
        assert_eq!(d.hit(x, y), Some(1));
        let only = d.scene(&assets);
        let mut full = Dock::new();
        full.focus(0, true);
        full.show_inputs(Ok(demo_inventory().inputs));
        assert!(!full.picker.as_ref().unwrap().low);
        full.reveal = 1.;
        // The picker draws the same either way; the dock and its strip do not.
        let dock = full.scene(&assets);
        assert!(!only.is_empty() && only.len() < dock.len());
        // Back has no dock to return to.
        assert!(!d.close_picker());
        assert!(d.picker.is_none());
    }
    #[test]
    fn picker_scrolls_to_signal_and_keeps_all_ports_reachable() {
        let mut inputs = demo_inventory()
            .inputs
            .into_iter()
            .cycle()
            .take(ROWS + 2)
            .collect::<Vec<_>>();
        inputs[ROWS + 1].signal = Some(true);
        let mut p = Picker::load(Ok(inputs));
        assert_eq!((p.selected, p.first), (ROWS + 1, 2));
        p.select(0);
        assert_eq!((p.selected, p.first), (0, 0));
    }
    #[test]
    fn missing_inventory_never_launches_an_app() {
        let mut d = Dock::new();
        for result in [Ok(vec![]), Err("unavailable".into())] {
            d.picker = Some(Picker::load(result));
            d.step(1);
            assert!(d.activate().is_none());
            assert_eq!(d.hit(120., 760.), None);
        }
    }
}
