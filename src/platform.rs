//! Platform workers keep blocking calls off the SDL thread.
//! TV calls originate from this native executable's LS2 connection, not a CLI
//! process trying to impersonate its application identity.
use crate::{
    app_artwork, button_mapper,
    model::{App, Input, Inventory, demo_inventory, valid_app_id},
};
use magic_mapper_runtime::editor::{Reply as MapperReply, Request as MapperRequest};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::{Mutex, mpsc},
    thread,
};

#[path = "platform-install.rs"]
mod installation;
pub(crate) mod quick;
pub(crate) mod status;
#[path = "platform-usb.rs"]
mod usb;

pub const APP_ID: &str = "com.ecklf.luma";
pub const HOME_ID: &str = "com.webos.app.home";
pub const FULL_HOME_ID: &str = "com.webos.app.fullhome";

pub fn is_home_id(id: &str) -> bool {
    matches!(id, HOME_ID | FULL_HOME_ID)
}

/// Keep the window surface and SAM lifecycle identity aligned with the executed Home app.
fn home_identity(executable: Option<&std::path::Path>, metadata: Option<&Value>) -> &'static str {
    if let Some(executable) = executable {
        if executable == std::path::Path::new("/usr/bin/com.webos.app.fullhome") {
            return FULL_HOME_ID;
        }
        if executable == std::path::Path::new(LG_HOME_EXE) {
            return HOME_ID;
        }
    }
    if metadata.is_some_and(|value| {
        ["nid", "appId"]
            .iter()
            .any(|key| value.get(key).and_then(Value::as_str) == Some(FULL_HOME_ID))
    }) {
        FULL_HOME_ID
    } else {
        HOME_ID
    }
}

/// Derive the identity from SAM's actual launch, never from a saved preference.
pub fn home_id() -> &'static str {
    let executable = std::env::current_exe().ok();
    let metadata = std::env::args()
        .nth(1)
        .and_then(|arg| serde_json::from_str::<Value>(&arg).ok());
    home_identity(executable.as_deref(), metadata.as_ref())
}
/// LG's Home executable. A root integration may bind-mount Luma over it, so sam starts Luma
/// under LG's own Home manifest and LS2 role (lifecycle v2, keep-alive, no sam restart).
pub const LG_HOME_EXE: &str = "/usr/bin/com.webos.app.home";

/// Whether this process runs in place of LG's Home executable.
pub fn runs_as_lg_home() -> bool {
    std::env::current_exe().is_ok_and(|exe| {
        exe == std::path::Path::new(LG_HOME_EXE)
            || exe == std::path::Path::new("/usr/bin/com.webos.app.fullhome")
    })
}

/// A staged Home (webOS 10/11) falls back to restarting per Home key when registration
/// failed to bring it forward. The marker records the failing Luma version, so a different
/// release can retry without leaving users permanently on the restart path.
#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
pub const HOME_LIFECYCLE_OFF: &str = "/var/lib/luma-home/no-lifecycle";

#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
pub fn home_lifecycle_disabled(path: &std::path::Path, version: &str) -> bool {
    match std::fs::read(path) {
        // Legacy markers were empty and could survive many releases. Retry once; a failed
        // foreground check writes the current version before ending the registration.
        Ok(marker) if marker.is_empty() => {
            eprintln!("Luma lifecycle: retrying registration after a legacy fallback");
            false
        }
        Ok(marker) => match serde_json::from_slice::<Value>(&marker)
            .ok()
            .and_then(|value| value.get("version")?.as_str().map(str::to_owned))
            .filter(|value| !value.is_empty())
        {
            Some(failed_version) if failed_version != version => {
                eprintln!(
                    "Luma lifecycle: retrying registration after fallback in {failed_version} (now {version})"
                );
                false
            }
            Some(_) => true,
            // Unknown or damaged markers must not silently bypass the safety fallback.
            None => {
                eprintln!("Luma lifecycle: unreadable fallback marker contents; keeping fallback");
                true
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => {
            eprintln!("Luma lifecycle: cannot read fallback marker: {error}; keeping fallback");
            true
        }
    }
}

#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
pub fn disable_home_lifecycle(path: &std::path::Path, version: &str) -> std::io::Result<()> {
    std::fs::write(path, json!({"version": version}).to_string())
}

/// Whether a relaunch actually brought a staged Home (webOS 10/11) to the front. Only the
/// compositor's focus or remote input counts: SDL_ShowWindow emits Shown by itself, so Shown
/// and Restored say nothing about whether the raise reached the screen.
#[derive(Debug, Default)]
pub struct ForegroundCheck {
    deadline: Option<std::time::Instant>,
}

impl ForegroundCheck {
    pub const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

    /// A relaunch arrived. `in_front`: Luma was already focused and visible, so nothing to check.
    pub fn relaunched(&mut self, now: std::time::Instant, in_front: bool) {
        if !in_front {
            self.deadline = Some(now + Self::TIMEOUT);
        }
    }

    /// The compositor focused Luma, or remote input reached it.
    pub fn confirmed(&mut self) {
        self.deadline = None;
    }

    /// Whether a pending relaunch has failed by `now`. Reports each failure once.
    pub fn failed(&mut self, now: std::time::Instant) -> bool {
        let failed = self.deadline.is_some_and(|deadline| now >= deadline);
        if failed {
            self.deadline = None;
        }
        failed
    }
}

/// Identity for a direct lifecycle-v2 connection. A staged LG Home keeps its separate
/// root/app-ID registration path; ordinary launches always use Luma's own identity.
#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
pub fn direct_lifecycle_id(as_home: bool, replaces_lg_home: bool) -> Option<&'static str> {
    if !as_home {
        Some(APP_ID)
    } else if replaces_lg_home {
        Some(home_id())
    } else {
        None
    }
}

/// What sam asks of a registered app, from one lifecycle reply. Only TV builds register.
#[cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Switcher(crate::switcher::Destination),
    /// Bring the running instance to the front instead of a restart.
    Relaunch,
    /// Exit.
    Close,
}

impl Lifecycle {
    /// Lifecycle v2 (`registerApp`) names the event in `event`; v1 (`registerNativeApp`) in
    /// `message`. Other replies (`registered`, `pause`, keep-alive) need no action.
    #[cfg_attr(
        not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
        allow(dead_code)
    )]
    pub fn from_reply(reply: &Value) -> Option<Self> {
        let name = reply
            .get("event")
            .or_else(|| reply.get("message"))
            .and_then(Value::as_str)?;
        match name {
            "relaunch" => {
                Some(crate::switcher::requested(reply).map_or(Self::Relaunch, Self::Switcher))
            }
            "close" => Some(Self::Close),
            _ => None,
        }
    }
}

/// Directory holding assets/, lib/ and splash.png: next to the executable, or the installed
/// package when the executable runs in place of LG's Home.
pub fn install_dir() -> Result<std::path::PathBuf, String> {
    static DIRECTORY: std::sync::OnceLock<Result<std::path::PathBuf, String>> =
        std::sync::OnceLock::new();
    DIRECTORY
        .get_or_init(|| {
            let executable = std::env::current_exe().map_err(|error| error.to_string())?;
            installation::find_directory(&executable, installation::directories())
        })
        .clone()
}

pub fn redirect_to_home() -> Result<bool, String> {
    thread::spawn(redirect_launch)
        .join()
        .map_err(|_| "Home launch worker failed".to_string())?
}

fn redirect_launch() -> Result<bool, String> {
    let Some(target) = launch_target(|file| std::fs::read_to_string(file).ok(), host_home_target)
    else {
        return Ok(false);
    };
    call(
        "luna://com.webos.applicationManager/launch",
        json!({"id":target}),
    )?;
    Ok(true)
}

fn launch_target(
    read: impl Fn(&str) -> Option<String>,
    host: impl FnOnce() -> Option<String>,
) -> Option<String> {
    // The root-only integration mounts this marker with its native Home
    // manifest, or writes it to /var/run on webOS 5/6, where it mounts this
    // executable over LG's (a tile's jail sees /usr/bin without that mount).
    // A normal tile launch then opens that same instance instead of starting
    // a second renderer writing the same preferences.
    let marked = |file| read(file).is_some_and(|marker| marker.trim() == APP_ID);
    let target = if marked("/var/run/luma-home") {
        read("/var/run/luma-home-target").unwrap_or_else(|| HOME_ID.into())
    } else if marked("/usr/palm/applications/com.webos.app.home/.luma-home") {
        HOME_ID.into()
    } else if marked("/usr/palm/applications/com.webos.app.fullhome/.luma-home") {
        FULL_HOME_ID.into()
    } else {
        host()?
    };
    is_home_id(target.trim()).then(|| target.trim().to_owned())
}

/// SAM jails can omit /etc/starfish-release. Read the host's copy once on a
/// worker when the local release is unavailable, including Home Chooser launches.
pub fn webos_major() -> Option<u8> {
    let local = std::fs::read_to_string("/etc/starfish-release").ok();
    release_major(local.as_deref(), || {
        let reply = call(
            "luna://org.webosbrew.hbchannel.service/exec",
            json!({"command":"head -c 256 /etc/starfish-release"}),
        )
        .ok()?;
        Some(reply["stdoutString"].as_str()?.to_owned())
    })
}

fn release_major(local: Option<&str>, host: impl FnOnce() -> Option<String>) -> Option<u8> {
    fn parse(release: &str) -> Option<u8> {
        let mut words = release.split_whitespace();
        words.find(|word| *word == "release")?;
        let (major, rest) = words.next()?.split_once('.')?;
        rest.starts_with(|c: char| c.is_ascii_digit())
            .then_some(())?;
        major.parse().ok()
    }
    local
        .and_then(parse)
        .or_else(|| host().as_deref().and_then(parse))
}

#[test]
fn jailed_release_detection_falls_back_to_the_host() {
    for local in [None, Some(""), Some("release"), Some("release 5.invalid")] {
        for (host, expected) in [
            (
                "Rockhopper release 4.10.2-29 (goldilocks2-grampians)\n",
                Some(4),
            ),
            ("Rockhopper release 5.6.2", Some(5)),
            ("release 11.2", Some(11)),
            ("unknown", None),
        ] {
            assert_eq!(release_major(local, || Some(host.into())), expected);
        }
        assert_eq!(release_major(local, || None), None);
    }
    assert_eq!(release_major(Some("release 4.4.3"), || panic!()), Some(4));
}

fn host_home_target() -> Option<String> {
    // An EIM launch can be jailed with a private /var/run. Check the
    // host's live marker, not a possibly inactive saved Home configuration.
    let command = format!(
        r#"if [ "$(cat /var/run/luma-home 2>/dev/null)" = "{APP_ID}" ]; then cat /var/run/luma-home-target; fi"#
    );
    let uri = "luna://org.webosbrew.hbchannel.service/exec";
    let payload = json!({"command":command});
    // Don't hold up an ordinary tile launch for a full inventory timeout.
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    let reply =
        crate::luna::call_with_timeout(uri, &payload, std::time::Duration::from_millis(800));
    #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
    let reply = raw_call(uri, &payload);
    Some(
        reply.and_then(checked_response).ok()?["stdoutString"]
            .as_str()?
            .to_owned(),
    )
}

// These operations share the TV helper's nonblocking shortcut lock. Keep
// them on one FIFO so an automatic check cannot race the next edit.
pub enum ButtonJob {
    Editor(button_mapper::Job),
    Shortcut(String),
}

pub enum Request {
    Refresh,
    RefreshInputs,
    Launch(String),
    /// Launch for a content item with adapter-built parameters (validated object, <= 8 KiB).
    LaunchContent {
        app_id: String,
        params: serde_json::Value,
    },
    Uninstall(String),
    /// Read (`None`) or change Luma's TV input registration.
    TvInput(Option<bool>),
}
/// Installed apps delivered immediately once `listApps` succeeds.
/// `inputs` is `None` on TV refreshes (inputs and USB storage arrive in a
/// separate `Response::Inputs` update with `input_generation`) and `Some` on desktop previews.
#[derive(Clone, Debug)]
pub struct InventoryUpdate {
    pub apps: Vec<App>,
    pub inputs: Option<Vec<Input>>,
    pub input_generation: Option<u64>,
}

pub enum Response {
    Inventory(Result<InventoryUpdate, String>),
    Clock(Option<bool>),
    Inputs {
        generation: u64,
        result: Result<Vec<Input>, String>,
    },
    Launched {
        id: String,
        result: Result<(), String>,
    },
    Uninstalled {
        id: String,
        result: Result<(), String>,
    },
    ButtonMapper(button_mapper::Job, MapperReply),
    MapperArmed {
        paired: bool,
        revision: u64,
        target: bool,
    },
    Shortcut(Result<String, String>),
    TvInput {
        request: Option<bool>,
        result: Result<bool, String>,
    },
}

#[derive(Clone)]
struct InputTrigger {
    sender: mpsc::SyncSender<()>,
    next_id: std::sync::Arc<std::sync::atomic::AtomicU64>,
    requested: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl InputTrigger {
    /// Allocate a strictly newer generation before sending an apps-only
    /// `Response::Inventory`, so the worker cannot publish it before the apps reply.
    fn reserve(&self) -> u64 {
        self.next_id
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
            + 1
    }

    /// Publish a reserved generation to the inputs worker and wake it (coalescing bursts).
    fn submit(&self, generation: u64) {
        self.requested
            .fetch_max(generation, std::sync::atomic::Ordering::AcqRel);
        let _ = self.sender.try_send(());
    }

    /// Allocate and immediately submit a new input refresh generation.
    fn request(&self) -> u64 {
        let generation = self.reserve();
        self.submit(generation);
        generation
    }
}

/// Adapter launch parameters stay bounded JSON objects across the worker boundary.
fn valid_content_launch_params(params: &serde_json::Value) -> bool {
    params.is_object() && params.to_string().len() <= 8192
}

pub struct Platform {
    sender: mpsc::Sender<Request>,
    clock: mpsc::SyncSender<()>,
    inputs: Option<InputTrigger>,
    buttons: mpsc::SyncSender<ButtonJob>,
    pub receiver: mpsc::Receiver<Response>,
    pub webos: bool,
    input_changed: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Platform {
    pub fn new(webos: bool) -> Self {
        let (sender, requests) = mpsc::channel();
        let (responses, receiver) = mpsc::channel();
        // A slow locale service must not stall SDL, inventory or app launches. Coalesce
        // foreground events into at most one follow-up read while a request is running.
        let (clock, refreshes) = mpsc::sync_channel(1);
        if webos {
            let replies = responses.clone();
            thread::spawn(move || {
                while refreshes.recv().is_ok() {
                    let format = clock_format();
                    if replies.send(Response::Clock(format)).is_err() {
                        break;
                    }
                }
            });
        }
        // Discovery and test actions can wait for a remote press or a network
        // reply. Keep the app launcher responsive while the mapper waits.
        let (buttons, jobs) = mpsc::sync_channel::<ButtonJob>(4);
        let button_replies = responses.clone();
        thread::spawn(move || {
            let mut desktop_shortcut = String::from("off");
            let mut preview = button_mapper::Preview::desktop();
            while let Ok(job) = jobs.recv() {
                let response = match job {
                    ButtonJob::Editor(job) => {
                        let result = if webos {
                            button_mapper_call(&job, &button_replies)
                        } else if let Some(digest) = &job.startup {
                            preview.change_startup(digest)
                        } else if let Some(reset) = &job.reset {
                            let reply = preview.reset(reset);
                            if reply.as_ref().is_ok_and(|r| r["stale"] != true) {
                                desktop_shortcut = "off".into();
                            }
                            reply
                        } else {
                            if matches!(job.request, MapperRequest::Stop) {
                                desktop_shortcut = "off".into();
                            }
                            let mut result = preview.handle(&job.request);
                            if matches!(job.request, MapperRequest::Status)
                                && let Ok(value) = &mut result
                                && value["status"]["active"] == true
                            {
                                value["shortcut"] = json!(desktop_shortcut);
                            }
                            result
                        };
                        Response::ButtonMapper(job, result)
                    }
                    ButtonJob::Shortcut(button) => Response::Shortcut(if webos {
                        remote_shortcut(&button)
                    } else {
                        if button != "status" {
                            desktop_shortcut = button;
                        }
                        Ok(desktop_shortcut.clone())
                    }),
                };
                if button_replies.send(response).is_err() {
                    break;
                }
            }
        });
        let input_changed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
        if webos {
            let changed = input_changed.clone();
            // Subscribe from the native process, off the SDL and inventory threads.
            // Coalesce bursts rather than queueing one inventory request per event.
            thread::spawn(move || {
                if let Err(error) = crate::luna::subscribe(
                    None,
                    "luna://com.webos.service.eim/getAllInputStatus",
                    &json!({"subscribe": true}),
                    std::time::Duration::from_secs(4),
                    move |reply| {
                        if reply.get("returnValue").and_then(Value::as_bool) == Some(true)
                            && reply.get("devices").is_some_and(Value::is_array)
                        {
                            changed.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    },
                ) {
                    eprintln!("Luma input subscription: {error}; using periodic refresh");
                }
            });
        }
        // Inputs and USB storage run on their own worker so slow or failing
        // EIM/USB calls never hold up the app list or app launches.
        let inputs = if webos {
            let mut storage = usb::Storage::default();
            Some(spawn_inputs_worker(responses.clone(), move || {
                input_inventory(&mut storage)
            }))
        } else {
            None
        };
        spawn_platform_worker(webos, requests, responses, inputs.clone(), apps_inventory);
        Self {
            sender,
            clock,
            inputs,
            buttons,
            receiver,
            webos,
            input_changed,
        }
    }

    pub fn send(&self, request: Request) {
        if matches!(request, Request::RefreshInputs)
            && let Some(inputs) = &self.inputs
        {
            inputs.request();
        } else {
            let _ = self.sender.send(request);
        }
    }

    pub fn refresh_inputs(&self) -> u64 {
        if let Some(inputs) = &self.inputs {
            inputs.request()
        } else {
            let _ = self.sender.send(Request::RefreshInputs);
            0
        }
    }

    pub fn refresh_clock(&self) {
        let _ = self.clock.try_send(());
    }

    pub fn send_buttons(&self, job: ButtonJob) -> Result<(), ButtonJob> {
        self.buttons.try_send(job).map_err(|error| match error {
            mpsc::TrySendError::Full(job) | mpsc::TrySendError::Disconnected(job) => job,
        })
    }

    pub fn take_input_changed(&self) -> bool {
        self.input_changed
            .swap(false, std::sync::atomic::Ordering::Relaxed)
    }
}

/// Homebrew remains the privilege boundary for normal app jails. Each argument is shell-quoted
/// independently; there is no interpreter source and no untrusted command name.
fn helper_command(operation: &str, arguments: &[String]) -> Result<String, String> {
    let executable = install_dir()?.join("luma-helper");
    let quote = |text: &str| format!("'{}'", text.replace('\'', "'\\''"));
    let mut parts = vec![quote(&executable.to_string_lossy()), quote(operation)];
    parts.extend(arguments.iter().map(|argument| quote(argument)));
    Ok(parts.join(" "))
}

/// Quote for the exec service's shell and systemd's ExecStart environment expansion. Shell
/// quoting alone does not protect `$` variables inside the embedded installer script.
/// Doubling dollars works on older TV systemd versions without --expand-environment=no.
/// Leave `%` untouched: systemd-run passes ExecStart over D-Bus, not through unit-file parsing.
fn update_argument(value: &str) -> String {
    let escaped = value.replace('$', "$$");
    format!("'{}'", escaped.replace('\'', "'\\''"))
}

/// Hands a downloaded, verified update to `tv/self-update.sh`, run as root through Homebrew
/// Channel's exec in its own systemd unit: exec ends its children when the call returns, and the
/// install closes Luma.
pub fn start_update(
    release: &crate::update::Release,
    attempt: &str,
    ipk: &std::path::Path,
) -> Result<(), String> {
    let directory = install_dir()?;
    let command = format!(
        "systemd-run --unit=luma-update-{} --collect /bin/sh -c {} self-update {} {} {} {} {}",
        attempt,
        update_argument(include_str!("../tv/self-update.sh")),
        update_argument(&ipk.to_string_lossy()),
        update_argument(&release.sha256),
        update_argument(&release.version),
        update_argument(&directory.to_string_lossy()),
        update_argument(attempt),
    );
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": command}),
    )?;
    // systemd-run prints nothing on stdout once the unit started; only its exit status counts.
    // A transport error can be ambiguous: the worker preserves the IPK and observes the result.
    for key in ["returnCode", "exitCode"] {
        if let Some(code) = envelope.get(key)
            && code != 0
            && code != "0"
        {
            let stderr = envelope.get("stderrString").and_then(Value::as_str);
            return Err(format!(
                "The installer could not be started ({key}={code}): {}",
                output_excerpt(stderr.unwrap_or(""))
            ));
        }
    }
    Ok(())
}

/// Read only the root-owned result; the caller matches its unguessable attempt ID.
pub fn update_result_for(
    attempt: Option<&str>,
) -> Result<Option<crate::update::InstallResult>, String> {
    let file = match attempt {
        Some(id) if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {
            format!("result.{id}.json")
        }
        Some(_) => return Err("Invalid update attempt".into()),
        None => "result.json".into(),
    };
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({
            "command": format!("cat /var/lib/luma-update/{file} 2>/dev/null || true")
        }),
    )?;
    let output = envelope
        .get("stdoutString")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if output.is_empty() {
        return Ok(None);
    }
    serde_json::from_str(output)
        .map(Some)
        .map_err(|e| format!("Invalid installer result: {e}"))
}

/// Reads or changes whether LG lists Luma as a TV input, through the packaged native helper
/// (`luma-helper tv-input`). It verifies LG's input list itself and rolls back an unlisted add.
fn tv_input(request: Option<bool>) -> Result<bool, String> {
    let command = helper_command(
        "tv-input",
        &[match request {
            None => "status",
            Some(true) => "enable",
            Some(false) => "disable",
        }
        .to_owned()],
    )?;
    helper_setting(command, "registered")?
        .as_bool()
        .ok_or_else(|| "Invalid TV input status".into())
}

fn button_mapper_argument(request: &MapperRequest) -> Result<String, String> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    if matches!(request, MapperRequest::Uninstall) {
        return Err("Uninstall is unavailable in Luma.".into());
    }
    let bytes = serde_json::to_vec(request).map_err(|_| "Invalid button mapper request.")?;
    // The helper caps its single base64 argument at 96 KiB.
    if bytes.len() > 72 * 1024 {
        return Err("The mapping is too large.".into());
    }
    Ok(STANDARD.encode(bytes))
}

fn button_mapper_call(job: &button_mapper::Job, replies: &mpsc::Sender<Response>) -> MapperReply {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let request = &job.request;
    let argument = if job.prefetch {
        STANDARD.encode(br#"{"prefetch":true}"#)
    } else if let Some(digest) = &job.startup {
        STANDARD.encode(json!({"startup":digest}).to_string())
    } else if let Some(reset) = &job.reset {
        STANDARD.encode(json!({"reset":reset}).to_string())
    } else {
        button_mapper_argument(request)?
    };
    let reply = mapper_exchange(request, job.prefetch, argument)?;
    if let MapperRequest::Discover { target } = request
        && reply["armed"] == true
    {
        let id = reply["requestId"]
            .as_str()
            .ok_or("Invalid button mapper response.")?;
        replies
            .send(Response::MapperArmed {
                paired: job.paired,
                revision: job.revision,
                target: *target,
            })
            .map_err(|_| "Mapper unavailable")?;
        // Keep both calls on the same worker so another capture cannot
        // replace this one between arming and reading its result.
        return mapper_exchange(
            request,
            false,
            STANDARD.encode(json!({"capture":id}).to_string()),
        );
    }
    Ok(reply)
}

fn mapper_exchange(request: &MapperRequest, prefetch: bool, argument: String) -> MapperReply {
    #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
    let _ = (request, prefetch);
    let command =
        helper_command("button-mapper", &[argument]).map_err(|_| "Cannot find the Luma helper.")?;
    let payload = json!({"command":command});
    let uri = "luna://org.webosbrew.hbchannel.service/exec";
    // A timeout may follow a committed change. Never replay a mutation.
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    let response = crate::luna::call_with_timeout(
        uri,
        &payload,
        std::time::Duration::from_secs(if prefetch {
            2
        } else if matches!(request, MapperRequest::Test(_)) {
            45
        } else {
            30
        }),
    );
    #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
    let response = raw_call(uri, &payload);
    button_mapper_response(response)
}

fn button_mapper_response(response: MapperReply) -> MapperReply {
    // Exec errors may echo a private URL or a complete configuration. Only
    // display known helper messages, even when the TV refuses the call.
    let envelope = response.and_then(checked_response).map_err(|error| {
        if error == "The TV service timed out" {
            "The TV service timed out"
        } else {
            "Check that Homebrew Channel has root access."
        }
    })?;
    let result = command_reply(&envelope).map_err(|error| match error.as_str() {
        button_mapper::MAPPER_BLOCKED
        | button_mapper::SETUP_REQUIRED
        | "The action failed."
        | "The button is already mapped."
        | "Start the mapper before discovering a button."
        | "Another shortcut change is in progress"
        | "cancelled"
        | "remote_missing"
        | "unsupported"
        | "ir_busy"
        | "timeout" => error,
        _ => "Magic Mapper could not complete the request.".to_owned(),
    })?;
    if result["ok"] != true {
        return Err("Invalid button mapper response.".into());
    }
    Ok(result)
}

fn remote_shortcut(button: &str) -> Result<String, String> {
    let valid = |value: &str| {
        crate::web_settings::SHORTCUT_OPTIONS
            .iter()
            .any(|&(key, _)| key == value)
    };
    if button != "status" && !valid(button) {
        return Err("Invalid remote shortcut".into());
    }
    let command = helper_command("shortcut-setting", &[button.to_owned()])?;
    helper_setting(command, "button")?
        .as_str()
        .filter(|v| matches!(*v, "conflict" | "blocked" | "inactive") || valid(v))
        .map(str::to_owned)
        .ok_or_else(|| "Invalid shortcut status".into())
}

fn helper_setting(command: String, field: &str) -> Result<Value, String> {
    let payload = json!({"command": command});
    // Up to three EIM calls of at most 4 s each: longer than the default Luna timeout.
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    let envelope = crate::luna::call_with_timeout(
        "luna://org.webosbrew.hbchannel.service/exec",
        &payload,
        std::time::Duration::from_secs(20),
    );
    #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
    let envelope = raw_call("luna://org.webosbrew.hbchannel.service/exec", &payload);
    inventory_payload(&envelope.and_then(checked_response)?, field)
}

/// Protect launcher identities and vendor system namespaces, never titles.
/// Conservatively includes removable vendor apps until firmware provides a
/// reliable cross-version removability flag.
pub fn can_uninstall(id: &str) -> bool {
    valid_app_id(id)
        && !id.starts_with(crate::model::CUSTOM_TILE_PREFIX)
        && !crate::scroll_preview::is_placeholder(id)
        && !["com.webos.", "com.palm.", "com.lge."]
            .iter()
            .any(|prefix| id.starts_with(prefix))
        && !matches!(
            id,
            APP_ID
                | HOME_ID
                | "com.luma.native"
                | "com.luma.launcher"
                | "com.luma.launcher.native"
                | "org.webosbrew.hbchannel"
                | "org.webosbrew.hbchannel.service"
                | "org.webosbrew.homechooser"
        )
}

pub fn uninstall_request(id: &str) -> Result<(&'static str, Value), String> {
    if !can_uninstall(id) {
        return Err("This application is protected from deletion".into());
    }
    // The elevated helper subscribes to normal remove and waits for status 31.
    // Homebrew's uninstall uses dev/remove, which rejects Content Store apps.
    // Send once: an ambiguous timeout must never automatically retry a mutation.
    Ok((
        "luna://com.webos.appInstallService/remove",
        json!({"id": id, "subscribe": true}),
    ))
}

/// Use the unfiltered inventory: a hidden/system app must not look uninstalled
/// merely because it would be excluded from Luma's visible catalogue.
pub fn inventory_confirms_removal(apps: &Value, id: &str) -> Result<bool, String> {
    let apps = apps
        .as_array()
        .filter(|apps| apps.len() <= 1000)
        .ok_or("Invalid app inventory while confirming deletion")?;
    let mut present = false;
    for app in apps {
        let app_id = app
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| valid_app_id(id))
            .ok_or("Incomplete app inventory while confirming deletion")?;
        present |= app_id == id;
    }
    Ok(!present)
}

fn raw_call(uri: &str, payload: &Value) -> Result<Value, String> {
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    let response = crate::luna::call(uri, payload);
    #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
    let response: Result<Value, String> = {
        let _ = (uri, payload);
        Err("Native Luna services are only available in an ARM webOS build".into())
    };
    response
}

/// Desktop-only inventory fixture for scripted visual/regression captures. Gated
/// behind `review-discovery` and never read by the TV inventory path.
#[cfg(feature = "review-discovery")]
fn desktop_inventory_with_test_apps(webos: bool) -> Inventory {
    let mut inventory = demo_inventory();
    if !webos && let Ok(raw) = std::env::var("LUMA_TEST_INSTALLED_APPS") {
        apply_test_installed_apps(&mut inventory, &raw);
    }
    inventory
}

#[cfg(not(feature = "review-discovery"))]
fn desktop_inventory_with_test_apps(_webos: bool) -> Inventory {
    demo_inventory()
}

#[cfg(feature = "review-discovery")]
fn apply_test_installed_apps(inventory: &mut Inventory, raw: &str) {
    if raw.len() > 8192 {
        return;
    }
    let mut apps = Vec::new();
    let mut seen = HashSet::new();
    for entry in raw.split(',').take(64) {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let (id, explicit_title) = match entry.split_once('=') {
            Some((id, title)) => (id.trim(), Some(title.trim())),
            None => (entry, None),
        };
        if !valid_app_id(id) || !seen.insert(id.to_owned()) {
            continue;
        }
        let known = crate::discovery::playback::PLAYBACK_APPS
            .iter()
            .find(|app| app.app_id == id)
            .map(|app| app.app_name);
        let title: String = explicit_title
            .filter(|title| !title.is_empty())
            .or(known)
            .unwrap_or(id)
            .chars()
            .filter(|character| !character.is_control())
            .take(120)
            .collect();
        let title = title.trim();
        let title = if title.is_empty() { id } else { title };
        apps.push(App::new(id, title));
    }
    if !apps.is_empty() {
        inventory.apps = apps;
    }
}

fn call(uri: &str, payload: Value) -> Result<Value, String> {
    raw_call(uri, &payload)
        .and_then(checked_response)
        .map_err(|error| {
            let error = format!("{uri}: {error}");
            eprintln!("Luma TV service: {error}");
            error
        })
}

fn checked_response(value: Value) -> Result<Value, String> {
    if value.get("returnValue").and_then(Value::as_bool) != Some(true) {
        return Err(value
            .get("errorText")
            .and_then(Value::as_str)
            .unwrap_or("The TV denied this action")
            .chars()
            .take(240)
            .collect());
    }
    Ok(value)
}

fn inventory_read(uri: &str, field: &str) -> Result<Value, String> {
    inventory_read_with_payload(uri, field, json!({}))
}

fn inventory_read_with_payload(uri: &str, field: &str, payload: Value) -> Result<Value, String> {
    // In place of LG's Home, Luma holds LG Home's LS2 role and asks sam/EIM itself: an early
    // root integration can bring this Home up long before Homebrew's service starts (~21 s vs
    // ~51 s into a cold boot). A refused call answers at once and falls back below.
    if runs_as_lg_home()
        && let Ok(response) = call(uri, payload.clone())
        && let Some(value) = response.get(field)
    {
        return Ok(value.clone());
    }
    // Fixed inventory commands use Homebrew's elevated service.
    // Use the same one-reply invocation as the web launcher, without guessing
    // CLI behavior from a firmware-version string.
    let envelope = hbchannel_exec_luna(uri, &payload)?;
    inventory_payload(&envelope, field).map_err(|error| {
        let error = format!("{uri}: {error}");
        eprintln!("Luma TV inventory: {error}");
        error
    })
}

fn hbchannel_exec_luna(uri: &str, payload: &Value) -> Result<Value, String> {
    let payload = payload.to_string().replace('\'', "'\\''");
    let command = format!(
        "if [ \"$(id -u)\" = 0 ]; then /usr/bin/luna-send -n 1 -w 4000 {uri} '{payload}'; else printf '%s\\n' '{{\"returnValue\":false,\"errorText\":\"Homebrew Channel needs root access\"}}'; fi"
    );
    call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": command}),
    )
}

pub fn read_app_icons(source: &app_artwork::Source) -> Result<Vec<Vec<u8>>, String> {
    if !cfg!(feature = "webos") {
        return Err("Installed artwork is only read on TV builds".into());
    }
    let command = helper_command(
        "read-app-icon",
        &[serde_json::to_string(source).map_err(|e| e.to_string())?],
    )?;
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": command}),
    )?;
    let icons = inventory_payload(&envelope, "icons")?;
    let mut remaining = app_artwork::MAX_FILE;
    icons
        .as_array()
        .ok_or("Invalid installed icon reply")?
        .iter()
        .map(|value| {
            let hex = value.as_str().ok_or("Invalid installed icon data")?;
            if hex.len() % 2 != 0 || hex.len() / 2 > remaining {
                return Err("Installed icon reply exceeds its size limit".into());
            }
            remaining -= hex.len() / 2;
            hex.as_bytes()
                .chunks_exact(2)
                .map(|pair| {
                    let digit = |b: u8| {
                        (b as char)
                            .to_digit(16)
                            .ok_or("Invalid installed icon encoding")
                    };
                    Ok((digit(pair[0])? * 16 + digit(pair[1])?) as u8)
                })
                .collect()
        })
        .collect()
}

/// Called only on a paired preview worker, never on SDL. Keep display pixels out of logs.
pub fn capture_display() -> Result<Vec<u8>, String> {
    if !cfg!(all(
        feature = "webos",
        target_os = "linux",
        target_arch = "arm"
    )) {
        return Err("Display capture requires an ARM webOS build".into());
    }
    let reply = if luma_tv_helper::system::System::uid(&luma_tv_helper::system::Tv) == 0 {
        luma_tv_helper::capture::display(&luma_tv_helper::system::Tv)?
    } else {
        capture_display_via_helper()?
    };
    display_jpeg(&reply)
}

fn capture_display_helper_once() -> Result<Value, String> {
    let command = helper_command("capture-display", &[])?;
    // Do not use call(): its generic error logger could print captured pixel data.
    let envelope = raw_call(
        "luna://org.webosbrew.hbchannel.service/exec",
        &json!({"command": command}),
    )?;
    command_reply(&envelope).map_err(|_| {
        format!(
            "Display capture helper failed: {}",
            output_excerpt(
                envelope["stderrString"]
                    .as_str()
                    .unwrap_or("No helper diagnostic")
            )
        )
    })
}

type CaptureJob = (
    Box<dyn FnOnce() -> Result<Value, String> + Send>,
    mpsc::SyncSender<Result<Value, String>>,
);

struct CaptureWorker {
    generation: u64,
    sender: mpsc::Sender<CaptureJob>,
}

/// Run helper-backed display captures on one persistent worker so per-request
/// web threads reuse its thread-local Luna connection instead of opening a new
/// connection for every preview frame.
fn capture_display_via_helper() -> Result<Value, String> {
    static WORKER: Mutex<(u64, Option<CaptureWorker>)> = Mutex::new((0, None));
    run_on_persistent_worker(&WORKER, capture_display_helper_once)
}

fn run_on_persistent_worker(
    worker: &Mutex<(u64, Option<CaptureWorker>)>,
    task: impl FnOnce() -> Result<Value, String> + Send + 'static,
) -> Result<Value, String> {
    let (generation, sender) = {
        let mut state = worker.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = state.1.as_ref() {
            (existing.generation, existing.sender.clone())
        } else {
            let (tx, rx) = mpsc::channel::<CaptureJob>();
            thread::Builder::new()
                .name("luma-display-capture".into())
                .spawn(move || {
                    while let Ok((job, reply)) = rx.recv() {
                        let _ = reply.send(job());
                    }
                })
                .map_err(|error| format!("Display capture worker failed to start: {error}"))?;
            state.0 = state.0.wrapping_add(1);
            let generation = state.0;
            state.1 = Some(CaptureWorker {
                generation,
                sender: tx.clone(),
            });
            (generation, tx)
        }
    };
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    if sender.send((Box::new(task), reply_tx)).is_err() {
        let mut state = worker.lock().unwrap_or_else(|e| e.into_inner());
        if state.1.as_ref().is_some_and(|w| w.generation == generation) {
            state.1 = None;
        }
        return Err("Display capture worker stopped".to_owned());
    }
    match reply_rx.recv() {
        Ok(result) => result,
        Err(_) => {
            let mut state = worker.lock().unwrap_or_else(|e| e.into_inner());
            if state.1.as_ref().is_some_and(|w| w.generation == generation) {
                state.1 = None;
            }
            Err("Display capture worker stopped".to_owned())
        }
    }
}

fn display_jpeg(reply: &Value) -> Result<Vec<u8>, String> {
    let hex = reply["jpeg"]
        .as_str()
        .ok_or("Missing display capture JPEG")?;
    if hex.len() % 2 != 0 || hex.len() / 2 > luma_tv_helper::capture::MAX_JPEG {
        return Err("Display capture exceeds its size limit".into());
    }
    let bytes: Vec<u8> = hex
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let digit = |b: u8| {
                (b as char)
                    .to_digit(16)
                    .ok_or("Invalid display capture encoding")
            };
            Ok((digit(pair[0])? * 16 + digit(pair[1])?) as u8)
        })
        .collect::<Result<_, String>>()?;
    use image::ImageDecoder;
    let decoder = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(&bytes))
        .map_err(|_| "Invalid display capture JPEG")?;
    if decoder.dimensions()
        != (
            luma_tv_helper::capture::WIDTH,
            luma_tv_helper::capture::HEIGHT,
        )
    {
        return Err("Unexpected display capture dimensions".into());
    }
    Ok(bytes)
}

fn output_excerpt(output: &str) -> String {
    output
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control())
        .take(320)
        .collect()
}

fn inventory_payload(envelope: &Value, field: &str) -> Result<Value, String> {
    let response = command_reply(envelope)?;
    response
        .get(field)
        .cloned()
        .ok_or_else(|| format!("Missing TV inventory field: {field}"))
}

fn command_reply(envelope: &Value) -> Result<Value, String> {
    let stdout = envelope
        .get("stdoutString")
        .and_then(Value::as_str)
        .unwrap_or("");
    let stderr = envelope
        .get("stderrString")
        .and_then(Value::as_str)
        .unwrap_or("");
    let failure = |reason: &str| {
        format!(
            "{reason}; stdout: {}; stderr: {}",
            output_excerpt(stdout),
            output_excerpt(stderr),
        )
    };
    for key in ["returnCode", "exitCode"] {
        if let Some(code) = envelope.get(key)
            && code != 0
            && code != "0"
        {
            return Err(failure(&format!(
                "Homebrew inventory command failed ({key}={code})"
            )));
        }
    }
    if stdout.trim().is_empty() {
        return Err(failure("Homebrew returned no inventory"));
    }
    if stdout.len() > 2 * 1024 * 1024 {
        return Err("Homebrew inventory exceeds the 2 MiB limit".into());
    }
    // Parse an entire JSON object, including pretty-printed multi-line replies.
    // A stream parser permits CLI timing text after that object; a preamble can
    // precede its opening brace. Never mistake a nested one-line app for a reply.
    let start = stdout
        .find('{')
        .ok_or_else(|| failure("Homebrew inventory contains no JSON object"))?;
    let response = serde_json::Deserializer::from_str(&stdout[start..])
        .into_iter::<Value>()
        .next()
        .ok_or_else(|| failure("Homebrew inventory contains no JSON reply"))?
        .map_err(|error| {
            failure(&format!(
                "Homebrew inventory JSON could not be parsed: {error}"
            ))
        })?;
    if !response.is_object() || !response.get("returnValue").is_some_and(Value::is_boolean) {
        return Err(failure("Homebrew inventory JSON is not a Luna response"));
    }
    checked_response(response)
}

const TV_LOCALE_INFO_PATH: &str = "/var/luna/preferences/localeInfo";
const MAX_LOCALE_INFO_BYTES: usize = 64 * 1024;

fn tv_clock_from_locale_file_bytes(bytes: &[u8]) -> Option<bool> {
    if bytes.len() > MAX_LOCALE_INFO_BYTES {
        return None;
    }
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let locale_info = value.get("localeInfo").filter(|info| info.is_object())?;
    crate::model::tv_hour_24(locale_info)
}

/// Synchronously read the TV's world-readable `localeInfo` file with a 64 KiB cap.
fn tv_clock_from_file(path: &std::path::Path) -> Option<bool> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_LOCALE_INFO_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    tv_clock_from_locale_file_bytes(&bytes)
}

/// Read on a worker, including for a cold App Switcher with no launcher state.
pub(crate) fn clock_format() -> Option<bool> {
    tv_clock_from_file(std::path::Path::new(TV_LOCALE_INFO_PATH)).or_else(tv_clock)
}

fn read_tv_clock(
    direct: impl FnOnce() -> Result<Value, String>,
    elevated: impl FnOnce() -> Result<Value, String>,
) -> Option<bool> {
    let locale_info = |reply: Result<Value, String>| {
        reply
            .ok()?
            .get("settings")?
            .get("localeInfo")
            .filter(|info| info.is_object())
            .cloned()
    };
    let info = locale_info(direct()).or_else(|| locale_info(elevated()))?;
    crate::model::tv_hour_24(&info)
}

/// The TV's clock format. webOS 4 lets public apps read `localeInfo`; where a firmware
/// does not (or omits `settings.localeInfo`), Homebrew's elevated service asks instead.
fn tv_clock() -> Option<bool> {
    let uri = "luna://com.webos.settingsservice/getSystemSettings";
    let payload = json!({"keys": ["localeInfo"]});
    let clock = read_tv_clock(
        || call(uri, payload.clone()),
        || command_reply(&hbchannel_exec_luna(uri, &payload)?),
    );
    eprintln!("Luma TV clock: {clock:?}");
    clock
}

pub(crate) fn recent_call(command: &crate::recents::Command) -> Result<Value, String> {
    let (uri, payload) = command.request()?;
    // The native process uses its own authenticated Homebrew connection, as
    // inventory does. Fixed operations only; no app-ID impersonation or retries
    // of mutations after an ambiguous timeout. LG owns close/keep-alive policy.
    let envelope = hbchannel_exec_luna(uri, &payload)?;
    command_reply(&envelope)
}

fn spawn_platform_worker(
    webos: bool,
    requests: mpsc::Receiver<Request>,
    responses: mpsc::Sender<Response>,
    inputs_worker: Option<InputTrigger>,
    mut read_apps: impl FnMut() -> Result<Vec<App>, String> + Send + 'static,
) {
    thread::spawn(move || {
        let mut desktop_inventory = desktop_inventory_with_test_apps(webos);
        let mut desktop_tv_input = false;
        while let Ok(request) = requests.recv() {
            let response = match request {
                Request::Refresh => {
                    if let Some(inputs) = &inputs_worker {
                        if !refresh_tv_inventory(&responses, inputs, &mut read_apps) {
                            break;
                        }
                        continue;
                    }
                    Response::Inventory(Ok(InventoryUpdate {
                        apps: desktop_inventory.apps.clone(),
                        inputs: Some(desktop_inventory.inputs.clone()),
                        input_generation: None,
                    }))
                }
                Request::RefreshInputs => {
                    if let Some(inputs) = &inputs_worker {
                        inputs.request();
                        continue;
                    }
                    Response::Inputs {
                        generation: 0,
                        result: Ok(desktop_inventory.inputs.clone()),
                    }
                }
                Request::Uninstall(id) => {
                    // Validate again at the worker boundary, not just in the UI.
                    let result = uninstall_request(&id).and_then(|(_, _)| {
                        if webos {
                            let command =
                                helper_command("uninstall-app", std::slice::from_ref(&id))?;
                            #[cfg(all(
                                feature = "webos",
                                target_os = "linux",
                                target_arch = "arm"
                            ))]
                            let result = crate::luna::call_with_timeout(
                                "luna://org.webosbrew.hbchannel.service/exec",
                                &json!({"command": command}),
                                std::time::Duration::from_secs(20),
                            );
                            #[cfg(not(all(
                                feature = "webos",
                                target_os = "linux",
                                target_arch = "arm"
                            )))]
                            let result = raw_call(
                                "luna://org.webosbrew.hbchannel.service/exec",
                                &json!({"command": command}),
                            );
                            let result = result
                                .and_then(checked_response)
                                .and_then(|envelope| command_reply(&envelope))
                                .map(|_| ());
                            if let Err(error) = result {
                                // A lost completion reply does not imply the mutation
                                // failed. Reconcile against complete inventory reads,
                                // never by issuing the uninstall a second time.
                                let mut confirmed = false;
                                for attempt in 0..3 {
                                    if attempt > 0 {
                                        thread::sleep(std::time::Duration::from_millis(500));
                                    }
                                    let check = inventory_read(
                                        "luna://com.webos.applicationManager/listApps",
                                        "apps",
                                    )
                                    .and_then(|apps| inventory_confirms_removal(&apps, &id));
                                    match check {
                                        Ok(true) => {
                                            confirmed = true;
                                            break;
                                        }
                                        Ok(false) => {}
                                        Err(read_error) => {
                                            eprintln!("Luma uninstall inventory: {read_error}");
                                            break;
                                        }
                                    }
                                }
                                if confirmed { Ok(()) } else { Err(error) }
                            } else {
                                Ok(())
                            }
                        } else {
                            desktop_inventory.apps.retain(|app| app.id != id);
                            Ok(())
                        }
                    });
                    Response::Uninstalled { id, result }
                }
                Request::LaunchContent { app_id, params } => {
                    let result = if webos {
                        if crate::scroll_preview::is_placeholder(&app_id) {
                            Err("Scroll preview cards cannot be launched".into())
                        } else if app_id.starts_with("luma.usb.") {
                            usb::launch(&app_id)
                        } else if !valid_app_id(&app_id) {
                            Err("Invalid application identifier".into())
                        } else if !valid_content_launch_params(&params) {
                            Err("Invalid content launch parameters".into())
                        } else {
                            call(
                                "luna://com.webos.applicationManager/launch",
                                json!({"id": app_id, "params": params}),
                            )
                            .map(|_| ())
                        }
                    } else if !valid_app_id(&app_id) {
                        Err("Invalid application identifier".into())
                    } else if !valid_content_launch_params(&params) {
                        Err("Invalid content launch parameters".into())
                    } else {
                        Ok(())
                    };
                    Response::Launched { id: app_id, result }
                }
                Request::Launch(id) => {
                    let result = if webos {
                        if crate::scroll_preview::is_placeholder(&id) {
                            Err("Scroll preview cards cannot be launched".into())
                        } else if id.starts_with("luma.usb.") {
                            usb::launch(&id)
                        } else if !valid_app_id(&id) {
                            Err("Invalid application identifier".into())
                        } else {
                            call(
                                "luna://com.webos.applicationManager/launch",
                                json!({"id": id}),
                            )
                            .map(|_| ())
                        }
                    } else {
                        Ok(())
                    };
                    Response::Launched { id, result }
                }
                Request::TvInput(request) => Response::TvInput {
                    request,
                    result: if webos {
                        tv_input(request)
                    } else {
                        // Desktop previews keep the registration in memory, never a TV's.
                        if let Some(enable) = request {
                            desktop_tv_input = enable;
                        }
                        Ok(desktop_tv_input)
                    },
                },
            };
            if responses.send(response).is_err() {
                break;
            }
        }
    });
}

fn spawn_inputs_worker(
    responses: mpsc::Sender<Response>,
    mut read_inputs: impl FnMut() -> Result<Vec<Input>, String> + Send + 'static,
) -> InputTrigger {
    let (sender, receiver) = mpsc::sync_channel::<()>(1);
    let next_id = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let requested = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let worker_requested = requested.clone();
    thread::spawn(move || {
        let mut completed = 0u64;
        while receiver.recv().is_ok() {
            loop {
                let generation = worker_requested.load(std::sync::atomic::Ordering::Acquire);
                if generation <= completed {
                    break;
                }
                let result = read_inputs();
                completed = generation;
                if responses
                    .send(Response::Inputs { generation, result })
                    .is_err()
                {
                    return;
                }
            }
        }
    });
    InputTrigger {
        sender,
        next_id,
        requested,
    }
}

/// Deliver installed apps as soon as `listApps` returns; trigger inputs and USB
/// storage afterwards so slow or failing EIM/USB calls never block the app list.
fn refresh_tv_inventory(
    responses: &mpsc::Sender<Response>,
    inputs: &InputTrigger,
    read_apps: impl FnOnce() -> Result<Vec<App>, String>,
) -> bool {
    match read_apps() {
        Ok(apps) => {
            let generation = inputs.reserve();
            if responses
                .send(Response::Inventory(Ok(InventoryUpdate {
                    apps,
                    inputs: None,
                    input_generation: Some(generation),
                })))
                .is_err()
            {
                return false;
            }
            inputs.submit(generation);
            true
        }
        Err(error) => responses.send(Response::Inventory(Err(error))).is_ok(),
    }
}

fn apps_inventory() -> Result<Vec<App>, String> {
    let apps = normalize_apps(&inventory_read(
        "luna://com.webos.applicationManager/listApps",
        "apps",
    )?)?;
    eprintln!("Luma TV inventory: {} apps", apps.len());
    Ok(apps)
}

pub fn switcher_inputs() -> Result<Vec<Input>, String> {
    input_inventory(&mut usb::Storage::default())
}

pub fn switcher_switch(input: &Input) -> Result<(), String> {
    if input.is_usb_storage() {
        return usb::launch(&input.id);
    }
    call(
        "luna://com.webos.applicationManager/launch",
        json!({"id":input.id}),
    )
    .map(drop)
}

fn input_inventory(storage: &mut usb::Storage) -> Result<Vec<Input>, String> {
    let mut inputs = inventory_read("luna://com.webos.service.eim/getAllInputStatus", "devices")
        .and_then(|raw| normalize_inputs(&raw))?;
    inputs.extend_from_slice(storage.refresh());
    Ok(inputs)
}

fn title(value: Option<&str>, fallback: &str) -> String {
    let clean: String = value
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect();
    if clean.trim().is_empty() {
        fallback.into()
    } else {
        clean.trim().into()
    }
}

fn breezyfin_launch_version(value: &Value) -> Option<u32> {
    value
        .as_u64()
        .and_then(|version| u32::try_from(version).ok())
}

fn manifest_launch_version(manifest: &Value, expected_id: &str) -> Option<u32> {
    if manifest.get("id").and_then(Value::as_str) != Some(expected_id) {
        return None;
    }
    manifest
        .get("breezyfinLaunchVersion")
        .and_then(breezyfin_launch_version)
}

fn read_breezyfin_launch_version_via_helper(source: &app_artwork::Source) -> Result<bool, String> {
    if !cfg!(feature = "webos") {
        return Err("Installed app metadata is only read on TV builds".into());
    }
    let command = helper_command(
        "read-app-meta",
        &[serde_json::to_string(source).map_err(|e| e.to_string())?],
    )?;
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": command}),
    )?;
    inventory_payload(&envelope, "breezyfinLaunchV1")?
        .as_bool()
        .ok_or_else(|| "Invalid installed metadata reply".into())
}

fn read_breezyfin_launch_version(source: &app_artwork::Source) -> Option<u32> {
    if let Some(manifest) = app_artwork::local_manifest(source) {
        return manifest_launch_version(&manifest, &source.id);
    }
    if runs_as_lg_home() {
        return None;
    }
    read_breezyfin_launch_version_via_helper(source)
        .ok()
        .and_then(|exact_v1| exact_v1.then_some(1))
}

fn normalize_apps_with(
    raw: &Value,
    mut read_breezyfin_marker: impl FnMut(&app_artwork::Source) -> Option<u32>,
) -> Result<Vec<App>, String> {
    let entries = raw
        .as_array()
        .filter(|a| a.len() <= 1000)
        .ok_or("Invalid app inventory")?;
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for entry in entries {
        let Some(id) = entry
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| valid_app_id(id))
        else {
            continue;
        };
        let live = id == "com.webos.app.livetv";
        let visible = entry.get("visible");
        if id == APP_ID
            || id == "com.luma.native"
            || id == "com.luma.launcher"
            || id == "com.luma.launcher.native"
            || is_home_id(id)
            || id.starts_with("com.webos.app.hdmi")
            || id.starts_with("com.webos.app.externalinput.")
            || (!live && entry["noDisplay"] == true)
            || (!live && (visible == Some(&json!(false)) || visible == Some(&json!("false"))))
            || (!live
                && ["com.webos.", "com.palm.", "com.lge."]
                    .iter()
                    .any(|prefix| id.starts_with(prefix))
                && visible != Some(&json!(true)))
            || !seen.insert(id)
        {
            continue;
        }
        let mut app = App::new(id, &title(entry.get("title").and_then(Value::as_str), id));
        let source = app_artwork::Source::new(id, entry);
        if id == crate::discovery::playback::BREEZYFIN_APP_ID {
            app.breezyfin_launch_version = match entry.get("breezyfinLaunchVersion") {
                Some(value) => breezyfin_launch_version(value),
                None => read_breezyfin_marker(&source),
            };
        }
        app.icon = Some(source);
        apps.push(app);
    }
    apps.sort_by_key(|a| a.title.to_lowercase());
    Ok(apps)
}

pub fn normalize_apps(raw: &Value) -> Result<Vec<App>, String> {
    normalize_apps_with(raw, read_breezyfin_launch_version)
}

// Use the same exact identities in inventory and history. Physical sources
// belong on the Inputs row where visibility settings and launch routing apply.
pub(crate) fn physical_port(id: &str) -> Option<(&'static str, u8)> {
    let (suffix, kind) = if let Some(n) = id.strip_prefix("com.webos.app.hdmi") {
        (n, "HDMI")
    } else {
        (id.strip_prefix("com.webos.app.externalinput.av")?, "AV")
    };
    if !(1..=2).contains(&suffix.len())
        || suffix.starts_with('0')
        || !suffix.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((kind, suffix.parse().ok()?))
}

pub fn normalize_inputs(raw: &Value) -> Result<Vec<Input>, String> {
    let entries = raw
        .as_array()
        .filter(|a| a.len() <= 128)
        .ok_or("Invalid input inventory")?;
    let mut inputs = Vec::new();
    for entry in entries {
        let Some(id) = entry.get("appId").and_then(Value::as_str) else {
            continue;
        };
        let Some((kind, number)) = physical_port(id) else {
            continue;
        };
        if entries
            .iter()
            .filter(|e| e.get("appId").and_then(Value::as_str) == Some(id))
            .count()
            != 1
        {
            continue;
        }
        if entry
            .get("id")
            .is_some_and(|v| v != &format!("{kind}_{number}"))
        {
            continue;
        }
        if entry
            .get("port")
            .is_some_and(|v| v != &json!(number) && v != &number.to_string())
        {
            continue;
        }
        let port = format!("{kind} {number}");
        let hdmi = kind == "HDMI";
        inputs.push(Input {
            id: id.into(),
            title: title(entry.get("label").and_then(Value::as_str), &port),
            port,
            signal: hdmi
                .then(|| entry.get("hdmiSignalExist").and_then(Value::as_bool))
                .flatten(),
            // Some firmware reports `connected: true` for every existing port;
            // `hdmiPlugIn` is the actual cable state where it is provided.
            connected: hdmi
                .then(|| entry.get("hdmiPlugIn").and_then(Value::as_bool))
                .flatten()
                .or_else(|| entry.get("connected").and_then(Value::as_bool)),
        });
    }
    Ok(inputs)
}

#[cfg(test)]
mod button_mapper_tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    fn job(request: MapperRequest, paired: bool) -> button_mapper::Job {
        let mut session = button_mapper::Session::default();
        session.open();
        let mut job = session.take(paired).unwrap();
        job.request = request;
        job
    }

    #[test]
    fn mapper_worker_retains_preview_edits_across_tv_and_paired_requests() {
        let platform = Platform::new(false);
        let run = |request, paired| {
            assert!(
                platform
                    .send_buttons(ButtonJob::Editor(job(request, paired)))
                    .is_ok()
            );
            let response = platform
                .receiver
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap();
            let Response::ButtonMapper(job, result) = response else {
                panic!("Unexpected platform reply")
            };
            assert_eq!(job.paired, paired);
            result.unwrap()
        };
        run(MapperRequest::Install, false);
        run(
            MapperRequest::Configure(json!({"key":"green","previous":null,"binding":"disabled"})),
            true,
        );
        let status = run(MapperRequest::Status, false);
        assert_eq!(status["status"]["config"]["green"], "disabled");
    }

    #[test]
    fn mapper_status_editor_and_shortcut_share_one_queue() {
        let mut platform = Platform::new(false);
        let (sender, receiver) = mpsc::sync_channel(3);
        platform.buttons = sender;
        assert!(
            platform
                .send_buttons(ButtonJob::Editor(job(MapperRequest::Status, false)))
                .is_ok()
        );
        assert!(
            platform
                .send_buttons(ButtonJob::Editor(job(MapperRequest::Install, false)))
                .is_ok()
        );
        assert!(
            platform
                .send_buttons(ButtonJob::Shortcut("status".into()))
                .is_ok()
        );
        assert!(matches!(receiver.try_recv(), Ok(ButtonJob::Editor(_))));
        assert!(matches!(receiver.try_recv(), Ok(ButtonJob::Editor(_))));
        assert!(matches!(receiver.try_recv(), Ok(ButtonJob::Shortcut(_))));
    }

    #[test]
    fn mapper_worker_returns_unsent_jobs_instead_of_waiting() {
        let mut platform = Platform::new(false);
        let (sender, receiver) = mpsc::sync_channel(1);
        platform.buttons = sender;
        assert!(
            platform
                .send_buttons(ButtonJob::Editor(job(MapperRequest::Status, false)))
                .is_ok()
        );
        let rejected = platform
            .send_buttons(ButtonJob::Editor(job(MapperRequest::Stop, true)))
            .unwrap_err();
        let ButtonJob::Editor(rejected) = rejected else {
            panic!("wrong job")
        };
        assert!(rejected.paired);
        assert!(matches!(rejected.request, MapperRequest::Stop));
        drop(receiver);
        assert!(
            platform
                .send_buttons(ButtonJob::Editor(job(MapperRequest::Status, true)))
                .is_err()
        );
    }

    #[test]
    fn mapper_wire_format_is_bounded_and_errors_never_echo_private_data() {
        let request = MapperRequest::Test(json!({"url":"a'b $(echo bad)"}));
        let arg = button_mapper_argument(&request).unwrap();
        assert!(
            arg.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"+/=".contains(&c))
        );
        assert_eq!(
            STANDARD.decode(arg).unwrap(),
            serde_json::to_vec(&request).unwrap()
        );
        assert!(button_mapper_argument(&MapperRequest::Uninstall).is_err());
        assert!(
            button_mapper_argument(&MapperRequest::Test(json!("x".repeat(72 * 1024)))).is_err()
        );
        let envelope = |reply: Value| {
            Ok(json!({"returnValue":true,"stdoutString":reply.to_string(),"exitCode":0}))
        };
        let success = json!({"returnValue":true,"ok":true,"status":{"active":false}});
        assert_eq!(
            button_mapper_response(envelope(success.clone())).unwrap(),
            success
        );
        for bad in [
            Err("private".to_owned()),
            Ok(json!({"returnValue":false,"errorText":"private"})),
            Ok(json!({"returnValue":true,"stdoutString":"private","stderrString":"private"})),
            envelope(json!({"returnValue":false,"errorText":"private"})),
            envelope(json!({"returnValue":true,"ok":false,"error":"private"})),
        ] {
            assert!(!button_mapper_response(bad).unwrap_err().contains("private"));
        }
        for reason in ["cancelled", "timeout"] {
            let failure = envelope(json!({"returnValue":false,"errorText":reason}));
            assert_eq!(button_mapper_response(failure).unwrap_err(), reason);
        }
    }
}

#[cfg(test)]
mod update_argument_tests {
    use super::*;

    #[test]
    fn display_jpegs_are_bounded_and_require_the_fixed_capture_dimensions() {
        let jpeg = |width, height| {
            let image = image::RgbImage::new(width, height);
            let mut bytes = Vec::new();
            image::codecs::jpeg::JpegEncoder::new(&mut bytes)
                .encode_image(&image)
                .unwrap();
            let hex = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
            (bytes, json!({"jpeg": hex}))
        };
        let (bytes, reply) = jpeg(1024, 576);
        assert_eq!(display_jpeg(&reply).unwrap(), bytes);
        assert!(display_jpeg(&jpeg(1920, 1080).1).is_err());
        for reply in [
            json!({}),
            json!({"jpeg": "f"}),
            json!({"jpeg": "xx"}),
            json!({"jpeg": "ffd8ffd9"}),
            json!({"jpeg": "00".repeat(luma_tv_helper::capture::MAX_JPEG + 1)}),
        ] {
            assert!(display_jpeg(&reply).is_err());
        }
    }

    #[test]
    fn installer_variables_are_escaped_and_printf_formats_are_preserved() {
        let script = include_str!("../tv/self-update.sh");
        let argument = update_argument(script);
        assert!(argument.contains("$${#ATTEMPT}"));
        assert!(argument.contains("$$(date +%T)"));
        assert!(argument.contains("$$IPK"));
        assert!(argument.contains("%s"));
        assert!(!argument.contains("%%s"));
    }

    #[test]
    fn exec_shell_preserves_systemd_escapes_and_argument_boundaries() {
        for value in [
            include_str!("../tv/self-update.sh"),
            "path with 'quotes' and $VARIABLE ${BRACES} $(command) %n %% \\slashes",
        ] {
            let output = std::process::Command::new("/bin/sh")
                .args(["-c", &format!("printf '%s' {}", update_argument(value))])
                .output()
                .unwrap();
            assert!(output.status.success());
            let argument = String::from_utf8(output.stdout).unwrap();
            assert_eq!(argument, value.replace('$', "$$"));
            // systemd reduces each escaped dollar pair, leaving expansion to /bin/sh.
            assert_eq!(argument.replace("$$", "$"), value);
        }
    }
}

#[cfg(test)]
mod home_identity_tests {
    use super::*;
    #[test]
    fn executable_identity_has_priority_over_conflicting_launch_metadata() {
        assert_eq!(
            home_identity(
                Some(std::path::Path::new(LG_HOME_EXE)),
                Some(&json!({"appId": FULL_HOME_ID}))
            ),
            HOME_ID
        );
        assert_eq!(
            home_identity(
                Some(std::path::Path::new("/usr/bin/com.webos.app.fullhome")),
                Some(&json!({"nid": HOME_ID}))
            ),
            FULL_HOME_ID
        );
        assert_eq!(
            home_identity(None, Some(&json!({"appId": FULL_HOME_ID}))),
            FULL_HOME_ID
        );
        assert_eq!(
            home_identity(None, Some(&json!({"nid": FULL_HOME_ID}))),
            FULL_HOME_ID
        );
        assert_eq!(
            home_identity(None, Some(&json!({"nid": "other.app"}))),
            HOME_ID
        );
        assert_eq!(home_identity(None, None), HOME_ID);
    }
    #[test]
    fn jailed_input_launch_uses_only_a_recognized_host_home_target() {
        for id in [HOME_ID, FULL_HOME_ID] {
            assert_eq!(
                launch_target(|_| None, || Some(format!("{id}\n"))).as_deref(),
                Some(id)
            );
        }
        for target in ["", APP_ID, "another.app", "com.webos.app.home\nextra"] {
            assert_eq!(launch_target(|_| None, || Some(target.into())), None);
        }
        assert_eq!(launch_target(|_| None, || None), None);
        assert_eq!(
            launch_target(
                |path| (path == "/var/run/luma-home").then(|| APP_ID.into()),
                || panic!("local marker should win")
            )
            .as_deref(),
            Some(HOME_ID)
        );
    }

    #[test]
    fn both_home_variants_are_hidden_from_application_inventory() {
        let raw = json!([{"id":HOME_ID,"title":"Home","visible":true}, {"id":FULL_HOME_ID,"title":"Home","visible":true}]);
        assert!(normalize_apps(&raw).unwrap().is_empty());
    }
}

#[cfg(test)]
mod content_launch_param_tests {
    use super::*;

    #[test]
    fn content_launch_parameters_must_be_a_bounded_object() {
        assert!(!valid_content_launch_params(&serde_json::Value::Null));
        assert!(!valid_content_launch_params(&json!([])));
        assert!(!valid_content_launch_params(&json!("id")));
        assert!(valid_content_launch_params(&json!({})));
        assert!(valid_content_launch_params(
            &json!({"itemId": "movie-1", "play": true})
        ));
        let oversized = json!({"contentTarget": "x".repeat(8200)});
        assert!(!valid_content_launch_params(&oversized));
    }
}

#[cfg(test)]
mod breezyfin_inventory_tests {
    use super::*;

    const BREEZYFIN: &str = "com.breezyfin.app";

    #[test]
    fn breezyfin_top_level_marker_accepts_only_exact_integer_one() {
        let apps = normalize_apps(&json!([
            {"id": BREEZYFIN, "title": "Breezyfin", "breezyfinLaunchVersion": 1}
        ]))
        .unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].breezyfin_launch_version, Some(1));
        for marker in [
            json!(2),
            json!("1"),
            json!(1.0),
            json!(true),
            json!(null),
            json!([1]),
        ] {
            let apps = normalize_apps(&json!([
                {"id": BREEZYFIN, "title": "Breezyfin", "breezyfinLaunchVersion": marker}
            ]))
            .unwrap();
            assert_ne!(
                apps[0].breezyfin_launch_version,
                Some(1),
                "marker {marker} must not enable item launch"
            );
        }
    }

    #[test]
    fn breezyfin_missing_top_level_marker_reads_manifest_only_for_breezyfin() {
        let mut inspected = None;
        let apps = normalize_apps_with(
            &json!([{"id": BREEZYFIN, "title": "Breezyfin"}]),
            |source| {
                inspected = Some(source.id.clone());
                Some(1)
            },
        )
        .unwrap();
        assert_eq!(inspected.as_deref(), Some(BREEZYFIN));
        assert_eq!(apps[0].breezyfin_launch_version, Some(1));

        // A present invalid marker must not be overridden by a manifest read.
        let apps = normalize_apps_with(
            &json!([{"id": BREEZYFIN, "title": "Breezyfin", "breezyfinLaunchVersion": 2}]),
            |_| panic!("manifest must not be read when the top-level marker is present"),
        )
        .unwrap();
        assert_eq!(apps[0].breezyfin_launch_version, Some(2));

        // Normal apps never read Breezyfin metadata.
        let apps = normalize_apps_with(&json!([{"id": "netflix", "title": "Netflix"}]), |_| {
            panic!("normal apps must not inspect Breezyfin metadata")
        })
        .unwrap();
        assert_eq!(apps[0].breezyfin_launch_version, None);
    }

    #[test]
    fn breezyfin_manifest_marker_requires_matching_id_and_number_one() {
        assert_eq!(
            manifest_launch_version(
                &json!({"id": BREEZYFIN, "breezyfinLaunchVersion": 1}),
                BREEZYFIN
            ),
            Some(1)
        );
        for (manifest, id) in [
            (
                json!({"id": "other.app", "breezyfinLaunchVersion": 1}),
                BREEZYFIN,
            ),
            (
                json!({"id": BREEZYFIN, "breezyfinLaunchVersion": "1"}),
                BREEZYFIN,
            ),
            (
                json!({"id": BREEZYFIN, "breezyfinLaunchVersion": 1.0}),
                BREEZYFIN,
            ),
            (json!({"id": BREEZYFIN}), BREEZYFIN),
            (
                json!({"id": BREEZYFIN, "breezyfinLaunchVersion": 1}),
                "other.app",
            ),
        ] {
            assert_eq!(manifest_launch_version(&manifest, id), None);
        }
        assert_eq!(
            manifest_launch_version(
                &json!({"id": BREEZYFIN, "breezyfinLaunchVersion": 2}),
                BREEZYFIN
            ),
            Some(2)
        );
    }
}

#[cfg(all(test, feature = "review-discovery"))]
mod test_installed_apps_tests {
    use super::*;

    #[test]
    fn parses_safe_entries_known_titles_and_ignores_invalid_input() {
        let mut inventory = demo_inventory();
        let original = inventory.apps.clone();
        apply_test_installed_apps(
            &mut inventory,
            "org.litefin.app,com.ocenfin.app=OcenFin, bad id,,netflix=Netflix",
        );
        let apps: Vec<_> = inventory
            .apps
            .iter()
            .map(|app| (app.id.as_str(), app.title.as_str()))
            .collect();
        assert_eq!(
            apps,
            vec![
                ("org.litefin.app", "Litefin"),
                ("com.ocenfin.app", "OcenFin"),
                ("netflix", "Netflix"),
            ]
        );

        for raw in ["", "  ,, ", "bad id", "=NoId", "bad id,com.webos.x y"] {
            let mut inventory = demo_inventory();
            let before: Vec<_> = inventory.apps.iter().map(|app| app.id.clone()).collect();
            apply_test_installed_apps(&mut inventory, raw);
            let after: Vec<_> = inventory.apps.iter().map(|app| app.id.clone()).collect();
            assert_eq!(
                after, before,
                "invalid fixture {raw:?} must keep demo inventory"
            );
        }

        let mut inventory = demo_inventory();
        apply_test_installed_apps(&mut inventory, "netflix=First,netflix=Second");
        let apps: Vec<_> = inventory
            .apps
            .iter()
            .map(|app| (app.id.as_str(), app.title.as_str()))
            .collect();
        assert_eq!(apps, vec![("netflix", "First")]);

        let mut inventory = demo_inventory();
        apply_test_installed_apps(&mut inventory, &"x".repeat(8193));
        assert_eq!(inventory.apps.len(), original.len());
    }

    #[test]
    fn covers_all_eight_compatible_jellyfin_playback_clients() {
        let mut inventory = demo_inventory();
        apply_test_installed_apps(
            &mut inventory,
            "org.litefin.app,com.breezyfin.app,org.jellyfin.webos,nl.timsas.jellyfin.multiuser,\
             org.moonfin.webos,com.sostk.nativejelly,com.ocenfin.app,app.pelagica.pelagica",
        );
        let installed: Vec<_> = inventory.apps.iter().map(|app| app.id.clone()).collect();
        let compatible = crate::discovery::playback::compatible_jellyfin_apps(&installed, true);
        assert_eq!(compatible.len(), 8);
    }
}

#[cfg(test)]
mod tv_clock_tests {
    use super::*;

    #[test]
    fn falls_back_to_elevated_when_direct_fails_or_omits_locale_info() {
        let british = || {
            Ok(json!({
                "settings": {
                    "localeInfo": {
                        "locales": {"UI": "de-DE", "FMT": "en-GB"},
                        "clock": "locale"
                    }
                },
                "returnValue": true
            }))
        };

        // Direct reply with localeInfo does not call the elevated fallback.
        let mut elevated_called = false;
        assert_eq!(
            read_tv_clock(british, || {
                elevated_called = true;
                Err("unexpected".into())
            }),
            Some(true)
        );
        assert!(!elevated_called);

        // Direct error falls back to elevated.
        let mut elevated_called = false;
        assert_eq!(
            read_tv_clock(
                || Err("denied".into()),
                || {
                    elevated_called = true;
                    british()
                }
            ),
            Some(true)
        );
        assert!(elevated_called);

        // Direct reply succeeding without settings.localeInfo also falls back to elevated.
        for missing in [
            json!({"settings": {}, "returnValue": true}),
            json!({"settings": {"localeInfo": null}, "returnValue": true}),
            json!({"returnValue": true}),
        ] {
            let mut elevated_called = false;
            assert_eq!(
                read_tv_clock(
                    || Ok(missing),
                    || {
                        elevated_called = true;
                        british()
                    }
                ),
                Some(true)
            );
            assert!(elevated_called);
        }

        // Direct reply with an explicit localeInfo object that names no region does not call elevated.
        let mut elevated_called = false;
        assert_eq!(
            read_tv_clock(
                || Ok(
                    json!({"settings": {"localeInfo": {"locales": {"FMT": "en"}}}, "returnValue": true})
                ),
                || {
                    elevated_called = true;
                    british()
                }
            ),
            None
        );
        assert!(!elevated_called);

        // Both failing yields None.
        assert_eq!(
            read_tv_clock(|| Err("denied".into()), || Err("hbchannel down".into())),
            None
        );
    }

    #[test]
    fn reads_tv_clock_from_locale_file_and_enforces_size_limit() {
        let webos5 = br#"{"localeInfo":{"locales":{"UI":"de-DE","TV":"en-GB","FMT":"en-GB"},"clock":"locale","keyboards":["en","de"],"timezone":""},"country":"DEU"}"#;
        assert_eq!(tv_clock_from_locale_file_bytes(webos5), Some(true));
        let us = br#"{"localeInfo":{"locales":{"UI":"en-US","FMT":"en-US"},"clock":"locale"}}"#;
        assert_eq!(tv_clock_from_locale_file_bytes(us), Some(false));
        assert_eq!(tv_clock_from_locale_file_bytes(b"not json"), None);
        assert_eq!(tv_clock_from_locale_file_bytes(b"{}"), None);
        assert_eq!(
            tv_clock_from_locale_file_bytes(br#"{"localeInfo":null}"#),
            None
        );

        let dir = std::env::temp_dir().join(format!("luma-locale-info-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let valid = dir.join("localeInfo");
        std::fs::write(&valid, webos5).unwrap();
        assert_eq!(tv_clock_from_file(&valid), Some(true));
        assert_eq!(tv_clock_from_file(&dir.join("missing")), None);

        // Files exceeding 64 KiB are rejected without unbounded allocation.
        let oversized = dir.join("oversized");
        let mut big = webos5.to_vec();
        big.resize(MAX_LOCALE_INFO_BYTES + 64, b' ');
        std::fs::write(&oversized, &big).unwrap();
        assert_eq!(tv_clock_from_file(&oversized), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apps_are_delivered_before_slow_inputs_and_usb() {
        let (responses, receiver) = mpsc::channel();
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let expected_inputs = vec![
            Input {
                id: "com.webos.app.hdmi1".into(),
                title: "HDMI 1".into(),
                port: "HDMI 1".into(),
                connected: Some(true),
                signal: Some(true),
            },
            Input {
                id: "luma.usb.0123456789abcdef".into(),
                title: "Movies".into(),
                port: "USB".into(),
                connected: Some(true),
                signal: None,
            },
        ];
        let worker_inputs = expected_inputs.clone();
        let inputs = spawn_inputs_worker(responses.clone(), move || {
            let _ = started_tx.send(());
            release_rx.recv().unwrap();
            Ok(worker_inputs.clone())
        });

        let apps = vec![
            App::new("youtube.leanback.v4", "YouTube"),
            App::new("netflix", "Netflix"),
        ];
        assert!(refresh_tv_inventory(&responses, &inputs, || Ok(
            apps.clone()
        )));

        // Apps must arrive immediately while the inputs/USB worker is still blocked.
        let first = receiver
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        let Response::Inventory(Ok(update)) = first else {
            panic!("Expected apps-only inventory response first");
        };
        assert_eq!(update.apps.len(), apps.len());
        assert_eq!(update.apps[0].id, "youtube.leanback.v4");
        assert!(update.inputs.is_none());
        let expected_gen = update.input_generation.unwrap();

        // Inputs worker has started but has not delivered yet.
        started_rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        assert!(matches!(
            receiver.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));

        // Unblock inputs/USB and confirm they arrive in a separate follow-up update.
        release_tx.send(()).unwrap();
        let second = receiver
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        let Response::Inputs {
            generation,
            result: Ok(inputs_reply),
        } = second
        else {
            panic!("Expected inputs response after apps");
        };
        assert_eq!(generation, expected_gen);
        assert_eq!(inputs_reply, expected_inputs);
    }

    #[test]
    fn failing_inputs_do_not_block_or_retry_apps_and_failing_apps_skip_inputs() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        // 1. Failing inputs/USB still deliver apps first and never retry listApps.
        let (responses, receiver) = mpsc::channel();
        let app_calls = Arc::new(AtomicUsize::new(0));
        let inputs =
            spawn_inputs_worker(responses.clone(), || Err("The TV service timed out".into()));
        let app_calls_ref = app_calls.clone();
        assert!(refresh_tv_inventory(&responses, &inputs, || {
            app_calls_ref.fetch_add(1, Ordering::SeqCst);
            Ok(vec![App::new("youtube.leanback.v4", "YouTube")])
        }));
        let first = receiver
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        assert!(matches!(
            first,
            Response::Inventory(Ok(ref u))
                if u.apps.len() == 1 && u.inputs.is_none() && u.input_generation == Some(1)
        ));
        let second = receiver
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        assert!(matches!(
            second,
            Response::Inputs {
                generation: 1,
                result: Err(_)
            }
        ));
        assert_eq!(app_calls.load(Ordering::SeqCst), 1);

        // 2. Failing listApps reports an inventory error and does not trigger inputs/USB.
        let (responses, receiver) = mpsc::channel();
        let input_calls = Arc::new(AtomicUsize::new(0));
        let input_calls_ref = input_calls.clone();
        let inputs = spawn_inputs_worker(responses.clone(), move || {
            input_calls_ref.fetch_add(1, Ordering::SeqCst);
            Ok(vec![])
        });
        assert!(refresh_tv_inventory(&responses, &inputs, || {
            Err("The TV service timed out".into())
        }));
        let reply = receiver
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        assert!(matches!(reply, Response::Inventory(Err(_))));
        drop(inputs);
        assert!(
            receiver
                .recv_timeout(std::time::Duration::from_millis(200))
                .is_err()
        );
        assert_eq!(input_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn repeated_refreshes_deliver_apps_before_inputs_in_order() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let (responses, receiver) = mpsc::channel();
        let generation = Arc::new(AtomicUsize::new(0));
        let gen_ref = generation.clone();
        let inputs = spawn_inputs_worker(responses.clone(), move || {
            let n = gen_ref.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(vec![Input {
                id: format!("com.webos.app.hdmi{n}"),
                title: format!("HDMI {n}"),
                port: format!("HDMI {n}"),
                connected: Some(true),
                signal: None,
            }])
        });

        for n in 1..=2 {
            assert!(refresh_tv_inventory(&responses, &inputs, || {
                Ok(vec![App::new(&format!("com.example.app{n}"), "App")])
            }));
            let first = receiver
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap();
            let second = receiver
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap();
            match (first, second) {
                (
                    Response::Inventory(Ok(update)),
                    Response::Inputs {
                        generation,
                        result: Ok(inputs_reply),
                    },
                ) => {
                    assert!(update.inputs.is_none());
                    assert_eq!(update.input_generation, Some(generation));
                    assert_eq!(update.apps[0].id, format!("com.example.app{n}"));
                    assert_eq!(inputs_reply[0].id, format!("com.webos.app.hdmi{n}"));
                }
                _ => panic!("Expected Inventory(apps) followed by Inputs"),
            }
        }
    }

    #[test]
    fn overlapping_reads_coalesce_and_superseded_completions_preserve_backoff() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::{Duration, Instant};

        let (responses, receiver) = mpsc::channel();
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let read_count = Arc::new(AtomicUsize::new(0));
        let read_count_ref = read_count.clone();
        let stale_input = Input {
            id: "com.webos.app.hdmi1".into(),
            title: "Stale".into(),
            port: "HDMI 1".into(),
            connected: Some(false),
            signal: None,
        };
        let stale_reply = stale_input.clone();
        let inputs = spawn_inputs_worker(responses.clone(), move || {
            let n = read_count_ref.fetch_add(1, Ordering::SeqCst) + 1;
            let _ = started_tx.send(n);
            release_rx.recv().unwrap();
            if n == 1 {
                Ok(vec![stale_reply.clone()])
            } else {
                Err("The TV service timed out".into())
            }
        });

        let now = Instant::now();
        let mut refresh = crate::input_refresh::Refresh::default();
        refresh.invalidate(now);
        assert!(refresh.due_with(now, true, || inputs.request()));
        assert_eq!(started_rx.recv_timeout(Duration::from_secs(2)).unwrap(), 1);

        // While periodic read A (gen 1) is still blocked, an apps refresh queues B (gen 2)
        // and an extra trigger queues C (gen 3) — B and C must coalesce into one follow-up read.
        assert!(refresh_tv_inventory(&responses, &inputs, || {
            Ok(vec![App::new("youtube.leanback.v4", "YouTube")])
        }));
        let apps_reply = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        let Response::Inventory(Ok(update)) = apps_reply else {
            panic!("Expected apps update while input read A is blocked");
        };
        assert_eq!(update.input_generation, Some(2));
        refresh.started(2);

        let coalesced_gen = inputs.request();
        assert_eq!(coalesced_gen, 3);
        refresh.started(coalesced_gen);

        // Unblock read A (gen 1): its completion is superseded and must neither publish
        // its stale snapshot nor clear in-flight status / backoff.
        release_tx.send(()).unwrap();
        let reply_a = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        let Response::Inputs {
            generation: gen_a,
            result: res_a,
        } = reply_a
        else {
            panic!("Expected read A completion");
        };
        assert_eq!(gen_a, 1);
        assert!(
            !refresh
                .completed(now + Duration::from_secs(1), gen_a, res_a)
                .unwrap()
        );
        assert!(refresh.take_pending(true).is_none());
        assert!(!refresh.due_with(now + Duration::from_secs(20), true, || inputs.request()));

        // Exactly one coalesced follow-up read runs at generation 3 and fails; backoff applies.
        assert_eq!(started_rx.recv_timeout(Duration::from_secs(2)).unwrap(), 2);
        release_tx.send(()).unwrap();
        let reply_b = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        let Response::Inputs {
            generation: gen_b,
            result: res_b,
        } = reply_b
        else {
            panic!("Expected coalesced read B completion");
        };
        assert_eq!(gen_b, 3);
        assert!(
            refresh
                .completed(now + Duration::from_secs(2), gen_b, res_b)
                .is_err()
        );
        assert!(!refresh.due_with(now + Duration::from_secs(11), true, || inputs.request()));
        assert!(refresh.due_with(now + Duration::from_secs(12), true, || inputs.request()));
        assert_eq!(started_rx.recv_timeout(Duration::from_secs(2)).unwrap(), 3);
        release_tx.send(()).unwrap();
        let _ = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(read_count.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn blocked_inputs_worker_does_not_delay_app_launches() {
        use std::time::Duration;

        let (requests_tx, requests_rx) = mpsc::channel();
        let (responses_tx, receiver) = mpsc::channel();
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let inputs = spawn_inputs_worker(responses_tx.clone(), move || {
            let _ = started_tx.send(());
            release_rx.recv().unwrap();
            Ok(vec![Input {
                id: "com.webos.app.hdmi1".into(),
                title: "HDMI 1".into(),
                port: "HDMI 1".into(),
                connected: Some(true),
                signal: Some(true),
            }])
        });
        spawn_platform_worker(false, requests_rx, responses_tx, Some(inputs), || {
            Ok(vec![App::new("youtube.leanback.v4", "YouTube")])
        });

        requests_tx.send(Request::Refresh).unwrap();
        let first = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(first, Response::Inventory(Ok(ref u)) if u.inputs.is_none()));
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        // Launch an app while the inputs worker is still blocked: it must complete at once.
        requests_tx
            .send(Request::Launch("youtube.leanback.v4".into()))
            .unwrap();
        let second = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(
            second,
            Response::Launched { ref id, result: Ok(()) } if id == "youtube.leanback.v4"
        ));

        // Unblock inputs and confirm they arrive afterwards.
        release_tx.send(()).unwrap();
        let third = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(
            third,
            Response::Inputs {
                generation: 1,
                result: Ok(ref list)
            } if list.len() == 1
        ));
    }

    #[test]
    fn persistent_capture_worker_reuses_one_thread_across_callers_and_recovers() {
        let worker: Mutex<(u64, Option<CaptureWorker>)> = Mutex::new((0, None));
        let first = thread::scope(|scope| {
            scope
                .spawn(|| {
                    run_on_persistent_worker(&worker, || {
                        Ok(json!(format!("{:?}", thread::current().id())))
                    })
                })
                .join()
                .unwrap()
                .unwrap()
        });
        let second = thread::scope(|scope| {
            scope
                .spawn(|| {
                    run_on_persistent_worker(&worker, || {
                        Ok(json!(format!("{:?}", thread::current().id())))
                    })
                })
                .join()
                .unwrap()
                .unwrap()
        });
        assert_eq!(first, second);

        // If the worker stops unexpectedly, the caller gets an error and the next call respawns it.
        let panic_err = run_on_persistent_worker(&worker, || panic!("simulated worker exit"));
        assert!(panic_err.is_err());
        let recovered = run_on_persistent_worker(&worker, || {
            Ok(json!(format!("{:?}", thread::current().id())))
        })
        .unwrap();
        assert_ne!(recovered, first);
    }
}
