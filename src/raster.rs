//! Logical layout is independent of drawable density. Vector coverage and
//! glyph-origin snapping use the drawable's physical pixel scale in shaders.
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}
impl Size {
    pub const HD: Self = Self {
        width: 1920,
        height: 1080,
    };
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
    pub fn scale(self) -> f32 {
        (self.width as f32 / 1920.).min(self.height as f32 / 1080.)
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Viewport {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
}
impl Viewport {
    pub fn new(size: Size) -> Self {
        let scale = size.scale();
        let width = (1920. * scale).round() as i32;
        let height = (1080. * scale).round() as i32;
        Self {
            x: (size.width as i32 - width) / 2,
            y: (size.height as i32 - height) / 2,
            width,
            height,
            scale,
        }
    }
    pub fn text_scale(self) -> f32 {
        self.height as f32 / 1080.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_letterboxed_drawable_uses_its_fitted_density() {
        let viewport = Viewport::new(Size::new(3840, 2400));
        assert_eq!(viewport.scale, 2.);
        assert_eq!(viewport.y, 120);
        assert_eq!(viewport.width, 3840);
        assert_eq!(viewport.height, 2160);
    }
}
