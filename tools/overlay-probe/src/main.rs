//! Standalone transparency and input diagnostic. Dismissal exits the process.
#[allow(dead_code)]
#[path = "../../../src/sdl_events.rs"]
mod sdl_events;
#[cfg(all(target_os = "linux", target_arch = "arm"))]
#[path = "../../../src/webos-compat.rs"]
mod webos_compat;

use sdl2::{event::Event, keyboard::Keycode, rect::Rect, video::GLProfile};
use std::time::{Duration, Instant};

const ID: &str = "com.ecklf.luma.nativeprobe";
const TV: bool = cfg!(all(target_os = "linux", target_arch = "arm"));

fn cards(w: u32, h: u32) -> [Rect; 3] {
    [20, 41, 62].map(|x| {
        Rect::new(
            (w * x / 100) as i32,
            (h * 74 / 100) as i32,
            w * 18 / 100,
            h / 10,
        )
    })
}

fn draw(window: &sdl2::video::Window, selected: usize) {
    let (w, h) = window.drawable_size();
    // Scissored clears write premultiplied RGBA directly, without shaders or assets.
    // SAFETY: the GLES context is current on this thread for the entire loop.
    unsafe {
        gl::Disable(gl::SCISSOR_TEST);
        gl::ClearColor(0., 0., 0., 0.);
        gl::Clear(gl::COLOR_BUFFER_BIT);
        gl::Enable(gl::SCISSOR_TEST);
        let fill = |r: Rect, [red, green, blue, alpha]: [f32; 4]| {
            gl::Scissor(
                r.x(),
                h as i32 - r.bottom(),
                r.width() as i32,
                r.height() as i32,
            );
            gl::ClearColor(red, green, blue, alpha);
            gl::Clear(gl::COLOR_BUFFER_BIT);
        };
        fill(
            Rect::new(
                (w / 10) as i32,
                (h * 64 / 100) as i32,
                w * 8 / 10,
                h * 3 / 10,
            ),
            [0.06, 0.07, 0.09, 0.7],
        );
        for (i, r) in cards(w, h).into_iter().enumerate() {
            fill(
                r,
                if i == selected {
                    [0.15, 0.52, 0.92, 1.]
                } else {
                    [0.18, 0.22, 0.28, 1.]
                },
            );
            // One, two or three white marks identify the cards.
            let side = (h / 50).max(1);
            for j in 0..=i {
                let x = r.center().x() + (2 * j as i32 - i as i32) * side as i32;
                fill(Rect::from_center((x, r.center().y()), side, side), [1.; 4]);
            }
        }
    }
    window.gl_swap_window();
}

fn main() -> Result<(), String> {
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
    eprintln!(
        "Native overlay: {} alpha bits, {:?}",
        attr.alpha_size(),
        window.drawable_size()
    );
    if attr.alpha_size() == 0 {
        return Err("No alpha channel".into());
    }
    let mut pump = sdl.event_pump()?;
    let start = Instant::now();
    let mut selected = 0;
    draw(&window, selected);
    while start.elapsed() < Duration::from_secs(20) {
        match sdl_events::wait(&mut pump, 100, TV) {
            Some(Event::Quit { .. }) => break,
            Some(Event::KeyDown {
                keycode: Some(k), ..
            }) => match k {
                Keycode::Left => selected = (selected + 2) % 3,
                Keycode::Right => selected = (selected + 1) % 3,
                Keycode::Return | Keycode::KpEnter | Keycode::Escape | Keycode::AcBack => break,
                _ if matches!(i32::from(k), 461 | sdl_events::WEBOS_EXIT_KEYCODE) => break,
                _ => continue,
            },
            Some(Event::MouseButtonDown { x, y, .. }) => {
                let (w, h) = window.size();
                if cards(w, h).iter().any(|r| r.contains_point((x, y))) {
                    break;
                }
                continue;
            }
            Some(Event::Window {
                win_event: sdl2::event::WindowEvent::Exposed,
                ..
            }) => (),
            _ => continue,
        }
        draw(&window, selected);
    }
    Ok(())
}
