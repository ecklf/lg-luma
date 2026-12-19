//! Standalone ribbon. Only this process owns the overlay window.
use crate::{
    app_artwork, branding,
    model::App,
    platform, recents,
    renderer::{Color, Draw, Renderer, TextStyle},
    sdl_events,
    state::Rect,
};
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::Keycode,
    video::GLProfile,
};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub const ID: &str = "com.ecklf.luma.nativeprobe";
const TV: bool = cfg!(all(target_os = "linux", target_arch = "arm"));
const SHORTCUTS: [(&str, &str); 3] = [
    ("Inputs", "input-hdmi"),
    ("Network", "wifi"),
    ("TV settings", "ribbon-gear"),
];
const LUMA: usize = SHORTCUTS.len();
const SHORTCUT_LEFT: f32 = 60.;
const SHORTCUT_WIDTH: f32 = 72.;
const LEFT: f32 = SHORTCUT_LEFT + SHORTCUT_WIDTH * LUMA as f32 + 10.;
const WIDTH: f32 = 1920.;
const BASE: f32 = 1080.;
const HEIGHT: f32 = 170.;
const MID: f32 = BASE - HEIGHT / 2.;
const TITLE_Y: f32 = BASE - 240.;
const PITCH: f32 = 194.;
// Leave space for the raised tile's sloped right edge. Paint one more tile
// into the remaining pixels, clipped by the viewport.
const FULL: usize = ((WIDTH - LEFT - 47.) / PITCH) as usize;
const SLOTS: usize = FULL + 1;

fn history() -> Result<Vec<App>, String> {
    let entries = if TV {
        recents::normalize(&platform::recent_call(&recents::Command::List)?)?
    } else {
        recents::demo()
    };
    Ok(entries
        .into_iter()
        .map(|e| e.app)
        .filter(|a| {
            !matches!(a.id.as_str(), ID | "com.ecklf.luma.overlayprobe")
                && !crate::scroll_preview::is_placeholder(&a.id)
        })
        .collect())
}

fn activate(index: usize, id: String) -> Result<(), String> {
    if !TV {
        return Ok(());
    }
    let payload = match index {
        0 => {
            let hub = if std::path::Path::new(
                "/usr/palm/applications/com.webos.app.inputmgr/appinfo.json",
            )
            .is_file()
                && !std::path::Path::new(
                    "/usr/palm/applications/com.webos.app.homeconnect/appinfo.json",
                )
                .is_file()
            {
                "com.webos.app.inputmgr"
            } else {
                "com.webos.app.homeconnect"
            };
            json!({"id":hub})
        }
        1 => json!({"id":"com.palm.app.settings","params":{"target":"network"}}),
        2 => json!({"id":"com.palm.app.settings"}),
        LUMA => json!({"id":platform::APP_ID}),
        _ => return platform::recent_call(&recents::Command::Launch(id)).map(drop),
    };
    platform::call("luna://com.webos.applicationManager/launch", payload).map(drop)
}

struct Ribbon {
    apps: Vec<App>,
    selected: usize,
    first: usize,
    status: &'static str,
    launch_status: Option<&'static str>,
}

impl Ribbon {
    fn new() -> Self {
        Self {
            apps: vec![App::new(platform::APP_ID, "Luma")],
            selected: LUMA,
            first: 0,
            status: "Loading recent apps…",
            launch_status: None,
        }
    }

    fn select(&mut self, index: usize) {
        self.launch_status = None;
        self.selected = index.min(LUMA + self.apps.len() - 1);
        let app = self.selected.saturating_sub(LUMA);
        self.first = self.first.clamp((app + 1).saturating_sub(FULL), app);
    }

    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let dy = BASE - y;
        if !(0. ..WIDTH).contains(&x) || !(0. ..=206.).contains(&dy) {
            return None;
        }
        if dy <= HEIGHT
            && (SHORTCUT_LEFT..SHORTCUT_LEFT + SHORTCUT_WIDTH * LUMA as f32).contains(&x)
        {
            return Some(((x - SHORTCUT_LEFT) / SHORTCUT_WIDTH) as usize);
        }
        let offset = x - LEFT - dy * 38. / HEIGHT;
        if offset < 0. {
            return None;
        }
        let slot = (offset / PITCH) as usize;
        let i = self.first + slot;
        (slot < SLOTS && i < self.apps.len() && (dy <= HEIGHT || self.selected == LUMA + i))
            .then_some(LUMA + i)
    }

    fn scene(&self, root: &std::path::Path, art: &app_artwork::Service) -> Vec<Draw> {
        let icon = |name: &str| {
            root.join(format!("ui-icons/{name}.lvec"))
                .to_string_lossy()
                .into_owned()
        };
        let mut draws = vec![
            Draw::RoundedGradient(
                Rect::new(0., BASE - 352., 1920., 352.),
                0.,
                [0.; 4],
                [0., 0., 0., 0.74],
            ),
            Draw::Shape(
                Rect::new(0., BASE - HEIGHT, 1920., HEIGHT),
                0.,
                0.,
                rgb(0x222930),
            ),
        ];
        let shortcut_center = |i: usize| SHORTCUT_LEFT + (i as f32 + 0.5) * SHORTCUT_WIDTH;
        let mut center = shortcut_center(self.selected);
        let mut title = SHORTCUTS.get(self.selected).map_or("", |s| s.0);
        for (i, (_, name)) in SHORTCUTS.iter().enumerate() {
            let cx = shortcut_center(i);
            let focused = i == self.selected;
            if focused {
                draws.push(Draw::Shape(square(cx, MID, 58.), 29., 0., [1.; 4]));
            }
            draws.push(Draw::TintedImage(
                icon(name),
                square(cx, MID, 31.),
                0.,
                true,
                if focused { rgb(0x222930) } else { [1.; 4] },
            ));
        }
        for (slot, app) in self.apps.iter().skip(self.first).take(SLOTS).enumerate() {
            let focused = self.first + slot + LUMA == self.selected;
            let x = LEFT + slot as f32 * PITCH;
            let (tile, w, h) = if focused {
                ("ribbon-focus", PITCH + 47., 206.)
            } else {
                ("ribbon-tile", PITCH + 39., HEIGHT)
            };
            let rect = Rect::new(x, BASE - h, w, h);
            let (cx, cy) = rect.center();
            if focused {
                center = cx;
                title = &app.title;
            }
            let logo = branding::for_app(&app.id);
            let installed = if logo.is_none() {
                app.icon.as_ref().and_then(|s| art.get(s))
            } else {
                None
            };
            let color = match app.brand.as_str() {
                "netflix" => 0xffffff,
                "youtube" => 0x181818,
                "apple-tv" => 0x000000,
                "apple-music" => 0xfa274c,
                "twitch" => 0x9146ff,
                "jellyfin" => 0x03082c,
                "disney-plus" => 0x073357,
                "prime-video" => 0x006eaa,
                "spotify" => 0x133d2a,
                "plex" => 0x342539,
                "hbo-max" => 0x2437cc,
                "browser" => 0x126ab5,
                _ if app.id == platform::APP_ID => 0x101931,
                _ => [0x335570, 0x443359, 0x175b64, 0x544339][(slot + self.first) % 4],
            };
            let tint = installed.as_ref().map_or_else(
                || rgb(color),
                |a| {
                    let [r, g, b] = a.backdrop[0];
                    [r as f32 / 255., g as f32 / 255., b as f32 / 255., 1.]
                },
            );
            draws.push(Draw::TintedImage(icon(tile), rect, 0., false, tint));
            let scale = if focused { 1.1 } else { 1. };
            if app.id == platform::APP_ID {
                draws.push(Draw::Image(
                    icon("luma-mark"),
                    square(cx, cy, 104. * scale),
                    0.,
                    true,
                ));
            } else if let Some(brand) = logo {
                let (ratio, max_h) = brand.artwork_size();
                let width = ratio * 154. * scale;
                let height = max_h * scale;
                draws.push(Draw::Image(
                    root.join(format!("logos/{}.lvec", brand.key))
                        .to_string_lossy()
                        .into_owned(),
                    Rect::new(cx - width / 2., cy - height / 2., width, height),
                    0.,
                    true,
                ));
            } else if let Some(image) = installed {
                draws.push(Draw::AppImage(
                    image,
                    square(cx, cy, 116. * scale),
                    16.,
                    [1.; 4],
                ));
            } else {
                draws.push(label(&app.title, cx, cy, 138., 21.));
            }
        }
        if !self.status.is_empty() {
            draws.push(label(self.status, 890., MID, 610., 23.));
        }
        let title = self.launch_status.unwrap_or(title);
        let center = center.clamp(88., 1790.);
        let mut shadow = label(title, center, TITLE_Y + 2., 376., 27.);
        if let Draw::Text(_, _, _, color, _) = &mut shadow {
            *color = [0., 0., 0., 0.9];
        }
        draws.push(shadow);
        draws.push(label(title, center, TITLE_Y, 376., 27.));
        draws
    }
}

fn square(x: f32, y: f32, size: f32) -> Rect {
    Rect::new(x - size / 2., y - size / 2., size, size)
}
fn rgb(n: u32) -> Color {
    [
        (n >> 16) as f32 / 255.,
        ((n >> 8) & 255) as f32 / 255.,
        (n & 255) as f32 / 255.,
        1.,
    ]
}
fn label(text: &str, x: f32, y: f32, w: f32, size: f32) -> Draw {
    Draw::Text(
        text.into(),
        Rect::new(x - w / 2., y - 23., w, 46.),
        TextStyle::new(size).weight(650),
        [1.; 4],
        true,
    )
}

pub fn run() -> Result<(), String> {
    if TV {
        // SAFETY: no threads or SDL subsystems have started yet.
        unsafe {
            std::env::set_var("APPID", ID);
            std::env::set_var("SDL_VIDEO_WAYLAND_WMCLASS", ID);
        }
    }
    for (name, value) in [
        ("SDL_WEBOS_WINDOW_TYPE", "_WEBOS_WINDOW_TYPE_OVERLAY"),
        ("SDL_VIDEO_EGL_ALLOW_TRANSPARENCY", "1"),
        ("SDL_WEBOS_ACCESS_POLICY_KEYS_BACK", "true"),
    ] {
        if !sdl2::hint::set(name, value) && sdl2::hint::get(name).as_deref() != Some(value) {
            return Err(format!("Could not set {name}"));
        }
    }
    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    let attr = video.gl_attr();
    attr.set_context_profile(GLProfile::GLES);
    attr.set_context_version(2, 0);
    attr.set_alpha_size(8);
    let window = video
        .window("Luma native overlay probe", 1920, 1080)
        .opengl()
        .borderless()
        .build()
        .map_err(|e| e.to_string())?;
    let _context = window.gl_create_context()?;
    gl::load_with(|name| video.gl_get_proc_address(name).cast());
    if attr.alpha_size() == 0 {
        return Err("No alpha channel".into());
    }
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(history());
    });
    let root = if TV {
        platform::install_dir()?.join("assets")
    } else {
        PathBuf::from(".build/assets")
    };
    let mut renderer = Renderer::new(&root, true, 0.)?;
    renderer.transparent = true;
    let art = app_artwork::Service::new(TV);
    let mut pump = sdl.event_pump()?;
    let mut ribbon = Ribbon::new();
    let mut last_input = Instant::now();
    let mut dirty = true;
    let mut pending = false;
    let (sent, launched) = mpsc::channel();
    while last_input.elapsed() < Duration::from_secs(20) {
        if let Ok(result) = rx.try_recv() {
            ribbon.status = match result {
                Ok(apps) if apps.is_empty() => "No recent apps",
                Ok(apps) => {
                    ribbon.apps.extend(apps);
                    ""
                }
                Err(e) => {
                    eprintln!("Recent apps: {e}");
                    "Recent apps unavailable"
                }
            };
            dirty = true;
        }
        if let Ok(result) = launched.try_recv() {
            match result {
                Ok(()) => break,
                Err(e) => {
                    eprintln!("Launch: {e}");
                    pending = false;
                    ribbon.launch_status = Some("Couldn’t open");
                    dirty = true;
                }
            }
        }
        dirty |= art.poll(|a| renderer.prepare_app_image(a));
        if dirty {
            let (w, h) = window.drawable_size();
            renderer.render(&ribbon.scene(&root, &art), w, h, None);
            if !TV
                && ribbon.apps.len() > 1
                && let Some(file) = std::env::var_os("PROBE_SCREENSHOT")
            {
                renderer.screenshot(&PathBuf::from(file), w, h)?;
                break;
            }
            window.gl_swap_window();
            dirty = false;
        }
        let Some(event) = sdl_events::wait(&mut pump, 40, TV) else {
            continue;
        };
        let mut launch = false;
        match event {
            Event::Quit { .. } => break,
            Event::Window {
                win_event: WindowEvent::Exposed,
                ..
            } => {
                dirty = true;
                continue;
            }
            Event::KeyDown {
                keycode: Some(k), ..
            } if crate::is_back(k, TV) || i32::from(k) == sdl_events::WEBOS_EXIT_KEYCODE => break,
            _ if pending => continue,
            Event::MouseWheel {
                x,
                y,
                precise_x,
                precise_y,
                direction,
                ..
            } => {
                let (dx, dy) = sdl_events::wheel_delta(x, y, precise_x, precise_y, direction);
                let delta = if dx.abs() > dy.abs() { dx } else { -dy };
                if delta == 0. {
                    continue;
                }
                ribbon.select(if delta > 0. {
                    ribbon.selected + 1
                } else {
                    ribbon.selected.saturating_sub(1)
                });
            }
            Event::KeyDown {
                keycode: Some(k),
                repeat,
                ..
            } => match k {
                Keycode::Left => ribbon.select(ribbon.selected.saturating_sub(1)),
                Keycode::Right => ribbon.select(ribbon.selected + 1),
                Keycode::Return | Keycode::KpEnter if !repeat => launch = true,
                _ => continue,
            },
            Event::MouseMotion { x, y, .. } | Event::MouseButtonDown { x, y, .. } => {
                let (w, h) = window.size();
                let Some(i) = ribbon.hit(x as f32 * 1920. / w as f32, y as f32 * 1080. / h as f32)
                else {
                    continue;
                };
                launch = matches!(event, Event::MouseButtonDown { .. });
                if !launch && i == ribbon.selected {
                    continue;
                }
                // Pointer focus must not scroll the partially visible tile out
                // from under a click. Only remote/wheel navigation scrolls.
                ribbon.selected = i;
                ribbon.launch_status = None;
            }
            _ => continue,
        }
        dirty = true;
        last_input = Instant::now();
        if launch {
            let index = ribbon.selected;
            let id = ribbon.apps[index.saturating_sub(LUMA)].id.clone();
            let tx = sent.clone();
            pending = true;
            ribbon.launch_status = Some("Opening…");
            thread::spawn(move || {
                let _ = tx.send(activate(index, id));
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_and_pointer_follow_the_same_scrolled_tiles() {
        let mut ribbon = Ribbon::new();
        assert_eq!(ribbon.selected, LUMA);
        assert_eq!(ribbon.hit(LEFT + 120., 888.), Some(LUMA));
        assert_eq!(ribbon.hit(LEFT + PITCH + 120., MID), None);
        ribbon.apps.extend(crate::model::demo_inventory().apps);
        for i in 0..ribbon.apps.len() {
            ribbon.select(LUMA + i);
            let slot = i - ribbon.first;
            assert!(slot < FULL);
            let center = LEFT + slot as f32 * PITCH + 120.;
            assert_eq!(ribbon.hit(center, 888.), Some(LUMA + i));
            assert_eq!(ribbon.hit(center, MID), Some(LUMA + i));
        }
        ribbon.select(1);
        assert_eq!(ribbon.first, 0);
        assert_eq!(ribbon.hit(168., MID), Some(1));
        assert_eq!(ribbon.hit(LEFT + 120., 888.), None);
        assert_eq!(ribbon.hit(LEFT + 120., MID), Some(LUMA));
    }

    #[test]
    fn sloping_edges_and_shortcuts_have_distinct_hit_areas() {
        let ribbon = Ribbon::new();
        assert_eq!(ribbon.hit(96., MID), Some(0));
        assert_eq!(ribbon.hit(240., MID), Some(2));
        assert_eq!(ribbon.hit(LEFT + 10., 913.), None);
        assert_eq!(ribbon.hit(LEFT + 10., 1079.), Some(LUMA));
    }

    #[test]
    fn right_edge_exposes_only_real_overflow() {
        let mut ribbon = Ribbon::new();
        ribbon.apps.extend(
            crate::model::demo_inventory()
                .apps
                .into_iter()
                .take(FULL - 1),
        );
        assert_eq!(ribbon.hit(1919., MID), None);
        ribbon.apps.push(App::new("example.app", "Example"));
        assert_eq!(ribbon.hit(1919., MID), Some(LUMA + FULL));
        assert_eq!(ribbon.hit(WIDTH, MID), None);
        ribbon.select(LUMA + FULL);
        assert_eq!(ribbon.first, 1);
        assert_eq!(ribbon.hit(1919., MID), None);
        assert_eq!(ribbon.hit(461., 720.), None);
    }
}
