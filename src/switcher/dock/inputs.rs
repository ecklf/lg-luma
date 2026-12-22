use super::{Assets, Cover, Dock, Draw, Rect, SCALE, TextStyle, WHITE, icon, line, view};
use crate::model::Input;

impl Dock<'_> {
    /// Returns the status dot for compositing after the card's depth shading.
    pub(super) fn input_face(
        &self,
        draw: &mut Vec<Draw>,
        assets: &Assets,
        input: &Input,
        card: &Cover,
        radius: f32,
    ) -> Draw {
        let custom = self.prefs.input_name(input);
        let kind = self
            .prefs
            .input_icon(&input.id)
            .unwrap_or_else(|| view::input_icon(input, custom));
        let (top, base, aspect) = match kind {
            "playstation" => ([0.09, 0.32, 0.65, 1.], [0.025, 0.11, 0.31, 1.], 1.30),
            "apple-tv" => ([0.24, 0.25, 0.28, 1.], [0.045, 0.05, 0.065, 1.], 1.92),
            "switch" | "switch2" => ([0.75, 0.11, 0.16, 1.], [0.37, 0.035, 0.065, 1.], 1.),
            _ => ([0.13, 0.35, 0.40, 1.], [0.035, 0.11, 0.15, 1.], 1.12),
        };
        draw.push(Draw::RoundedGradient(card.rect, radius, top, base));

        let title = custom.unwrap_or(&input.title).trim();
        let title = if title.is_empty() { &input.port } else { title };
        let status;
        let port = if title == input.port {
            status = view::input_status(input, false, self.prefs.language);
            status.as_str()
        } else {
            &input.port
        };
        let visible = card.exposed();
        let (cx, cy) = visible.center();
        // Content follows the animated slot, not pointer selection. Even long
        // renamed devices keep a readable icon and a gutter on both sides.
        let focus = (1. - card.depth).max(0.);
        let padding = (26. + 10. * focus) * SCALE;
        let gap = (11. + 6. * focus) * SCALE;
        let mut height = (34. + 13. * focus) * SCALE;
        if matches!(kind, "switch" | "switch2") {
            height *= 1.35;
        }
        let available = visible.w - 2. * padding - gap;
        let title_style = |size| TextStyle::new(size * SCALE).weight(600).tracking(-0.024);
        let title_min = assets.width(title, title_style(17.)).ceil() + 2.;
        let icon_width = (height * aspect).min((available - title_min).max(33. * SCALE));
        let width = available - icon_width;
        let (label, style) =
            assets.fit_line(title, title_style(21. + 4. * focus), width, 17. * SCALE);
        // The slot follows the typography, but the status light stays six pixels.
        const DOT_SLOT: f32 = 13. * SCALE;
        let (port, port_style) = assets.fit_line(
            port,
            TextStyle::new((17. + 3. * focus) * SCALE)
                .weight(500)
                .tracking(-0.015),
            width - DOT_SLOT,
            15. * SCALE,
        );

        let text_width = assets
            .width(&label, style)
            .ceil()
            .max(DOT_SLOT + assets.width(&port, port_style).ceil());
        let x = cx - (icon_width + gap + text_width) / 2.;
        draw.push(icon(
            assets,
            &format!("input-{kind}"),
            Rect::new(x, cy - height / 2., icon_width, height),
            WHITE,
        ));
        let tx = x + icon_width + gap;
        let port_y = cy + (13. + 2. * focus) * SCALE;
        // The renderer needs a few spare pixels against wrap. They aren't ink,
        // so exclude them above when centering the entire icon/label group.
        draw.push(line(
            label,
            style,
            tx,
            cy - (11. + 2. * focus) * SCALE,
            text_width + 3.,
            1.,
        ));
        draw.push(line(
            port,
            port_style,
            tx + DOT_SLOT,
            port_y,
            text_width + 3. - DOT_SLOT,
            0.76,
        ));
        Draw::Shape(
            Rect::new(tx, port_y - 3., 6., 6.),
            3.,
            0.,
            view::c(view::input_status_color(input), 1.),
        )
    }
}
