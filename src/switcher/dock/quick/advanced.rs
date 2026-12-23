//! Advanced Settings uses fixed hit boxes, including when its values arrive
//! asynchronously. The RTL transform stays inside the left-hand pane.
use super::{
    paint::{button, centered, dim, display, panel},
    *,
};
use crate::switcher::{
    Style,
    advanced::{Item, Panel, Section},
};

const FRAME: Rect = Rect::new(60., 90., 980., 900.);
const PITCH: f32 = 74.;
const CORNER: f32 = 22.;
const DIVIDER: Color = [1., 1., 1., 0.105];

#[derive(Clone, Copy)]
struct Layout(Rect);

impl Layout {
    fn new(rtl: bool) -> Self {
        let mut r = FRAME;
        if rtl {
            r.mirror();
        }
        Self(r)
    }
    fn back(self) -> Rect {
        Rect::new(self.0.x + 25., self.0.y + 24., 56., 56.)
    }
    fn section(self, i: usize) -> Rect {
        Rect::new(
            self.0.x + 22.,
            self.0.y + 108. + i as f32 * PITCH,
            282.,
            66.,
        )
    }
    fn row(self, i: usize) -> Rect {
        Rect::new(
            self.0.x + 339.,
            self.0.y + 104. + i as f32 * PITCH,
            617.,
            PITCH,
        )
    }
    fn group(self, count: usize) -> Rect {
        let r = self.row(0);
        Rect::new(r.x, r.y, r.w, PITCH * count as f32)
    }
    fn editor(self, row: usize, count: usize, slider: bool) -> Rect {
        let r = self.row(row);
        let h = if slider {
            268.
        } else {
            count.min(OPTIONS) as f32 * 64. + 84.
        };
        let y = (r.center().1 - h / 2.).clamp(self.row(0).y, self.0.y + self.0.h - 60. - h);
        Rect::new(r.x + 30., y, r.w - 60., h)
    }
}

fn option_box(editor: Rect, slot: usize) -> Rect {
    Rect::new(
        editor.x + 12.,
        editor.y + 72. + slot as f32 * 64.,
        editor.w - 24.,
        64.,
    )
}
fn slider_track(editor: Rect) -> Rect {
    Rect::new(editor.x + 35., editor.y + 116., editor.w - 70., 14.)
}
fn slider_button(editor: Rect, accept: bool) -> Rect {
    let w = (editor.w - 62.) / 2.;
    Rect::new(
        editor.x + 24. + if accept { w + 14. } else { 0. },
        editor.y + 180.,
        w,
        64.,
    )
}

impl Dock<'_> {
    pub(super) fn advanced_pointer(
        &mut self,
        x: f32,
        y: f32,
        click: bool,
    ) -> (bool, Option<Action>) {
        let rtl = self.prefs.language.is_rtl();
        let l = Layout::new(rtl);
        let x = if rtl { 1920. - x } else { x };
        let p = self.menu.panel.as_ref().unwrap();
        if let (Some(current), Some(i), Some(item)) = (p.draft, p.row, p.item()) {
            let count = self.menu.count(item);
            let e = l.editor(i, count, item.slider());
            if !e.contains(x, y) {
                return (click && self.back(), None);
            }
            if item.slider() {
                if click {
                    if slider_button(e, true).contains(x, y) {
                        return (true, self.advanced_activate());
                    }
                    if slider_button(e, false).contains(x, y) {
                        return (self.back(), None);
                    }
                    let track = slider_track(e);
                    if (y - track.center().1).abs() < 32. {
                        let fraction = ((x - track.x) / track.w).clamp(0., 1.);
                        self.menu
                            .draft((fraction * count.saturating_sub(1) as f32).round() as usize);
                        return (true, None);
                    }
                }
            } else {
                for (slot, i) in (p.first..count).take(OPTIONS).enumerate() {
                    if option_box(e, slot).contains(x, y) {
                        self.menu.draft(i);
                        return (
                            click || current != i,
                            if click {
                                self.advanced_activate()
                            } else {
                                None
                            },
                        );
                    }
                }
            }
            return (false, None);
        }
        if !l.0.contains(x, y) || l.back().contains(x, y) {
            return (click && self.back(), None);
        }
        for (i, s) in Section::ALL.into_iter().enumerate() {
            if l.section(i).contains(x, y) {
                let changed = p.section != s || p.row.is_some();
                if changed {
                    self.launch_status = None;
                    self.menu.switch_page(s);
                }
                return (changed, None);
            }
        }
        for (i, item) in p.section.items().iter().enumerate() {
            if l.row(i).contains(x, y) && item.editable(&self.menu.values) {
                let changed = p.row != Some(i);
                self.launch_status = None;
                self.menu.detail(i);
                return (
                    click || changed,
                    if click {
                        self.advanced_activate()
                    } else {
                        None
                    },
                );
            }
        }
        (false, None)
    }

    pub(super) fn paint_advanced(&self, scene: &mut Scene, assets: &Assets, p: &Panel) {
        let lang = self.prefs.language;
        let l = Layout::new(lang.is_rtl());
        let mut pane = Scene::new();
        let draw = &mut pane.draw;
        let r = l.0;
        panel(draw, r, 42.);
        let back = l.back();
        button(draw, back, back.w / 2., false, SOFT);
        draw.push(icon(assets, "chevron-left", back.inset(10.), WHITE));
        let (title, style) = assets.fit_line(
            lang.t("advTitle"),
            TextStyle::new(36.).weight(650).tracking(-0.035),
            488.,
            24.,
        );
        draw.push(line(title, style, r.x + 100., back.center().1, 488., WHITE));
        // Information already shows the signal in the detail column.
        if p.section != Section::Info {
            super::signal::draw(
                draw,
                assets,
                &p.signal,
                r.x + r.w - 35.,
                back.center().1,
                340.,
                false,
            );
        }
        draw.push(Draw::Shape(
            Rect::new(r.x + 321., r.y + 119., 1., 708.),
            0.,
            0.,
            DIVIDER,
        ));
        for (i, s) in Section::ALL.into_iter().enumerate() {
            let rect = l.section(i);
            let active = p.section == s;
            let tint = if active {
                button(draw, rect, CORNER, p.row.is_none(), dim(WHITE, 0.17))
            } else {
                dim(WHITE, 0.82)
            };
            let (key, symbol) = s.title();
            let cy = rect.center().1;
            draw.push(icon(
                assets,
                symbol,
                Rect::new(rect.x + 19., cy - 14., 28., 28.),
                tint,
            ));
            let (name, style) = assets.fit_line(
                lang.t(key),
                TextStyle::new(24.)
                    .weight(if active { 600 } else { 500 })
                    .tracking(-0.024),
                rect.w - 78.,
                18.,
            );
            draw.push(line(name, style, rect.x + 63., cy, rect.w - 78., tint));
        }
        let start = pane.draw.len();
        let items = p.section.items();
        let group = l.group(items.len());
        button(&mut pane.draw, group, 26., false, dim(WHITE, 0.075));
        for (i, &item) in items.iter().enumerate() {
            let row = l.row(i);
            if i > 0 && p.row != Some(i) && p.row != Some(i - 1) {
                pane.draw.push(Draw::Shape(
                    Rect::new(row.x + 24., row.y, row.w - 48., 1.),
                    0.,
                    0.,
                    DIVIDER,
                ));
            }
            self.paint_detail(&mut pane.draw, assets, p, item, row, p.row == Some(i));
        }
        if let (Some(i), Some(draft), Some(item)) = (p.row, p.draft, p.item()) {
            pane.fade(start, 1., 0.45);
            let editor = l.editor(i, self.menu.count(item), item.slider());
            self.paint_editor(&mut pane.draw, assets, p, editor, item, draft);
        }
        let hint = self.launch_status.or_else(|| {
            if self.menu.failed {
                Some(lang.t("quickFailed"))
            } else if self.menu.loading() {
                Some("…")
            } else if self.menu.busy() {
                Some(lang.t("webSaving"))
            } else if p.draft.is_some() {
                Some(lang.t("advApply"))
            } else if !items.iter().any(|item| item.editable(&self.menu.values)) {
                Some(lang.t("advNoChoices"))
            } else {
                None
            }
        });
        if let Some(hint) = hint {
            pane.draw.push(centered(
                assets,
                hint,
                Rect::new(group.x, r.y + r.h - 54., group.w, 44.),
                19.,
                dim(WHITE, 0.69),
            ));
        }
        if lang.is_rtl() {
            pane.mirror();
        }
        if self.picker_progress < 1. {
            pane.fade(0, self.picker_progress, 1.);
        }
        scene.draw.extend(pane.draw);
    }

    fn value_label(&self, item: Item, index: usize) -> String {
        let lang = self.prefs.language;
        match item {
            Item::Tv(c, _) => display(lang, c, &self.menu.values.choices(c)[index]),
            Item::Animation => lang.t(Style::ALL[index].label_key()).into(),
            Item::Clock | Item::Motion => lang
                .t(if index == 1 { "stateOn" } else { "stateOff" })
                .into(),
            _ => String::new(),
        }
    }

    fn readout(&self, p: &Panel, item: Item) -> Option<String> {
        let lang = self.prefs.language;
        let status = &p.status;
        let network = status.network.as_ref();
        match item {
            Item::Connection => Some(
                lang.t(if network?.wireless {
                    "advWireless"
                } else {
                    "advWired"
                })
                .into(),
            ),
            Item::NetworkName => network?.name.clone(),
            Item::Internet => Some(
                lang.t(if network?.internet? {
                    "connected"
                } else {
                    "webNotConnected"
                })
                .into(),
            ),
            Item::Address => network?.address.clone(),
            Item::Dns => network?.dns.clone(),
            Item::Source => status.source.clone(),
            Item::Model => status.model.clone(),
            Item::Software => status.software.clone(),
            _ => self.selected_value(item).map(|i| self.value_label(item, i)),
        }
    }

    fn paint_detail(
        &self,
        draw: &mut Vec<Draw>,
        assets: &Assets,
        p: &Panel,
        item: Item,
        r: Rect,
        focused: bool,
    ) {
        let cy = r.center().1;
        let lang = self.prefs.language;
        let enabled = item.editable(&self.menu.values);
        let tint = if focused {
            button(draw, r, CORNER, true, SOFT)
        } else if !enabled && matches!(item, Item::Tv(..)) {
            dim(WHITE, 0.42)
        } else {
            WHITE
        };
        let mut end = r.x + r.w - 25.;
        let toggle = match item {
            Item::Tv(c, _) if self.menu.count(item) == 2 => self
                .menu
                .values
                .value(c)
                .and_then(switch_state)
                .filter(|_| {
                    self.menu
                        .values
                        .choices(c)
                        .iter()
                        .all(|v| switch_state(v).is_some())
                }),
            Item::Clock | Item::Motion => self.selected_value(item).map(|n| n != 0),
            _ => None,
        };
        if let Some(on) = toggle {
            let track = Rect::new(end - 54., cy - 15., 54., 30.);
            let color = if on {
                view::c(0x32c77b, 1.)
            } else {
                dim(tint, 0.25)
            };
            draw.push(Draw::Shape(track, 15., 0., color));
            draw.push(Draw::Shape(
                Rect::new(track.x + if on { 27. } else { 3. }, cy - 12., 24., 24.),
                12.,
                0.,
                WHITE,
            ));
            end -= 70.;
        } else if enabled && !item.slider() {
            draw.push(icon(
                assets,
                "right",
                Rect::new(end - 18., cy - 13., 26., 26.),
                dim(tint, 0.72),
            ));
            end -= 26.;
        }
        if item == Item::Signal && !p.status.signal.is_empty() {
            let width = super::signal::draw(draw, assets, &p.status.signal, end, cy, 325., false);
            end -= width + 18.;
        } else if item != Item::OpenLg {
            let value = self.readout(p, item).unwrap_or_else(|| {
                if self.menu.loading() {
                    "…".into()
                } else {
                    lang.t("advUnavailable").into()
                }
            });
            let (label, style) = assets.fit_line(
                &value,
                TextStyle::new(22.).weight(500).tracking(-0.02).right(),
                if enabled { 230. } else { 315. },
                17.,
            );
            let w = assets.width(&label, style).ceil() + 3.;
            draw.push(line(
                label,
                style,
                end - w,
                cy,
                w,
                dim(tint, if focused { 0.82 } else { 0.73 }),
            ));
            if item.slider()
                && let Some(i) = self.selected_value(item)
            {
                let track = Rect::new(end - 222., cy - 4., 154., 8.);
                slider(draw, track, i, self.menu.count(item), tint);
                end = track.x - 18.;
            } else {
                end -= w + 18.;
            }
        }
        let x = r.x + 24.;
        if matches!(item, Item::Tv(Control::Atmos, _)) {
            // A setting label, not evidence of the current audio format.
            draw.push(icon(
                assets,
                "format-dolby-atmos",
                Rect::new(x, cy - 13., 184., 26.),
                tint,
            ));
            return;
        }
        let (label, style) = assets.fit_line(
            lang.t(item.key()),
            TextStyle::new(24.).weight(550).tracking(-0.024),
            end - x,
            18.,
        );
        draw.push(line(label, style, x, cy, end - x, tint));
    }

    fn paint_editor(
        &self,
        draw: &mut Vec<Draw>,
        assets: &Assets,
        p: &Panel,
        e: Rect,
        item: Item,
        draft: usize,
    ) {
        let lang = self.prefs.language;
        let count = self.menu.count(item);
        panel(draw, e, 32.);
        if item.slider() {
            let (title, style) = assets.fit_line(
                lang.t(item.key()),
                TextStyle::new(26.).weight(600).tracking(-0.025),
                e.w - 160.,
                18.,
            );
            draw.push(line(title, style, e.x + 34., e.y + 55., e.w - 160., WHITE));
            draw.push(line(
                self.value_label(item, draft),
                TextStyle::new(32.).weight(600).right(),
                e.x + e.w - 134.,
                e.y + 55.,
                100.,
                WHITE,
            ));
            slider(draw, slider_track(e), draft, count, WHITE);
            for (accept, key) in [(false, "cancel"), (true, "confirm")] {
                let rect = slider_button(e, accept);
                let tint = button(draw, rect, 22., accept, SOFT);
                draw.push(centered(assets, lang.t(key), rect.inset(10.), 23., tint));
            }
        } else {
            let (name, style) = assets.fit_line(
                lang.t(item.key()),
                TextStyle::new(24.).weight(600).tracking(-0.02),
                e.w - 68.,
                18.,
            );
            draw.push(line(name, style, e.x + 34., e.y + 37., e.w - 68., WHITE));
            for (slot, index) in (p.first..count).take(OPTIONS).enumerate() {
                let row = option_box(e, slot);
                let tint = if draft == index {
                    button(draw, row, 20., true, SOFT)
                } else {
                    WHITE
                };
                let (text, style) = assets.fit_line(
                    &self.value_label(item, index),
                    TextStyle::new(24.).weight(550).tracking(-0.02),
                    row.w - 86.,
                    18.,
                );
                draw.push(line(
                    text,
                    style,
                    row.x + 24.,
                    row.center().1,
                    row.w - 86.,
                    tint,
                ));
                if self.selected_value(item) == Some(index) {
                    draw.push(icon(
                        assets,
                        "check",
                        Rect::new(row.x + row.w - 48., row.center().1 - 13., 26., 26.),
                        tint,
                    ));
                }
            }
            if count > OPTIONS {
                let step = (e.h - 124.) / count as f32;
                draw.push(Draw::Shape(
                    Rect::new(
                        e.x + e.w - 8.,
                        e.y + 92. + p.first as f32 * step,
                        4.,
                        OPTIONS as f32 * step,
                    ),
                    2.,
                    0.,
                    dim(WHITE, 0.55),
                ));
            }
        }
    }
}

fn slider(draw: &mut Vec<Draw>, track: Rect, index: usize, count: usize, tint: Color) {
    let fraction = index as f32 / count.saturating_sub(1).max(1) as f32;
    let radius = track.h / 2.;
    draw.push(Draw::Shape(track, radius, 0., dim(tint, 0.23)));
    let w = fraction * track.w;
    if w > 0. {
        draw.push(Draw::Shape(
            Rect::new(track.x, track.y, w, track.h),
            radius,
            0.,
            tint,
        ));
    }
    let thumb = track.h * 1.8;
    draw.push(Draw::Shape(
        Rect::new(
            track.x + w - thumb / 2.,
            track.center().1 - thumb / 2.,
            thumb,
            thumb,
        ),
        thumb / 2.,
        0.,
        tint,
    ));
}

fn switch_state(value: &str) -> Option<bool> {
    match value {
        "on" | "true" => Some(true),
        "off" | "false" => Some(false),
        _ => None,
    }
}
