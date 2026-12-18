//! Text bundled by build.rs. Only trusted, compile-time paths reach the inflater.
macro_rules! unpack {
    ($file:literal) => {
        miniz_oxide::inflate::decompress_to_vec(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/",
            $file,
            ".deflate"
        )))
        .expect(concat!("Invalid bundled asset: ", $file))
    };
}

pub fn translations() -> Vec<u8> {
    unpack!("messages.json")
}

pub enum Page {
    Tiles,
    Wallpaper,
    Remote,
}

impl Page {
    /// Keep each server's public routes explicit. Drop the decoded copy after the response.
    pub fn asset(self, route: &str) -> Option<(&'static str, Vec<u8>)> {
        use Page::*;
        const HTML: &str = "text/html; charset=utf-8";
        const CSS: &str = "text/css; charset=utf-8";
        const JS: &str = "text/javascript; charset=utf-8";
        Some(match (self, route) {
            (Tiles, "") => (HTML, unpack!("tile-editor/index.html")),
            (Tiles, "app.css") => (CSS, unpack!("tile-editor/app.css")),
            (Tiles, "app.js") => (JS, unpack!("tile-editor/app.js")),
            (Tiles, "tiles.js") => (JS, unpack!("tile-editor/tiles.js")),
            (Wallpaper, "") => (HTML, unpack!("wallpaper-upload/index.html")),
            (Wallpaper, "app.css") => (CSS, unpack!("wallpaper-upload/app.css")),
            (Wallpaper, "app.js") => (JS, unpack!("wallpaper-upload/app.js")),
            (Wallpaper, "storage.js") => (JS, unpack!("wallpaper-upload/storage.js")),
            (Wallpaper | Remote, "crop.js") => (JS, unpack!("wallpaper-upload/crop.js")),
            (Remote, "") => (HTML, unpack!("web-access/index.html")),
            (Remote, "web.css") => (CSS, unpack!("web-access/web.css")),
            (Remote, "app.js") => (JS, unpack!("web-access/app.js")),
            (Remote, "pip.js") => (JS, unpack!("web-access/pip.js")),
            (_, "luma-mark.svg") => (
                "image/svg+xml",
                include_bytes!("../assets/app-icon.svg").to_vec(),
            ),
            _ => return None,
        })
    }
}
