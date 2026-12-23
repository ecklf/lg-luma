use super::{Assets, Dock, Draw, Rect, Scene, TextStyle, WHITE, icon, line, view};
use crate::{
    model::Input,
    switcher::navigation::{Picker, VISIBLE_INPUTS},
};

const WIDTH: f32 = 556.;
const PAD: f32 = 12.;
const HEIGHT: f32 = 78.;
const PITCH: f32 = HEIGHT + 6.;
const DOT_SIZE: f32 = 12.;

impl Picker {
    pub(super) fn rows(&self, panel: Rect) -> impl Iterator<Item = (usize, Rect)> {
        (self.first..self.inputs.len())
            .take(VISIBLE_INPUTS)
            .enumerate()
            .map(move |(slot, index)| {
                let y = panel.y + PAD + slot as f32 * PITCH;
                (
                    index,
                    Rect::new(panel.x + PAD, y, panel.w - PAD * 2., HEIGHT),
                )
            })
    }

    pub(super) fn hit(&self, panel: Rect, x: f32, y: f32) -> Option<usize> {
        self.rows(panel)
            .find(|(_, row)| row.contains(x, y))
            .map(|(index, _)| index)
    }
}

impl Dock<'_> {
    pub(super) fn input_panel(&self, picker: &Picker) -> Rect {
        let slots = picker.inputs.len().clamp(1, VISIBLE_INPUTS);
        let height = 2. * PAD + HEIGHT + (slots - 1) as f32 * PITCH;
        let bottom = self.card_top() - 28. + 22. * (1. - self.picker_progress);
        Rect::new(
            self.strip().center().0 - WIDTH / 2.,
            (bottom - height).round(),
            WIDTH,
            height,
        )
    }

    pub(super) fn paint_inputs(&self, scene: &mut Scene, assets: &Assets, picker: &Picker) {
        // Mirror only the list contents, keeping its anchor above the app strip
        // even when the clock reserves space on the right.
        let rtl = self.prefs.language.is_rtl();
        let mut panel = self.input_panel(picker);
        if rtl {
            panel.mirror();
        }
        let mut list = Scene::new();
        let draw = &mut list.draw;
        draw.push(Draw::Shadow(
            Rect::new(panel.x, panel.y + 12., panel.w, panel.h),
            33.,
            36.,
            [0., 0., 0., 0.48],
        ));
        draw.push(Draw::RoundedGradient(
            panel,
            33.,
            [0.14, 0.16, 0.19, 0.96],
            [0.06, 0.075, 0.095, 0.97],
        ));
        draw.push(Draw::Shape(panel, 33., 1.5, [1., 1., 1., 0.18]));
        if picker.inputs.is_empty() {
            let r = panel.inset(24.);
            let (label, style) =
                assets.fit_line(picker.status, TextStyle::new(25.).weight(500), r.w, 20.);
            draw.push(Draw::Text(label, r, style, WHITE, true));
        }
        for (index, row) in picker.rows(panel) {
            self.paint_input(
                draw,
                assets,
                &picker.inputs[index],
                row,
                index == picker.selected,
            );
        }
        if picker.inputs.len() > VISIBLE_INPUTS {
            let track = panel.h - 60.;
            let thumb = (track * VISIBLE_INPUTS as f32 / picker.inputs.len() as f32).max(22.);
            let offset = picker.first as f32 / (picker.inputs.len() - VISIBLE_INPUTS) as f32;
            let y = panel.y + 30. + (track - thumb) * offset;
            draw.push(Draw::Shape(
                Rect::new(panel.x + panel.w - 8., y, 4., thumb),
                2.,
                0.,
                [1., 1., 1., 0.55],
            ));
        }
        if rtl {
            list.mirror();
        }
        if self.picker_progress < 1. {
            list.fade(0, self.picker_progress, 1.);
        }
        scene.draw.extend(list.draw);
    }

    fn paint_input(
        &self,
        draw: &mut Vec<Draw>,
        assets: &Assets,
        input: &Input,
        row: Rect,
        selected: bool,
    ) {
        let fg = if selected {
            draw.push(Draw::Shape(row, 21., 0., [0.95, 0.96, 0.97, 1.]));
            [0.075, 0.09, 0.11, 1.]
        } else {
            WHITE
        };
        let cy = row.center().1;
        let custom = self.prefs.input_name(input);
        let kind = self
            .prefs
            .input_icon(&input.id)
            .unwrap_or_else(|| view::input_icon(input, custom));
        draw.push(icon(
            assets,
            &format!("input-{kind}"),
            Rect::new(row.x + 22., cy - 21., 48., 42.),
            fg,
        ));

        let name = custom.unwrap_or(&input.title).trim();
        let name = if name.is_empty() { &input.port } else { name };
        let status;
        let detail = if name == input.port {
            status = view::input_status(input, false, self.prefs.language);
            status.as_str()
        } else {
            &input.port
        };
        // Give the port a stable trailing edge. Long custom names truncate before
        // they can crowd the connection light or push it out of the panel.
        let (detail, style) = assets.fit_line(
            detail,
            TextStyle::new(21.).weight(500).tracking(-0.015),
            180.,
            18.,
        );
        let width = assets.width(&detail, style).ceil() + 3.;
        let x = row.x + row.w - 24. - width;
        let title = if selected && self.picker.is_some() {
            self.launch_status.unwrap_or(name)
        } else {
            name
        };
        let title_x = row.x + 88.;
        let dot_x = x - 10. - DOT_SIZE;
        let title_width = dot_x - 23. - title_x;
        let (label, title_style) = assets.fit_line(
            title,
            TextStyle::new(26.).weight(600).tracking(-0.02),
            title_width,
            21.,
        );
        draw.push(line(label, title_style, title_x, cy, title_width, fg));
        let mut secondary = fg;
        secondary[3] = 0.74;
        draw.push(line(detail, style.right(), x, cy, width, secondary));
        draw.push(Draw::Shape(
            Rect::new(dot_x, cy - DOT_SIZE / 2., DOT_SIZE, DOT_SIZE),
            DOT_SIZE / 2.,
            0.,
            view::c(view::input_status_color(input), 1.),
        ));
    }
}
