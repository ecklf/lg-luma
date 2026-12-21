//! Draw over the focused launcher or create a transparent window over another app.
mod dock;
use crate::{
    model::{App, Input},
    platform, recents,
    renderer::Renderer,
    sdl_events, view,
};
use dock::Style;
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::Keycode,
    video::Window,
};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const ID: &str = "com.ecklf.luma.nativeprobe";
const TV: bool = cfg!(all(target_os = "linux", target_arch = "arm"));
const SHORTCUTS: [&str; 3] = ["input-hdmi", "wifi", "ribbon-gear"];
const LUMA: usize = SHORTCUTS.len();
const ROWS: usize = 7;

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

pub struct Opening {
    backdrop: Option<Vec<crate::renderer::Draw>>,
    history: mpsc::Receiver<Result<Vec<App>, String>>,
}

impl Opening {
    pub fn start(backdrop: Option<Vec<crate::renderer::Draw>>) -> Self {
        let (tx, history_rx) = mpsc::channel();
        thread::spawn(move || {
            let started = Instant::now();
            let result = history();
            eprintln!(
                "Luma switcher: history read in {} ms",
                started.elapsed().as_millis()
            );
            let _ = tx.send(result);
        });
        Self {
            backdrop,
            history: history_rx,
        }
    }
}

#[derive(Debug)]
enum Action {
    Network,
    Settings,
    Luma,
    Recent(String),
    Close(String),
    Input(Input),
}
fn open_network(
    mut launch: impl FnMut(serde_json::Value) -> Result<(), String>,
) -> Result<(), String> {
    // Older webOS releases lack the dedicated network overlay.
    let request = |id: &str| json!({"id":id,"params":{"target":"network"}});
    launch(request("com.webos.app.firstuse-overlay"))
        .or_else(|_| launch(request("com.palm.app.settings")))
}

#[test]
fn network_prefers_lg_overlay_and_only_retries_on_failure() {
    for fallback in [false, true] {
        let mut calls = Vec::new();
        open_network(|payload| {
            assert_eq!(payload["params"]["target"], "network");
            calls.push(payload["id"].as_str().unwrap().to_owned());
            if fallback && calls.len() == 1 {
                Err("missing".into())
            } else {
                Ok(())
            }
        })
        .unwrap();
        assert_eq!(calls[0], "com.webos.app.firstuse-overlay");
        assert_eq!(calls.len(), if fallback { 2 } else { 1 });
        if fallback {
            assert_eq!(calls[1], "com.palm.app.settings");
        }
    }
}
impl Action {
    fn execute(self) -> Result<(), String> {
        if !TV {
            return Ok(());
        }
        let launch = |payload| {
            platform::call("luna://com.webos.applicationManager/launch", payload).map(drop)
        };
        let payload = match self {
            Self::Close(id) => {
                return platform::recent_call(&recents::Command::Close(id)).map(drop);
            }
            Self::Input(input) => return platform::switcher_switch(&input),
            Self::Recent(id) => {
                return platform::recent_call(&recents::Command::Launch(id)).map(drop);
            }
            Self::Network => return open_network(launch),
            Self::Settings => json!({"id":"com.palm.app.settings"}),
            Self::Luma => unreachable!("handled on the SDL thread"),
        };
        launch(payload)
    }
}

#[derive(Default)]
struct Picker {
    inputs: Vec<Input>,
    selected: usize,
    first: usize,
    status: &'static str,
}

impl Picker {
    fn load(result: Result<Vec<Input>, String>) -> Self {
        let mut picker = Self::default();
        match result {
            Ok(inputs) if inputs.is_empty() => picker.status = "No inputs found",
            Ok(inputs) => {
                picker.inputs = inputs;
                let i = picker
                    .inputs
                    .iter()
                    .position(|v| v.signal == Some(true))
                    .or_else(|| picker.inputs.iter().position(|v| v.connected == Some(true)))
                    .unwrap_or(0);
                picker.select(i);
            }
            Err(error) => {
                eprintln!("Inputs: {error}");
                picker.status = "Inputs unavailable";
            }
        }
        picker
    }
    fn select(&mut self, i: usize) {
        self.selected = i.min(self.inputs.len().saturating_sub(1));
        self.first = self
            .first
            .clamp((self.selected + 1).saturating_sub(ROWS), self.selected);
    }
}

struct Dock {
    style: Style,
    opened: Instant,
    reveal: f32,
    apps: Vec<App>,
    selected: usize,
    position: f32,
    dismissal: Option<f32>,
    from: f32,
    target: f32,
    status: &'static str,
    launch_status: Option<&'static str>,
    picker: Option<Picker>,
    // At most one inventory read, even when rapidly reopening the picker.
    loading: Option<mpsc::Receiver<Result<Vec<Input>, String>>>,
    focused_at: Instant,
}

impl Dock {
    fn new() -> Self {
        Self {
            style: Style::TvOs,
            opened: Instant::now(),
            reveal: 0.,
            apps: vec![App::new(platform::APP_ID, "Luma")],
            selected: LUMA,
            position: 0.,
            dismissal: None,
            from: 0.,
            target: 0.,
            status: "Loading recent apps…",
            launch_status: None,
            picker: None,
            loading: None,
            focused_at: Instant::now(),
        }
    }
    fn focus(&mut self, i: usize, scroll: bool) {
        self.launch_status = None;
        if let Some(p) = &mut self.picker {
            p.select(i);
            return;
        }
        let next = i.min(LUMA + self.apps.len() - 1);
        let target = if scroll {
            next.saturating_sub(LUMA) as f32
        } else {
            self.position
        };
        if next != self.selected || target != self.target {
            self.focused_at = Instant::now();
            self.from = self.position;
            self.target = target;
        }
        self.selected = next;
    }
    fn animate(&mut self, t: f32) {
        let progress = if self.dismissal.is_none() {
            self.style.progress(t)
        } else {
            1. - (1. - t).powi(3)
        };
        self.position = (self.from + (self.target - self.from) * progress)
            .clamp(0., (self.apps.len() - 1) as f32);
        if self.dismissal.is_some() {
            if t < 1. {
                self.dismissal = Some(t);
            } else {
                self.dismissal = None;
                self.apps.remove(self.selected - LUMA);
                self.focus(self.selected, true);
                if self.apps.len() == 1 {
                    self.status = "No recent apps";
                }
            }
        }
    }
    fn up(&mut self) -> Option<Action> {
        if self.selected > LUMA {
            return Some(Action::Close(self.apps[self.selected - LUMA].id.clone()));
        }
        self.focus(0, true);
        self.open_inputs();
        None
    }
    // Navigation stays locked until the confirmed removal finishes animating.
    fn dismiss(&mut self) {
        self.launch_status = None;
        self.dismissal = Some(0.);
        self.focused_at = Instant::now();
        self.from = self.position;
        self.target = (self.selected - LUMA).min(self.apps.len() - 2) as f32;
    }
    fn step(&mut self, by: isize) {
        let current = self.picker.as_ref().map_or(self.selected, |p| p.selected);
        self.focus(current.saturating_add_signed(by), true);
    }
    fn open_inputs(&mut self) {
        self.picker = Some(Picker {
            status: "Looking for inputs…",
            ..Picker::default()
        });
        if self.loading.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        thread::spawn(move || {
            let inputs = if TV {
                platform::switcher_inputs()
            } else {
                Ok(crate::model::demo_inventory().inputs)
            };
            let _ = tx.send(inputs);
        });
    }
    fn close_picker(&mut self) -> bool {
        self.launch_status = None;
        self.picker.take().is_some()
    }
    fn activate(&mut self) -> Option<Action> {
        if let Some(p) = &self.picker {
            return p.inputs.get(p.selected).cloned().map(Action::Input);
        }
        match self.selected {
            0 => {
                self.open_inputs();
                None
            }
            1 => Some(Action::Network),
            2 => Some(Action::Settings),
            LUMA => Some(Action::Luma),
            i => Some(Action::Recent(self.apps[i - LUMA].id.clone())),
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

pub fn requested(value: &serde_json::Value) -> bool {
    value["lumaSwitcher"] == true
        || ["params", "parameters", "launchParams"].iter().any(|key| {
            let nested = &value[*key];
            nested["lumaSwitcher"] == true
                || nested.as_str().is_some_and(|s| {
                    serde_json::from_str::<serde_json::Value>(s)
                        .is_ok_and(|v| v["lumaSwitcher"] == true)
                })
        })
}

#[test]
fn only_explicit_launch_requests_route_to_the_switcher() {
    use crate::{Options, platform::Lifecycle};
    let mut options = Options::default();
    for metadata in [
        json!({"lumaSwitcher":true}),
        json!({"params":{"lumaSwitcher":true}}),
        json!({"appId":platform::APP_ID,"parameters":{"lumaSwitcher":true}}),
        json!({"launchParams":r#"{"lumaSwitcher":true}"#}),
    ] {
        options.apply_launch_metadata(&metadata);
        assert!(options.switcher);
        assert!(!options.redirect_on_start());
    }
    for metadata in [
        json!({"lumaSwitcher":"true"}),
        json!({"parameters":"invalid"}),
        json!({"preload":"warm","lumaSwitcher":true}),
        json!({"nid":platform::HOME_ID,"lumaSwitcher":true}),
    ] {
        options.apply_launch_metadata(&metadata);
        assert!(!options.switcher);
    }
    for id in [platform::HOME_ID, platform::FULL_HOME_ID] {
        options.apply_launch_metadata(&json!({"appId":id}));
        assert!(!options.redirect_on_start());
    }
    options.apply_launch_metadata(&json!({"appId":platform::APP_ID}));
    assert!(options.redirect_on_start());
    assert_eq!(
        Lifecycle::from_reply(&json!({"event":"relaunch","parameters":{"lumaSwitcher":true}})),
        Some(Lifecycle::Switcher)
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
    let _kind = Hint::set("SDL_WEBOS_WINDOW_TYPE", "_WEBOS_WINDOW_TYPE_OVERLAY")?;
    video
        .window("Luma switcher", 1920, 1080)
        .opengl()
        .borderless()
        .build()
        .map_err(|e| e.to_string())
}

pub fn cold(
    sdl: &sdl2::Sdl,
    pump: &mut sdl2::EventPump,
    root: &std::path::Path,
    lifecycle: Option<u32>,
) -> Result<Exit, String> {
    eprintln!("Luma switcher: cold launch");
    let opening = Opening::start(None);
    let _alpha = Hint::set("SDL_VIDEO_EGL_ALLOW_TRANSPARENCY", "1")?;
    let video = sdl.video()?;
    let attr = video.gl_attr();
    attr.set_context_profile(sdl2::video::GLProfile::GLES);
    attr.set_context_version(2, 0);
    attr.set_alpha_size(8);
    // The overlay only draws 2D color. Avoid a full-screen depth allocation
    // alongside the video app and the resident takeover launcher.
    attr.set_depth_size(0);
    attr.set_stencil_size(0);
    let window = window(&video)?;
    let _context = window.gl_create_context()?;
    gl::load_with(|name| video.gl_get_proc_address(name).cast());
    if attr.alpha_size() == 0 {
        return Err("No alpha channel".into());
    }
    if TV {
        // Commit the transparent overlay to the compositor before compiling
        // shaders and loading fonts, while the video surface is still active.
        // SAFETY: the new GLES context is current and its entry points are loaded.
        unsafe {
            gl::ClearColor(0., 0., 0., 0.);
            gl::Clear(gl::COLOR_BUFFER_BIT);
        }
        window.gl_swap_window();
    }
    let mut renderer = Renderer::new(root, true, 0.)?;
    renderer.transparent = true;
    let assets = view::Assets::load(root.into(), TV)?;
    run(
        &window,
        pump,
        &mut renderer,
        &assets,
        lifecycle,
        &mut Default::default(),
        opening,
    )
}

pub fn warm(
    launcher: &Window,
    context: &sdl2::video::GLContext,
    pump: &mut sdl2::EventPump,
    renderer: &mut Renderer,
    assets: &view::Assets,
    lifecycle: Option<u32>,
    deferred: &mut std::collections::VecDeque<(Event, bool)>,
) -> Result<Exit, String> {
    eprintln!("Luma switcher: warm launch");
    let opening = Opening::start(None);
    // Keep the launcher alive if this firmware rejects a second surface.
    let result = (|| {
        let _alpha = Hint::set("SDL_VIDEO_EGL_ALLOW_TRANSPARENCY", "1")?;
        let window = window(launcher.subsystem())?;
        window.gl_make_current(context)?;
        renderer.transparent = true;
        run(
            &window, pump, renderer, assets, lifecycle, deferred, opening,
        )
    })();
    renderer.transparent = false;
    launcher.gl_make_current(context)?;
    Ok(result.unwrap_or_else(|error| {
        eprintln!("Luma switcher: {error}");
        Exit::Dismiss
    }))
}

fn opening_exit(key: Keycode, elapsed: Duration) -> bool {
    i32::from(key) == sdl_events::WEBOS_EXIT_KEYCODE && elapsed < Duration::from_secs(1)
}

fn lifecycle_exit(code: i32, foreground: bool, elapsed: Duration) -> Option<Exit> {
    match code {
        1 => Some(Exit::Launcher),
        2 => Some(Exit::Quit),
        // A duplicate switcher request during startup can otherwise close the
        // new surface. Keep later toggle behavior on a separate overlay.
        3 if !foreground && elapsed >= Duration::from_secs(1) => Some(Exit::Dismiss),
        _ => None,
    }
}

#[test]
fn opening_a_second_surface_does_not_swallow_launcher_or_close_requests() {
    for foreground in [false, true] {
        assert_eq!(
            lifecycle_exit(1, foreground, Duration::ZERO),
            Some(Exit::Launcher)
        );
        assert_eq!(
            lifecycle_exit(2, foreground, Duration::ZERO),
            Some(Exit::Quit)
        );
        assert_eq!(lifecycle_exit(3, foreground, Duration::ZERO), None);
    }
    assert_eq!(
        lifecycle_exit(3, false, Duration::from_secs(1)),
        Some(Exit::Dismiss)
    );
    assert_eq!(lifecycle_exit(3, true, Duration::from_secs(1)), None);
}

#[test]
fn opening_hold_only_suppresses_early_native_exit_on_any_surface() {
    let exit = Keycode::from_i32(sdl_events::WEBOS_EXIT_KEYCODE).unwrap();
    let early = Duration::from_millis(300);
    assert!(opening_exit(exit, early));
    assert!(!opening_exit(Keycode::AcBack, early));
    assert!(!opening_exit(exit, Duration::from_secs(1)));
}

pub fn run(
    window: &Window,
    pump: &mut sdl2::EventPump,
    renderer: &mut Renderer,
    assets: &view::Assets,
    lifecycle: Option<u32>,
    deferred: &mut std::collections::VecDeque<(Event, bool)>,
    opening: Opening,
) -> Result<Exit, String> {
    let foreground = opening.backdrop.is_some();
    let mut draw = opening.backdrop.unwrap_or_default();
    let base = draw.len();
    if foreground {
        eprintln!("Luma switcher: foreground launch");
    }
    let mut dock = Dock::new();
    if !TV
        && let Ok(style) = std::env::var("PROBE_STYLE")
        && let Some(s) = Style::ALL.into_iter().find(|s| s.name() == style)
    {
        dock.style = s;
    }
    if !TV && std::env::var_os("PROBE_INPUTS").is_some() {
        dock.focus(0, true);
        dock.open_inputs();
    }
    let started = Instant::now();
    let mut last_input = started;
    let mut dirty = true;
    let mut pending = false;
    let (sent, completed) = mpsc::channel();
    while last_input.elapsed() < Duration::from_secs(20) {
        if let Ok(result) = opening.history.try_recv() {
            dock.status = match result {
                Ok(apps) if apps.is_empty() => "No recent apps",
                Ok(apps) => {
                    dock.apps.extend(apps);
                    if !TV
                        && dock.picker.is_none()
                        && let Ok(index) = std::env::var("PROBE_FOCUS")
                        && let Ok(index) = index.parse::<usize>()
                    {
                        dock.focus(LUMA.saturating_add(index), true);
                    }
                    ""
                }
                Err(e) => {
                    eprintln!("Recent apps: {e}");
                    "Recent apps unavailable"
                }
            };
            dirty = true;
        }
        if let Some(input_rx) = &dock.loading
            && let Ok(result) = input_rx.try_recv()
        {
            if dock.picker.is_some() {
                dock.picker = Some(Picker::load(result));
                dirty = true;
            }
            dock.loading = None;
        }
        if let Ok((closing, launched, result)) = completed.try_recv() {
            pending = false;
            dirty = true;
            match (result, launched) {
                (Ok(()), Some(id)) => return Ok(Exit::Launched(id)),
                (Ok(()), None) if closing => dock.dismiss(),
                (Ok(()), None) => break,
                (Err(e), _) => {
                    eprintln!("Dock action: {e}");
                    dock.launch_status = Some(if closing {
                        "Couldn’t close"
                    } else {
                        "Couldn’t open"
                    });
                }
            }
        }
        dirty |= assets.artwork.poll(|a| renderer.prepare_app_image(a));
        if dirty {
            let (w, h) = window.drawable_size();
            let duration = if dock.dismissal.is_none() {
                dock.style.duration()
            } else {
                0.22
            };
            dock.reveal = 1. - (1. - (dock.opened.elapsed().as_secs_f32() / 0.26).min(1.)).powi(3);
            let t = (dock.focused_at.elapsed().as_secs_f32() / duration).min(1.);
            dock.animate(t);
            draw.truncate(base);
            draw.extend(dock.scene(assets));
            renderer.render(&draw, w, h, None);
            if !TV
                && t >= 1.
                && dock.reveal >= 1.
                && dock.apps.len() > 1
                && dock.loading.is_none()
                && let Some(file) = std::env::var_os("PROBE_SCREENSHOT")
            {
                renderer.capture(&draw, &PathBuf::from(file))?;
                break;
            }
            window.gl_swap_window();
            dirty = t < 1. || dock.reveal < 1.;
        }
        let Some(event) = sdl_events::wait(pump, if dirty { 8 } else { 40 }, TV) else {
            continue;
        };
        let mut action = None;
        match event {
            Event::Quit { .. } => return Ok(Exit::Quit),
            Event::User { type_, code, .. } if Some(type_) == lifecycle => {
                eprintln!("Luma switcher: lifecycle {code}");
                if let Some(exit) = lifecycle_exit(code, foreground, started.elapsed()) {
                    return Ok(exit);
                }
                continue;
            }
            Event::Window { window_id, .. } if window_id != window.id() => {
                deferred.push_back((event, false));
                continue;
            }
            Event::User { .. } | Event::ControllerDeviceRemoved { .. } => {
                deferred.push_back((event, false));
                continue;
            }
            Event::Window {
                win_event:
                    reason @ (WindowEvent::Hidden
                    | WindowEvent::Minimized
                    | WindowEvent::FocusLost
                    | WindowEvent::Close),
                ..
            } if foreground => {
                eprintln!("Luma switcher: launcher {reason:?}");
                deferred.push_back((event, false));
                break;
            }
            Event::Window {
                win_event: WindowEvent::Close,
                ..
            } => break,
            Event::KeyDown {
                keycode: Some(k), ..
            } if k == Keycode::Home || i32::from(k) == sdl_events::WEBOS_HOME_KEYCODE => {
                return Ok(Exit::Launcher);
            }
            Event::Window {
                win_event: WindowEvent::Exposed,
                ..
            } => {
                dirty = true;
                continue;
            }
            Event::KeyDown {
                keycode: Some(k),
                repeat,
                ..
            } if crate::is_back(k, TV) || i32::from(k) == sdl_events::WEBOS_EXIT_KEYCODE => {
                // webOS may deliver the opening long Back as a separate Exit
                // to the newly focused window. Single Back must always work.
                if repeat || opening_exit(k, started.elapsed()) {
                    continue;
                }
                eprintln!("Luma switcher: dismiss key {k:?}");
                if pending || !dock.close_picker() {
                    break;
                }
            }
            _ if pending || dock.dismissal.is_some() => continue,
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
                dock.step(if delta > 0. { 1 } else { -1 });
            }
            Event::KeyDown {
                keycode: Some(k),
                repeat,
                ..
            } => match k {
                _ if !repeat && Style::key(k).is_some() && dock.picker.is_none() => {
                    dock.style = Style::key(k).unwrap();
                    dock.focus(dock.selected, true);
                    dock.opened = Instant::now();
                }
                Keycode::Up if dock.picker.is_some() => dock.step(-1),
                Keycode::Down if dock.picker.is_some() => dock.step(1),
                Keycode::Down if !repeat => {
                    dock.style = dock.style.next();
                    dock.focus(dock.selected, true);
                }
                Keycode::Up if !repeat => action = dock.up(),
                Keycode::Left | Keycode::Right if dock.picker.is_some() => {
                    dock.close_picker();
                }
                Keycode::Left => dock.step(-1),
                Keycode::Right => dock.step(1),
                Keycode::Return | Keycode::KpEnter if !repeat => action = dock.activate(),
                _ => continue,
            },
            Event::MouseMotion { x, y, .. } | Event::MouseButtonDown { x, y, .. } => {
                if dock.reveal < 1. {
                    continue;
                }
                let (w, h) = window.size();
                let click = matches!(event, Event::MouseButtonDown { .. });
                if let Some(i) = dock.hit(x as f32 * 1920. / w as f32, y as f32 * 1080. / h as f32)
                {
                    if !click
                        && dock.position == dock.target
                        && dock.picker.as_ref().map_or(dock.selected, |p| p.selected) == i
                    {
                        continue;
                    }
                    dock.focus(i, false);
                    if click {
                        action = dock.activate();
                    }
                } else if !click || !dock.close_picker() {
                    continue;
                }
            }
            _ => continue,
        }
        dirty = true;
        last_input = Instant::now();
        if let Some(action) = action {
            if matches!(action, Action::Luma) {
                return Ok(Exit::Launcher);
            }
            let tx = sent.clone();
            pending = true;
            let closing = matches!(action, Action::Close(_));
            dock.launch_status = Some(if closing { "Closing…" } else { "Opening…" });
            thread::spawn(move || {
                let launched = match &action {
                    Action::Recent(id) if TV => Some(id.clone()),
                    _ => None,
                };
                let _ = tx.send((closing, launched, action.execute()));
            });
        }
    }
    Ok(Exit::Dismiss)
}
