use super::*;

pub(super) fn dim(mut tint: Color, alpha: f32) -> Color {
    tint[3] *= alpha;
    tint
}

pub(super) fn button(
    draw: &mut Vec<Draw>,
    r: Rect,
    radius: f32,
    selected: bool,
    bg: Color,
) -> Color {
    if selected {
        draw.push(Draw::Shadow(r, radius, 14., [0., 0., 0., 0.22]));
        draw.push(Draw::RoundedGradient(r, radius, WHITE, BRIGHT));
        INK
    } else {
        draw.push(Draw::Shape(r, radius, 0., bg));
        draw.push(Draw::Shape(r, radius, 1.3, dim(WHITE, 0.09)));
        WHITE
    }
}

pub(super) fn panel(draw: &mut Vec<Draw>, r: Rect, radius: f32) {
    draw.push(Draw::Shadow(
        Rect::new(r.x + 4., r.y + 14., r.w, r.h),
        radius,
        46.,
        [0., 0., 0., 0.49],
    ));
    draw.push(Draw::RoundedGradient(
        r,
        radius,
        [0.15, 0.175, 0.21, 0.95],
        [0.043, 0.053, 0.08, 0.97],
    ));
    draw.push(Draw::Shape(r, radius, 1.5, dim(WHITE, 0.24)));
}

pub(super) fn centered(assets: &Assets, text: &str, r: Rect, size: f32, color: Color) -> Draw {
    let (label, style) = assets.fit_line(
        text,
        TextStyle::new(size).weight(550).tracking(-0.02),
        r.w,
        17.,
    );
    let h = style.size * style.line_height;
    let rect = Rect::new(r.x, r.center().1 - h / 2., r.w, h);
    Draw::Text(label, rect, style, color, true)
}

pub(super) fn display(lang: Language, c: Control, value: &str) -> String {
    if c == Control::Sleep {
        return match value {
            "off" | "0" => lang.t("stateOff").into(),
            _ => lang.format("webMinutes", &[("minutes", value)]),
        };
    }
    if c == Control::Gamma {
        return match value {
            "low" => "1.9",
            "medium" => "2.2",
            "high1" => "2.4",
            "high2" => "BT.1886",
            other => other,
        }
        .into();
    }
    match value {
        "adobeRGB" => "Adobe RGB",
        "dci-p3" => "DCI-P3",
        "off" | "false" => lang.t("stateOff"),
        "on" | "true" => lang.t("stateOn"),
        "auto" => lang.t("stateAuto"),
        "low" | "min" => lang.t("advLow"),
        "med" | "medium" => lang.t("advMedium"),
        "high" | "max" => lang.t("advHigh"),
        "external_optical" => lang.t("advOptical"),
        "external_arc" => "HDMI ARC",
        "tv_speaker" => lang.t("advSpeaker"),
        "pcm" => "PCM",
        "passThrough" => lang.t("advPassThrough"),
        "topLeft" => lang.t("advTopLeft"),
        "topRight" => lang.t("advTopRight"),
        "bottomLeft" => lang.t("advBottomLeft"),
        "bottomRight" => lang.t("advBottomRight"),
        "warm1" | "warm2" | "warm3" => return format!("{} {}", lang.t("advWarm"), &value[4..]),
        "cool" => lang.t("advCool"),
        "native" => lang.t("advNative"),
        "dynamic" => lang.t("advDynamic"),
        "smooth" => lang.t("advSmooth"),
        "natural" => lang.t("advNatural"),
        "cinemaClear" => lang.t("advCinemaClear"),
        "light" => lang.t("advLight"),
        "strong" => lang.t("advStrong"),
        "user" | "USER" => lang.t("advUser"),
        "HGIG" => "HGiG",
        "normal" | "standard" | "Standard" => lang.t("weatherStyleStandard"),
        "vivid" => lang.t("quickVivid"),
        "cinema" | "movie" => lang.t("quickCinema"),
        "sports" | "Sports" => lang.t("quickSport"),
        "game" => lang.t("quickGame"),
        "music" => lang.t("quickMusic"),
        "filmMaker" => "Filmmaker",
        "aiSound" => "AI Sound",
        "aiSoundPlus" => "AI Sound Pro+",
        "news" => "Clear Voice Pro",
        "expert1" => "ISF Bright",
        "expert2" => "ISF Dark",
        "eco" => "Eco",
        // Unknown model-specific IDs stay distinguishable and never become
        // service keys: writes always use the original validated choice.
        other => other,
    }
    .into()
}

impl Dock<'_> {
    pub(in crate::switcher::dock) fn paint_quick(
        &self,
        scene: &mut Scene,
        assets: &Assets,
        picker: &Picker,
    ) {
        if let Some(panel) = &self.menu.panel {
            self.paint_advanced(scene, assets, panel);
            return;
        }
        let lang = self.prefs.language;
        let rtl = lang.is_rtl();
        let layout = Layout::new(self.picker_progress, rtl);
        let p = layout.0;
        let mut pane = Scene::new();
        let draw = &mut pane.draw;
        panel(draw, p, 42.);
        let gear = layout.row(Focus::Settings);
        let (title, style) = assets.fit_line(
            lang.t("quickSettings"),
            TextStyle::new(37.).weight(650).tracking(-0.036),
            p.w - 128.,
            24.,
        );
        draw.push(line(
            title,
            style,
            p.x + 32.,
            gear.center().1,
            p.w - 128.,
            WHITE,
        ));
        let fg = button(
            draw,
            gear,
            gear.w / 2.,
            self.menu.focus == Focus::Settings,
            SOFT,
        );
        draw.push(icon(assets, "gear", gear.inset(14.), fg));
        self.paint_tiles(draw, assets, layout, picker);
        self.paint_adjustments(draw, assets, layout, picker);
        self.paint_signal(draw, assets, p);
        if let (Some(index), Focus::Value(c)) = (self.menu.choice, self.menu.focus) {
            let r = layout.options(&self.menu, rtl);
            panel(draw, r, 30.);
            let values = self.menu.values.choices(c);
            for (i, row) in choices(&self.menu, r, c) {
                let fg = if i == index {
                    button(draw, row, 20., true, SOFT)
                } else {
                    WHITE
                };
                let (text, style) = assets.fit_line(
                    &display(lang, c, &values[i]),
                    TextStyle::new(23.).weight(550).tracking(-0.02),
                    row.w - 74.,
                    18.,
                );
                draw.push(line(
                    text,
                    style,
                    row.x + 22.,
                    row.center().1,
                    row.w - 74.,
                    fg,
                ));
                if self.menu.index(c) == Some(i) {
                    draw.push(icon(
                        assets,
                        "check",
                        Rect::new(row.x + row.w - 42., row.center().1 - 11., 22., 22.),
                        fg,
                    ));
                }
            }
            if values.len() > OPTIONS {
                let track = r.h - 60.;
                let unit = track / values.len() as f32;
                let y = r.y + 30. + self.menu.first as f32 * unit;
                draw.push(Draw::Shape(
                    Rect::new(r.x + r.w - 7., y, 4., OPTIONS as f32 * unit),
                    2.,
                    0.,
                    dim(WHITE, 0.55),
                ));
            }
        }
        if rtl {
            pane.mirror();
        }
        if self.picker_progress < 1. {
            pane.fade(0, self.picker_progress, 1.);
        }
        scene.draw.extend(pane.draw);
    }

    fn paint_tiles(&self, draw: &mut Vec<Draw>, assets: &Assets, layout: Layout, picker: &Picker) {
        if picker.inputs.is_empty() {
            draw.push(centered(
                assets,
                picker.status,
                layout.row(Focus::Inputs),
                22.,
                dim(WHITE, 0.76),
            ));
        }
        for (index, r) in layout.tiles(picker) {
            let input = &picker.inputs[index];
            let focused = index == picker.selected && self.menu.focus == Focus::Inputs;
            let tint = button(draw, r, 26., focused, SOFT);
            let (kind, title) = self.input_label(input);
            let cx = r.center().0;
            draw.push(icon(
                assets,
                &kind,
                Rect::new(cx - 42., r.y + 18., 84., 47.),
                tint,
            ));
            draw.push(centered(
                assets,
                title,
                Rect::new(r.x + 12., r.y + 72., r.w - 24., 30.),
                23.,
                tint,
            ));
            let detail = if title == input.port {
                view::input_status(input, false, self.prefs.language)
            } else {
                input.port.clone()
            };
            draw.push(centered(
                assets,
                &detail,
                Rect::new(r.x + 12., r.y + 104., r.w - 24., 26.),
                18.,
                dim(tint, 0.66),
            ));
            let dot = Rect::new(r.x + r.w - 29., r.y + 18., 11., 11.);
            draw.push(Draw::Shape(
                dot,
                5.5,
                0.,
                view::c(view::input_status_color(input), 1.),
            ));
            draw.push(Draw::Shape(dot, 5.5, 1., dim(INK, 0.18)));
        }
        for (i, r) in layout.arrows(picker) {
            let (x, y) = r.center();
            draw.push(icon(
                assets,
                if i < picker.first {
                    "chevron-left"
                } else {
                    "right"
                },
                Rect::new(x - 15., y - 15., 30., 30.),
                WHITE,
            ));
        }
    }

    fn paint_adjustments(
        &self,
        draw: &mut Vec<Draw>,
        assets: &Assets,
        layout: Layout,
        picker: &Picker,
    ) {
        use Control::*;
        let lang = self.prefs.language;
        let group = layout.row(Focus::Value(Picture));
        for row in &ROWS[2..] {
            let r = layout.row(*row);
            let selected = self.menu.focus == *row;
            let enabled = self.menu.enabled(*row, picker);
            let (symbol, key) = match row {
                Focus::Value(Brightness) => ("weather-sun", "quickBrightness"),
                Focus::Value(Picture) => ("picture", "quickPicture"),
                Focus::Value(Sound) => ("volume", "quickSound"),
                Focus::Value(Sleep) => ("weather-moon", "webSleepTimer"),
                Focus::ScreenOff => ("eye-off", "webScreenOff"),
                _ => unreachable!(),
            };
            let slider = *row == Focus::Value(Brightness);
            if *row == Focus::Value(Picture) {
                button(
                    draw,
                    Rect::new(group.x, group.y, group.w, group.h * 3.),
                    26.,
                    false,
                    SOFT,
                );
            }
            let mut tint = if slider || *row == Focus::ScreenOff || selected {
                if selected && self.menu.choice.is_some() {
                    // Mark the parent without giving two rows the white focus fill.
                    button(draw, r, 24., false, dim(WHITE, 0.19))
                } else {
                    button(draw, r, 24., selected, SOFT)
                }
            } else {
                WHITE
            };
            if !enabled {
                tint[3] *= 0.42;
            }
            let y = if slider { r.y + 35. } else { r.center().1 };
            draw.push(icon(
                assets,
                symbol,
                Rect::new(r.x + 23., y - 14., 28., 28.),
                tint,
            ));
            let mut end = r.x + r.w - 24.;
            if let Focus::Value(c) = *row {
                let index = self.menu.index(c);
                let values = self.menu.values.choices(c);
                if slider {
                    let track = layout.track();
                    draw.push(Draw::Shape(track, 6., 0., dim(tint, 0.21)));
                    if let Some(i) = index {
                        let fraction = i as f32 / values.len().saturating_sub(1).max(1) as f32;
                        let filled = Rect::new(track.x, track.y, track.w * fraction, track.h);
                        if filled.w > 0. {
                            draw.push(Draw::Shape(filled, 6., 0., tint));
                        }
                        if selected {
                            draw.push(Draw::Shape(
                                Rect::new(
                                    track.x + filled.w - 10.,
                                    track.center().1 - 10.,
                                    20.,
                                    20.,
                                ),
                                10.,
                                0.,
                                tint,
                            ));
                        }
                    }
                } else if enabled {
                    draw.push(icon(
                        assets,
                        "right",
                        Rect::new(end - 17., y - 13., 26., 26.),
                        dim(tint, 0.66),
                    ));
                    end -= 24.;
                }
                let value = index
                    .map(|i| display(lang, c, &values[i]))
                    .unwrap_or_else(|| if self.menu.loading() { "…" } else { "—" }.into());
                let (label, style) = assets.fit_line(
                    &value,
                    TextStyle::new(22.).weight(500).tracking(-0.02).right(),
                    160.,
                    18.,
                );
                let width = assets.width(&label, style).ceil() + 3.;
                draw.push(line(label, style, end - width, y, width, dim(tint, 0.75)));
                end -= width + 16.;
            }
            let width = end - r.x - 69.;
            let (label, style) = assets.fit_line(
                lang.t(key),
                TextStyle::new(24.).weight(550).tracking(-0.02),
                width,
                18.,
            );
            draw.push(line(label, style, r.x + 69., y, width, tint));
        }
        for i in 1..=2 {
            if self.menu.focus != ROWS[2 + i] && self.menu.focus != ROWS[3 + i] {
                draw.push(Draw::Shape(
                    Rect::new(
                        group.x + 69.,
                        group.y + i as f32 * group.h,
                        group.w - 91.,
                        1.,
                    ),
                    0.,
                    0.,
                    dim(WHITE, 0.14),
                ));
            }
        }
    }

    fn paint_signal(&self, draw: &mut Vec<Draw>, assets: &Assets, p: Rect) {
        let y = p.y + p.h - 36.;
        if let Some(message) = self.launch_status.or_else(|| {
            self.menu
                .failed
                .then(|| self.prefs.language.t("quickFailed"))
        }) {
            draw.push(centered(
                assets,
                message,
                Rect::new(p.x + PAD, y - 18., p.w - 2. * PAD, 36.),
                21.,
                WHITE,
            ));
            return;
        }
        let style = TextStyle::new(18.).weight(600).tracking(-0.01);
        let badges = &self.menu.values.signal;
        let width = |s: &str| assets.width(s, style).ceil() + 24.;
        let total = badges.iter().map(|s| width(s) + 10.).sum::<f32>() - 10.;
        let mut x = p.center().0 - total / 2.;
        for badge in badges {
            let r = Rect::new(x, y - 16., width(badge), 32.);
            draw.push(Draw::Shape(r, 10., 0., SOFT));
            let text = Rect::new(x, y - 0.6 * style.size, r.w, 1.2 * style.size);
            draw.push(Draw::Text(
                badge.clone(),
                text,
                style,
                dim(WHITE, 0.85),
                true,
            ));
            x += r.w + 10.;
        }
    }
}
