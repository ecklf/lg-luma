use super::{Assets, Color, Dock, Draw, GUTTER, Rect, Scene, TextStyle, WHITE, icon, line, view};
use crate::{
    i18n::Language,
    platform::quick::Control,
    switcher::{
        Action,
        navigation::Picker,
        quick::{Focus, Menu, OPTIONS, ROWS, TILES},
    },
};

mod advanced;
mod paint;
use paint::button;

const INK: Color = [0.055, 0.065, 0.08, 1.];
const BRIGHT: Color = [0.96, 0.97, 0.985, 1.];
const SOFT: Color = [1., 1., 1., 0.095];
const PAD: f32 = 22.;
const PANEL: Rect = Rect::new(60., 148., 514., 784.);

/// The entry belongs to the first card, not a slot in the app row. On long
/// shelves only the chevron fits between the left edge and the focus ring.
impl Dock<'_> {
    pub(super) fn entry(&self) -> Option<Rect> {
        if self.recents.selected != 0 || self.dismissal.is_some() || self.picker.is_some() {
            return None;
        }
        let mid = self.shelf_mid();
        if self.apps.is_empty() {
            return Some(Rect::new(self.strip().x + GUTTER, mid - 32., 92., 64.));
        }
        let position = self.recents.position;
        let anchor = self
            .style
            .anchor(self.strip(), position, (self.apps.len() - 1) as f32);
        let first = self.style.card(0, -position, anchor, mid);
        let half = first.rect.w / 2.;
        let edge = first.rect.center().0 - half / (1. - half * first.tilt);
        if edge < 70. {
            return None;
        }
        let (width, gap) = if edge >= 152. { (92., 28.) } else { (48., 16.) };
        Some(Rect::new(edge - gap - width, mid - 32., width, 64.))
    }

    pub(super) fn paint_entry(&self, scene: &mut Scene, assets: &Assets) {
        let Some(r) = self.entry() else { return };
        let draw = &mut scene.draw;
        let tint = button(
            draw,
            r,
            r.w.min(r.h) / 2.,
            self.menu.hovered,
            [0.13, 0.15, 0.19, 0.88],
        );
        let (cx, cy) = r.center();
        let gear = r.w > r.h;
        let x = if gear { cx - 22. } else { cx };
        draw.push(icon(
            assets,
            "chevron-left",
            Rect::new(x - 16., cy - 16., 32., 32.),
            tint,
        ));
        if gear {
            draw.push(icon(
                assets,
                "gear",
                Rect::new(cx - 4., cy - 16., 32., 32.),
                tint,
            ));
        }
    }

    pub(in crate::switcher) fn pointer(
        &mut self,
        x: f32,
        y: f32,
        click: bool,
    ) -> (bool, Option<Action>) {
        if self.quick_open() && self.menu.panel.is_some() {
            return self.advanced_pointer(x, y, click);
        }
        if self.quick_open() {
            return self.quick_pointer(x, y, click);
        }
        let entry = self.entry().is_some_and(|r| r.contains(x, y));
        let hover_changed = self.menu.hovered != entry;
        self.menu.hovered = entry;
        if entry {
            if click {
                self.open_quick();
            }
            return (click || hover_changed, None);
        }
        if let Some(i) = self.hit(x, y) {
            let changed = self.focus(i, false);
            return (
                click || changed || hover_changed,
                if click { self.activate() } else { None },
            );
        }
        (hover_changed || (click && self.dismiss_outside(x, y)), None)
    }
}

/// Use the same coordinates for draw and hit testing. In RTL only the contents
/// mirror: the physical left edge and the side of the choices list stay fixed.
#[derive(Clone, Copy)]
struct Layout(Rect);

impl Layout {
    fn new(progress: f32, rtl: bool) -> Self {
        let mut r = PANEL;
        r.x -= (1. - progress) * 94.;
        if rtl {
            r.mirror();
        }
        Self(r)
    }

    fn row(self, focus: Focus) -> Rect {
        let p = self.0;
        let (top, height) = match focus {
            Focus::Settings => return Rect::new(p.x + p.w - PAD - 58., p.y + 22., 58., 58.),
            Focus::Inputs => (104., 148.),
            Focus::Value(Control::Brightness) => (270., 106.),
            Focus::Value(Control::Picture) => (394., 76.),
            Focus::Value(Control::Sound) => (470., 76.),
            Focus::Value(Control::Sleep) => (546., 76.),
            Focus::ScreenOff => (640., 74.),
            Focus::Value(_) => unreachable!("advanced control outside quick rows"),
        };
        Rect::new(p.x + PAD, p.y + top, p.w - PAD * 2., height)
    }

    fn tiles(self, picker: &Picker) -> impl Iterator<Item = (usize, Rect)> {
        let mut r = self.row(Focus::Inputs);
        if picker.inputs.len() > TILES {
            r.x += 28.;
            r.w -= 56.;
        }
        if picker.inputs.len() > 1 {
            r.w = (r.w - 14.) / 2.;
        }
        (picker.first..picker.inputs.len())
            .take(TILES)
            .enumerate()
            .map(move |(i, index)| {
                (
                    index,
                    Rect::new(r.x + i as f32 * (r.w + 14.), r.y, r.w, r.h),
                )
            })
    }

    fn arrows(self, picker: &Picker) -> impl Iterator<Item = (usize, Rect)> + use<> {
        let r = self.row(Focus::Inputs);
        let right = picker.first + TILES;
        [
            picker
                .first
                .checked_sub(1)
                .map(|i| (i, Rect::new(r.x - 12., r.y, 40., r.h))),
            (right < picker.inputs.len())
                .then(|| (right, Rect::new(r.x + r.w - 28., r.y, 40., r.h))),
        ]
        .into_iter()
        .flatten()
    }

    fn track(self) -> Rect {
        let row = self.row(Focus::Value(Control::Brightness));
        Rect::new(row.x + 24., row.y + 70., row.w - 48., 12.)
    }

    fn options(self, menu: &Menu, rtl: bool) -> Rect {
        let Focus::Value(c) = menu.focus else {
            unreachable!()
        };
        let row = self.row(menu.focus);
        let height = menu.values.choices(c).len().min(OPTIONS) as f32 * 64. + 20.;
        let width = 346.;
        let x = if rtl {
            self.0.x - width - 18.
        } else {
            self.0.x + self.0.w + 18.
        };
        Rect::new(
            x,
            (row.center().1 - height / 2.).min(self.0.y + self.0.h - height),
            width,
            height,
        )
    }
}

fn choices(menu: &Menu, panel: Rect, c: Control) -> impl Iterator<Item = (usize, Rect)> {
    (menu.first..menu.values.choices(c).len())
        .take(OPTIONS)
        .enumerate()
        .map(move |(i, index)| {
            (
                index,
                Rect::new(
                    panel.x + 10.,
                    panel.y + 10. + i as f32 * 64.,
                    panel.w - 20.,
                    64.,
                ),
            )
        })
}

impl Dock<'_> {
    fn quick_pointer(&mut self, x: f32, y: f32, click: bool) -> (bool, Option<Action>) {
        let rtl = self.prefs.language.is_rtl();
        let x = if rtl { 1920. - x } else { x };
        let layout = Layout::new(1., rtl);
        if let (Some(current), Focus::Value(c)) = (self.menu.choice, self.menu.focus) {
            let panel = layout.options(&self.menu, rtl);
            let hit = choices(&self.menu, panel, c).find(|(_, r)| r.contains(x, y));
            if let Some((i, _)) = hit {
                self.menu.select(i);
                if click {
                    self.quick_activate();
                }
                return (click || i != current, None);
            }
            return (click && !panel.contains(x, y) && self.back(), None);
        }
        if !layout.0.contains(x, y) {
            return (click && self.back(), None);
        }
        let picker = self.picker.as_ref().unwrap();
        let Some(row) = ROWS
            .into_iter()
            .find(|row| layout.row(*row).contains(x, y) && self.menu.enabled(*row, picker))
        else {
            return (false, None);
        };
        let mut changed = row != self.menu.focus;
        if row == Focus::Inputs {
            if let Some((index, _)) = layout.arrows(picker).find(|(_, r)| r.contains(x, y)) {
                if click {
                    self.menu.focus = row;
                    self.focus(index, true);
                }
                return (click, None);
            }
            let Some((index, _)) = layout.tiles(picker).find(|(_, r)| r.contains(x, y)) else {
                return (false, None);
            };
            changed |= self.focus(index, false);
        }
        self.menu.focus = row;
        if changed || click {
            self.launch_status = None;
            self.menu.failed = false;
        }
        if click && row == Focus::Value(Control::Brightness) {
            let track = layout.track();
            if (y - track.center().1).abs() <= 25. {
                let fraction = ((x - track.x) / track.w).clamp(0., 1.);
                let last = self.menu.values.choices(Control::Brightness).len() - 1;
                self.menu.apply(
                    Control::Brightness,
                    (fraction * last as f32).round() as usize,
                );
            }
            return (true, None);
        }
        (
            changed || click,
            if click { self.quick_activate() } else { None },
        )
    }
}
