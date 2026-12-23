use super::{Cover, FRONT, GUTTER, RING, Rect, SCALE, smoothstep};
use crate::state::HOME_TILE_HEIGHT;
use sdl2::keyboard::Keycode;

pub(crate) use crate::model::SwitcherStyle as Style;

// One side of a symmetric stack. Use the same interpolated geometry for
// rendering, centering the stack and calculating its scroll limits.
struct Slot {
    width: f32,
    height_ratio: f32,
    travel: f32,
    covered: f32,
    tilt: f32,
}

impl Style {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::TvOs => "tvos",
            Self::Wings => "wings",
            Self::CoverFlow => "cover-flow",
        }
    }
    pub(crate) fn key(k: Keycode) -> Option<Self> {
        let code = i32::from(k);
        let index = match code {
            49..=51 => code - 49,
            _ if ((1 << 30 | 486)..=(1 << 30 | 488)).contains(&code) => code - (1 << 30 | 486),
            _ => return None,
        };
        Self::ALL.get(index as usize).copied()
    }
    pub(crate) fn duration(self) -> f32 {
        match self {
            Self::TvOs => 0.22,
            _ => 0.29,
        }
    }
    pub(crate) fn progress(self, t: f32) -> f32 {
        match self {
            Self::TvOs => 1. - (1. - t).powi(3),
            _ => smoothstep(t, 0., 1.),
        }
    }

    fn slot(self, depth: f32) -> Slot {
        let near = depth.min(1.);
        let next = (depth - 1.).clamp(0., 1.);
        let far = (depth - 2.).max(0.);
        if self == Self::TvOs {
            let blend = |a: f32, b: f32, c: f32, d: f32| {
                a + (b - a) * near + (c - b) * next + (d - c) * far.min(1.)
            };
            let width = blend(FRONT, 264., 238., 226.);
            // Distance between outer edges is the width less the overlap.
            let advance = (264. - 30.) * near + (238. - 24.) * next + (226. - 20.) * far;
            return Slot {
                width,
                height_ratio: width / FRONT,
                travel: advance + (FRONT - width) / 2.,
                covered: blend(0., 30. + RING, 24., 20.),
                tilt: 0.,
            };
        }

        // A tilted side projects 75px toward the front and 96px away from it.
        // Wings clears the ring by 9px; Cover Flow tucks 12px under the face.
        let (pitch, overlap) = if self == Self::Wings {
            (237., 0.)
        } else {
            (212., 20.)
        };
        Slot {
            width: FRONT + (169. - FRONT) * near,
            height_ratio: 1. - 0.2 * near,
            travel: pitch * near + 125. * (depth - 1.).max(0.),
            // Overlap in the card's own plane, before the shader projects it.
            covered: overlap * (near - next) + 55. * next,
            tilt: 0.00145 * near,
        }
    }

    /// Distance from the front centre to the outermost projected edge.
    pub(super) fn extent(self, depth: f32) -> f32 {
        let slot = self.slot(depth);
        let half = slot.width / 2.;
        (slot.travel + half / (1. - half * slot.tilt)) * SCALE
    }

    pub(super) fn anchor(self, strip: Rect, position: f32, last: f32) -> f32 {
        // Positions of the focus if the projected stack were flush left or right.
        let left = strip.x + GUTTER + self.extent(position);
        let right = strip.x + strip.w - GUTTER - self.extent((last - position).max(0.));
        if left <= right {
            // Split spare room equally, including while the cards change size.
            left.midpoint(right)
        } else {
            // A longer row scrolls under the focus until it reaches either end.
            strip.center().0.clamp(right, left)
        }
    }

    pub(super) fn card(self, index: usize, offset: f32, anchor: f32, mid: f32) -> Cover {
        let depth = offset.abs();
        let side = offset.signum();
        let slot = self.slot(depth);
        let x = anchor + side * slot.travel * SCALE;
        let (w, h) = (slot.width * SCALE, slot.height_ratio * HOME_TILE_HEIGHT);
        Cover {
            index,
            rect: Rect::new(x - w / 2., mid - h / 2., w, h),
            depth,
            // Projection uses the product of the horizontal offset and tilt.
            // Scale the offset, not the angle, in both drawing and hit testing.
            tilt: -side * slot.tilt / SCALE,
            covered: side * slot.covered * SCALE,
        }
    }
}
