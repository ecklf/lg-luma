//! Bounded, shape-preserving cubic interpolation. One paint batch per run,
//! not one rounded rectangle or texture per pixel of the chart.
use super::{Color, Rect, Renderer};

// Uniform samples: use the harmonic mean of consecutive secants. A flat
// tangent at a peak or valley keeps interpolation inside the measured range.
fn slope(a: f32, b: f32) -> f32 {
    if a * b <= 0. {
        0.
    } else {
        2. * a * b / (a + b)
    }
}

struct Cubic {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
}

impl Cubic {
    fn segment(values: &[f32], i: usize) -> Self {
        let d = values[i];
        let next = values[i + 1];
        let delta = next - d;
        let c = if i == 0 {
            delta
        } else {
            slope(d - values[i - 1], delta)
        };
        let end = values.get(i + 2).map_or(delta, |v| slope(delta, v - next));
        Self {
            a: c + end - 2. * delta,
            b: 3. * delta - 2. * c - end,
            c,
            d,
        }
    }

    fn sample(&self, t: f32) -> (f32, f32) {
        let value = ((self.a * t + self.b) * t + self.c) * t + self.d;
        let tangent = (3. * self.a * t + 2. * self.b) * t + self.c;
        (value.clamp(0., 1.), tangent)
    }
}

#[derive(Clone, Copy)]
struct Point {
    x: f32,
    y: f32,
    nx: f32,
    ny: f32,
}

impl Renderer {
    pub(super) fn curve(&mut self, rect: Rect, values: &[f32], color: Color) {
        if values.len() < 2 || rect.w <= 0. || rect.h <= 0. {
            return;
        }
        let pitch = rect.w / (values.len() - 1) as f32;
        let bottom = rect.y + rect.h;
        // Small grid cells and stacked charts don't need full-width tessellation.
        let max_steps = (pitch / 2.).ceil().clamp(1., 16.);
        let start = self.vertices.len() / 14;
        for i in 0..values.len() - 1 {
            let curve = Cubic::segment(values, i);
            // Interpolation error is bounded by max |y''| / (8 * steps²).
            // Straight spans need just one segment, even across a wide card.
            let bend = curve.b.abs().max((3. * curve.a + curve.b).abs());
            let steps = (bend * rect.h).sqrt().ceil().clamp(1., max_steps) as usize;
            let point = |t| {
                let (value, tangent) = curve.sample(t);
                let rise = tangent * rect.h;
                let length = (pitch * pitch + rise * rise).sqrt();
                Point {
                    x: rect.x + (i as f32 + t) * pitch,
                    y: bottom - value * rect.h,
                    nx: rise / length,
                    ny: pitch / length,
                }
            };
            let mut left = point(0.);
            for j in 1..=steps {
                let right = point(j as f32 / steps as f32);
                self.curve_strip(left, right, bottom, color);
                left = right;
            }
        }
        self.paint_batch(
            start,
            self.vertices.len() / 14 - start,
            self.white.id,
            None,
            false,
            false,
        );
    }

    fn curve_strip(&mut self, left: Point, right: Point, bottom: f32, [r, g, b, a]: Color) {
        // Two adjacent triangles for the translucent area and two for the
        // stroke. The regular shape shader filters the stroke's two edges
        // using the interpolated signed distance along the curve normal.
        let corners = [
            (left, false),
            (right, false),
            (left, true),
            (left, true),
            (right, false),
            (right, true),
        ];
        for (p, base) in corners {
            let (y, alpha) = if base { (bottom, 0.02) } else { (p.y, 0.42) };
            self.vertices.extend_from_slice(&[
                p.x,
                y,
                0.,
                0.,
                r,
                g,
                b,
                a * alpha,
                0.,
                0.,
                4.,
                4.,
                0.,
                0.,
            ]);
        }
        for (p, lower) in corners {
            let offset = if lower { 2.5 } else { -2.5 };
            self.vertices.extend_from_slice(&[
                p.x + p.nx * offset,
                p.y + p.ny * offset,
                0.,
                0.,
                r,
                g,
                b,
                a,
                0.,
                offset,
                4.,
                1.5,
                0.,
                0.,
            ]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_samples_without_overshooting_or_losing_flat_runs() {
        let values = [0., 0.8, 0.81, 0.81, 0.25, 1., 0., 0.3];
        let mut previous: Option<f32> = None;
        for i in 0..values.len() - 1 {
            let curve = Cubic::segment(&values, i);
            let (left, right) = (values[i], values[i + 1]);
            assert_eq!(curve.sample(0.).0, left);
            assert!((curve.sample(1.).0 - right).abs() < 1e-6);
            if let Some(slope) = previous {
                assert!((curve.sample(0.).1 - slope).abs() < 1e-6);
            }
            previous = Some(curve.sample(1.).1);
            let mut y = left;
            for step in 1..=100 {
                let next = curve.sample(step as f32 / 100.).0;
                assert!((left.min(right) - 1e-6..=left.max(right) + 1e-6).contains(&next));
                assert!((next - y) * (right - left) >= -1e-6);
                y = next;
            }
        }
    }
}
