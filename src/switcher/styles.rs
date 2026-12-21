use super::{Cover, FIRST_LEFT, MID, Rect};
use sdl2::keyboard::Keycode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    TvOs,
    Wings,
    CoverFlow,
}

impl Style {
    pub(crate) const ALL: [Self; 3] = [Self::TvOs, Self::Wings, Self::CoverFlow];
    pub(crate) fn next(self) -> Self {
        match self {
            Self::TvOs => Self::Wings,
            Self::Wings => Self::CoverFlow,
            Self::CoverFlow => Self::TvOs,
        }
    }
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
            _ => t * t * (3. - 2. * t),
        }
    }
    fn travel(self, depth: f32) -> f32 {
        let (near, far) = match self {
            Self::TvOs => (222., 154.),
            // The projected neighbour reaches 75px towards the 148px
            // half-width centre card. Only the nearest pitch varies.
            Self::Wings => (236., 125.),
            Self::CoverFlow => (211., 125.),
        };
        near * depth.min(1.) + far * (depth - 1.).max(0.)
    }
    fn size(self, depth: f32) -> (f32, f32) {
        let focus = (1. - depth).max(0.);
        match self {
            Self::TvOs => {
                let w = 298. / (1. + 0.22 * depth.min(2.6));
                (w, w * 9. / 16.)
            }
            _ => (169. + 127. * focus, 133. + 33. * focus),
        }
    }
    pub(super) fn card(self, index: usize, slot: f32, position: f32) -> Cover {
        let offset = slot - position;
        let depth = offset.abs();
        let (w, h) = self.size(depth);
        let anchor = FIRST_LEFT + (self.size(position).0 / 2. + self.travel(position)).min(765.);
        let x = anchor + offset.signum() * self.travel(depth);
        let tilt = if self == Self::TvOs {
            0.
        } else {
            -0.00145 * offset.clamp(-1., 1.)
        };
        Cover {
            index,
            rect: Rect::new(x - w / 2., MID - h / 2., w, h),
            depth,
            tilt,
        }
    }
}
