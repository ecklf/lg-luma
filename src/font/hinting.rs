//! Light grid fitting for Inter. Measure straight edges on the original outline,
//! never on the short line segments used to approximate a curve.
use luma_vector_geometry::lyon_tessellation::path::{Event, Path};

#[derive(Default)]
pub struct Hints {
    // (x, signed length) of long vertical edges in em units. With Inter's winding
    // and our downward y axis, the sign gives the outward direction for emboldening.
    edges: Box<[(f32, f32)]>,
    height: Option<f32>,
}

impl Hints {
    pub(super) fn from_path(
        path: &Path,
        top: f32,
        x_height: Option<f32>,
        cap_height: Option<f32>,
    ) -> Self {
        let mut edges = Vec::new();
        let mut height = None;
        for event in path.iter() {
            let (a, b) = match event {
                Event::Line { from, to } => (from, to),
                Event::End {
                    last,
                    first,
                    close: true,
                } => (last, first),
                _ => continue,
            };
            let length = b.y - a.y;
            if a.x == b.x && length.abs() >= 0.2 {
                // Keep the phase search bounded even for elaborate outlines.
                if edges.len() == 8 {
                    return Self::default();
                }
                edges.push((a.x, length));
            }
            // A flat top under an accent or dot is more useful than the bounding box.
            if a.y == b.y && a.x != b.x && (Some(-a.y) == x_height || Some(-a.y) == cap_height) {
                height = Some(height.map_or(-a.y, |h: f32| h.max(-a.y)));
            }
        }
        // Keep a round letter's optical overshoot relative to its flat neighbours.
        let height = height.or_else(|| {
            [x_height, cap_height]
                .into_iter()
                .flatten()
                .find(|h| (top - h).abs() <= 0.02)
        });
        Self {
            edges: edges.into_boxed_slice(),
            height: height.filter(|h| *h > 0.),
        }
    }

    pub fn bytes(&self) -> usize {
        size_of_val(&*self.edges)
    }

    /// Return the horizontal bearing adjustment and vertical em size in logical pixels.
    /// One translation and one baseline-relative scale preserve curves, stem widths
    /// and shared triangle edges. Neither adjustment feeds back into advances.
    pub fn fit(&self, size: f32, [sx, sy]: [f32; 2], fringe: f32, bold: f32) -> (f32, f32) {
        let ppem = size * sx;
        // A straight edge splits a pixel at coverage f, with a contrast loss
        // proportional to f*(1-f). Model MSAA as box coverage; the analytic
        // shader's narrower ramp can already be sharp between grid lines.
        let blur = |p: f32| {
            let f = ((p - p.floor() - 0.5) / fringe + 0.5).clamp(0., 1.);
            f * (1. - f)
        };
        let y_size = self.height.map_or(size, |height| {
            let pixels = height * size * sy + bold;
            if blur(pixels) == 0. {
                size
            } else {
                size + (pixels.round() - pixels) / (height * sy)
            }
        });
        // Try aligning each edge, favouring the longest strokes. Penalize
        // displacement to keep the original spacing when the gain is small.
        let edge = |x: f32, dy: f32| x * ppem + dy.signum() * bold;
        let cost = |shift: f32| {
            self.edges
                .iter()
                .map(|&(x, dy)| dy.abs() * (blur(edge(x, dy) + shift) + 0.5 * shift * shift))
                .sum::<f32>()
        };
        let (mut best, mut score) = (0., cost(0.));
        for &(x, dy) in &self.edges {
            let p = edge(x, dy);
            let shift = p.round() - p;
            let candidate = cost(shift);
            if candidate < score {
                best = shift;
                score = candidate;
            }
        }
        (best / sx, y_size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use luma_vector_geometry::lyon_tessellation::math::point;

    #[test]
    fn aligns_both_sides_of_a_split_stem_and_the_flat_top_under_a_dot() {
        let mut path = Path::builder();
        path.begin(point(0.075, -0.53));
        path.line_to(point(0.175, -0.53));
        path.line_to(point(0.175, 0.));
        path.line_to(point(0.075, 0.));
        path.end(true);
        let hints = Hints::from_path(&path.build(), 0.75, Some(0.53), Some(0.75));
        assert_eq!(hints.edges.len(), 2, "include the closing edge");
        // 20 physical px/em: a 2px stem originally covers three columns.
        for scale in [1., 1.25, 2.] {
            let size = 20. / scale;
            let (shift, y_size) = hints.fit(size, [scale, scale], 1., 0.);
            assert!((shift.abs() * scale - 0.5).abs() < 1e-5);
            for &(x, _) in &hints.edges {
                let p = (x * size + shift) * scale;
                assert!((p - p.round()).abs() < 1e-5);
            }
            assert!((0.53 * y_size * scale - 11.).abs() < 1e-5);
        }
    }

    #[test]
    fn analytic_fit_accounts_for_outward_offsets_and_leaves_sharp_edges_alone() {
        let hints = Hints {
            edges: Box::new([(0.07, -0.7), (0.18, 0.7)]),
            height: Some(0.74),
        };
        // At 20px the edges at 1.4 and 3.6 are already sharp once expanded to 1.2 and 3.8.
        assert_eq!(hints.fit(20., [1.; 2], 0.5, 0.2), (0., 20.));
        assert_ne!(hints.fit(20., [1.; 2], 1., 0.).0, 0.);
    }

    #[test]
    fn curves_keep_their_overshoot_and_do_not_invent_vertical_stems() {
        let mut path = Path::builder();
        path.begin(point(0., 0.));
        path.quadratic_bezier_to(point(0., -1.1), point(0.5, 0.));
        path.end(true);
        let hints = Hints::from_path(&path.build(), 0.55, Some(0.54), Some(0.73));
        let (shift, y_size) = hints.fit(18., [1.; 2], 1., 0.);
        assert_eq!(shift, 0.);
        assert!((y_size * 0.54 - 10.).abs() < 1e-5);
        assert!(y_size * 0.55 > 10.);
        assert_eq!(Hints::default().fit(18., [1.; 2], 1., 0.), (0., 18.));
    }
}
