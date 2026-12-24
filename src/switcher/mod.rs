//! Draw over the focused launcher or create a transparent window over another app.
mod advanced;
mod dock;
mod navigation;
mod quick;
mod remote;
use crate::{
    model::{App, Input, Preferences},
    overlay_probe::{self, record},
    platform, recents,
    renderer::Renderer,
    sdl_events, view,
};
pub use advanced::Settings;
use dock::Style;
use navigation::Dock;
pub use remote::Remote;
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::Keycode,
    video::Window,
};
use std::{
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use time::{OffsetDateTime, UtcOffset};

const ID: &str = "com.ecklf.luma.nativeprobe";
const TV: bool = cfg!(all(target_os = "linux", target_arch = "arm"));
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
                && platform::physical_port(&a.id).is_none()
        })
        .collect())
}

#[derive(Debug)]
enum Action {
    Recent(String),
    Close(String),
    Input(Input),
    Tv(platform::quick::Command),
}

impl Action {
    fn execute(self) -> Result<(), String> {
        if !TV {
            return Ok(());
        }
        match self {
            Self::Close(id) => platform::recent_call(&recents::Command::Close(id)).map(drop),
            Self::Input(input) => platform::switcher_switch(&input),
            Self::Tv(command) => {
                if matches!(command, platform::quick::Command::ScreenOff) {
                    // Give the remote time to release OK so it doesn't wake the screen.
                    thread::sleep(Duration::from_millis(450));
                }
                command.execute()
            }
            Self::Recent(id) => platform::recent_call(&recents::Command::Launch(id)).map(drop),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Exit {
    Dismiss,
    Launched(String),
    Launcher,
    Quit,
}

pub use luma_tv_helper::shortcut_setting::switcher::Destination;

pub fn requested(value: &serde_json::Value) -> Option<Destination> {
    let target = |v: &serde_json::Value| {
        if v["lumaAdvancedSettings"] == true {
            Some(Destination::Advanced)
        } else if v["lumaQuickSettings"] == true {
            Some(Destination::Quick)
        } else if v["lumaSwitcher"] == true {
            Some(Destination::Switcher)
        } else {
            None
        }
    };
    target(value).or_else(|| {
        ["params", "parameters", "launchParams"]
            .iter()
            .find_map(|key| {
                let nested = &value[*key];
                match nested.as_str() {
                    Some(s) => target(&serde_json::from_str(s).ok()?),
                    None => target(nested),
                }
            })
    })
}

#[cfg(test)]
fn test_assets() -> view::Assets {
    view::Assets {
        root: Default::default(),
        version: "test".into(),
        metrics: Default::default(),
        artwork: crate::app_artwork::Service::new(false),
    }
}

#[test]
fn only_explicit_launch_requests_route_to_the_switcher() {
    use crate::{Options, platform::Lifecycle};
    use serde_json::json;
    let mut options = Options::default();
    for metadata in [
        json!({"lumaSwitcher":true}),
        json!({"params":{"lumaSwitcher":true}}),
        json!({"launchParams":r#"{"lumaSwitcher":true}"#}),
    ] {
        options.apply_launch_metadata(&metadata);
        assert_eq!(options.switcher, Some(Destination::Switcher));
    }
    options.apply_launch_metadata(&json!({"params":{"lumaAdvancedSettings":true}}));
    assert_eq!(options.switcher, Some(Destination::Advanced));
    assert_eq!(
        Lifecycle::from_reply(
            &json!({"message":"relaunch","launchParams":r#"{"lumaAdvancedSettings":true}"#})
        ),
        Some(Lifecycle::Switcher(Destination::Advanced))
    );
    options.apply_launch_metadata(&json!({"params":{"lumaQuickSettings":true}}));
    assert_eq!(options.switcher, Some(Destination::Quick));
    assert_eq!(
        Lifecycle::from_reply(
            &json!({"message":"relaunch","launchParams":r#"{"lumaQuickSettings":true}"#})
        ),
        Some(Lifecycle::Switcher(Destination::Quick))
    );
    for metadata in [
        json!({"lumaSwitcher":"true"}),
        json!({"lumaQuickSettings":"true"}),
        json!({"lumaAdvancedSettings":"true"}),
        json!({"preload":"warm","lumaAdvancedSettings":true}),
        json!({"preload":"warm","lumaQuickSettings":true}),
        json!({"parameters":"invalid"}),
        json!({"preload":"warm","lumaSwitcher":true}),
        json!({"nid":platform::HOME_ID,"lumaSwitcher":true}),
    ] {
        options.apply_launch_metadata(&metadata);
        assert_eq!(options.switcher, None);
    }
    assert_eq!(
        Lifecycle::from_reply(&json!({"event":"relaunch","parameters":{"lumaSwitcher":true}})),
        Some(Lifecycle::Switcher(Destination::Switcher))
    );
    assert_eq!(
        Lifecycle::from_reply(&json!({"event":"close","lumaSwitcher":true})),
        Some(Lifecycle::Close)
    );
    assert_eq!(
        Lifecycle::from_reply(&json!({"event":"registered","lumaSwitcher":true})),
        None
    );
}

// Both hints are process-wide. Restore them even when window creation fails.
struct Hint(&'static str, Option<String>);
impl Hint {
    fn set(name: &'static str, value: &str) -> Result<Self, String> {
        let previous = sdl2::hint::get(name);
        if !sdl2::hint::set(name, value) && previous.as_deref() != Some(value) {
            return Err(format!("Could not set {name}"));
        }
        Ok(Self(name, previous))
    }
}
impl Drop for Hint {
    fn drop(&mut self) {
        if let Some(value) = &self.1 {
            sdl2::hint::set(self.0, value);
        } else {
            let key = std::ffi::CString::new(self.0).unwrap();
            // SAFETY: SDL uses the valid hint name only during this call.
            unsafe {
                sdl2::sys::SDL_ResetHint(key.as_ptr());
            }
        }
    }
}
fn window(video: &sdl2::VideoSubsystem) -> Result<Window, String> {
    let fullscreen = overlay_probe::fullscreen();
    if overlay_probe::ENABLED {
        record(format_args!(
            "create overlay driver={} fullscreen={fullscreen}",
            video.current_video_driver()
        ));
    }
    let _kind = Hint::set("SDL_WEBOS_WINDOW_TYPE", "_WEBOS_WINDOW_TYPE_OVERLAY")?;
    let mut builder = video.window("Luma switcher", 1920, 1080);
    builder.opengl().borderless();
    if fullscreen {
        builder.fullscreen_desktop();
    }
    builder
        .build()
        .inspect(|_| record(format_args!("window created")))
        .inspect_err(|error| record(format_args!("window creation failed: {error}")))
        .map_err(|e| e.to_string())
}

fn trace_context(window: &Window) {
    if !overlay_probe::ENABLED {
        return;
    }
    use sdl2::sys::SDL_GLattr::*;
    let attribute = |key| {
        let mut value = 0;
        // SAFETY: the SDL thread has a current context and the output is writable.
        if unsafe { sdl2::sys::SDL_GL_GetAttribute(key, &mut value) } == 0 {
            value
        } else {
            -1
        }
    };
    record(format_args!(
        "context drawable={:?} rgba={:?} samples={}",
        window.drawable_size(),
        [
            SDL_GL_RED_SIZE,
            SDL_GL_GREEN_SIZE,
            SDL_GL_BLUE_SIZE,
            SDL_GL_ALPHA_SIZE
        ]
        .map(attribute),
        attribute(SDL_GL_MULTISAMPLESAMPLES)
    ));
}

/// Per-opening state shared by cold, warm and foreground launches. The ordinary
/// launcher remains suspended until its modal switcher returns.
pub struct Session<'a> {
    pub destination: Destination,
    pub prefs: &'a Preferences,
    pub settings: &'a mut Settings,
    pub tv_hour_24: Option<bool>,
    pub local_offset: UtcOffset,
    pub fixed_time: Option<OffsetDateTime>,
    pub lifecycle: Option<u32>,
    pub remote: Option<Remote<'a>>,
    pub deferred: &'a mut std::collections::VecDeque<(Event, bool)>,
}

pub fn cold(
    sdl: &sdl2::Sdl,
    pump: &mut sdl2::EventPump,
    root: &std::path::Path,
    session: Session<'_>,
) -> Result<Exit, String> {
    eprintln!("Luma switcher: cold launch");
    record(format_args!("cold launch"));
    let _alpha = Hint::set("SDL_VIDEO_EGL_ALLOW_TRANSPARENCY", "1")?;
    let video = sdl.video()?;
    let attr = video.gl_attr();
    let gles = TV || std::env::var("LUMA_GLES").as_deref() == Ok("1");
    crate::configure_gl(&attr, gles);
    let window = window(&video)?;
    let _context = window
        .gl_create_context()
        .inspect_err(|e| record(format_args!("create context failed: {e}")))?;
    trace_context(&window);
    gl::load_with(|name| video.gl_get_proc_address(name).cast());
    if attr.alpha_size() == 0 {
        record(format_args!("missing alpha channel"));
        return Err("No alpha channel".into());
    }
    let mut renderer = Renderer::new(root, gles, 0.)?;
    record(format_args!("renderer ready"));
    renderer.transparent = true;
    let assets = view::Assets::load(root.into(), TV)?;
    run(&window, pump, &mut renderer, &assets, session, None)
}

pub fn warm(
    launcher: &Window,
    context: &sdl2::video::GLContext,
    pump: &mut sdl2::EventPump,
    renderer: &mut Renderer,
    assets: &view::Assets,
    session: Session<'_>,
) -> Result<Exit, String> {
    eprintln!("Luma switcher: warm launch");
    record(format_args!("warm launch"));
    // Keep the launcher alive if this firmware rejects a second surface.
    let result = (|| {
        let _alpha = Hint::set("SDL_VIDEO_EGL_ALLOW_TRANSPARENCY", "1")?;
        let window = window(launcher.subsystem())?;
        window
            .gl_make_current(context)
            .inspect_err(|e| record(format_args!("bind context failed: {e}")))?;
        trace_context(&window);
        renderer.transparent = true;
        run(&window, pump, renderer, assets, session, None)
    })();
    renderer.transparent = false;
    launcher.gl_make_current(context)?;
    Ok(result.unwrap_or_else(|error| {
        record(format_args!("warm launch failed"));
        eprintln!("Luma switcher: {error}");
        Exit::Dismiss
    }))
}

fn opening_exit(foreground: bool, key: Keycode, elapsed: Duration) -> bool {
    foreground
        && i32::from(key) == sdl_events::WEBOS_EXIT_KEYCODE
        && elapsed < Duration::from_secs(1)
}

#[test]
fn opening_hold_only_suppresses_early_native_exit_in_the_launcher() {
    let exit = Keycode::from_i32(sdl_events::WEBOS_EXIT_KEYCODE).unwrap();
    let early = Duration::from_millis(300);
    assert!(opening_exit(true, exit, early));
    assert!(!opening_exit(true, Keycode::AcBack, early));
    assert!(!opening_exit(false, exit, early));
    assert!(!opening_exit(true, exit, Duration::from_secs(1)));
}

enum DockInput {
    Settings(Destination),
    Key(Keycode, bool),
    Pointer { x: f32, y: f32, click: bool },
    Native(Event),
}

impl DockInput {
    fn native(event: Event, window: &Window, lifecycle: Option<u32>) -> Self {
        match event {
            Event::User { type_, code: 4, .. } if Some(type_) == lifecycle => {
                Self::Settings(Destination::Quick)
            }
            Event::User { type_, code: 5, .. } if Some(type_) == lifecycle => {
                Self::Settings(Destination::Advanced)
            }
            Event::KeyDown {
                keycode: Some(key),
                repeat,
                ..
            } => Self::Key(key, repeat),
            Event::MouseMotion { x, y, .. } | Event::MouseButtonDown { x, y, .. } => {
                let (w, h) = window.size();
                Self::Pointer {
                    x: x as f32 * 1920. / w as f32,
                    y: y as f32 * 1080. / h as f32,
                    click: matches!(event, Event::MouseButtonDown { .. }),
                }
            }
            _ => Self::Native(event),
        }
    }
}

pub fn run(
    window: &Window,
    pump: &mut sdl2::EventPump,
    renderer: &mut Renderer,
    assets: &view::Assets,
    session: Session<'_>,
    backdrop: Option<Vec<crate::renderer::Draw>>,
) -> Result<Exit, String> {
    let Session {
        destination,
        prefs,
        settings,
        mut tv_hour_24,
        local_offset,
        fixed_time,
        lifecycle,
        mut remote,
        deferred,
    } = session;
    let lang = prefs.language;
    let foreground = backdrop.is_some();
    record(format_args!("dock {destination:?} foreground={foreground}"));
    let mut first_frame = true;
    let mut draw = backdrop.unwrap_or_default();
    let base = draw.len();
    if foreground {
        eprintln!("Luma switcher: foreground launch");
    }
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(history());
    });
    let mut clock_rx = None;
    let mut clock_slot = None;
    let mut clock = String::new();
    let mut date = String::new();
    let mut dock = Dock::new(prefs);
    if destination != Destination::Switcher {
        // Reveal the panel directly without briefly painting recent apps below it.
        dock.picker_progress = 1.;
        dock.open_settings(destination);
    }
    if !TV
        && let Ok(style) = std::env::var("PROBE_STYLE")
        && let Some(s) = Style::ALL.into_iter().find(|s| s.name() == style)
    {
        dock.style = s;
    }
    let preview_index = |name: &str| {
        if TV {
            return None;
        }
        std::env::var(name).ok()?.parse::<usize>().ok()
    };
    let preview_focus = preview_index("PROBE_FOCUS");
    let preview_inputs = !TV && std::env::var_os("PROBE_INPUTS").is_some();
    let advanced =
        preview_index("PROBE_ADVANCED").and_then(|i| advanced::Section::ALL.get(i).copied());
    let preview_quick = advanced.is_some() || !TV && std::env::var_os("PROBE_QUICK").is_some();
    let app_focus = if preview_quick || preview_inputs {
        dock.key(Keycode::Down, false);
        preview_index("PROBE_APP_FOCUS")
    } else {
        preview_focus
    };
    let mut history_loaded = false;
    let started = Instant::now();
    let vsync = window.subsystem().gl_get_swap_interval() != sdl2::video::SwapInterval::Immediate;
    let mut frame_started = started;
    let mut last_input = started;
    let mut dirty = true;
    let mut pending = false;
    let (sent, completed) = mpsc::channel();
    while last_input.elapsed()
        < Duration::from_secs(if dock.menu.panel.is_some() { 120 } else { 20 })
    {
        if let Ok(result) = rx.try_recv() {
            record(format_args!("history success={}", result.is_ok()));
            dock.set_history(result);
            history_loaded = true;
            if let Some(index) = app_focus {
                dock.focus_recent(index, true);
            }
            dirty = true;
        }
        if dock.poll_inputs() {
            if preview_quick {
                // PROBE_FOCUS counts from brightness, independent of the fixture's inputs.
                dock.menu.focus = dock.menu.first_control();
                if let Some(page) = advanced {
                    dock.menu.focus = quick::Focus::Advanced;
                    dock.key(Keycode::Return, false);
                    dock.menu.switch_page(page);
                    if let Some(i) = preview_focus {
                        dock.menu.detail(i);
                    }
                } else {
                    for _ in 0..preview_focus.unwrap_or(0).min(quick::ROWS.len()) {
                        dock.key(Keycode::Down, false);
                    }
                }
                if std::env::var_os("PROBE_CHOICES").is_some()
                    && (advanced.is_none() || preview_focus.is_some())
                {
                    dock.key(Keycode::Return, false);
                }
            } else if preview_inputs && let Some(index) = preview_focus {
                dock.focus(index, true);
            }
            dirty = true;
        }
        dirty |= dock.menu.poll();
        if dock.settings.clock {
            if TV && prefs.clock_hour_24.is_none() && tv_hour_24.is_none() && clock_rx.is_none() {
                let (tx, rx) = mpsc::channel();
                thread::spawn(move || {
                    let _ = tx.send(platform::clock_format());
                });
                clock_rx = Some(rx);
            }
            if let Some(rx) = &clock_rx
                && let Ok(format) = rx.try_recv()
            {
                tv_hour_24 = format;
                clock_slot = None;
            }
            let now =
                fixed_time.unwrap_or_else(|| OffsetDateTime::now_utc().to_offset(local_offset));
            let slot = now.unix_timestamp() / if prefs.show_seconds { 1 } else { 60 };
            if clock_slot != Some(slot) {
                clock_slot = Some(slot);
                clock = lang.clock(now, prefs.hour_24_clock(tv_hour_24), prefs.show_seconds);
                date = lang.short_date(now);
                dirty = true;
            }
        }
        if let Ok((closing, launched, result)) = completed.try_recv() {
            pending = false;
            dirty = true;
            match (result, launched) {
                (Ok(()), Some(id)) => {
                    record(format_args!("exit: launched app"));
                    return Ok(Exit::Launched(id));
                }
                (Ok(()), None) if closing => dock.dismiss(),
                (Ok(()), None) => {
                    record(format_args!("exit: action completed"));
                    break;
                }
                (Err(e), _) => {
                    eprintln!("Dock action: {e}");
                    dock.launch_status = Some(lang.t(if closing {
                        "switcherRemoveError"
                    } else {
                        "switcherOpenError"
                    }));
                }
            }
        }
        dirty |= assets.artwork.poll(|a| renderer.prepare_app_image(a));
        if dirty {
            frame_started = Instant::now();
            let (w, h) = window.drawable_size();
            let duration = if dock.dismissal.is_none() {
                dock.style.duration()
            } else {
                0.267
            };
            let reduced_motion = dock.settings.reduced_motion;
            let progress = |start: Instant, seconds: f32| {
                if reduced_motion {
                    1.
                } else {
                    (start.elapsed().as_secs_f32() / seconds).min(1.)
                }
            };
            dock.reveal = 1. - (1. - progress(dock.opened, 0.26)).powi(3);
            let t = progress(dock.focused_at, duration);
            dock.animate(t);
            let switching = dock.animate_picker();
            draw.truncate(base);
            draw.extend(dock.scene(assets, &clock, &date));
            if first_frame && overlay_probe::ENABLED {
                record(format_args!("first render {w}x{h}"));
            }
            renderer.render(&draw, w, h, None);
            if !TV
                && t >= 1.
                && dock.reveal >= 1.
                && !switching
                && history_loaded
                && dock.loading.is_none()
                && let Some(file) = std::env::var_os("PROBE_SCREENSHOT")
            {
                renderer.capture(&draw, &PathBuf::from(file))?;
                break;
            }
            if first_frame && overlay_probe::ENABLED {
                record(format_args!("first swap start"));
                sdl2::clear_error();
            }
            window.gl_swap_window();
            if first_frame && overlay_probe::ENABLED {
                record(format_args!(
                    "first swap returned error={:?}",
                    sdl2::get_error()
                ));
                first_frame = false;
            }
            dirty = t < 1. || dock.reveal < 1. || switching;
        }
        // As in Luma's main loop, VSync paces the animation: waiting for events on top of
        // presenting made each frame render time + 8 ms and missed the refresh.
        let timeout = if dirty {
            crate::animation_wait(vsync, frame_started.elapsed())
        } else {
            40
        };
        let input = match remote
            .as_mut()
            .map(|r| r.poll(renderer, assets, &draw, foreground))
        {
            Some(std::ops::ControlFlow::Break(())) => {
                record(format_args!("exit: deferred remote command"));
                break;
            }
            Some(std::ops::ControlFlow::Continue(Some(input))) => input,
            _ => {
                let Some(event) = sdl_events::wait(pump, timeout, TV) else {
                    continue;
                };
                DockInput::native(event, window, lifecycle)
            }
        };
        let mut action = None;
        match input {
            DockInput::Native(Event::Quit { .. }) => {
                record(format_args!("exit: SDL quit"));
                return Ok(Exit::Quit);
            }
            DockInput::Native(Event::User { type_, code, .. }) if Some(type_) == lifecycle => {
                eprintln!("Luma switcher: lifecycle {code}");
                record(format_args!("dock lifecycle code={code}"));
                match code {
                    1 => return Ok(Exit::Launcher),
                    2 => return Ok(Exit::Quit),
                    3 if foreground => continue,
                    _ => break,
                }
            }
            DockInput::Native(event @ Event::Window { window_id, .. })
                if window_id != window.id() =>
            {
                deferred.push_back((event, false));
                continue;
            }
            DockInput::Native(
                event @ (Event::User { .. } | Event::ControllerDeviceRemoved { .. }),
            ) => {
                deferred.push_back((event, false));
                continue;
            }
            DockInput::Native(
                event @ Event::Window {
                    win_event:
                        reason @ (WindowEvent::Hidden
                        | WindowEvent::Minimized
                        | WindowEvent::FocusLost
                        | WindowEvent::Close),
                    ..
                },
            ) if foreground => {
                eprintln!("Luma switcher: launcher {reason:?}");
                record(format_args!("exit: launcher {reason:?}"));
                deferred.push_back((event, false));
                break;
            }
            DockInput::Native(Event::Window {
                win_event: WindowEvent::Close,
                ..
            }) => {
                record(format_args!("exit: overlay closed"));
                break;
            }
            DockInput::Key(k, _)
                if k == Keycode::Home || i32::from(k) == sdl_events::WEBOS_HOME_KEYCODE =>
            {
                record(format_args!("exit: Home"));
                return Ok(Exit::Launcher);
            }
            DockInput::Native(Event::Window {
                win_event: WindowEvent::Exposed,
                ..
            }) => {
                dirty = true;
                continue;
            }
            DockInput::Key(k, repeat)
                if crate::is_back(k, TV) || i32::from(k) == sdl_events::WEBOS_EXIT_KEYCODE =>
            {
                // webOS may deliver the opening long Back as a separate Exit
                // to the focused launcher. Single Back must always work.
                if repeat || opening_exit(foreground, k, started.elapsed()) {
                    continue;
                }
                eprintln!("Luma switcher: dismiss key {k:?}");
                if pending || !dock.back() {
                    record(format_args!("exit: dismiss {k:?}"));
                    break;
                }
            }
            _ if pending || dock.dismissal.is_some() => continue,
            DockInput::Settings(destination) => dock.open_settings(destination),
            DockInput::Native(Event::MouseWheel {
                x,
                y,
                precise_x,
                precise_y,
                direction,
                ..
            }) => {
                let (dx, dy) = sdl_events::wheel_delta(x, y, precise_x, precise_y, direction);
                let delta = if dx.abs() > dy.abs() { dx } else { -dy };
                if delta == 0. || dock.menu.resize.is_some() {
                    continue;
                }
                dock.step(if delta > 0. { 1 } else { -1 });
            }
            DockInput::Key(k, repeat) => action = dock.key(k, repeat),
            DockInput::Pointer { x, y, click } => {
                if !dock.pointer_ready() {
                    continue;
                }
                let (changed, request) = dock.pointer(x, y, click);
                if !changed {
                    continue;
                }
                action = request;
            }
            _ => continue,
        }
        dirty = true;
        last_input = Instant::now();
        *settings = dock.settings;
        if let Some(action) = action {
            let tx = sent.clone();
            pending = true;
            let closing = matches!(action, Action::Close(_));
            dock.launch_status = (!closing).then(|| lang.t("opening"));
            thread::spawn(move || {
                let launched = match &action {
                    Action::Recent(id) if TV => Some(id.clone()),
                    _ => None,
                };
                let _ = tx.send((closing, launched, action.execute()));
            });
        }
    }
    record(format_args!(
        "dismiss idle_ms={}",
        last_input.elapsed().as_millis()
    ));
    Ok(Exit::Dismiss)
}
