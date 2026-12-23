//! Only normalized source formats get artwork. In particular, a generic HDR
//! reply does not establish HDR10, and the Atmos toggle is not a signal.
use super::{Assets, Draw, Rect, TextStyle, icon};

fn mark(value: &str) -> Option<(&'static str, f32, f32)> {
    // Optical sizes at 1080p. The renderer contains the original viewBox.
    Some(match value {
        "4K" => ("format-4k", 40., 32.),
        "HDR" => ("format-hdr", 48., 24.),
        "HDR10" => ("format-hdr10", 86., 31.),
        "HDR10+" => ("format-hdr10-plus", 96., 35.),
        "Dolby Vision" => ("format-dolby-vision", 155., 23.),
        _ => return None,
    })
}

/// A single bounded line for the quick footer, advanced header and Info row.
/// The caller mirrors the finished scene in RTL, not the artwork itself.
pub(super) fn draw(
    draw: &mut Vec<Draw>,
    assets: &Assets,
    values: &[String],
    anchor: f32,
    cy: f32,
    available: f32,
    centered: bool,
) -> f32 {
    if values.is_empty() {
        return 0.;
    }
    let style = TextStyle::new(21.).weight(550).tracking(-0.02);
    let gap = 18.;
    let width = |v: &str| mark(v).map_or_else(|| assets.width(v, style).ceil() + 2., |(_, w, _)| w);
    let natural = values.iter().map(|v| width(v)).sum::<f32>() + (values.len() - 1) as f32 * gap;
    let scale = (available / natural).min(1.);
    let total = natural * scale;
    let mut x = anchor - if centered { total / 2. } else { total };
    for value in values {
        let w = width(value) * scale;
        if let Some((name, _, h)) = mark(value) {
            let h = h * scale;
            draw.push(icon(
                assets,
                name,
                Rect::new(x, cy - h / 2., w, h),
                [1., 1., 1., 0.95],
            ));
        } else {
            let font = TextStyle {
                size: style.size * scale,
                ..style
            };
            draw.push(Draw::Text(
                value.clone(),
                Rect::new(x, cy - 0.6 * font.size, w, 1.2 * font.size),
                font,
                [1., 1., 1., 0.82],
                true,
            ));
        }
        x += w + gap * scale;
    }
    total
}
