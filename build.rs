use std::{env, fs, path::PathBuf};

fn main() -> std::io::Result<()> {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for file in [
        "messages.json",
        "tile-editor/index.html",
        "tile-editor/app.css",
        "tile-editor/app.js",
        "tile-editor/tiles.js",
        "wallpaper-upload/index.html",
        "wallpaper-upload/app.css",
        "wallpaper-upload/app.js",
        "wallpaper-upload/crop.js",
        "wallpaper-upload/storage.js",
        "web-access/index.html",
        "web-access/web.css",
        "web-access/app.js",
        "web-access/pip.js",
    ] {
        let source = format!("assets/{file}");
        println!("cargo:rerun-if-changed={source}");
        let dest = out.join(format!("{file}.deflate"));
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::write(
            dest,
            miniz_oxide::deflate::compress_to_vec(&fs::read(source)?, 9),
        )?;
    }
    Ok(())
}
