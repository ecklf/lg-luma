use super::{Assets, Color, Dock, Draw, Rect, Scene, TextStyle, WHITE, icon, line, view};
use crate::{
    i18n::Language,
    platform::quick::Control,
    switcher::{
        Action,
        quick::{Focus, Menu, OPTIONS, ROWS},
    },
};

mod advanced;
mod paint;
mod signal;

const INK: Color = [0.055, 0.065, 0.08, 1.];
const BRIGHT: Color = [0.96, 0.97, 0.985, 1.];
const SOFT: Color = [1., 1., 1., 0.095];
const PAD: f32 = 22.;
const PANEL: Rect = Rect::new(60., 257., 514., 566.);

impl Dock<'_> {
    pub(super) fn entry(&self) -> Option<Rect> {
        // Keep the target at the physical left edge, independent of the clock,
        // app count, animation style and language.
        (self.picker.is_none() && self.dismissal.is_none())
            .then(|| Rect::new(24., self.shelf_mid() - 54., super::STRIP_MARGIN - 24., 108.))
    }

    pub(super) fn paint_entry(&self, scene: &mut Scene, assets: &Assets) {
        let Some(hit) = self.entry() else { return };
        if self.recents.selected != 0 && !self.menu.hovered {
            return;
        }
        let y = hit.center().1;
        let label_x = 83.;
        let width = hit.x + hit.w - label_x - 17.;
        let (label, style) = assets.fit_line(
            self.prefs.language.t("settings"),
            TextStyle::new(31.).weight(550).tracking(-0.027),
            width,
            19.,
        );
        let tint = if self.menu.hovered {
            let hover = Rect::new(28., y - 34., 72. + assets.width(&label, style), 68.);
            paint::button(&mut scene.draw, hover, 34., true, SOFT)
        } else {
            paint::dim(WHITE, 0.96)
        };
        scene.draw.push(icon(
            assets,
            "chevron-left",
            Rect::new(39.5, y - 20.5, 41., 41.),
            tint,
        ));
        scene.draw.push(line(label, style, label_x, y, width, tint));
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
            Focus::Value(Control::Brightness) => (PAD, 106.),
            Focus::Value(Control::Picture) => (146., 76.),
            Focus::Value(Control::Sound) => (222., 76.),
            Focus::Value(Control::Sleep) => (298., 76.),
            Focus::ScreenOff => (392., 74.),
            Focus::Advanced => (478., 66.),
            Focus::Value(_) => unreachable!("advanced control outside quick rows"),
        };
        Rect::new(p.x + PAD, p.y + top, p.w - PAD * 2., height)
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
            (row.center().1 - height / 2.).clamp(self.0.y, self.0.y + self.0.h - height),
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
        let Some(row) = ROWS
            .into_iter()
            .find(|row| layout.row(*row).contains(x, y) && self.menu.enabled(*row))
        else {
            return (false, None);
        };
        let changed = row != self.menu.focus;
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
