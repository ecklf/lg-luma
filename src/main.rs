mod app_artwork;
mod bidi;
mod button_mapper;
// Used by the TV build's Home lifecycle; the host build compiles it for its tests.
#[cfg(all(feature = "webos", target_os = "linux"))]
#[cfg_attr(not(target_arch = "arm"), allow(dead_code))]
#[path = "app-subscription.rs"]
mod app_subscription;
mod branding;
mod bundle;
mod companion;
mod connections;
mod damage;
mod diagnostics;
mod discovery;
mod egl_damage;
mod feedback;
mod font;
mod font_metrics;
mod gamepad;
mod glass_backdrop;
#[cfg(any(test, all(feature = "webos", target_os = "linux", target_arch = "arm")))]
mod helper_lifecycle;
mod i18n;
#[path = "input-refresh.rs"]
mod input_refresh;
mod jellyfin;
mod keyboard_devices;
#[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
mod luna;
mod markets;
mod model;
mod platform;
mod preload;
mod raster;
mod recents;
mod renderer;
#[path = "scroll-preview.rs"]
mod scroll_preview;
mod sdl_events;
mod state;
mod storage;
mod switcher;
mod text_input;
mod text_rendering;
#[path = "tile-editor.rs"]
mod tile_editor;
#[path = "tv-remote.rs"]
mod tv_remote;
mod update;
mod vector;
mod view;
mod wallpaper_cycle;
mod wallpapers;
mod weather;
#[path = "weather-service.rs"]
mod weather_service;
#[path = "web-access.rs"]
mod web_access;
#[path = "web-settings.rs"]
mod web_settings;
mod webhook;
#[cfg(all(feature = "webos", any(target_os = "linux", test)))]
#[path = "webos-compat.rs"]
mod webos_compat;
mod whats_new;
mod widgets;

#[cfg(test)]
mod tests;

use feedback::{Cue, Route};
use platform::{ButtonJob, Platform, Request, Response};
use raster::Size;
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::Keycode,
    mouse::MouseButton,
    video::GLProfile,
};
use state::{Direction, Effect, Overlay, State, Target};
use std::{
    collections::VecDeque,
    path::PathBuf,
    time::{Duration, Instant},
};
use time::OffsetDateTime;

#[derive(Default)]
struct Options {
    switcher: Option<switcher::Destination>,
    market_test_server: Option<String>,
    webos_home: bool,
    /// SAM preload launches must stay in the background until an ordinary Home launch.
    preload: Option<String>,
    assets: Option<PathBuf>,
    preferences: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    dump: Option<PathBuf>,
    frames: Option<u64>,
    script: VecDeque<String>,
    fullscreen: bool,
    time: Option<OffsetDateTime>,
    diagnostics: Option<PathBuf>,
    profile_frames: Option<usize>,
    weather_test_server: Option<String>,
    jellyfin_test_server: Option<String>,
    test_extra_apps: usize,
    test_whats_new: bool,
    test_update_version: Option<String>,
}

impl Options {
    fn apply_launch_metadata(&mut self, metadata: &serde_json::Value) {
        // Luma's staged Home passes nid; LG's executable-based Home passes appId.
        self.webos_home = ["nid", "appId"].iter().any(|key| {
            metadata
                .get(key)
                .and_then(serde_json::Value::as_str)
                .is_some_and(platform::is_home_id)
        }) || platform::runs_as_lg_home();
        self.switcher = if self.webos_home || metadata.get("preload").is_some() {
            None
        } else {
            switcher::requested(metadata)
        };
        self.preload = self
            .webos_home
            .then(|| metadata.get("preload").and_then(serde_json::Value::as_str))
            .flatten()
            .filter(|mode| !mode.is_empty())
            .map(str::to_owned);
    }

    fn start_hidden(&self) -> bool {
        self.webos_home && self.preload.is_some()
    }

    fn parse() -> Result<Self, String> {
        let mut result = Self::default();
        let mut args = std::env::args().skip(1).peekable();
        // SAM/jailer puts native launch metadata (e.g. @system_native_app and
        // nid) in argv[1]. It is not a Luma CLI option. Keep the original argv
        // intact for SDL/libhelpers, which also read the process launch data.
        if cfg!(feature = "webos")
            && args.peek().is_some_and(|argument| {
                serde_json::from_str::<serde_json::Value>(argument)
                    .is_ok_and(|value| value.is_object())
            })
        {
            if let Some(argument) = args.next() {
                let metadata: serde_json::Value =
                    serde_json::from_str(&argument).map_err(|error| error.to_string())?;
                result.apply_launch_metadata(&metadata);
            }
            eprintln!("Luma webOS launch parameters accepted");
        }
        while let Some(arg) = args.next() {
            if arg == "--help" {
                println!(
                    "Luma native\n\n  --assets PATH       Generated artwork directory\n  --preferences PATH  Isolated preferences file\n  --fullscreen        Fullscreen desktop preview\n  --frames N          Exit after N event-loop frames\n  --profile-frames N  Force N presentations (20+) and report pacing after warmup\n  --script ACTIONS    Comma-separated home/apps/settings/up/down/left/right/enter/back/menu/hold/type:TEXT/click:X:Y/wait\n  --time RFC3339      Fix the preview's clock and date\n  --screenshot PATH   Save a 1920x1080 PNG\n  --diagnostics PATH  Save actual drawable, GPU, font-cache and timing information\n  --dump-state PATH   Save final UI state as JSON\n\nCompile with --features webos for the TV backend. Desktop builds never call TV services."
                );
                println!(
                    "\n  --test-extra-apps N  Explicit scroll preview with up to 300 non-launchable extra cards; separate preferences"
                );
                println!(
                    "  --jellyfin-test-server URL  Desktop-only loopback Jellyfin server for auth testing"
                );
                println!(
                    "  --test-update-version VERSION  Preview an available update without HTTP; also LUMA_TEST_UPDATE_VERSION\n  --test-whats-new  Check the upgrade guide with isolated --preferences on desktop"
                );
                println!(
                    "\n  Hold Back / Escape for 600 ms from any page to open Recent apps.\n  --script recents,await-recents  Open the desktop recent-app preview."
                );
                std::process::exit(0);
            }
            if arg == "--test-whats-new" {
                result.test_whats_new = true;
                continue;
            }
            if arg == "--fullscreen" {
                result.fullscreen = true;
                continue;
            }
            let value = args
                .next()
                .ok_or_else(|| format!("Missing value for {arg}"))?;
            match arg.as_str() {
                "--assets" => result.assets = Some(value.into()),
                "--preferences" => result.preferences = Some(value.into()),
                "--screenshot" => result.screenshot = Some(value.into()),
                "--dump-state" => result.dump = Some(value.into()),
                "--diagnostics" => result.diagnostics = Some(value.into()),
                "--weather-test-server" => result.weather_test_server = Some(value),
                "--jellyfin-test-server" => result.jellyfin_test_server = Some(value),
                "--market-test-server" => result.market_test_server = Some(value),
                "--test-update-version" => result.test_update_version = Some(value),
                "--test-extra-apps" => {
                    result.test_extra_apps = value
                        .parse::<usize>()
                        .ok()
                        .filter(|count| *count <= 300)
                        .ok_or("--test-extra-apps must be between 0 and 300")?;
                }
                "--profile-frames" => {
                    result.profile_frames = Some(
                        value
                            .parse::<usize>()
                            .ok()
                            .filter(|n| (20..=1000000).contains(n))
                            .ok_or("--profile-frames must be between 20 and 1000000")?,
                    )
                }
                "--time" => {
                    result.time = Some(
                        OffsetDateTime::parse(
                            &value,
                            &time::format_description::well_known::Rfc3339,
                        )
                        .map_err(|e| e.to_string())?,
                    )
                }
                "--frames" => {
                    result.frames = Some(
                        value
                            .parse::<u64>()
                            .ok()
                            .filter(|n| *n > 0)
                            .ok_or("--frames must be positive")?,
                    )
                }
                "--script" => result.script = value.split(',').map(str::to_owned).collect(),
                _ => return Err(format!("Unknown option: {arg}")),
            }
        }
        if result.test_whats_new && result.preferences.is_none() {
            return Err("--test-whats-new requires an isolated --preferences path".into());
        }
        if result.test_update_version.is_none() {
            result.test_update_version = std::env::var("LUMA_TEST_UPDATE_VERSION").ok();
        }
        if let Some(version) = &result.test_update_version {
            update::validate_preview(version, env!("CARGO_PKG_VERSION"))?;
        }
        if result.screenshot.is_some() && result.frames.is_none() && result.profile_frames.is_none()
        {
            result.frames = Some(90);
        }
        Ok(result)
    }
}

// A worker can change a focused control between input events. Do not let a
// held pointer or OK key activate its replacement on release.
fn sync_press(press: &mut Option<Press>, state: &mut State) {
    if press
        .as_ref()
        .is_some_and(|p| !p.held && p.target != state.focus)
    {
        *press = None;
    }
    let pressed = press.as_ref().filter(|p| !p.held).map(|p| p.target.clone());
    if state.pressed != pressed {
        state.pressed = pressed;
        state.dirty = true;
    }
}

struct Press {
    target: Target,
    start: Instant,
    held: bool,
    pointer: bool,
    pointer_gap: Option<Instant>,
}

impl Press {
    const POINTER_GAP_GRACE: Duration = Duration::from_millis(150);

    fn gap_expired(&self, now: Instant) -> bool {
        self.pointer_gap
            .is_some_and(|start| now.duration_since(start) >= Self::POINTER_GAP_GRACE)
    }

    /// Keep short cursor gaps, but never revive a cancelled drag on re-entry.
    fn pointer_motion(&mut self, hovered: Option<&Target>, now: Instant) -> bool {
        if !self.pointer {
            return true;
        }
        if self.gap_expired(now) {
            return false;
        }
        match hovered {
            Some(target) if target == &self.target => self.pointer_gap = None,
            Some(_) => return false,
            None => {
                self.pointer_gap.get_or_insert(now);
            }
        }
        true
    }

    fn hold_ready(&self, now: Instant) -> bool {
        !self.held
            && self.pointer_gap.is_none()
            && now.duration_since(self.start) >= self.hold_after()
    }

    fn release(press: &mut Option<Self>, pointer: bool) -> Option<Self> {
        if press.as_ref().is_some_and(|p| p.pointer == pointer) {
            press.take()
        } else {
            None
        }
    }

    /// Remote OK stays at 600 ms. Magic Remote wheel clicks often last longer
    /// than that, so pointer uses a higher bar before reorder/options steal the
    /// click (right-click still opens options immediately).
    fn hold_after(&self) -> Duration {
        if self.pointer {
            Duration::from_millis(1100)
        } else {
            Duration::from_millis(600)
        }
    }
}

const SCRIPT_POINTER: u32 = u32::MAX - 1;
// SDL-webOS's Back scancode is outside rust-sdl2's standard Scancode enum.
// Keycode retains the raw value: SDL_SCANCODE_TO_KEYCODE(SDL_SCANCODE_WEBOS_BACK).
const WEBOS_BACK_KEYCODE: i32 = (1 << 30) | 482;

fn is_home(key: Keycode, webos: bool) -> bool {
    webos && i32::from(key) == sdl_events::WEBOS_HOME_KEYCODE
}

fn is_back(key: Keycode, webos: bool) -> bool {
    matches!(key, Keycode::Escape | Keycode::AcBack)
        || i32::from(key) == 461
        || (webos && i32::from(key) == WEBOS_BACK_KEYCODE)
}

fn launch_app(state: &mut State, webos: bool, id: String, send: impl FnOnce(Request)) {
    if scroll_preview::is_placeholder(&id) {
        state.notify(state.preferences.language.t("scrollTestOnly"));
        return;
    }
    if state.launching {
        return;
    }
    if webos {
        state.launching = true;
        send(Request::Launch(id));
    } else {
        let title = state
            .inventory
            .apps
            .iter()
            .find(|a| a.id == id)
            .map_or(id.as_str(), |app| app.title.as_str());
        state.notify(
            state
                .preferences
                .language
                .format("desktopPreview", &[("app", title)]),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn launch_content_app(
    state: &mut State,
    webos: bool,
    app_id: String,
    params: serde_json::Value,
    send: impl FnOnce(Request),
) {
    if scroll_preview::is_placeholder(&app_id) {
        state.notify(state.preferences.language.t("scrollTestOnly"));
        return;
    }
    if state.launching {
        return;
    }
    if webos {
        state.launching = true;
        send(Request::LaunchContent { app_id, params });
    } else {
        let title = state
            .inventory
            .apps
            .iter()
            .find(|a| a.id == app_id)
            .map_or(app_id.as_str(), |app| app.title.as_str());
        state.notify(
            state
                .preferences
                .language
                .format("desktopPreview", &[("app", title)]),
        );
    }
}

fn dispatch_buttons(state: &mut State, platform: &Platform, paired: bool) {
    let session = if paired {
        &mut state.web_buttons
    } else {
        &mut state.buttons
    };
    // Desktop has no TV helper reading the remote. Leave discovery pending
    // until an SDL key or an explicit scripted button supplies the input.
    if !platform.webos && session.awaiting_preview_button() {
        return;
    }
    let Some(job) = session.take(paired) else {
        return;
    };
    // Both pickers use the same visible apps as the launcher.
    if matches!(job.request, magic_mapper_runtime::editor::Request::Apps) {
        let rule = session.model.as_ref().is_some_and(|m| {
            matches!(
                m.rows().get(m.selection()).map(|r| &r.op),
                Some(magic_mapper_runtime::editor::Op::PickApp)
            )
        });
        state.button_reply(job, Ok(state.mapper_apps(rule)));
    } else if let Err(ButtonJob::Editor(job)) = platform.send_buttons(ButtonJob::Editor(job)) {
        state.button_reply(job, Err("Mapper unavailable".into()));
    }
}

fn preview_button(state: &mut State, platform: &Platform, button: &str) -> bool {
    if platform.webos {
        return false;
    }
    let (session, paired) = if state.buttons.awaiting_preview_button() {
        (&mut state.buttons, false)
    } else if state.web_buttons.awaiting_preview_button() {
        (&mut state.web_buttons, true)
    } else {
        return false;
    };
    let (button, source) = button
        .strip_prefix("ir:")
        .map_or((button, "bluetooth"), |k| (k, "ir"));
    let reply = match button {
        "back" => Err("cancelled".into()),
        "timeout" | "remote_missing" | "ir_busy" | "unsupported" => Err(button.to_owned()),
        _ => {
            let Some(code) = magic_mapper_core::code(button) else {
                return false;
            };
            Ok(serde_json::json!({"button":button,"code":code,"source":source}))
        }
    };
    let job = session.take(paired).unwrap();
    state.button_reply(job, reply);
    dispatch_buttons(state, platform, paired);
    true
}

fn preview_key(key: Keycode) -> String {
    match key {
        Keycode::R | Keycode::F1 => "red".into(),
        Keycode::G | Keycode::F2 => "green".into(),
        Keycode::Y | Keycode::F3 => "yellow".into(),
        Keycode::B | Keycode::F4 => "blue".into(),
        Keycode::Return | Keycode::KpEnter => "ok".into(),
        key if is_back(key, false) => "back".into(),
        _ => key.name().to_ascii_lowercase(),
    }
}

struct EffectServices<'a> {
    platform: &'a Platform,
    preferences: &'a std::path::Path,
    weather: &'a weather_service::Service,
    wallpapers: &'a mut wallpapers::Service,
    webhook: &'a webhook::Service,
    updates: &'a update::Worker,
    jellyfin: &'a jellyfin::Service,
}

impl EffectServices<'_> {
    fn apply(&self, effects: impl IntoIterator<Item = Effect>, state: &mut State) -> bool {
        let mut queued = state.take_deferred_effects();
        queued.extend(effects);
        for effect in queued {
            match effect {
                Effect::Save => {
                    if let Err(error) = storage::save(self.preferences, &state.preferences) {
                        eprintln!("{error}");
                        state.notify(state.preferences.language.t("savedError"));
                    }
                }
                effect @ (Effect::Refresh | Effect::Reload) => {
                    state.reload_artwork |= effect == Effect::Reload;
                    if !state.loading {
                        state.loading = true;
                        state.dirty = true;
                        self.platform.send(Request::Refresh);
                    }
                }
                Effect::Launch(id) => {
                    launch_app(state, self.platform.webos, id, |request| {
                        self.platform.send(request)
                    });
                }
                Effect::LaunchContent { app_id, params } => {
                    launch_content_app(state, self.platform.webos, app_id, params, |request| {
                        self.platform.send(request)
                    });
                }
                Effect::FireWebhook(tile) => self.webhook.send(tile),
                Effect::UpdateDownload(release) => {
                    self.updates.request(update::Request::Download(release))
                }
                Effect::Quit => return false,
                Effect::Uninstall(id) => self.platform.send(Request::Uninstall(id)),
                Effect::DeleteWallpaper(id) => self
                    .wallpapers
                    .delete(id, state.preferences.background.clone()),
                Effect::PrepareSubtleWallpapers => self.wallpapers.prepare_subtle(),
                Effect::Weather(command) => self.weather.send(command),
                Effect::Jellyfin(command) => self.jellyfin.send(command),
                Effect::ButtonMapper(paired) => dispatch_buttons(state, self.platform, paired),
                Effect::Shortcut(button) => {
                    if self
                        .platform
                        .send_buttons(ButtonJob::Shortcut(button))
                        .is_err()
                    {
                        state.shortcut_response(Err("Mapper unavailable".into()));
                    }
                }
                Effect::TvInput(request) => self.platform.send(Request::TvInput(request)),
            }
        }
        true
    }
}

fn script(
    action: &str,
    state: &mut State,
    controls: &[state::Control],
) -> Result<Vec<Effect>, String> {
    Ok(match action {
        "home" => {
            state.open(0);
            vec![]
        }
        "apps" => {
            state.open(1);
            vec![]
        }
        "settings" => {
            state.open(2);
            vec![]
        }
        "discover" => {
            if !crate::discovery::home::discovery_allowed(crate::discovery::home::mock_enabled()) {
                return Err("Discovery review mock is disabled in this build".into());
            }
            state.set_discovery_scenario(crate::discovery::Scenario::Ready);
            state.open_discovery();
            vec![]
        }
        action if action.starts_with("discover:") => {
            if !crate::discovery::home::discovery_allowed(crate::discovery::home::mock_enabled()) {
                return Err("Discovery review mock is disabled in this build".into());
            }
            let scenario = crate::discovery::Scenario::parse(&action[9..])
                .ok_or_else(|| format!("Unknown discovery scenario: {action}"))?;
            state.set_discovery_scenario(scenario);
            state.open_discovery();
            vec![]
        }
        "up" => state.direction(Direction::Up, controls),
        "down" => state.direction(Direction::Down, controls),
        "left" => state.direction(Direction::Left, controls),
        "right" => state.direction(Direction::Right, controls),
        "enter" => state.activate(),
        "back" => state.back(),
        "menu" => {
            state.options();
            vec![]
        }
        "hold" => {
            state.hold();
            vec![]
        }
        "wait" => vec![],
        action if action.starts_with("type:") => {
            if !state.text_input_active() {
                let field = match state.subpage {
                    Some(state::Subpage::WeatherLocation) => state::TextField::Location,
                    Some(state::Subpage::Input(_)) => state::TextField::InputName,
                    Some(state::Subpage::Greeting) => state::TextField::GreetingName,
                    _ => state
                        .focused_text_field()
                        .ok_or("type: needs a text field")?,
                };
                state.open_keyboard(field);
            }
            state.text(&action[5..]);
            vec![]
        }
        "await-search" | "await-stocks" => vec![],
        "await-weather" => vec![],
        "await-upload" => vec![],
        "await-tile-editor" => vec![],
        "await-web-pairing" => vec![],
        "jellyfin-token-rejected" => state.jellyfin_token_rejected(),
        "await-jellyfin" => vec![],
        _ => return Err(format!("Unknown scripted action: {action}")),
    })
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Luma native: {error}");
        std::process::exit(1);
    }
}

fn sync_home_background(state: &mut State, renderer: &mut renderer::Renderer, now: Instant) {
    let readiness = if let Some(path) = state.home_backdrop_target_path() {
        let path = path.to_owned();
        renderer.request_cached_image(&path);
        match renderer.image_state(&path) {
            renderer::ImageState::Ready | renderer::ImageState::NonAsync => {
                state::HomeBackdropReadiness::Ready
            }
            renderer::ImageState::Pending => state::HomeBackdropReadiness::Pending,
            renderer::ImageState::Failed => state::HomeBackdropReadiness::Failed,
        }
    } else {
        state::HomeBackdropReadiness::Ready
    };
    state.sync_home_background_with(now, readiness);
}

fn compose_with_renderer(
    state: &mut State,
    assets: &view::Assets,
    renderer: &mut renderer::Renderer,
    now: OffsetDateTime,
) -> view::Scene {
    sync_home_background(state, renderer, Instant::now());
    let scene = view::scene(state, assets, now);
    if !state.pointer && state.overlay.is_none() && state.reveal_focus(&scene.controls) {
        sync_home_background(state, renderer, Instant::now());
        view::scene(state, assets, now)
    } else {
        scene
    }
}

#[cfg(test)]
fn compose(state: &mut State, assets: &view::Assets, now: OffsetDateTime) -> view::Scene {
    state.sync_home_background_at(Instant::now());
    let scene = view::scene(state, assets, now);
    if !state.pointer && state.overlay.is_none() && state.reveal_focus(&scene.controls) {
        state.sync_home_background_at(Instant::now());
        view::scene(state, assets, now)
    } else {
        scene
    }
}

/// Every background Settings offers, with the thumbnail the companion page shows for it.
fn web_backgrounds(state: &State, assets: &view::Assets) -> Vec<web_settings::Background> {
    (0..state.background_count())
        .filter_map(|index| state.background_id(index))
        .map(|id| {
            let custom = state.wallpapers.iter().find(|item| item.id == id);
            web_settings::Background {
                id: id.to_owned(),
                name: model::BACKGROUNDS
                    .iter()
                    .find(|(known, _)| *known == id)
                    .map_or_else(String::new, |(_, name)| (*name).to_owned()),
                thumbnail: custom.map_or_else(
                    || assets.root.join(format!("thumbnails/{id}.jpg")),
                    |item| item.thumbnail().into(),
                ),
            }
        })
        .collect()
}

/// Every app and shortcut in the order the companion page lists them and sheets draw them.
fn library_apps(state: &State) -> Vec<&model::App> {
    let mut apps: Vec<_> = state.inventory.apps.iter().collect();
    apps.sort_by_cached_key(|app| state.preferences.app_sort_key(app));
    apps
}

fn web_library(state: &State) -> web_settings::Library {
    web_settings::Library {
        apps: library_apps(state)
            .into_iter()
            .map(|app| web_settings::LibraryApp {
                id: app.id.clone(),
                title: app.title.clone(),
            })
            .collect(),
        favorites: state.preferences.favorites(&state.inventory.apps),
        hidden: state.preferences.hidden.clone(),
    }
}

fn web_inputs(state: &State) -> Vec<web_settings::WebInput> {
    let preferences = &state.preferences;
    state
        .inventory
        .inputs
        .iter()
        .map(|input| web_settings::WebInput {
            id: input.id.clone(),
            port: input.port.clone(),
            name: preferences.input_name(input).unwrap_or_default().to_owned(),
            mode: preferences
                .input_modes
                .get(&input.id)
                .copied()
                .unwrap_or_default(),
            icon: preferences
                .input_icon(&input.id)
                .unwrap_or_default()
                .to_owned(),
            auto_icon: view::input_icon(input, preferences.input_name(input)).to_owned(),
        })
        .collect()
}

/// Jellyfin Content status for the paired page; preferences hold no tokens, account IDs or cache.
fn web_content(state: &State) -> web_settings::Content {
    web_content_with(state, crate::discovery::home::mock_enabled())
}

fn web_content_with(state: &State, mock: bool) -> web_settings::Content {
    let status = match state.jellyfin_status_with(mock) {
        state::JellyfinStatus::Connected => web_settings::ContentStatus::Connected,
        state::JellyfinStatus::NotConnected => web_settings::ContentStatus::NotConnected,
        state::JellyfinStatus::SessionExpired => web_settings::ContentStatus::SessionExpired,
    };
    web_settings::Content {
        status,
        server_name: state.jellyfin_server_name(),
        account_name: state.jellyfin_account_name_with(mock),
        playback_app: state.preferences.jellyfin_playback_app.clone(),
        playback_missing: state.jellyfin_playback_missing_with(mock),
        playback_apps: state
            .jellyfin_playback_apps_with(mock)
            .into_iter()
            .map(|app| web_settings::ContentApp {
                id: app.app_id.to_owned(),
                name: app.app_name.to_owned(),
                handoff: app.handoff,
            })
            .collect(),
        home_rows: state.preferences.jellyfin_home_rows,
    }
}

/// One sheet of app tiles for the companion page, drawn only when its tiles changed.
fn app_sheet(
    state: &State,
    assets: &view::Assets,
    renderer: &mut renderer::Renderer,
    page: usize,
    known: Option<u64>,
) -> Result<web_access::Frame, String> {
    let apps = library_apps(state);
    // Page 0 exists even without apps; any other page needs at least one app on it.
    let first = page
        .checked_mul(view::SHEET_TILES)
        .filter(|&first| page == 0 || first < apps.len())
        .ok_or_else(|| "Not found".to_owned())?;
    let apps: Vec<_> = apps
        .into_iter()
        .skip(first)
        .take(view::SHEET_TILES)
        .collect();
    let scene = view::app_sheet(state, assets, &apps);
    let key = renderer::fingerprint(&scene.draw);
    if known == Some(key) {
        return Ok(web_access::Frame {
            key,
            on_screen: true,
            image: None,
        });
    }
    let image = renderer.capture_rgba(&scene.draw, Size::HD)?;
    Ok(web_access::Frame {
        key,
        on_screen: true,
        image: Some(image),
    })
}

/// What Luma shows right now, as the companion page's live picture. While another app is in
/// front Luma's own Home stands in: other apps' pictures are never captured.
fn live_preview(
    state: &mut State,
    assets: &view::Assets,
    renderer: &mut renderer::Renderer,
    now: OffsetDateTime,
    known: Option<u64>,
    on_screen: bool,
) -> Result<web_access::Frame, String> {
    // Never draw pairing codes, per-device details or webhook URLs into a browser frame.
    if state.web_private() {
        return Err("Private TV screen".into());
    }
    let scene = if on_screen {
        view::scene(state, assets, now)
    } else {
        let page = std::mem::replace(&mut state.page, state::Page::Home);
        let focus = std::mem::replace(&mut state.focus, state::Target::Nav(0));
        let overlay = state.overlay.take();
        let subpage = state.subpage.take();
        let notice = state.notice.take();
        let panel = state.panel_started.take();
        let previous = state.previous_background.take();
        let hover = state.hover.take();
        let scroll = std::mem::take(&mut state.scroll);
        let scene = view::scene(state, assets, now);
        state.page = page;
        state.focus = focus;
        state.overlay = overlay;
        state.subpage = subpage;
        state.notice = notice;
        state.panel_started = panel;
        state.previous_background = previous;
        state.hover = hover;
        state.scroll = scroll;
        scene
    };
    preview_frame(&scene.draw, renderer, known, on_screen)
}

fn preview_frame(
    draw: &[renderer::Draw],
    renderer: &mut renderer::Renderer,
    known: Option<u64>,
    on_screen: bool,
) -> Result<web_access::Frame, String> {
    // The same scene behind another app is a different picture for the page.
    let key = renderer::fingerprint(draw) ^ u64::from(on_screen);
    if known == Some(key) {
        return Ok(web_access::Frame {
            key,
            on_screen,
            image: None,
        });
    }
    let image = renderer.capture_rgba(draw, Size::new(1024, 576))?;
    Ok(web_access::Frame {
        key,
        on_screen,
        image: Some(image),
    })
}

fn wallpaper_upload_active(state: &State, webos: bool, focused: bool, visible: bool) -> bool {
    // Desktop users need to switch to a browser without invalidating the upload URL.
    visible && (!webos || focused) && matches!(state.overlay, Some(Overlay::WallpaperUpload))
}

fn input_refresh_active(state: &State, webos: bool, focused: bool, visible: bool) -> bool {
    webos
        && focused
        && visible
        && !state.loading
        && (state.overlay.is_none() || matches!(state.overlay, Some(Overlay::Inputs)))
        && state.moving.is_none()
        && state.pressed.is_none()
}

/// Whether an already-completed input snapshot can be merged into `State`.
/// Hidden or unfocused preload applies snapshots immediately so paired devices
/// can see and launch TV inputs, while active interactions still defer updates.
fn input_snapshot_ready(state: &State, focused: bool, visible: bool, initial: bool) -> bool {
    !state.loading
        && state.moving.is_none()
        && state.pressed.is_none()
        && (!focused
            || !visible
            // The startup guide has no input targets and can outlast companion polling.
            || (initial && state.showing_whats_new())
            || state.overlay.is_none()
            || matches!(state.overlay, Some(Overlay::Inputs)))
}

fn home_on_focus(state: &State, webos: bool, was_focused: bool) -> bool {
    webos
        && !was_focused
        && !state.loading
        && state.page != state::Page::Settings
        && state.overlay.is_none()
        && state.moving.is_none()
}

#[derive(Default)]
struct TvClockRefresh {
    automatic: bool,
    hide_until: Option<Instant>,
    revealed: bool,
}

impl TvClockRefresh {
    /// Request the format on entry to Auto and on foreground return. Never blank a
    /// clock that has already been shown, even if a later service call is slow.
    fn request(&mut self, automatic: bool, foreground: bool, now: Instant) -> bool {
        let request = automatic && (!self.automatic || foreground);
        self.automatic = automatic;
        if !automatic {
            self.completed();
        } else if request && !self.revealed && self.hide_until.is_none() {
            self.hide_until = Some(now + Duration::from_secs(2));
        }
        request
    }

    fn completed(&mut self) {
        self.hide_until = None;
        self.revealed = true;
    }

    fn pending(&mut self, now: Instant) -> bool {
        if self.hide_until.is_some_and(|deadline| now >= deadline) {
            self.completed();
        }
        self.hide_until.is_some()
    }
}

fn pointer_motion_active(state: &State, xrel: i32, yrel: i32) -> bool {
    state.pointer || xrel != 0 || yrel != 0
}

#[derive(Default)]
struct PointerMotion {
    position: Option<(i32, i32)>,
    suppress_until: Option<Instant>,
}

impl PointerMotion {
    fn reset(&mut self) {
        self.reset_at(Instant::now());
    }

    fn reset_at(&mut self, now: Instant) {
        self.position = None;
        self.suppress_until = Some(now + Duration::from_millis(750));
    }

    fn accept(&mut self, state: &State, x: i32, y: i32, xrel: i32, yrel: i32) -> bool {
        self.accept_at(state, (x, y), (xrel, yrel), Instant::now())
    }

    fn accept_at(
        &mut self,
        state: &State,
        position: (i32, i32),
        relative: (i32, i32),
        now: Instant,
    ) -> bool {
        let previous = self.position.replace(position);
        // An active Magic Pointer can keep moving across the foreground handoff.
        // Track its position during the grace period without stealing Home focus.
        if self.suppress_until.is_some_and(|until| now < until) {
            return false;
        }
        // webOS may report the restored cursor position with a nonzero delta.
        // Establish a fresh baseline before allowing hover to replace remote focus.
        previous.is_some_and(|previous| previous != position)
            && pointer_motion_active(state, relative.0, relative.1)
    }
}

fn animation_wait(vsync: bool, elapsed: Duration) -> u32 {
    if vsync {
        0
    } else {
        Duration::from_millis(16)
            .saturating_sub(elapsed)
            .as_millis() as u32
    }
}

fn weather_tick(
    state: &mut State,
    service: &weather_service::Service,
    extra: &mut Vec<Option<weather_service::Service>>,
    visible: bool,
) {
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let (command, changed) = state.weather.sync(
        &state.preferences,
        visible && state.page == state::Page::Home,
        now,
    );
    state.dirty |= changed;
    service.generations(state.weather.generations());
    if let Some(command) = command {
        service.send(command);
    }
    while let Ok(response) = service.receiver.try_recv() {
        match response {
            weather_service::Response::Search { id, result } => {
                state.dirty |= state.weather.accept_search(id, result)
            }
            weather_service::Response::Forecast { id, key, result } => {
                let (changed, command) = state.weather.accept_response(id, &key, result, now);
                state.dirty |= changed;
                if let Some(command) = command {
                    service.send(command);
                }
            }
        }
    }
    for (index, config) in state.preferences.extra_weather.iter().enumerate() {
        let subscribed;
        let config = if !config.enabled
            && widgets::subscribed(
                &state.preferences,
                model::HomeWidget::ExtraWeather(index as u8),
            ) {
            subscribed = model::WeatherWidgetSettings {
                enabled: true,
                ..config.clone()
            };
            &subscribed
        } else {
            config
        };
        if index == extra.len() {
            extra.push(None);
        }
        if extra[index].is_none()
            && config.enabled
            && config.location.is_some()
            && visible
            && state.page == state::Page::Home
        {
            let instance = service.instance(index);
            state.extra_weather[index].cache = instance.cached();
            extra[index] = Some(instance);
        }
        let Some(service) = &extra[index] else {
            continue;
        };
        let weather = &mut state.extra_weather[index];
        weather.set_extended(widgets::extended(
            &state.preferences,
            model::HomeWidget::ExtraWeather(index as u8),
        ));
        let (command, changed) =
            weather.sync_widget(config, visible && state.page == state::Page::Home, now);
        state.dirty |= changed;
        service.generations(weather.generations());
        if let Some(command) = command {
            service.send(command);
        }
        while let Ok(response) = service.receiver.try_recv() {
            if let weather_service::Response::Forecast { id, key, result } = response {
                let (changed, command) = weather.accept_response(id, &key, result, now);
                state.dirty |= changed;
                if let Some(command) = command {
                    service.send(command);
                }
            }
        }
    }
}

fn scripted_click(
    sdl: &sdl2::Sdl,
    window: &sdl2::video::Window,
    position: &str,
) -> Result<(), String> {
    let coordinates: Vec<f32> = position
        .split(':')
        .map(|value| value.parse::<f32>().map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    let [x, y] = coordinates.as_slice() else {
        return Err("click: expects logical x:y coordinates".into());
    };
    if !x.is_finite() || !y.is_finite() {
        return Err("Pointer coordinates must be finite".into());
    }
    let (w, h) = window.size();
    let scale = (w as f32 / 1920.).min(h as f32 / 1080.);
    let x = (x * scale + (w as f32 - 1920. * scale) / 2.).round() as i32;
    let y = (y * scale + (h as f32 - 1080. * scale) / 2.).round() as i32;
    let events = sdl.event()?;
    for event in [
        Event::MouseButtonDown {
            timestamp: 0,
            window_id: window.id(),
            which: SCRIPT_POINTER,
            mouse_btn: MouseButton::Left,
            clicks: 1,
            x,
            y,
        },
        Event::MouseButtonUp {
            timestamp: 0,
            window_id: window.id(),
            which: SCRIPT_POINTER,
            mouse_btn: MouseButton::Left,
            clicks: 1,
            x,
            y,
        },
    ] {
        events.push_event(event)?;
    }
    Ok(())
}

/// sam discards a system app's output. As Home, keep it in a small log.
#[cfg(all(feature = "webos", unix))]
fn log_home_output() {
    use std::os::unix::io::IntoRawFd;
    if let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open("/tmp/luma-home.log")
    {
        unsafe { libc::dup2(file.into_raw_fd(), 2) };
    }
    unsafe { sdl2::sys::SDL_LogSetAllPriority(sdl2::sys::SDL_LogPriority::SDL_LOG_PRIORITY_INFO) };
}

fn next_prewarm(
    prewarm: &mut Vec<state::Page>,
    state: &state::State,
    idle: bool,
) -> Option<state::Page> {
    if !idle || state.dirty {
        return None;
    }
    prewarm.pop()
}

#[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
fn lifecycle_sender(
    sender: sdl2::event::EventSender,
    event_type: u32,
) -> impl Fn(platform::Lifecycle) {
    move |lifecycle| {
        let code = match lifecycle {
            platform::Lifecycle::Relaunch => 1,
            platform::Lifecycle::Close => 2,
            platform::Lifecycle::Switcher(switcher::Destination::Switcher) => 3,
            platform::Lifecycle::Switcher(switcher::Destination::Quick) => 4,
            platform::Lifecycle::Switcher(switcher::Destination::Advanced) => 5,
        };
        let _ = sender.push_event(Event::User {
            timestamp: 0,
            window_id: 0,
            type_: event_type,
            code,
            data1: std::ptr::null_mut(),
            data2: std::ptr::null_mut(),
        });
    }
}

fn configure_gl(attributes: &sdl2::video::gl_attr::GLAttr<'_>, gles: bool) {
    if gles {
        attributes.set_context_profile(GLProfile::GLES);
        attributes.set_context_version(2, 0);
    } else {
        attributes.set_context_profile(GLProfile::Core);
        attributes.set_context_version(3, 2);
    }
    attributes.set_double_buffer(true);
    attributes.set_alpha_size(8);
    attributes.set_depth_size(0);
    attributes.set_stencil_size(0);
}

fn run() -> Result<(), String> {
    let startup = Instant::now();
    // In place of LG's Home, before parsing, so option errors are kept too.
    #[cfg(all(feature = "webos", unix))]
    if platform::runs_as_lg_home() {
        log_home_output();
    }
    let mut options = Options::parse()?;
    // A staged Home manifest (webOS 10/11) is only recognised from its launch parameters.
    #[cfg(all(feature = "webos", unix))]
    if options.webos_home && !platform::runs_as_lg_home() {
        log_home_output();
    }
    let webos = cfg!(feature = "webos");
    // Exercise the shipping shader profile on a desktop without enabling TV services.
    let gles = webos || std::env::var("LUMA_GLES").as_deref() == Ok("1");
    let mut startup_stages = std::collections::BTreeMap::new();
    let mut startup_stage = |stage: &str| {
        startup_stages.insert(stage.to_owned(), startup.elapsed().as_secs_f64() * 1000.);
        if webos {
            eprintln!(
                "Luma startup: {stage} after {} ms",
                startup.elapsed().as_millis()
            );
        }
    };
    if !webos && std::path::Path::new("/etc/starfish-release").exists() {
        return Err("This desktop build cannot run on a TV. Build with --features webos.".into());
    }
    if webos {
        // Explicit overlays need their own surface even when Home owns the launcher.
        if !options.webos_home && options.switcher.is_none() && platform::redirect_to_home()? {
            return Ok(());
        }
        let surface_id = if options.webos_home {
            platform::home_id()
        } else {
            platform::APP_ID
        };
        // SDL-webOS reads APPID for its shell surface and getenv (not a hint)
        // for WMCLASS. Set these before video init and before starting workers.
        // SAFETY: startup is still single-threaded here.
        unsafe {
            std::env::set_var("APPID", surface_id);
            std::env::set_var("SDL_VIDEO_WAYLAND_WMCLASS", surface_id);
        }
        eprintln!("Luma webOS surface: {surface_id}");
        sdl2::hint::set("SDL_WEBOS_ACCESS_POLICY_KEYS_BACK", "true");
        // Magic Remotes send the separate Exit key for a long Back press.
        // Claim it before video init so the compositor does not close Luma.
        sdl2::hint::set("SDL_WEBOS_ACCESS_POLICY_KEYS_EXIT", "true");
        // While Luma is foreground, Home returns to its Home tab, including normal tile
        // and Home Chooser launches. This surface policy is not a global Home-key filter.
        sdl2::hint::set("SDL_WEBOS_ACCESS_POLICY_KEYS_HOME", "true");
        // SDL-webOS answers tvpower's screen saver requests with `ack: !suspend_screensaver`, and
        // SDL suspends the screen saver unless this hint allows it: LG's screen saver never
        // started while Luma was in front. A launcher has no video to protect.
        sdl2::hint::set("SDL_VIDEO_ALLOW_SCREENSAVER", "1");
        // Luma owns lifecycle v2 below, both under its own identity and in place of LG Home.
        // Disable SDL's competing app-named connection before video initialization. A staged
        // LG Home keeps its existing SDL/root registration behavior.
        if platform::direct_lifecycle_id(options.webos_home, platform::runs_as_lg_home()).is_some()
        {
            sdl2::hint::set("SDL_WEBOS_REGISTER_APP", "0");
        }
    }
    // Resolve the local offset before artwork, HTTP or platform workers start.
    let local_offset = OffsetDateTime::now_local()
        .map(|now| now.offset())
        .unwrap_or(time::UtcOffset::UTC);
    let sdl = sdl2::init()?;
    let mut events = sdl.event_pump()?;
    // Home Chooser's webOS 6–9 gate waits only three seconds for SAM to launch us
    // when the last app closes. SDL_Init loads libhelpers. Register as soon as the
    // event queue is live, before loading assets, starting widgets or creating GL.
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    let ordinary_event = if webos && !options.webos_home {
        let subsystem = sdl.event()?;
        // SAFETY: registers one SDL user event type before any are pushed.
        let event_type = unsafe { subsystem.register_event()? };
        let push = lifecycle_sender(subsystem.event_sender(), event_type);
        match helper_lifecycle::subscribe(move |message| {
            eprintln!("Luma lifecycle (shared libhelpers): {message}");
            if let Some(lifecycle) = platform::Lifecycle::from_reply(&message) {
                push(lifecycle);
            }
        }) {
            Ok(()) => {
                startup_stage("registerApp submitted");
                eprintln!("Luma lifecycle: registerApp submitted on SDL/libhelpers connection");
                Some(event_type)
            }
            Err(error) => {
                eprintln!("Luma lifecycle: {error}; continuing without registration");
                None
            }
        }
    } else {
        None
    };
    let root = match options.assets.clone() {
        Some(root) => root,
        None if webos => platform::install_dir()?.join("assets"),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".build/assets"),
    };
    let default_preferences = options
        .preferences
        .clone()
        .map(Ok)
        .unwrap_or_else(|| storage::default_path(webos))?;
    let preferences_path = if options.test_extra_apps > 0 && options.preferences.is_none() {
        default_preferences.with_file_name("scroll-preview-preferences.json")
    } else {
        default_preferences.clone()
    };
    // Start the preview with the user's current choices, but keep test favorites
    // and hidden placeholders out of their normal preferences file.
    let mut initial_preferences = if options.test_extra_apps > 0
        && options.preferences.is_none()
        && !preferences_path.exists()
    {
        storage::load(&default_preferences)?
    } else {
        storage::load(&preferences_path)?
    };
    let destination = if webos {
        options.switcher
    } else {
        match std::env::var("LUMA_SWITCHER").as_deref() {
            Ok("1") => Some(switcher::Destination::Switcher),
            Ok("quick") => Some(switcher::Destination::Quick),
            Ok("advanced") => Some(switcher::Destination::Advanced),
            _ => None,
        }
    };
    if let Some(destination) = destination {
        #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
        let lifecycle = ordinary_event;
        #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
        let lifecycle = None;
        let mut settings = switcher::Settings::from(&initial_preferences);
        let session = switcher::Session {
            destination,
            prefs: &initial_preferences,
            settings: &mut settings,
            tv_hour_24: None,
            local_offset,
            fixed_time: options.time,
            lifecycle,
            remote: None,
            deferred: &mut VecDeque::new(),
        };
        let exit = switcher::cold(&sdl, &mut events, &root, session)?;
        if settings.apply(&mut initial_preferences) {
            storage::save(&preferences_path, &initial_preferences)?;
        }
        if exit != switcher::Exit::Launcher {
            return Ok(());
        }
        if webos && platform::redirect_to_home()? {
            return Ok(());
        }
    }
    let assets = view::Assets::load(root, webos)?;
    startup_stage("asset metadata");
    let public_update_checks = update::public_checks_enabled(
        !options.script.is_empty(),
        options.test_update_version.is_some(),
    );
    if webos && let Some(directory) = preferences_path.parent() {
        app_artwork::set_disk_cache(directory.join("icon-cache"));
        renderer::set_program_cache(directory.join("shader-cache"));
        preload::set_image_cache(directory.join("image-cache"));
    }
    let mut state = State::new(initial_preferences);
    if webos && options.jellyfin_test_server.is_some() {
        return Err("Jellyfin test servers are only available in desktop builds".into());
    }
    let jellyfin_client =
        jellyfin::Client::new(&preferences_path, options.jellyfin_test_server.as_deref())
            .map_err(|error| format!("Luma Jellyfin client: {error}"))?;
    let jellyfin_service = if options.jellyfin_test_server.is_some() {
        jellyfin::Service::with_config(
            jellyfin_client,
            &preferences_path,
            jellyfin::ServiceConfig {
                quick_connect_poll_initial: Duration::from_millis(25),
                quick_connect_poll_backoff: Duration::from_millis(100),
                quick_connect_max_duration: Duration::from_secs(30),
            },
        )
    } else {
        jellyfin::Service::new(jellyfin_client, &preferences_path)
    };
    // Switcher-only launches already returned above. A preloaded Home must wait
    // for its first visible launch, respecting any changes made during preload.
    let check_guide = (webos || options.test_whats_new) && options.test_extra_apps == 0;
    let mut guide_pending = check_guide && options.start_hidden();
    if check_guide && !options.start_hidden() && state.whats_new_due() {
        state.show_whats_new(0);
    }
    let keyboard_devices = keyboard_devices::Devices::new(webos);
    if let Some(version) = &options.test_update_version {
        eprintln!(
            "Luma update preview: simulated version {version}; public release check disabled"
        );
        state.available_update = (version != env!("CARGO_PKG_VERSION")).then(|| version.clone());
        state.update_status = update::Status::Checked;
    } else if public_update_checks {
        state.update_status = update::Status::Checking;
    }
    // Scripted desktop captures must never open a server on the real LAN.
    let mut wallpaper_service =
        wallpapers::Service::new(&preferences_path, !webos && !options.script.is_empty())?;
    if state.preferences.subtle_photo_gradient {
        // Uploads from an older version; the worker handles this after its first catalog.
        wallpaper_service.prepare_subtle();
    }
    let mut tile_editor_service = tile_editor::Service::new(!webos && !options.script.is_empty())?;
    if webos && options.market_test_server.is_some() {
        return Err("Market test servers are only available in desktop builds".into());
    }
    let market_service = markets::Service::new(
        options.market_test_server.as_deref(),
        options.script.is_empty()
            && options.time.is_none()
            && options.frames.is_none()
            && options.screenshot.is_none(),
    )?;
    let mut web_access_service = web_access::Service::new(
        preferences_path.with_file_name("web-devices.json"),
        (webos && options.preferences.is_none()).then_some(preferences_path.as_path()),
        !webos && !options.script.is_empty(),
        weather_service::Client::new(options.weather_test_server.as_deref())?,
        market_service.search.clone(),
    )?;
    state.web_devices = web_access_service.devices();
    // Only the TV has the remote-app interface; desktop previews report it unavailable.
    let mut tv_remote_service = tv_remote::Service::new(&preferences_path, webos);
    if options.test_extra_apps > 0 {
        eprintln!(
            "Luma scroll preview: explicit {}-app expansion; preferences {}",
            options.test_extra_apps,
            preferences_path.display()
        );
    }
    if webos && options.weather_test_server.is_some() {
        return Err("Weather test servers are only available in desktop builds".into());
    }
    let weather_cache = weather_service::cache_path(&preferences_path);
    state.weather.cache = weather_service::load_cache(&weather_cache);
    let initial_time = options
        .time
        .unwrap_or_else(|| OffsetDateTime::now_utc().to_offset(local_offset));
    for widget in state.preferences.widgets() {
        if model::HomeWidget::ALL.contains(&widget.kind()) && state.preferences.has_widget(widget) {
            state.builtin_cards.rows(&state, widget, initial_time, None);
        }
    }
    let mut extra_weather_services = Vec::new();
    let weather_service = weather_service::Service::new(
        weather_service::Client::new(options.weather_test_server.as_deref())?,
        weather_cache,
    );
    let updates = update::Worker::new(
        webos && public_update_checks,
        update::reported_path(&preferences_path),
    );
    let platform = Platform::new(webos);
    let redraw_policy = egl_damage::policy(
        webos,
        state.preferences.partial_redraw,
        std::env::var("LUMA_PARTIAL").ok().as_deref(),
    );
    // Let SDL start with full frames while the worker checks the TV outside the jail.
    let mut release_probe = redraw_policy.is_none().then(|| {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(platform::webos_major());
        });
        receive
    });
    let webhook_service = webhook::Service::new();
    let update_service = update::Service::new(public_update_checks);
    let services = EffectServices {
        platform: &platform,
        preferences: &preferences_path,
        weather: &weather_service,
        wallpapers: &mut wallpaper_service,
        webhook: &webhook_service,
        updates: &updates,
        jellyfin: &jellyfin_service,
    };
    if check_guide && !preferences_path.exists() {
        // Remember a clean install even if the owner never changes a setting.
        services.apply([Effect::Save], &mut state);
    }
    let mut initial_effects = vec![Effect::Refresh];
    initial_effects.extend(state.jellyfin_startup_restore());
    services.apply(initial_effects, &mut state);
    let mut tv_clock_refresh = TvClockRefresh::default();
    if tv_clock_refresh.request(
        webos && state.preferences.clock_hour_24.is_none(),
        false,
        Instant::now(),
    ) {
        state.set_tv_clock_pending(true);
        platform.refresh_clock();
    }
    startup_stage("preferences and workers");

    // The first scene's images need no GL context: decode them on other cores while video,
    // the window and the shaders start, instead of serially before the first frame.
    {
        let now = options
            .time
            .unwrap_or_else(|| OffsetDateTime::now_utc().to_offset(local_offset));
        state.builtin_cards.poll();
        let scene = view::scene(&state, &assets, now);
        let has_glass = scene
            .draw
            .iter()
            .any(|draw| matches!(draw, renderer::Draw::Glass(..)));
        let mut paths = Vec::new();
        for draw in &scene.draw {
            if let renderer::Draw::Image(path, rect, ..)
            | renderer::Draw::TintedImage(path, rect, ..) = draw
                && !path.ends_with(".lvec")
            {
                paths.push((path.clone(), preload::Kind::Image));
                let full_screen = rect.x <= 0.
                    && rect.y <= 0.
                    && rect.x + rect.w >= 1920.
                    && rect.y + rect.h >= 1080.;
                if has_glass && full_screen {
                    let sidecar = glass_backdrop::sidecar_path(std::path::Path::new(path));
                    paths.push((
                        sidecar.to_string_lossy().into_owned(),
                        preload::Kind::GlassAtlas,
                    ));
                }
            }
        }
        preload::start(paths, 3);
    }
    // Controller initialization must not prevent remote-only use on older TVs.
    let mut gamepads = gamepad::Gamepads::new(&sdl)
        .map_err(|error| eprintln!("Luma controllers unavailable: {error}"))
        .ok();
    let mut feedback = feedback::Feedback::default();
    let drivers: Vec<_> = sdl2::video::drivers().collect();
    if webos && !drivers.contains(&"wayland") {
        return Err(format!(
            "SDL has no Wayland backend (drivers: {}). Rebuild the package with the SDL-webOS runtime.",
            drivers.join(", ")
        ));
    }
    let video = sdl.video().map_err(|error| {
        format!(
            "SDL video initialization: {error}; drivers: {}; XDG_RUNTIME_DIR={:?}; WAYLAND_DISPLAY={:?}",
            drivers.join(", "),
            std::env::var_os("XDG_RUNTIME_DIR"),
            std::env::var_os("WAYLAND_DISPLAY"),
        )
    })?;
    eprintln!("Luma SDL video driver: {}", video.current_video_driver());
    startup_stage("SDL video");
    let attributes = video.gl_attr();
    configure_gl(&attributes, gles);
    let requested = if webos {
        Size::HD
    } else {
        Size::new(1280, 720)
    };
    let start_hidden = options.start_hidden();
    if let Some(mode) = &options.preload {
        eprintln!("Luma launch: preload={mode}; starting hidden until Home is launched");
    }
    let create_window = || {
        let mut builder = video.window("Luma", requested.width, requested.height);
        builder.opengl().allow_highdpi().position_centered();
        if start_hidden {
            builder.hidden();
        }
        if options.fullscreen || webos {
            builder.fullscreen_desktop();
        } else {
            builder.resizable();
        }
        let window = builder.build().map_err(|e| e.to_string())?;
        let context = window.gl_create_context()?;
        Ok::<_, String>((window, context))
    };
    let mut opened = None;
    let mut failures = Vec::new();
    // MSAA is the default on TV and desktop. The System setting is applied only at launch.
    let text_config = text_rendering::Configuration::new(
        state.preferences.text_rendering,
        std::env::var("LUMA_MSAA").ok().as_deref(),
        std::env::var("LUMA_EMBOLDEN").ok().as_deref(),
    );
    eprintln!(
        "Luma text rendering: {:?}, embolden {} px",
        text_config.mode, text_config.embolden
    );
    for &samples in text_config.sample_counts {
        attributes.set_multisample_buffers(u8::from(samples > 0));
        attributes.set_multisample_samples(samples);
        match create_window() {
            Ok(window) => {
                opened = Some(window);
                break;
            }
            Err(error) => failures.push(format!("{samples}x MSAA: {error}")),
        }
    }
    let (window, _context) = opened.ok_or_else(|| failures.join("; "))?;
    gl::load_with(|name| video.gl_get_proc_address(name) as *const _);
    if !webos {
        unsafe { gl::Enable(gl::MULTISAMPLE) };
    }
    let mut samples = 0;
    unsafe { gl::GetIntegerv(gl::SAMPLES, &mut samples) };
    eprintln!("Luma GL multisampling: {samples} samples");
    startup_stage("window and GL context");
    let vsync = match video.gl_set_swap_interval(1) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("VSync: {error}");
            false
        }
    };
    let mut renderer = renderer::Renderer::new(&assets.root, gles, text_config.embolden)?;
    startup_stage("renderer");
    let mut partial = redraw_policy.and_then(egl_damage::PartialUpdate::configure);
    let mut damage_tracker = damage::Tracker::default();
    // Hidden pages are demand-loaded. Only the explicit diagnostic script action
    // queues preparation: doing it automatically blocks SDL input/lifecycle events.
    let mut prewarm: Vec<state::Page> = Vec::new();
    let profile_finish = std::env::var("LUMA_PROFILE_FINISH").as_deref() == Ok("1");
    let verify_damage = std::env::var("LUMA_DAMAGE_VERIFY").as_deref() == Ok("1");
    // Partial frames: verified, mismatched, worst pixels, largest difference; full frames alike.
    let mut damage_report = (0usize, 0usize, 0usize, 0u8);
    let mut full_report = (0usize, 0usize, 0usize, 0u8);
    let mut redrawn_total = 0.;
    let mut profile = diagnostics::Profile::default();
    let mut presented = 0usize;
    // What the Apps page and the Settings sections first draw: images decoded in the
    // background once Home is ready, then images, logos and text prepared one small piece
    // per idle pass while nothing animates, so their first opening is smooth.
    let mut drawer_artwork_due = false;
    let mut drawer_artwork: Option<std::sync::mpsc::Receiver<(String, Option<image::RgbaImage>)>> =
        None;
    let mut drawer_vectors: Vec<String> = Vec::new();
    let mut decoded_icons = VecDeque::new();
    let mut idle_text: VecDeque<renderer::Draw> = VecDeque::new();
    // When the app inventory last arrived: a Home relaunch already refreshes it, so the
    // window events that follow (Restored, FocusGained) need not ask again right away.
    let mut inventory_at: Option<Instant> = None;
    let mut first_frame_stats = None;
    let mut first_ready_frame_stats = None;
    let mut startup_inventory_reported = false;
    let mut startup_inputs_reported = false;
    let mut inputs_applied = false;
    let mut captured = None;
    let mut last_drawable = None;
    // App lifecycle: sam sends "relaunch" (bring the running Luma to the front) instead of
    // killing and restarting it, and "close" when it wants Luma to exit. `end_registration`
    // drops a staged Home's registration (webOS 10/11) if a relaunch did not reach the front.
    type EndRegistration = Box<dyn Fn()>;
    #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
    let (lifecycle_event, end_registration): (Option<u32>, Option<EndRegistration>) = (None, None);
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    let (lifecycle_event, end_registration): (Option<u32>, Option<EndRegistration>) = if webos
        && options.webos_home
    {
        let subsystem = sdl.event()?;
        // SAFETY: registers one SDL user event type before any are pushed.
        let event_type = unsafe { subsystem.register_event()? };
        // SAFETY: geteuid has no preconditions.
        let as_root = unsafe { libc::geteuid() } == 0;
        if let Some(app_id) =
            platform::direct_lifecycle_id(options.webos_home, platform::runs_as_lg_home())
        {
            // In place of LG's Home executable (webOS 5/6), its path-bound role allows
            // the LG Home identity on Luma's own lifecycle-v2 connection.
            let push = lifecycle_sender(subsystem.event_sender(), event_type);
            luna::subscribe(
                Some(app_id),
                "luna://com.webos.applicationManager/registerApp",
                &serde_json::json!({"id": app_id}),
                // sam answers "registered" at once; without it sam would end Home later.
                Duration::from_secs(10),
                move |message| {
                    eprintln!("Luma lifecycle: {message}");
                    let refused = message
                        .get("returnValue")
                        .and_then(serde_json::Value::as_bool)
                        == Some(false);
                    match platform::Lifecycle::from_reply(&message) {
                        Some(lifecycle) => push(lifecycle),
                        // Registration lost (e.g. sam restarted): quit, so sam starts Home
                        // afresh.
                        None if refused => push(platform::Lifecycle::Close),
                        None => {}
                    }
                },
            )?;
            (Some(event_type), None)
        } else if !as_root {
            (None, None)
        } else if platform::home_lifecycle_disabled(
            std::path::Path::new(platform::HOME_LIFECYCLE_OFF),
            env!("CARGO_PKG_VERSION"),
        ) {
            eprintln!(
                "Luma lifecycle: {} keeps fallback active for this version; Home stays unregistered",
                platform::HOME_LIFECYCLE_OFF
            );
            (None, None)
        } else {
            // A staged Home manifest (webOS 10/11) runs Luma's own executable as root under
            // LG's app-ID based Home role, which Luma's connection cannot claim. Hold the
            // registration as that app through `luna-send -a`; sam then expects lifecycle v1.
            // This does not wait for sam: until it answers, Home is simply unregistered.
            let push = lifecycle_sender(subsystem.event_sender(), event_type);
            let close = lifecycle_sender(subsystem.event_sender(), event_type);
            match luna::subscribe_as_app(
                platform::home_id(),
                "luna://com.webos.applicationManager/registerNativeApp",
                &serde_json::json!({}),
                Duration::from_secs(10),
                move |message| {
                    eprintln!("Luma lifecycle: {message}");
                    if let Some(lifecycle) = platform::Lifecycle::from_reply(&message) {
                        push(lifecycle);
                    }
                },
                // A registration sam had accepted is gone: quit, so sam starts Home afresh.
                // Never accepted: stay, unregistered, as before.
                move |registered| {
                    if registered {
                        close(platform::Lifecycle::Close);
                    }
                },
            ) {
                Ok(subscription) => (
                    Some(event_type),
                    Some(Box::new(move || subscription.end()) as EndRegistration),
                ),
                Err(error) => {
                    eprintln!("Luma lifecycle: {error}; Home stays unregistered");
                    (None, None)
                }
            }
        }
    } else {
        (ordinary_event, None)
    };
    // Whether a staged Home's relaunch reached the front; see platform::ForegroundCheck.
    let mut foreground = platform::ForegroundCheck::default();
    let mut focused = !start_hidden;
    let mut pointer_motion = PointerMotion::default();
    pointer_motion.reset();
    let mut press: Option<Press> = None;
    let mut last_minute = None;
    let mut frame = 0u64;
    let mut visible = !start_hidden;
    let mut running = true;
    let mut queued_event = None;
    // Hide SDL's startup panel. Physical text listening is enabled separately
    // for focused fields; sdl_events validates native UTF-8 before conversion.
    video.text_input().stop();
    let mut text_input_session = text_input::Input::default();
    let mut initial_focus = options.script.is_empty();
    let mut startup_cycle_pending = state.preferences.wallpaper_cycle;
    let mut wallpapers_scanned = false;
    let launched = Instant::now();
    // When to ask for the inventory again after a failed load (State::inventory_failed).
    let mut inventory_retry: Option<Instant> = None;
    let mut input_refresh = input_refresh::Refresh::default();
    let scripted_input = !options.script.is_empty();
    let widget_network = !scripted_input
        && options.screenshot.is_none()
        && options.frames.is_none()
        && options.time.is_none()
        && options.profile_frames.is_none()
        && options.weather_test_server.is_none()
        && options.market_test_server.is_none();
    let mut scene = compose_with_renderer(
        &mut state,
        &assets,
        &mut renderer,
        options.time.unwrap_or_else(OffsetDateTime::now_utc),
    );
    let mut sleep_at: Option<(Instant, web_access::Grant)> = None;
    let mut web_signouts: Vec<(u64, std::sync::mpsc::Sender<web_access::ContentReply>)> =
        Vec::new();
    // Scripted captures and demo runs never read or write a real connection.
    if widget_network {
        state.connections.open(&preferences_path);
    }
    let mut lua_widgets = widgets::Scheduler::new(&preferences_path);
    while running {
        let frame_started = Instant::now();
        let now = options
            .time
            .unwrap_or_else(|| OffsetDateTime::now_utc().to_offset(local_offset));
        // Redraw once per minute, or once per second while seconds are shown.
        let clock_slot = if state.preferences.show_seconds {
            now.unix_timestamp()
        } else {
            now.unix_timestamp() / 60
        };
        if last_minute != Some(clock_slot) {
            last_minute = Some(clock_slot);
            state.dirty = true;
        }
        state.tick();
        let due = state
            .tv_input_due()
            .or_else(|| state.button_mapper_due())
            .or_else(|| state.shortcut_due());
        running &= services.apply(due, &mut state);
        services
            .wallpapers
            .set_active(wallpaper_upload_active(&state, webos, focused, visible));
        while let Ok(event) = services.wallpapers.receiver.try_recv() {
            match event {
                wallpapers::Event::Catalog(items) => {
                    wallpapers_scanned = true;
                    state.set_wallpapers(items);
                }
                wallpapers::Event::Deleted(id, result) => state.wallpaper_deleted(id, result),
                wallpapers::Event::Session(generation, result)
                    if generation == services.wallpapers.generation()
                        && matches!(state.overlay, Some(Overlay::WallpaperUpload)) =>
                {
                    if let Err(error) = &result {
                        eprintln!("Luma wallpaper upload: {error}");
                    }
                    state.wallpaper_upload = Some(result);
                    state.dirty = true;
                }
                wallpapers::Event::Ended(generation)
                    if generation == services.wallpapers.generation()
                        && matches!(state.overlay, Some(Overlay::WallpaperUpload)) =>
                {
                    state.back();
                    state.notify(state.preferences.language.t("wallpaperUploadEnded"));
                }
                _ => {}
            }
        }
        tile_editor_service.set_active(
            focused && visible && matches!(state.overlay, Some(Overlay::TileEditor)),
            &state.preferences.custom_tiles,
        );
        while let Ok(event) = tile_editor_service.receiver.try_recv() {
            match event {
                // Applied even after the dialog closed: the phone was already told it saved.
                tile_editor::Event::Tiles(revision, tiles) => {
                    let pending = state.replace_tiles(tiles);
                    tile_editor_service.acknowledge(revision);
                    running &= services.apply(pending, &mut state);
                }
                tile_editor::Event::Session(generation, result)
                    if generation == tile_editor_service.generation()
                        && matches!(state.overlay, Some(Overlay::TileEditor)) =>
                {
                    if let Err(error) = &result {
                        eprintln!("Luma tile editor: {error}");
                    }
                    state.tile_editor = Some(result);
                    state.dirty = true;
                }
                tile_editor::Event::Ended(generation)
                    if generation == tile_editor_service.generation()
                        && matches!(state.overlay, Some(Overlay::TileEditor)) =>
                {
                    state.back();
                    state.notify(state.preferences.language.t("tileEditorEnded"));
                }
                _ => {}
            }
        }
        tv_remote_service.set_enabled(state.preferences.web_access && state.preferences.tv_remote);
        let status = tv_remote_service.tick(&web_access_service);
        if status != state.tv_remote {
            state.tv_remote = status;
            state.dirty = true;
        }
        for id in std::mem::take(&mut state.forget_web_devices) {
            let language = state.preferences.language;
            match web_access_service.forget(id.as_deref()) {
                Ok(()) => {
                    if let Some(device) = state
                        .web_devices
                        .iter()
                        .find(|d| Some(&d.id) == id.as_ref())
                    {
                        state.notify(
                            language.format("webAccessRemoved", &[("device", &device.name)]),
                        );
                    }
                }
                Err(error) => {
                    eprintln!("Luma web access: {error}");
                    state.notify(language.t("webDeviceSaveError"));
                }
            }
        }
        if let Some(devices) = web_access_service.changed_devices() {
            state.update_web_devices(devices);
        }
        // Apply worker auth/session changes before syncing Content so the paired page
        // sees the new state and revision in the same frame; bounded web replies wait on this.
        while let Ok(event) = jellyfin_service.receiver.try_recv() {
            let outcome = match &event {
                jellyfin::Event::SignedOut { generation, .. } => {
                    Some((*generation, web_access::ContentReply::Updated))
                }
                jellyfin::Event::SignOutFailed { generation, .. } => {
                    Some((*generation, web_access::ContentReply::SignOutFailed))
                }
                _ => None,
            };
            let pending = state.jellyfin_event(event);
            running &= services.apply(pending, &mut state);
            if let Some((generation, reply)) = outcome
                && generation == state.jellyfin_generation()
            {
                web_access_service.content_synced(&web_content(&state));
                let mut remaining = Vec::new();
                for (waiting, sender) in web_signouts.drain(..) {
                    if waiting <= generation {
                        let _ = sender.send(reply);
                    } else {
                        remaining.push((waiting, sender));
                    }
                }
                web_signouts = remaining;
            } else {
                web_access_service.content_synced(&web_content(&state));
            }
        }
        web_access_service.sync(
            state.preferences.web_access,
            focused && visible && matches!(state.overlay, Some(Overlay::WebAccessPair)),
            &web_settings::Settings::of(&state.preferences),
            &web_settings::Catalog {
                assets_root: assets.root.clone(),
                backgrounds: web_backgrounds(&state, &assets),
                library: web_library(&state),
                inputs: web_inputs(&state),
                inputs_ready: inputs_applied,
                weather_location: state.preferences.weather_location.clone(),
                tiles: state.preferences.custom_tiles.clone(),
                system: web_settings::SystemStatus {
                    update_title: state
                        .preferences
                        .language
                        .t(view::update_title(&state))
                        .to_owned(),
                    update_detail: view::update_detail(&state, &assets),
                    update_action: view::update_value(&state),
                    update_busy: state.update_busy(),
                    refreshing: state.loading,
                    button_mapper: state
                        .web_buttons
                        .snapshot(state.preferences.language, &state.inventory),
                    shortcut: state.shortcut.clone(),
                    switcher: state.switcher_shortcut.clone(),
                    switcher_notice: state.switcher_notice.unwrap_or_default().into(),
                    quick: state.quick_shortcut.clone(),
                    quick_notice: state.quick_notice.unwrap_or_default().into(),
                    advanced: state.advanced_shortcut.clone(),
                    advanced_notice: state.advanced_notice.unwrap_or_default().into(),
                    tv_input: web_settings::TvInputStatus::of(state.tv_input),
                },
                widgets: web_settings::WebWidget::all(&state.preferences),
                tv_remote: state.tv_remote,
                content: web_content(&state),
                tv_remote_error: tv_remote_service.diagnostic(),
            },
        );
        let mut web_switcher = None;
        if let Some((at, owner)) = &sleep_at {
            if !state.preferences.tv_remote || !owner.valid() {
                sleep_at = None;
            } else if Instant::now() >= *at {
                tv_remote_service.send(tv_remote::Command::PowerOff, Some(owner.clone()));
                sleep_at = None;
            }
        }
        while let Some((event, grant)) = web_access_service.next_event() {
            let luma_active = focused && visible;
            let whole = state.whole_tv_ready();
            let send_tv = |command| {
                if let Some(owner) = &grant {
                    tv_remote_service.send(command, Some(owner.clone()));
                }
            };
            match event {
                // Applied even when Luma is in the background: that is what web access is for.
                web_access::Event::Settings(revision, _) if !web_access_service.newer(revision) => {
                    web_access_service.acknowledge(revision);
                }
                web_access::Event::Settings(revision, settings) => {
                    let pending = state.apply_web_settings(settings);
                    web_access_service.acknowledge(revision);
                    running &= services.apply(pending, &mut state);
                }
                web_access::Event::Pairing(generation, result)
                    if generation == web_access_service.generation()
                        && matches!(state.overlay, Some(Overlay::WebAccessPair)) =>
                {
                    if let Err(error) = &result {
                        eprintln!("Luma web access: {error}");
                    }
                    state.web_access_pairing = Some(result);
                    state.dirty = true;
                }
                web_access::Event::Paired(name) => {
                    if matches!(state.overlay, Some(Overlay::WebAccessPair)) {
                        state.back();
                    }
                    state.notify(
                        state
                            .preferences
                            .language
                            .format("webAccessPaired", &[("device", &name)]),
                    );
                }
                web_access::Event::Preview { known, reply } => {
                    let on_screen = visible && (focused || !webos);
                    let result = if state.web_private() {
                        Err("Private TV screen".into())
                    } else if webos && !on_screen && state.whole_tv_ready() {
                        Ok(web_access::Preview::Display)
                    } else {
                        live_preview(&mut state, &assets, &mut renderer, now, known, on_screen)
                            .map(web_access::Preview::Luma)
                    };
                    let _ = reply.send(result);
                }
                web_access::Event::AppSheet { page, known, reply } => {
                    let _ = reply.send(app_sheet(&state, &assets, &mut renderer, page, known));
                }
                web_access::Event::Arrange(arrangement) => {
                    let pending =
                        state.apply_web_arrangement(arrangement.favorites, arrangement.hidden);
                    web_access_service.arranged();
                    running &= services.apply(pending, &mut state);
                }
                web_access::Event::Input(change) => {
                    let pending = state.apply_web_input(change);
                    web_access_service.inputs_applied();
                    running &= services.apply(pending, &mut state);
                }
                web_access::Event::WeatherLocation(widget, place) => {
                    let pending = state.apply_web_weather_location(widget, place);
                    web_access_service.location_applied();
                    running &= services.apply(pending, &mut state);
                }
                web_access::Event::Tiles(tiles) => {
                    let pending = state.replace_tiles(tiles);
                    web_access_service.tiles_applied();
                    running &= services.apply(pending, &mut state);
                }
                web_access::Event::Photo {
                    bytes,
                    valid,
                    reply,
                } => services.wallpapers.store(bytes, valid, reply),
                web_access::Event::DeletePhoto(id) => {
                    let pending = state.delete_web_photo(&id);
                    running &= services.apply(pending, &mut state);
                }
                web_access::Event::Action(action) => {
                    let pending = state.web_action(&action);
                    running &= services.apply(pending, &mut state);
                }
                // This is a Luma action, not a synthetic long press or an SSAP key.
                // Leave subsequent commands in the bounded queue for the dock itself.
                web_access::Event::Key(key @ ("switcher" | "quick" | "advanced")) => {
                    if whole
                        && !state.web_private()
                        && let Some(owner) = grant
                    {
                        let destination = match key {
                            "advanced" => switcher::Destination::Advanced,
                            "quick" => switcher::Destination::Quick,
                            _ => switcher::Destination::Switcher,
                        };
                        web_switcher = Some((owner, destination));
                        break;
                    }
                }
                web_access::Event::Key(key) if state.web_key_to_tv(key, luma_active) => {
                    if let Some(owner) = grant {
                        tv_remote_service.press(key, owner);
                    }
                }
                // Consume each remote input on the SDL thread while it is still authorized.
                // Re-queueing synthetic SDL events would lose their source and bypass TV-only controls.
                input @ (web_access::Event::Key(_) | web_access::Event::Tap(..)) => {
                    if !luma_active || state.web_private() || press.is_some() {
                        continue;
                    }
                    if state.dirty {
                        scene = compose_with_renderer(&mut state, &assets, &mut renderer, now);
                    }
                    let before = Route::capture(&state);
                    let (pending, cue) = match input {
                        web_access::Event::Key(key) => (
                            state.web_key(key, &scene.controls),
                            match key {
                                "up" | "down" | "left" | "right" => Cue::Navigate,
                                "back" => Cue::Back,
                                _ => Cue::Select,
                            },
                        ),
                        web_access::Event::Tap(x, y) => {
                            (state.web_tap(&scene.controls, x, y), Cue::Select)
                        }
                        _ => unreachable!(),
                    };
                    if state.preferences.ui_sounds
                        && !scripted_input
                        && let Some(cue) = before.cue(Some(cue), &state, !pending.is_empty())
                    {
                        feedback.play(&sdl, cue);
                    }
                    running &= services.apply(pending, &mut state);
                }
                web_access::Event::Launch(id) => {
                    let pending = state.web_launch(&id);
                    running &= services.apply(pending, &mut state);
                }
                // Private TV forms must not accept browser text (including via webOS).
                web_access::Event::Text(..)
                    if state.web_private() || (luma_active && state.remote_page()) =>
                {
                    continue;
                }
                web_access::Event::Text(text, enter) => {
                    if whole {
                        send_tv(tv_remote::Command::Text(text));
                        if enter {
                            send_tv(tv_remote::Command::Enter);
                        }
                    } else if luma_active && state.text_input_active() {
                        // Without the TV interface, type into Luma's own field.
                        state.text(&text);
                        if enter {
                            let pending = state.submit_text_input();
                            running &= services.apply(pending, &mut state);
                        }
                    }
                }
                web_access::Event::Tv(change, reply) => {
                    let (reading, answer) = std::sync::mpsc::channel();
                    if whole {
                        if let Some(level) = change.volume {
                            send_tv(tv_remote::Command::Volume(level));
                        }
                        if let Some(on) = change.screen {
                            send_tv(tv_remote::Command::Screen(on));
                        }
                        match change.sleep {
                            Some(0) => sleep_at = None,
                            Some(minutes) => {
                                sleep_at = grant.clone().map(|owner| {
                                    (
                                        Instant::now()
                                            + std::time::Duration::from_secs(
                                                u64::from(minutes) * 60,
                                            ),
                                        owner,
                                    )
                                });
                            }
                            None => {}
                        }
                        send_tv(tv_remote::Command::Read(reading));
                    }
                    let _ = reply.send(web_access::TvAnswer {
                        sleep_left: sleep_at
                            .as_ref()
                            .map(|(at, _)| at.saturating_duration_since(Instant::now())),
                        reading: answer,
                    });
                }
                web_access::Event::Widgets(change) => {
                    let pending = state.apply_web_widget(change);
                    running &= services.apply(pending, &mut state);
                }
                web_access::Event::JellyfinPlayback {
                    app_id,
                    expected,
                    reply,
                } => {
                    let current = web_content(&state);
                    if current != expected {
                        web_access_service.content_synced(&current);
                        let _ = reply.send(web_access::ContentReply::Conflict);
                    } else if current.status != web_settings::ContentStatus::Connected {
                        web_access_service.content_synced(&current);
                        let _ = reply.send(web_access::ContentReply::Unavailable);
                    } else {
                        let pending = state.apply_web_jellyfin_playback(&app_id);
                        running &= services.apply(pending, &mut state);
                        let updated = web_content(&state);
                        web_access_service.content_synced(&updated);
                        let _ = reply.send(web_access::ContentReply::Updated);
                    }
                }
                web_access::Event::JellyfinHomeRows {
                    rows,
                    expected,
                    reply,
                } => {
                    let current = web_content(&state);
                    if current != expected {
                        web_access_service.content_synced(&current);
                        let _ = reply.send(web_access::ContentReply::Conflict);
                    } else if current.status != web_settings::ContentStatus::Connected {
                        web_access_service.content_synced(&current);
                        let _ = reply.send(web_access::ContentReply::Unavailable);
                    } else {
                        let pending = state.apply_web_jellyfin_home_rows(rows);
                        running &= services.apply(pending, &mut state);
                        let updated = web_content(&state);
                        web_access_service.content_synced(&updated);
                        let _ = reply.send(web_access::ContentReply::Updated);
                    }
                }
                web_access::Event::JellyfinSignOut { reply } => {
                    let pending = state.apply_web_jellyfin_sign_out();
                    let generation = pending.iter().find_map(|effect| match effect {
                        Effect::Jellyfin(jellyfin::Command::SignOut { generation }) => {
                            Some(*generation)
                        }
                        _ => None,
                    });
                    let waiting = generation.or_else(|| {
                        state
                            .jellyfin_signout_pending()
                            .then(|| state.jellyfin_generation())
                    });
                    if let Some(generation) = waiting {
                        web_signouts.push((generation, reply));
                    } else {
                        web_access_service.content_synced(&web_content(&state));
                        let _ = reply.send(web_access::ContentReply::Updated);
                    }
                    running &= services.apply(pending, &mut state);
                }
                web_access::Event::Lua(edit, reply) => {
                    let result = widgets::edit(&mut state, edit, &preferences_path);
                    let _ = reply.send(result);
                }
                web_access::Event::Connection(change, reply) => {
                    let _ = reply.send(state.web_connection(change));
                }
                web_access::Event::LuaSnapshot(manifest, reply) => {
                    let _ = reply.send(widgets::Snapshot::for_script(&state, &manifest));
                }
                web_access::Event::Pairing(..) => {}
            }
        }
        state.dirty |= assets.artwork.poll(|icon| {
            if webos {
                decoded_icons.push_back(std::sync::Arc::downgrade(icon));
            }
        });
        let unix = state::unix_now();
        let startup_cycle = wallpaper_cycle::startup_due(
            state.preferences.wallpaper_cycle,
            startup_cycle_pending,
            wallpapers_scanned,
            launched.elapsed(),
        );
        if focused
            && visible
            && state.overlay.is_none()
            && state.moving.is_none()
            && state.deleting_wallpaper.is_none()
            && !state.animating()
            && (startup_cycle
                || state.preferences.wallpaper_interval_minutes.due(
                    state.preferences.wallpaper_cycle,
                    state.preferences.wallpaper_changed,
                    unix,
                ))
        {
            let cycled = state.cycle_wallpaper(unix);
            if startup_cycle {
                startup_cycle_pending = false;
            }
            if cycled && let Err(error) = storage::save(&preferences_path, &state.preferences) {
                eprintln!("{error}");
            }
        }
        while let Ok(response) = updates.receiver.try_recv() {
            state.install_response(response);
        }
        if std::mem::take(&mut state.reset_icon_cache) {
            assets.artwork.reset_icon_cache();
            assets.artwork.prefetch(
                state
                    .inventory
                    .apps
                    .iter()
                    .filter(|app| crate::branding::for_key(&app.brand).is_none())
                    .filter_map(|app| app.icon.clone()),
            );
        }
        while let Ok(response) = platform.receiver.try_recv() {
            match response {
                Response::Inventory(Ok(mut update)) => {
                    inventory_at = Some(Instant::now());
                    if std::mem::take(&mut state.reload_artwork) {
                        assets.artwork.reset();
                    } else {
                        assets.artwork.refresh();
                    }
                    scroll_preview::append(
                        &mut update.apps,
                        options.test_extra_apps,
                        state.preferences.language,
                    );
                    if let Some(inputs) = update.inputs {
                        input_refresh.superseded(Instant::now());
                        state.set_inventory(
                            model::Inventory {
                                apps: update.apps,
                                inputs,
                            },
                            None,
                        );
                        inputs_applied = true;
                        if !startup_inputs_reported {
                            startup_stage("input inventory");
                            startup_inputs_reported = true;
                        }
                    } else {
                        if let Some(generation) = update.input_generation {
                            input_refresh.started(generation);
                        }
                        state.set_apps(update.apps);
                    }
                    if !startup_inventory_reported {
                        // The first inventory names the dock's apps: decode their surfaces
                        // on the startup workers instead of one by one in the first frame.
                        let scene = view::scene(&state, &assets, now);
                        preload::start(
                            scene
                                .draw
                                .iter()
                                .filter_map(|draw| match draw {
                                    renderer::Draw::Image(path, ..)
                                    | renderer::Draw::TintedImage(path, ..)
                                        if !path.ends_with(".lvec")
                                            && !renderer.has_image(path) =>
                                    {
                                        Some((path.clone(), preload::Kind::Image))
                                    }
                                    _ => None,
                                })
                                .collect(),
                            3,
                        );
                    }
                    if !startup_inventory_reported {
                        startup_stage("app inventory");
                        startup_inventory_reported = true;
                    }
                    // Decode every installed icon now, on the artwork worker, rather than when
                    // the Apps page first shows it: a long-running Home then opens Apps ready.
                    assets.artwork.prefetch(
                        state
                            .inventory
                            .apps
                            .iter()
                            .filter(|app| crate::branding::for_key(&app.brand).is_none())
                            .filter_map(|app| app.icon.clone()),
                    );
                    if initial_focus
                        && state.focus == Target::Nav(0)
                        && state.page == state::Page::Home
                    {
                        state.focus = state.first_content();
                    }
                    initial_focus = false;
                }
                Response::Inventory(Err(error)) => {
                    if let Some(delay) = state.inventory_failed(error) {
                        eprintln!(
                            "Luma TV inventory: retry {} in {} s",
                            state.inventory_failures,
                            delay.as_secs()
                        );
                        inventory_retry = Some(Instant::now() + delay);
                    } else if initial_focus {
                        if !state.showing_whats_new() {
                            state.focus = state.first_content();
                        }
                        initial_focus = false;
                    }
                }
                Response::Clock(hour_24) => {
                    tv_clock_refresh.completed();
                    state.set_tv_clock_pending(false);
                    state.tv_clock_response(hour_24);
                }
                Response::Inputs { generation, result } => {
                    let count = result.as_ref().ok().map(Vec::len);
                    match input_refresh.completed(Instant::now(), generation, result) {
                        Ok(true) => {
                            if !startup_inputs_reported {
                                if webos && let Some(count) = count {
                                    eprintln!("Luma TV inputs: {count} inputs");
                                }
                                startup_stage("input inventory");
                                startup_inputs_reported = true;
                            }
                        }
                        Ok(false) => {}
                        Err(error) => {
                            eprintln!("Luma input refresh: {error}");
                        }
                    }
                }
                Response::Launched { id, result } => {
                    state.launching = false;
                    match result {
                        Err(error) => {
                            eprintln!("{error}");
                            state.notify(state.preferences.language.t("appOpenError"));
                        }
                        Ok(()) => {
                            state.notice = None;
                            state.dirty = true;
                            let pending = state.record_app_launch(&id);
                            running &= services.apply(pending, &mut state);
                        }
                    }
                }
                Response::MapperArmed {
                    paired,
                    revision,
                    target,
                } => {
                    let session = if paired {
                        &mut state.web_buttons
                    } else {
                        &mut state.buttons
                    };
                    session.discovery_ready(revision, target);
                    state.dirty = true;
                }
                Response::ButtonMapper(job, reply) => {
                    let paired = job.paired;
                    state.button_reply(job, reply);
                    // Discovering the target of a button copy queues the edit immediately.
                    dispatch_buttons(&mut state, &platform, paired);
                }
                Response::Shortcut(result) => state.shortcut_response(result),
                Response::TvInput { request, result } => {
                    let pending = state.tv_input_response(request, result);
                    running &= services.apply(pending, &mut state);
                }
                Response::Uninstalled { id, result } => {
                    let pending = state.uninstall_response(id, result);
                    running &= services.apply(pending, &mut state);
                }
            }
        }
        let mut refresh_tv_clock = false;
        while let Ok(webhook::Response::Done { title, result }) =
            webhook_service.receiver.try_recv()
        {
            let key = match result {
                Ok(()) => "tileSent",
                Err(error) => {
                    eprintln!("Luma webhook {title}: {error}");
                    "tileFailed"
                }
            };
            state.notify(state.preferences.language.format(key, &[("tile", &title)]));
        }
        let page_visible = visible && !state.showing_whats_new();
        weather_tick(
            &mut state,
            &weather_service,
            &mut extra_weather_services,
            page_visible,
        );
        if page_visible {
            state.dirty |= state.stock_search.tick(market_service.search.as_ref());
        }
        state.dirty |= state.builtin_cards.poll();
        state.dirty |= state.markets.tick(
            &market_service,
            &state.preferences,
            state.page,
            page_visible,
            OffsetDateTime::now_utc().unix_timestamp(),
        );
        state.dirty |= lua_widgets.tick(&mut state, now, page_visible, widget_network);
        sync_press(&mut press, &mut state);
        if std::mem::take(&mut state.update_check_requested) {
            if let Some(version) = &options.test_update_version {
                state.update_response(Ok(
                    (version != env!("CARGO_PKG_VERSION")).then(|| version.clone())
                ));
            } else {
                update_service.check();
            }
        }
        for result in update_service.receiver.try_iter() {
            state.update_response(result);
        }
        // Rebuild hit regions before input whenever inventory/layout changed.
        if let Some(connected) = keyboard_devices.latest() {
            state.hardware_keyboard_connected = connected;
        }
        if state.dirty {
            scene = compose_with_renderer(&mut state, &assets, &mut renderer, now);
        }
        text_input_session.sync(
            &video,
            text_input::Mode::for_state(&state, focused, visible),
            webos,
        );
        let mut input_events = VecDeque::new();
        input_events.extend(
            queued_event
                .take()
                .into_iter()
                .chain(std::iter::from_fn(|| sdl_events::poll(&mut events, webos)))
                .map(|event| (event, false)),
        );
        if let Some(gamepads) = &mut gamepads {
            if focused && visible && !scripted_input {
                input_events.extend(
                    gamepads
                        .repeats(Instant::now())
                        .into_iter()
                        .map(|e| (e, true)),
                );
            } else {
                gamepads.reset();
            }
        }
        loop {
            // Process pending window/lifecycle events before deciding which surface to use.
            // A paired request never enters SDL's event queue and retains its grant until now.
            let switcher = match input_events.front().map(|(event, _)| event) {
                Some(Event::User {
                    type_,
                    code: code @ 3..=5,
                    ..
                }) if !options.webos_home && Some(*type_) == lifecycle_event => Some((
                    false,
                    match *code {
                        5 => switcher::Destination::Advanced,
                        4 => switcher::Destination::Quick,
                        _ => switcher::Destination::Switcher,
                    },
                )),
                Some(Event::KeyDown {
                    keycode: Some(key @ (Keycode::F8 | Keycode::F9)),
                    repeat: false,
                    ..
                }) if !webos && !options.webos_home => {
                    Some((*key == Keycode::F8, switcher::Destination::Switcher))
                }
                None if running => web_switcher
                    .take()
                    .filter(|(owner, _)| switcher::Remote::allowed(&state, owner))
                    .map(|(_, destination)| (false, destination)),
                _ => None,
            };
            let (event, controller_input) = if let Some((force_window, destination)) = switcher {
                input_events.pop_front();
                web_switcher = None;
                press = None;
                state.pressed = None;
                pointer_motion.reset();
                let mut settings = switcher::Settings::from(&state.preferences);
                let session = switcher::Session {
                    destination,
                    prefs: &state.preferences,
                    settings: &mut settings,
                    tv_hour_24: state.tv_hour_24,
                    local_offset,
                    fixed_time: options.time,
                    lifecycle: lifecycle_event,
                    remote: Some(switcher::Remote {
                        state: &state,
                        web: &mut web_access_service,
                        tv: &mut tv_remote_service,
                    }),
                    deferred: &mut input_events,
                };
                let result = if focused && visible && !force_window {
                    // Partial redraw transfers the last frame to the damage tracker.
                    // Compose a complete backdrop even when scene.draw is empty.
                    let backdrop = view::switcher_backdrop(&state, &assets, now);
                    switcher::run(
                        &window,
                        &mut events,
                        &mut renderer,
                        &assets,
                        session,
                        Some(backdrop),
                    )
                } else {
                    switcher::warm(
                        &window,
                        &_context,
                        &mut events,
                        &mut renderer,
                        &assets,
                        session,
                    )
                }?;
                damage_tracker = damage::Tracker::default();
                state.dirty = true;
                if settings.apply(&mut state.preferences) {
                    running &= services.apply([Effect::Save], &mut state);
                }
                let event = match result {
                    switcher::Exit::Quit => Event::Quit { timestamp: 0 },
                    switcher::Exit::Dismiss => continue,
                    switcher::Exit::Launched(id) => {
                        let effects = state.record_app_launch(&id);
                        running &= services.apply(effects, &mut state);
                        continue;
                    }
                    switcher::Exit::Launcher => {
                        if let Some(type_) = lifecycle_event {
                            Event::User {
                                timestamp: 0,
                                window_id: 0,
                                type_,
                                code: 1,
                                data1: std::ptr::null_mut(),
                                data2: std::ptr::null_mut(),
                            }
                        } else {
                            state.return_home();
                            continue;
                        }
                    }
                };
                (event, false)
            } else if let Some(input) = input_events.pop_front() {
                input
            } else {
                break;
            };
            if controller_input && !(focused && visible) {
                continue;
            }
            if let Some(gamepads) = &mut gamepads {
                // Disconnecting must cancel holds, never synthesize an OK release.
                if matches!(event, Event::ControllerDeviceRemoved { .. }) {
                    press = None;
                    input_events.retain(|(_, controller)| !controller);
                }
                if let Some(translated) = gamepads.handle(
                    &event,
                    focused && visible && !scripted_input,
                    Instant::now(),
                ) {
                    if !translated.is_empty() {
                        // A physical release/direction change supersedes this frame's repeats.
                        input_events.retain(|(_, controller)| !controller);
                    }
                    for event in translated.into_iter().rev() {
                        input_events.push_front((event, true));
                    }
                    continue;
                }
                if matches!(
                    event,
                    Event::Window {
                        win_event: WindowEvent::Hidden
                            | WindowEvent::Minimized
                            | WindowEvent::FocusLost,
                        ..
                    }
                ) {
                    gamepads.reset();
                    input_events.retain(|(_, controller)| !controller);
                }
            }
            // Window-entry pointer events can arrive after a slow first upload.
            // Bounded scripted captures own input until their final frame; only
            // their explicitly injected SDL clicks may alter pointer focus.
            let script_owns_input = scripted_input
                && (options.frames.is_some()
                    || options.profile_frames.is_some()
                    || !options.script.is_empty());
            let external_input = match &event {
                Event::MouseButtonDown { which, .. } | Event::MouseButtonUp { which, .. } => {
                    *which != SCRIPT_POINTER
                }
                Event::MouseMotion { .. }
                | Event::MouseWheel { .. }
                | Event::KeyDown { .. }
                | Event::KeyUp { .. }
                | Event::TextEditing { .. }
                | Event::TextInput { .. } => true,
                _ => false,
            };
            if script_owns_input && external_input {
                continue;
            }
            // As Home, these go to /tmp/luma-home.log and show whether a relaunch reached the
            // compositor.
            if options.webos_home
                && let Event::Window { win_event, .. } = &event
                && matches!(
                    win_event,
                    WindowEvent::Shown
                        | WindowEvent::Hidden
                        | WindowEvent::Minimized
                        | WindowEvent::Restored
                        | WindowEvent::FocusGained
                        | WindowEvent::FocusLost
                )
            {
                eprintln!("Luma window: {win_event:?}");
            }
            let mut pending = vec![];
            // A key can precede FocusGained. Restore Home before marking the
            // surface focused, otherwise the later window event skips recovery.
            if !controller_input && matches!(event, Event::KeyDown { .. } | Event::KeyUp { .. }) {
                if !focused {
                    refresh_tv_clock = true;
                }
                if home_on_focus(&state, webos, focused) {
                    pending.extend(state.return_home());
                    pointer_motion.reset();
                }
                focused = true;
                foreground.confirmed();
            }
            let before_input = Route::capture(&state);
            let mut cue = None;
            let native_panel_open = webos
                && text_input_session.mode == text_input::Mode::Panel
                && video.text_input().is_active();
            if webos
                && !controller_input
                && text_input::physical_key_with_panel(&mut state, &event, native_panel_open)
            {
                text_input_session.sync(&video, text_input::Mode::Physical, webos);
            }
            match event {
                Event::Quit { .. } => running = false,
                Event::User { type_, code, .. } if Some(type_) == lifecycle_event => {
                    if code == 1 || (matches!(code, 3..=5) && options.webos_home) {
                        press = None;
                        pending = state.return_home();
                        pointer_motion.reset();
                        // A staged Home must come forward itself. If it does not, its
                        // registration would leave the Home key dead: check below.
                        if end_registration.is_some() {
                            foreground.relaunched(Instant::now(), focused && visible);
                        }
                        // SAFETY: the window outlives the event loop.
                        unsafe {
                            sdl2::sys::SDL_RestoreWindow(window.raw());
                            sdl2::sys::SDL_ShowWindow(window.raw());
                            sdl2::sys::SDL_RaiseWindow(window.raw());
                        }
                        visible = true;
                        state.dirty = true;
                        pending.push(Effect::Refresh);
                        refresh_tv_clock = true;
                    } else if code == 2 {
                        running = false;
                    }
                }
                Event::Window {
                    window_id,
                    win_event,
                    ..
                } if window_id == window.id() => match win_event {
                    WindowEvent::Hidden | WindowEvent::Minimized => {
                        if matches!(
                            state.overlay,
                            Some(
                                Overlay::WallpaperUpload
                                    | Overlay::TileEditor
                                    | Overlay::WebAccessPair
                            )
                        ) {
                            state.back();
                        }
                        services.wallpapers.set_active(false);
                        tile_editor_service.set_active(false, &[]);
                        visible = false;
                        focused = false;
                        pointer_motion.reset();
                        press = None;
                        if matches!(
                            state.overlay,
                            Some(Overlay::SystemKeyboard | Overlay::HardwareKeyboard)
                        ) {
                            pending = state.finish_text_input();
                        }
                        profile.pause();
                    }
                    WindowEvent::Leave => {
                        state.hover = None;
                        state.dirty = true;
                    }
                    WindowEvent::FocusLost => {
                        pointer_motion.reset();
                        if webos {
                            if matches!(
                                state.overlay,
                                Some(
                                    Overlay::WallpaperUpload
                                        | Overlay::TileEditor
                                        | Overlay::WebAccessPair
                                )
                            ) {
                                state.back();
                            }
                            services.wallpapers.set_active(false);
                            tile_editor_service.set_active(false, &[]);
                        }
                        focused = false;
                        press = None;
                    }
                    WindowEvent::Shown | WindowEvent::Restored | WindowEvent::FocusGained => {
                        visible = true;
                        // Shown and Restored can come from SDL itself; only focus confirms.
                        if matches!(win_event, WindowEvent::FocusGained) {
                            if home_on_focus(&state, webos, focused) {
                                // Some firmware only restores the SDL surface on Home,
                                // without delivering a lifecycle relaunch or Home key.
                                pending.extend(state.return_home());
                                pointer_motion.reset();
                            }
                            focused = true;
                            foreground.confirmed();
                            refresh_tv_clock = true;
                        }
                        state.dirty = true;
                        if webos
                            && inventory_at.is_none_or(|at| at.elapsed() > Duration::from_secs(5))
                        {
                            pending.push(Effect::Refresh);
                        }
                    }
                    WindowEvent::Resized(..)
                    | WindowEvent::SizeChanged(..)
                    | WindowEvent::Exposed => state.dirty = true,
                    _ => {}
                },
                Event::TextInput { text, .. } => {
                    press = None;
                    text_input::text_commit(&mut state, &text, webos);
                }
                Event::TextEditing {
                    text,
                    start,
                    length,
                    ..
                } if text.is_empty() && matches!(state.overlay, Some(Overlay::SystemKeyboard)) => {
                    state.delete_surrounding_text(start, length);
                }
                Event::KeyDown {
                    keycode: Some(key),
                    keymod,
                    repeat,
                    ..
                } => {
                    if !webos
                        && !repeat
                        && (state.buttons.awaiting_preview_button()
                            || state.web_buttons.awaiting_preview_button())
                        && preview_button(&mut state, &platform, &preview_key(key))
                    {
                        press = None;
                        continue;
                    }
                    match key {
                        key if is_home(key, webos) => {
                            if !repeat {
                                eprintln!("Luma Home key: returning to Home tab");
                                press = None;
                                pending = state.return_home();
                                pointer_motion.reset();
                            }
                        }
                        key if is_back(key, webos) => {
                            if !repeat {
                                press = None;
                                pending = state.back();
                                cue = Some(Cue::Back);
                            }
                        }
                        _ if state.edit_key(key, keymod) => {
                            press = None;
                        }
                        Keycode::Return | Keycode::KpEnter if state.hardware_editing() => {
                            press = None;
                            if !repeat {
                                pending = state.submit_hardware_text();
                            }
                            cue = Some(Cue::Select);
                        }
                        Keycode::Tab if state.hardware_editing() => {
                            press = None;
                            pending = state.finish_text_input();
                            pending.extend(state.direction(
                                if keymod.intersects(
                                    sdl2::keyboard::Mod::LSHIFTMOD | sdl2::keyboard::Mod::RSHIFTMOD,
                                ) {
                                    Direction::Up
                                } else {
                                    Direction::Down
                                },
                                &scene.controls,
                            ));
                        }
                        Keycode::Up => {
                            pending = state.direction(Direction::Up, &scene.controls);
                            cue = Some(Cue::Navigate);
                        }
                        Keycode::Down => {
                            pending = state.direction(Direction::Down, &scene.controls);
                            cue = Some(Cue::Navigate);
                        }
                        Keycode::Left => {
                            pending = state.direction(Direction::Left, &scene.controls);
                            cue = Some(Cue::Navigate);
                        }
                        Keycode::Right => {
                            pending = state.direction(Direction::Right, &scene.controls);
                            cue = Some(Cue::Navigate);
                        }
                        Keycode::Return | Keycode::KpEnter
                            if matches!(state.overlay, Some(Overlay::SystemKeyboard)) =>
                        {
                            press = None;
                            pending = state.submit_text_input();
                            cue = Some(Cue::Select);
                        }
                        Keycode::Return | Keycode::KpEnter if !repeat => {
                            // Magic Remote may emit Return alongside the wheel
                            // click; do not replace an in-flight pointer press.
                            // If a pointer hold already opened options and mouse-up
                            // was lost, drop it so D-pad OK is not stuck.
                            if press.as_ref().is_some_and(|p| p.pointer && p.held) {
                                press = None;
                            }
                            if !press.as_ref().is_some_and(|p| p.pointer) {
                                press = Some(Press {
                                    target: state.focus.clone(),
                                    start: Instant::now(),
                                    held: false,
                                    pointer: false,
                                    pointer_gap: None,
                                });
                            }
                        }
                        Keycode::Backspace if state.text_input_active() => state.delete(),
                        Keycode::Backspace if !repeat => {
                            press = None;
                            pending = state.back();
                            cue = Some(Cue::Back);
                        }
                        Keycode::Clear
                            if matches!(state.overlay, Some(Overlay::SystemKeyboard)) =>
                        {
                            let length = state.editing_text().len() as i32;
                            state.delete_surrounding_text(-length, length);
                        }
                        Keycode::M | Keycode::Menu
                            if !repeat
                                && state.overlay.is_none()
                                && (key == Keycode::Menu
                                    || state.focused_text_field().is_none()) =>
                        {
                            press = None;
                            state.options();
                            cue = Some(Cue::Select);
                        }
                        Keycode::F5 if !repeat => pending.push(Effect::Reload),
                        _ => {}
                    }
                }
                Event::KeyUp {
                    keycode: Some(Keycode::Return | Keycode::KpEnter),
                    ..
                } => {
                    // Only consume a keyboard press; never steal a pointer click.
                    if let Some(held) = Press::release(&mut press, false)
                        && !held.held
                        && held.target == state.focus
                    {
                        pending = state.activate();
                        cue = Some(Cue::Select);
                    }
                }
                Event::MouseMotion {
                    x, y, xrel, yrel, ..
                } if state.moving.is_none()
                    && (!webos
                        || (focused
                            && visible
                            && pointer_motion.accept(&state, x, y, xrel, yrel)))
                    && pointer_motion_active(&state, xrel, yrel)
                    && !matches!(
                        state.overlay,
                        Some(Overlay::SystemKeyboard | Overlay::HardwareKeyboard)
                    ) =>
                {
                    let hovered = hit(&scene.controls, &window, x, y, &state);
                    if let Some(target) = hovered.clone() {
                        let changed = state.focus != target;
                        state.pointer_focus(target);
                        if changed {
                            cue = Some(Cue::Navigate);
                        }
                    }
                    if state.hover != hovered {
                        state.hover = hovered.clone();
                        state.dirty = true;
                    }
                    // Brief jitter gaps survive; other targets and sustained departures do not.
                    if press
                        .as_mut()
                        .is_some_and(|p| !p.pointer_motion(hovered.as_ref(), Instant::now()))
                    {
                        press = None;
                    }
                }
                Event::MouseButtonDown {
                    mouse_btn, x, y, ..
                } => {
                    if let Some(target) = hit(&scene.controls, &window, x, y, &state)
                        && state.moving.is_none()
                    {
                        if matches!(
                            state.overlay,
                            Some(Overlay::SystemKeyboard | Overlay::HardwareKeyboard)
                        ) {
                            pending = state.finish_text_input();
                        }
                        // Pointer-down must not normalize scroll and move the clicked control.
                        state.pointer_focus(target);
                        if mouse_btn == MouseButton::Right {
                            pending = state.context_click();
                            cue = Some(Cue::Select);
                            press = None;
                        } else if mouse_btn == MouseButton::Left {
                            press = Some(Press {
                                target: state.focus.clone(),
                                start: Instant::now(),
                                held: false,
                                pointer: true,
                                pointer_gap: None,
                            });
                        }
                    } else if mouse_btn == MouseButton::Left {
                        press = None;
                    }
                }
                Event::MouseButtonUp {
                    mouse_btn: MouseButton::Left,
                    x,
                    y,
                    ..
                } => {
                    if press.as_ref().is_some_and(|p| p.pointer) {
                        if let Some(held) = Press::release(&mut press, true)
                            && !held.held
                            && held.target == state.focus
                            && !held.gap_expired(Instant::now())
                            && hit(&scene.controls, &window, x, y, &state).as_ref()
                                == Some(&held.target)
                        {
                            pending = state.activate();
                            cue = Some(Cue::Select);
                        }
                    } else if press.is_none()
                        && scene.modal.is_some_and(|rect| {
                            pointer_position(&window, x, y)
                                .is_some_and(|(x, y)| !rect.contains(x, y))
                        })
                    {
                        pending = state.back();
                        cue = Some(Cue::Back);
                    }
                }
                Event::MouseWheel {
                    x,
                    y,
                    precise_x,
                    precise_y,
                    direction,
                    mouse_x,
                    mouse_y,
                    ..
                } if state.overlay.is_none() => {
                    let (x, y) = sdl_events::wheel_delta(x, y, precise_x, precise_y, direction);
                    if state.wheel_scroll(
                        &scene.controls,
                        pointer_position(&window, mouse_x, mouse_y),
                        x,
                        y,
                    ) {
                        press = None;
                    }
                }
                _ => {}
            }
            if visible && std::mem::take(&mut guide_pending) && state.whats_new_due() {
                state.show_whats_new(0);
            }
            feedback.sync(state.preferences.ui_sounds, focused && visible);
            if state.preferences.ui_sounds
                && focused
                && visible
                && !scripted_input
                && let Some(cue) = before_input.cue(cue, &state, !pending.is_empty())
            {
                feedback.play(&sdl, cue);
            }
            running &= services.apply(pending, &mut state);
            services
                .wallpapers
                .set_active(running && wallpaper_upload_active(&state, webos, focused, visible));
            tile_editor_service.set_active(
                running && focused && visible && matches!(state.overlay, Some(Overlay::TileEditor)),
                &state.preferences.custom_tiles,
            );
            sync_press(&mut press, &mut state);
            // SDL may deliver several navigation events in a single poll.
            if state.dirty {
                scene = compose_with_renderer(&mut state, &assets, &mut renderer, now);
            }
        }
        let press_now = Instant::now();
        if press.as_ref().is_some_and(|p| p.gap_expired(press_now)) {
            press = None;
            state.pressed = None;
            state.dirty = true;
        }
        if let Some(held) = &mut press
            && held.hold_ready(press_now)
        {
            held.held = true;
            state.pressed = None;
            let before_hold = Route::capture(&state);
            state.hold();
            if state.preferences.ui_sounds
                && focused
                && visible
                && !scripted_input
                && before_hold
                    .cue(Some(Cue::Navigate), &state, false)
                    .is_some()
            {
                feedback.play(&sdl, Cue::Select);
            }
        }
        if !state.loading
            && frame.is_multiple_of(3)
            && !options.script.front().is_some_and(|action| {
                (action == "await-search" && state.weather.searching)
                    || (action == "await-stocks" && state.stock_search.searching)
                    || (action == "await-weather"
                        && (state.weather.fetching()
                            || state.extra_weather.iter().any(weather::Weather::fetching)))
                    || (action == "await-upload"
                        && matches!(state.overlay, Some(Overlay::WallpaperUpload))
                        && state.wallpaper_upload.is_none())
                    || (action == "await-tile-editor"
                        && matches!(state.overlay, Some(Overlay::TileEditor))
                        && state.tile_editor.is_none())
                    || (action == "await-web-pairing"
                        && matches!(state.overlay, Some(Overlay::WebAccessPair))
                        && state.web_access_pairing.is_none())
                    || (action == "await-jellyfin" && state.jellyfin_busy())
            })
            && let Some(action) = options.script.pop_front()
        {
            if let Some(position) = action.strip_prefix("click:") {
                scripted_click(&sdl, &window, position)?;
            } else if let Some(button) = action.strip_prefix("button:") {
                if !preview_button(&mut state, &platform, button) {
                    return Err(format!("No pending desktop discovery for {button}"));
                }
            } else if action == "prewarm" {
                prewarm = vec![state::Page::Settings, state::Page::Apps];
            } else {
                let pending = script(&action, &mut state, &scene.controls)?;
                running &= services.apply(pending, &mut state);
            }
        }
        services
            .wallpapers
            .set_active(running && wallpaper_upload_active(&state, webos, focused, visible));
        tile_editor_service.set_active(
            running && focused && visible && matches!(state.overlay, Some(Overlay::TileEditor)),
            &state.preferences.custom_tiles,
        );
        let clock_now = Instant::now();
        if tv_clock_refresh.request(
            webos && state.preferences.clock_hour_24.is_none(),
            refresh_tv_clock,
            clock_now,
        ) {
            platform.refresh_clock();
        }
        state.set_tv_clock_pending(tv_clock_refresh.pending(clock_now));
        // state.loading stays set meanwhile, so focus/relaunch refreshes do not add requests.
        if inventory_retry.is_some_and(|at| Instant::now() >= at) {
            inventory_retry = None;
            platform.send(Request::Refresh);
        }
        // Process queued pointer-down/up events first: keep their displayed hit targets
        // stable until release, even if an input reply arrived in the same event-loop turn.
        let inputs_ready =
            input_snapshot_ready(&state, focused, visible, !inputs_applied) && press.is_none();
        let inputs_active =
            input_refresh_active(&state, webos, focused, visible) && press.is_none();
        if platform.take_input_changed() {
            input_refresh.invalidate(Instant::now());
        }
        if let Some(inputs) = input_refresh.take_pending(inputs_ready) {
            state.set_inputs(inputs);
            inputs_applied = true;
        }
        input_refresh.due_with(Instant::now(), inputs_active, || platform.refresh_inputs());
        let page_visible = visible && !state.showing_whats_new();
        weather_tick(
            &mut state,
            &weather_service,
            &mut extra_weather_services,
            page_visible,
        );
        state.dirty |= state.markets.tick(
            &market_service,
            &state.preferences,
            state.page,
            page_visible,
            OffsetDateTime::now_utc().unix_timestamp(),
        );
        // A hardware key can dismiss LG's panel without forwarding its text.
        // Keep the field and draft active, even when dismissal preceded the
        // next physical key event. Back/Return still finish explicitly.
        if text_input_session.mode == text_input::Mode::Panel
            && matches!(state.overlay, Some(Overlay::SystemKeyboard))
            && !video.text_input().is_active()
        {
            press = None;
            state.use_hardware_keyboard();
        }
        text_input_session.sync(
            &video,
            text_input::Mode::for_state(&state, focused, visible),
            webos,
        );
        let async_images_ready = visible && renderer.poll_async_images();
        if async_images_ready {
            state.dirty = true;
        }
        let final_frame = options.frames.is_some_and(|limit| frame + 1 >= limit)
            || (visible
                && options
                    .profile_frames
                    .is_some_and(|limit| presented + 1 >= limit));
        if ((state.dirty || options.profile_frames.is_some()) && visible) || final_frame {
            let compose_started = Instant::now();
            scene = compose_with_renderer(&mut state, &assets, &mut renderer, now);
            let compose_ms = compose_started.elapsed().as_secs_f64() * 1000.;
            let (width, height) = window.drawable_size();
            if width > 0 && height > 0 {
                // Load EGL only on the SDL thread. The empty tracker forces a full
                // baseline frame even if several swaps preceded release detection.
                if let Some(probe) = &release_probe
                    && let Ok(major) = probe.try_recv()
                {
                    release_probe = None;
                    eprintln!("Luma TV release major: {major:?}");
                    partial = egl_damage::PartialUpdate::configure(egl_damage::automatic(major));
                }
                if final_frame && let Some(path) = &options.screenshot {
                    captured = Some(renderer.capture(&scene.draw, path)?);
                }
                let damage = partial.as_ref().and_then(|partial| {
                    if last_drawable != Some(Size::new(width, height)) || async_images_ready {
                        damage_tracker.reset();
                    }
                    let clip_padding = 2. * (1920. / width as f32).max(1080. / height as f32);
                    damage_tracker.compare(&scene.draw, clip_padding, |draw| {
                        if renderer.stats().target == Size::new(width, height) {
                            renderer.damage_bounds(draw)
                        } else {
                            damage::bounds(draw)
                        }
                    });
                    // A capture drew this frame already; keep its window frame whole.
                    if captured.is_some() && final_frame {
                        return None;
                    }
                    let damage = damage_tracker
                        .damage(partial.buffer_age())
                        .map(|rect| renderer::Renderer::damage_pixels(rect, width, height));
                    if let Some(pixels) = damage {
                        partial.set_damage(pixels);
                    }
                    damage
                });
                renderer.render(&scene.draw, width, height, damage);
                redrawn_total += renderer.stats().redrawn_fraction;
                if verify_damage {
                    // Full frames give the baseline difference of the two drawing paths.
                    let report = if damage.is_some() {
                        &mut damage_report
                    } else {
                        &mut full_report
                    };
                    let save = (damage.is_some() && report.1 == 0)
                        .then(|| std::path::Path::new("/tmp/luma-damage-check"));
                    let (differing, largest) =
                        renderer.verify_window(&scene.draw, width, height, save);
                    report.0 += 1;
                    if differing > 0 {
                        report.1 += 1;
                        if damage.is_some() {
                            eprintln!(
                                "Luma damage check: frame {presented}: {differing} pixels differ (max {largest})"
                            );
                        }
                    }
                    report.2 = report.2.max(differing);
                    report.3 = report.3.max(largest);
                }
                let finish_ms = if profile_finish {
                    let started = Instant::now();
                    unsafe { gl::Finish() };
                    started.elapsed().as_secs_f64() * 1000.
                } else {
                    0.
                };
                let swap_started = Instant::now();
                window.gl_swap_window();
                let swap_ms = swap_started.elapsed().as_secs_f64() * 1000.;
                if presented == 0 {
                    first_frame_stats = Some(renderer.stats().clone());
                    startup_stage("first frame");
                    if webos {
                        let stats = renderer.stats();
                        eprintln!(
                            "Luma startup: glass {:.1} ms, {} prepared loads, {} runtime filters",
                            stats.glass_prepare_ms,
                            stats.glass_precomputed_loads,
                            stats.glass_runtime_prepares,
                        );
                        eprintln!(
                            "Luma vector text: {} glyphs, {} text runs, {} KiB glyph geometry, {} KiB GPU text",
                            stats.cached_glyphs,
                            stats.cached_text_runs,
                            stats.glyph_geometry_bytes / 1024,
                            stats.text_geometry_bytes / 1024,
                        );
                    }
                }
                presented += 1;
                if startup_inventory_reported
                    && state.error.is_none()
                    && first_ready_frame_stats.is_none()
                {
                    startup_stage("apps ready frame");
                    preload::finish();
                    // LUMA_IDLE_PREPARE=0 turns idle preparation off, for comparisons.
                    drawer_artwork_due =
                        webos && std::env::var("LUMA_IDLE_PREPARE").as_deref() != Ok("0");
                    first_ready_frame_stats = Some(renderer.stats().clone());
                }
                if options.profile_frames.is_some() {
                    profile.record(
                        Instant::now(),
                        renderer.stats().cpu_submission_ms,
                        final_frame && options.screenshot.is_some(),
                        diagnostics::Frame {
                            interval_ms: 0.,
                            compose_ms,
                            render_ms: renderer.stats().cpu_submission_ms,
                            swap_ms,
                            finish_ms,
                            redrawn: renderer.stats().redrawn_fraction,
                            glyph_ms: renderer.stats().glyph_ms,
                            vector_ms: renderer.stats().vector_load_ms,
                            image_ms: renderer.stats().image_load_ms,
                        },
                    );
                }
                let drawable = Size::new(width, height);
                if last_drawable != Some(drawable) {
                    if options.diagnostics.is_some() {
                        eprintln!(
                            "Luma drawable: {}x{}, density {:.3}x",
                            width,
                            height,
                            drawable.scale()
                        );
                    }
                    last_drawable = Some(drawable);
                }
                if partial.is_some() {
                    damage_tracker.remember(std::mem::take(&mut scene.draw));
                }
            }
            state.dirty = false;
        }
        frame += 1;
        if final_frame {
            running = false;
        }
        if foreground.failed(Instant::now())
            && let Some(end_registration) = &end_registration
        {
            // Fall back to the restart sam does for an unregistered Home: remember that and
            // end the registration, which quits Luma so sam starts it afresh.
            eprintln!(
                "Luma lifecycle: a relaunch did not bring Luma to the front; creating {}",
                platform::HOME_LIFECYCLE_OFF
            );
            if let Err(error) = platform::disable_home_lifecycle(
                std::path::Path::new(platform::HOME_LIFECYCLE_OFF),
                env!("CARGO_PKG_VERSION"),
            ) {
                eprintln!("Luma lifecycle: {error}");
            }
            end_registration();
        }
        // Shadow textures seen in recent frames are prepared between them, never inside one.
        let idle = visible && !state.animating();
        if idle && let Some(key) = renderer.prepare_idle() {
            damage_tracker.refresh_shadows(
                |draw| renderer.shadow_key(draw) == Some(key),
                damage::bounds,
            );
        }
        if !state.showing_whats_new() && std::mem::take(&mut drawer_artwork_due) {
            let page = std::mem::replace(&mut state.page, state::Page::Apps);
            let visibility = std::mem::replace(&mut state.drawer_visibility, 1.);
            let section = state.section;
            let subpage = state.subpage.take();
            let focus = state.focus.clone();
            let scroll = state.scroll;
            let mut views = view::scene(&state, &assets, now).draw;
            let menu = view::options_menu_draws(&state, &assets);
            views.extend(menu.iter().cloned());
            // Each Settings section as the sidebar opens it.
            state.page = state::Page::Settings;
            state.drawer_visibility = 0.;
            state.scroll = 0.;
            for section in state::SETTINGS_ORDER {
                state.section = section;
                state.focus = state::Target::Sidebar(section);
                views.extend(view::scene(&state, &assets, now).draw);
            }
            // Then each subpage's labels as it first opens. Only labels: their images and
            // logos would compete with the drawer's for the texture budget.
            let mut subpage_labels = Vec::new();
            for (section, subpage) in idle_subpages(&state) {
                state.section = section;
                state.subpage = Some(subpage);
                state.focus = state::Target::Sidebar(section);
                subpage_labels.extend(
                    view::scene(&state, &assets, now)
                        .draw
                        .into_iter()
                        .filter(|draw| matches!(draw, renderer::Draw::Text(..))),
                );
            }
            state.subpage = None;
            state.page = page;
            state.drawer_visibility = visibility;
            state.section = section;
            state.subpage = subpage;
            state.focus = focus;
            state.scroll = scroll;
            idle_text = view::initial_drawer_labels(&state, &assets).into();
            idle_text.extend(
                menu.into_iter()
                    .filter(|draw| matches!(draw, renderer::Draw::Text(..)))
                    .chain(
                        views
                            .iter()
                            .filter(|draw| matches!(draw, renderer::Draw::Text(..)))
                            .cloned(),
                    )
                    .chain(subpage_labels),
            );
            let paths: Vec<String> = views
                .iter()
                .filter_map(|draw| match draw {
                    renderer::Draw::Image(path, ..) | renderer::Draw::TintedImage(path, ..)
                        if !path.ends_with(".lvec") && !renderer.has_image(path) =>
                    {
                        Some(path.clone())
                    }
                    _ => None,
                })
                .collect();
            if !paths.is_empty() {
                drawer_artwork = Some(preload::decode_in_background(paths));
            }
            drawer_vectors = views
                .iter()
                .filter_map(|draw| match draw {
                    renderer::Draw::Image(path, ..) | renderer::Draw::TintedImage(path, ..)
                        if path.ends_with(".lvec") =>
                    {
                        Some(path.clone())
                    }
                    _ => None,
                })
                .collect();
            // Taken from the end: the drawer's logos first, then each Settings section's.
            drawer_vectors.reverse();
        }
        // A few milliseconds of preparation per idle pass, so a key press never waits long.
        if idle {
            let started = Instant::now();
            while started.elapsed() < Duration::from_millis(4) {
                if let Some(handle) = decoded_icons.pop_front() {
                    if let Some(icon) = handle.upgrade() {
                        renderer.prepare_app_image(&icon);
                    }
                    continue;
                }
                let image = match &drawer_artwork {
                    Some(receiver) => match receiver.try_recv() {
                        Ok(image) => Some(image),
                        Err(std::sync::mpsc::TryRecvError::Empty) => None,
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            drawer_artwork = None;
                            None
                        }
                    },
                    None => None,
                };
                if let Some((path, image)) = image {
                    renderer.adopt_image(path, image);
                } else if let Some(path) = drawer_vectors.pop() {
                    // Logos load on this thread: they become GL buffers.
                    renderer.preload_vector(&path);
                } else if !idle_text.is_empty() && !renderer.text_cache_has_room() {
                    // Further labels would evict the drawer's and sections' prepared ones.
                    idle_text.clear();
                } else if let Some(label) = idle_text.pop_front() {
                    let (width, height) = window.drawable_size();
                    renderer.prepare(std::slice::from_ref(&label), width, height);
                } else {
                    break;
                }
            }
        }
        // Diagnostic scripts can opt into synchronous first-use preparation.
        // Normal startup, inventory refreshes and relaunches never queue it.
        while let Some(page) = next_prewarm(&mut prewarm, &state, visible) {
            if page != state.page {
                let started = Instant::now();
                let current = std::mem::replace(&mut state.page, page);
                let hidden = view::scene(&state, &assets, now);
                state.page = current;
                let (width, height) = window.drawable_size();
                renderer.prepare(&hidden.draw, width, height);
                if webos {
                    eprintln!(
                        "Luma prewarm: {page:?} in {} ms",
                        started.elapsed().as_millis()
                    );
                }
            }
        }
        // Block until input instead of polling at frame rate on idle screens.
        // VSync normally paces animation. Software/headless drivers may reject
        // it, so keep those loops paced too instead of exhausting scripted frame
        // budgets before wall-clock animations can finish.
        let timeout = if !visible {
            250
        } else if state.animating() || options.profile_frames.is_some() {
            animation_wait(vsync, frame_started.elapsed())
        } else if press.is_some()
            || options.frames.is_some()
            || assets.artwork.pending()
            || renderer.has_pending_async_images()
        {
            8
        } else if let Some(wait) = state.home_backdrop_preview_wait() {
            u32::try_from(wait.as_millis()).unwrap_or(50).clamp(8, 80)
        } else if !decoded_icons.is_empty()
            || drawer_artwork.is_some()
            || !drawer_vectors.is_empty()
            || !idle_text.is_empty()
        {
            16
        } else if !prewarm.is_empty() {
            500
        } else {
            100
        };
        queued_event = sdl_events::wait(&mut events, timeout, webos);
    }
    if text_input_session.mode != text_input::Mode::Off {
        video.text_input().stop();
    }
    if !options.script.is_empty() {
        return Err("Frame budget ended before the input script completed".into());
    }
    if let Some(path) = options.dump {
        let ui_text: Vec<String> = (if partial.is_some() {
            damage_tracker.previous()
        } else {
            &scene.draw
        })
        .iter()
        .filter_map(|draw| match draw {
            renderer::Draw::Text(value, ..) => Some(value),
            _ => None,
        })
        .map(|value| state.jellyfin_redact_text(value))
        .collect();
        let state = serde_json::json!({ "page": state.page, "focus": state.focus,
            "preferences": state.preferences.redacted_dump(), "apps": state.apps().iter().map(|a| &a.id).collect::<Vec<_>>(),
            "update_status": state.update_status, "available_update": state.available_update,
            "error": state.error, "scroll": state.scroll, "home_scroll": state.home_scroll, "apps_grid_top": state.apps_grid_top(), "home_row_starts": state.home_row_starts, "jellyfin_status": state.jellyfin_status(), "jellyfin_rows": state.home_rows().iter().map(|row| row.kind.title()).collect::<Vec<_>>(), "content_library_active": state.content_library_active, "content_rows": (0..3).map(|index| state.home_rows().get(index).map(|row| row.items.len()).unwrap_or(0)).collect::<Vec<_>>(), "content_row_counts": (0..3).map(|index| state.content_row_items_len(index)).collect::<Vec<_>>(), "content_row_loading": (0..3).map(|index| state.content_row_loading(index)).collect::<Vec<_>>(), "content_row_errors": (0..3).map(|index| state.content_row_error(index)).collect::<Vec<_>>(), "content_row_totals": (0..3).map(|index| state.content_row_total(index)).collect::<Vec<_>>(), "content_detail": state.content_detail.as_ref().map(|detail| serde_json::json!({"row": detail.row, "item_id": detail.item_id})), "subpage": state.subpage, "modal": state.overlay.is_some(), "weather": state.weather,
            "inventory": state.inventory.apps,
            "discovery": state.discovery, "discovery_launch": state.discovery.launcher.last(),
            "ui_text": ui_text });
        std::fs::write(
            path,
            serde_json::to_vec_pretty(&state).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(path) = options.diagnostics {
        let (width, height) = window.size();
        let (dw, dh) = window.drawable_size();
        let display_mode = window.display_index().ok().and_then(|index| video.current_display_mode(index).ok())
            .map(|mode| serde_json::json!({ "width": mode.w, "height": mode.h, "refresh_hz": mode.refresh_rate }));
        let report = serde_json::json!({
            "logical_layout": Size::HD, "requested_window": requested,
            "window": Size::new(width, height), "drawable": Size::new(dw, dh),
            "display_mode": display_mode,
            "presented_frames": presented,
            "graphics": renderer.info, "last_presented": renderer.stats(), "capture": captured,
            "text_rendering": text_config,
            "startup": { "stages_ms": startup_stages, "first_frame": first_frame_stats,
                "first_ready_frame": first_ready_frame_stats },
            "profile": options.profile_frames.map(|_| profile.summary()),
            "partial_redraw": partial.as_ref().map(egl_damage::PartialUpdate::describe),
            "redrawn_fraction_mean": redrawn_total / presented.max(1) as f64,
            "damage_verify": verify_damage.then(|| serde_json::json!({
                "verified_frames": damage_report.0, "mismatched_frames": damage_report.1,
                "worst_pixels": damage_report.2, "largest_difference": damage_report.3,
                "full_frames": full_report.0, "full_mismatched": full_report.1,
                "full_worst_pixels": full_report.2, "full_largest_difference": full_report.3,
            })),
        });
        std::fs::write(
            path,
            serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn pointer_position(window: &sdl2::video::Window, x: i32, y: i32) -> Option<(f32, f32)> {
    let (width, height) = window.size();
    let scale = (width as f32 / 1920.).min(height as f32 / 1080.);
    if scale <= 0. {
        return None;
    }
    Some((
        (x as f32 - (width as f32 - 1920. * scale) / 2.) / scale,
        (y as f32 - (height as f32 - 1080. * scale) / 2.) / scale,
    ))
}

fn hit(
    controls: &[state::Control],
    window: &sdl2::video::Window,
    x: i32,
    y: i32,
    state: &State,
) -> Option<Target> {
    let (x, y) = pointer_position(window, x, y)?;
    state.hit_test(controls, x, y)
}

/// Every Settings subpage with the section it opens from, for idle preparation.
fn idle_subpages(state: &state::State) -> Vec<(usize, state::Subpage)> {
    use state::Subpage::*;
    use state::{INPUTS_SECTION, SYSTEM_SECTION, WIDGETS_SECTION};
    let mut list: Vec<(usize, state::Subpage)> = [
        Clock,
        ClockFormat,
        TimeFormat,
        Language,
        AppDrawer,
        AppSorting,
        AppDrawerStyle,
        AppSwitcher,
        SwitcherStyle,
    ]
    .into_iter()
    .map(|subpage| (0, subpage))
    .collect();
    list.push((SYSTEM_SECTION, TextRendering));
    list.push((state::REMOTE_SECTION, RemoteShortcut));
    list.extend(
        [
            Greeting,
            DateFormat,
            Weather,
            ShortcutEdit {
                cell: 0,
                draft: Default::default(),
            },
            WeatherLocation,
            Temperature,
            WeatherStyle,
        ]
        .map(|subpage| (WIDGETS_SECTION, subpage)),
    );
    for widget in state.preferences.widgets() {
        if matches!(
            widget.kind(),
            model::HomeWidget::Crypto | model::HomeWidget::Stocks
        ) {
            list.push((WIDGETS_SECTION, Market(widget)));
        }
    }
    for input in &state.inventory.inputs {
        list.push((INPUTS_SECTION, Input(input.id.clone())));
        list.push((INPUTS_SECTION, InputIcons(input.id.clone())));
    }
    list
}
