use super::{Assets, Dock, Draw, Rect, TextStyle, WHITE, icon, line, view};
use crate::{
    model::Input,
    switcher::{
        navigation::{Picker, VISIBLE_INPUTS},
        quick::Focus,
    },
};

const HEIGHT: f32 = 64.;
const ROW_RADIUS: f32 = 22.;
const DOT_SIZE: f32 = 12.;

impl Picker {
    pub(super) fn height(&self) -> f32 {
        self.inputs.len().clamp(1, VISIBLE_INPUTS) as f32 * HEIGHT
    }

    pub(super) fn rows(&self, group: Rect) -> impl Iterator<Item = (usize, Rect)> {
        (self.first..self.inputs.len())
            .take(VISIBLE_INPUTS)
            .enumerate()
            .map(move |(slot, index)| {
                (
                    index,
                    Rect::new(group.x, group.y + slot as f32 * HEIGHT, group.w, HEIGHT),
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
    // Draw into the same scene as the other controls so RTL and transitions
    // apply to the whole panel exactly once.
    pub(super) fn paint_inputs(
        &self,
        draw: &mut Vec<Draw>,
        assets: &Assets,
        picker: &Picker,
        group: Rect,
    ) {
        if picker.inputs.is_empty() {
            let (label, style) = assets.fit_line(
                picker.status,
                TextStyle::new(22.).weight(500),
                group.w - 36.,
                19.,
            );
            draw.push(Draw::Text(label, group, style, [1., 1., 1., 0.72], true));
            return;
        }
        let active = self.menu.focus == Focus::Inputs;
        for (index, row) in picker.rows(group) {
            if index > picker.first
                && !(active && (picker.selected == index || picker.selected + 1 == index))
            {
                draw.push(Draw::Shape(
                    Rect::new(row.x + 69., row.y, row.w - 91., 1.),
                    0.,
                    0.,
                    [1., 1., 1., 0.14],
                ));
            }
            self.paint_input(
                draw,
                assets,
                &picker.inputs[index],
                row,
                active && index == picker.selected,
            );
        }
        if picker.inputs.len() > VISIBLE_INPUTS {
            let track = group.h - 2. * ROW_RADIUS;
            let thumb = (track * VISIBLE_INPUTS as f32 / picker.inputs.len() as f32).max(22.);
            let offset = picker.first as f32 / (picker.inputs.len() - VISIBLE_INPUTS) as f32;
            draw.push(Draw::Shape(
                Rect::new(
                    group.x + group.w + 8.,
                    group.y + ROW_RADIUS + offset * (track - thumb),
                    4.,
                    thumb,
                ),
                2.,
                0.,
                [1., 1., 1., 0.55],
            ));
        }
    }

    fn input_label<'a>(&'a self, input: &'a Input) -> (String, &'a str) {
        let custom = self.prefs.input_name(input);
        let kind = self
            .prefs
            .input_icon(&input.id)
            .unwrap_or_else(|| view::input_icon(input, custom));
        let name = custom.unwrap_or(&input.title).trim();
        (
            format!("input-{kind}"),
            if name.is_empty() { &input.port } else { name },
        )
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
            draw.push(Draw::Shape(row, ROW_RADIUS, 0., [0.95, 0.96, 0.97, 1.]));
            [0.075, 0.09, 0.11, 1.]
        } else {
            WHITE
        };
        let cy = row.center().1;
        let (kind, name) = self.input_label(input);
        draw.push(icon(
            assets,
            &kind,
            Rect::new(row.x + 18., cy - 18., 40., 36.),
            fg,
        ));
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
            TextStyle::new(19.).weight(500).tracking(-0.015),
            150.,
            18.,
        );
        let width = assets.width(&detail, style).ceil() + 3.;
        let x = row.x + row.w - 20. - width;
        let title_x = row.x + 69.;
        let dot_x = x - 8. - DOT_SIZE;
        let title_width = dot_x - 18. - title_x;
        let (label, title_style) = assets.fit_line(
            name,
            TextStyle::new(23.).weight(600).tracking(-0.02),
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
