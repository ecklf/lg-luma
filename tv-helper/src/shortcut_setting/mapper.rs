//! Serialize launcher ownership changes with the previous shortcut worker.
//! The runtime takes its own transaction lock for each mapper operation.
use super::{
    APP, BUTTON, HOOK, Owner, ROOTS, WORKER, apply, busy, button, guard, helper, hook, legacy,
    owner, reply, saved, stop, text,
};
use crate::{
    Result,
    system::{self, System},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use magic_mapper_runtime::{Runtime, editor::Request};
use magic_mapper_webos::core::Settings;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const STATE: &str = "/var/lib/webosbrew/magic-mapper";
const BLOCKED: &str = "Another remote mapper is active. Check the remote shortcut settings.";
const FAILED: &str = "Magic Mapper could not complete the request.";
const INVALID: &str = "Invalid button mapper request.";

fn script(exe: &str) -> String {
    format!(
        "#!/bin/sh\nif [ -x {exe} ]; then\n  exec {exe} mapper-start >/dev/null 2>&1\nfi\nrm -f \"$0\"\n"
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Hook {
    Missing,
    Legacy,
    Mapper,
    Foreign,
}

fn identify(body: Option<&str>) -> Hook {
    let Some(body) = body else {
        return Hook::Missing;
    };
    for root in ROOTS {
        let exe = format!("{root}/{APP}/luma-helper");
        if body == script(&exe) {
            return Hook::Mapper;
        }
        if body == hook(&exe) {
            return Hook::Legacy;
        }
    }
    Hook::Foreign
}

fn startup(sys: &impl System) -> Result<Hook> {
    Ok(identify(text(sys, HOOK)?.as_deref()))
}

pub(super) fn owns_hook(sys: &impl System) -> Result<bool> {
    Ok(startup(sys)? == Hook::Mapper)
}

fn release(sys: &impl System) -> Result<()> {
    match startup(sys)? {
        Hook::Mapper => system::remove(sys, HOOK),
        Hook::Missing => Ok(()),
        _ => Err(BLOCKED.into()),
    }
}

// A competing input reader blocks configuration and startup, but the
// runtime still permits the verified host to relinquish its own grab.
fn owns_mapper(sys: &impl System) -> Result<bool> {
    Ok(owns_hook(sys)?
        && text(sys, &format!("{STATE}/daemon.lock"))?.as_deref() == Some("66-luma-shortcut"))
}

fn stop_during_conflict(sys: &impl System, runtime: &Runtime) -> Result<Value> {
    // stop rechecks the owner while holding the runtime transaction lock.
    // Leave mappings untouched because check_host refuses edits during a conflict.
    let mut response = runtime.stop().map_err(|_| BLOCKED)?;
    release(sys)?;
    response["status"] = runtime.status().map_err(|_| FAILED)?;
    Ok(response)
}

pub(super) fn connect(sys: &impl System) -> Result<Runtime> {
    system::mkdir(sys, STATE)?;
    #[cfg(test)]
    let runtime = {
        let store = super::path(sys, STATE);
        let host = super::path(sys, "/test-helper");
        Runtime::embedded_preview(store, host)
    };
    #[cfg(not(test))]
    let runtime = Runtime::embedded();
    runtime.map_err(|_| FAILED.to_owned())
}

// The host must not hold its own controller lock in the long-lived child.
pub fn daemon(sys: &impl System) -> Result<Value> {
    system::root(sys)?;
    if !owns_hook(sys)? || !matches!(owner(sys)?, Owner::Local) {
        return Err(BLOCKED.into());
    }
    magic_mapper_runtime::run_embedded_daemon().map_err(|_| FAILED.into())
}

pub fn boot(sys: &impl System) -> Result<Value> {
    system::root(sys)?;
    let _guard = guard(sys)?;
    if !owns_hook(sys)? || !matches!(owner(sys)?, Owner::Local) {
        return Err(BLOCKED.into());
    }
    let runtime = connect(sys)?;
    let old = saved(sys)?;
    // A reboot may interrupt migration between replacing the startup hook
    // and committing the saved shortcut to the mapper.
    enable(sys, &runtime, (old != "off").then_some(old.as_str()))?;
    Ok(json!({"returnValue":true}))
}

fn enable(sys: &impl System, runtime: &Runtime, key: Option<&str>) -> Result<Value> {
    let original = text(sys, HOOK)?;
    let prior = identify(original.as_deref());
    let old = saved(sys)?;
    let had_worker = busy(sys, WORKER)?;
    let legacy = prior == Hook::Legacy || old != "off" || had_worker;
    let new = prior != Hook::Mapper;
    if prior == Hook::Foreign {
        return Err(BLOCKED.into());
    }
    if new || legacy {
        let exe = helper(sys)?;
        // Changing the hook first invalidates any queued shortcut-worker start.
        system::write(sys, HOOK, script(&exe).as_bytes(), 0o755)?;
    }
    let result = (|| {
        if legacy {
            stop(sys)?;
        }
        let response = if let Some(key) = key {
            let response = runtime.luma_shortcut(key).map_err(|_| FAILED)?;
            if response["button"] != key && (new || legacy) {
                return Err("The button is already mapped.".into());
            }
            response
        } else {
            runtime.start().map_err(|_| FAILED)?
        };
        if legacy {
            system::remove(sys, BUTTON)?;
        }
        Ok(response)
    })();
    if result.is_err() && new {
        // Never start the old worker until the embedded daemon released the grab.
        if runtime.status().is_ok_and(|s| s["embedded"] == true) {
            runtime.stop().map_err(|_| FAILED)?;
        }
        release(sys)?;
        // A saved preference alone never authorized a worker or startup hook.
        if let Some(script) = original.filter(|_| prior == Hook::Legacy) {
            system::write(sys, HOOK, script.as_bytes(), 0o755)?;
            if had_worker && old != "off" {
                apply(sys, &old)?;
            }
        }
    }
    result
}

fn shortcut_reply(request: &str, response: &Value) -> Result<Value> {
    let key = response["button"].as_str().ok_or(FAILED)?;
    let allowed = match key {
        "conflict" => true,
        "inactive" => request != "off",
        _ => (button(key) || key == "off") && (request == "status" || key == request),
    };
    if !allowed {
        return Err(FAILED.into());
    }
    Ok(reply(key))
}

pub(super) fn shortcut(sys: &impl System, value: &str) -> Result<Value> {
    let hook = startup(sys)?;
    if hook == Hook::Foreign {
        return Ok(reply("blocked"));
    }
    let old = saved(sys)?;
    let legacy =
        hook != Hook::Mapper && (hook == Hook::Legacy || old != "off" || busy(sys, WORKER)?);
    if legacy && value == "off" {
        apply(sys, "off")?;
        return Ok(reply("off"));
    }
    match owner(sys)? {
        Owner::Standalone | Owner::Conflict if value == "off" && owns_mapper(sys)? => {
            stop_during_conflict(sys, &connect(sys)?)?;
            return Ok(reply("off"));
        }
        Owner::Standalone | Owner::Conflict => return Ok(reply("blocked")),
        Owner::Local => (),
    }
    if hook != Hook::Mapper && old == "off" && matches!(value, "off" | "status") {
        return Ok(reply("off"));
    }
    // A saved file without a hook or worker does not authorize a new grab.
    if value == "status" && hook == Hook::Missing && !busy(sys, WORKER)? {
        return Ok(reply("off"));
    }
    let runtime = connect(sys)?;
    if value == "off" {
        if old != "off" || busy(sys, WORKER)? {
            stop(sys)?;
            system::remove(sys, BUTTON)?;
        }
        let response = runtime.luma_shortcut("off").map_err(|_| FAILED)?;
        // The shortcut is one binding, not the switch for the configured mapper.
        return shortcut_reply(value, &response);
    }
    if value == "status" && hook == Hook::Mapper && old == "off" {
        let response = runtime.luma_shortcut("status").map_err(|_| FAILED)?;
        return shortcut_reply(value, &response);
    }
    if hook != Hook::Mapper && runtime.status().map_err(|_| FAILED)?["config"] != json!({}) {
        // A legacy boot hook must not reactivate unrelated mappings.
        return Ok(reply("conflict"));
    }
    let key = if value == "status" { &old } else { value };
    let response = enable(sys, &runtime, Some(key))?;
    shortcut_reply(value, &response)
}

fn discover(runtime: &Runtime) -> Result<Value> {
    let id = format!(
        "luma-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| FAILED)?
            .as_micros()
    );
    runtime
        .discover(&id)
        .map_err(|_| "Start the mapper before discovering a button.")?;
    capture(runtime, &id, true)
}

fn capture(runtime: &Runtime, id: &str, wait_for_arm: bool) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(140));
        let result = runtime.discovery_result(id).map_err(|_| FAILED)?;
        if wait_for_arm && result["armed"] == true {
            return Ok(result);
        }
        if !wait_for_arm && result["pending"] == true && result["current"] == false {
            return Err("cancelled".into());
        }
        if result["pending"] != true {
            return match result["ok"].as_bool() {
                Some(true) => Ok(result),
                Some(false) => match result["error"].as_str() {
                    Some(
                        reason @ ("cancelled" | "timeout" | "remote_missing" | "unsupported"
                        | "ir_busy"),
                    ) => Err(reason.into()),
                    _ => Err(FAILED.into()),
                },
                _ => Err(FAILED.into()),
            };
        }
    }
    Err("timeout".into())
}

fn piccap(runtime: &Runtime) -> bool {
    runtime.capabilities().is_ok_and(|v| v["piccap"] == true)
}

pub(super) fn status(
    sys: &impl System,
    runtime: &Runtime,
    mut state: Value,
    guard: super::Guard,
    prefetch: bool,
    probe: impl FnOnce(&Runtime) -> bool,
) -> Result<Value> {
    // An app update can leave a pre-1.5 helper running with IR off. Only an
    // explicit Remote visit may restart it and migrate the old receiver setting.
    if state["active"] == true
        && state["installed"] == true
        && state["embedded"] == true
        && let Some(version) = state["version"].as_str()
        && let Some(rest) = version.strip_prefix("1.")
        && let Some(("0" | "1" | "2" | "3" | "4", _)) = rest.split_once('.')
        && owns_mapper(sys)?
    {
        if prefetch {
            return Ok(json!({}));
        }
        state = runtime.restart().map_err(|_| FAILED)?["status"].take();
    }
    // Resolve the shortcut under the same ownership guard, without a second
    // trip through Homebrew Channel after the menu has appeared.
    let mut result = json!({"status":state});
    if state["active"] == true
        && state["installed"] == true
        && let Ok(shortcut) = runtime.luma_shortcut("status")
    {
        result["shortcut"] = shortcut["button"].clone();
    }
    // A slow PicCap service can outlive the caller's timeout. Other Remote
    // reads and edits must be able to acquire the lock in the meantime.
    drop(guard);
    result["piccap"] = json!(probe(runtime));
    Ok(result)
}

fn request(sys: &impl System, command: Request, prefetch: bool) -> Result<Value> {
    if matches!(command, Request::Uninstall) {
        return Err("Uninstall is unavailable in Luma.".into());
    }
    if prefetch && !system::exists(sys, super::DIR) {
        return Ok(json!({}));
    }
    let guard = guard(sys)?;
    let hook = startup(sys)?;
    let legacy = hook == Hook::Legacy || saved(sys)? != "off" || busy(sys, WORKER)?;
    // A normal Status can migrate an old shortcut and start grabbing input.
    // Only the explicit Remote visit may trigger that migration.
    if prefetch && legacy {
        return Ok(json!({}));
    }
    // Report ownership in the same transaction as status. Never open a
    // standalone controller or expose its configuration to the editor.
    let owner = if hook == Hook::Foreign {
        Owner::Conflict
    } else {
        owner(sys)?
    };
    if !matches!(owner, Owner::Local) {
        let ours = owns_mapper(sys)?;
        if matches!(command, Request::Stop) && ours {
            return stop_during_conflict(sys, &connect(sys)?);
        }
        if !matches!(command, Request::Status) {
            return Err(BLOCKED.into());
        }
        // An installed app shares the store even with startup disabled.
        // Resolve that first, including when legacy scripts also exist.
        if matches!(owner, Owner::Standalone) || super::standalone_installed(sys) {
            return Ok(json!({"status":{"conflict":"native","lumaStartup":ours}}));
        }
        let conflict = match legacy::dispatch(sys, "diagnose")? {
            "clear" => "blocked",
            code => code,
        };
        let action = legacy::startup_action(sys);
        return Ok(json!({"status":{"conflict":conflict,"lumaStartup":ours,"startup":action}}));
    }
    let runtime = connect(sys)?;
    if legacy && matches!(command, Request::Stop) {
        if hook != Hook::Mapper {
            apply(sys, "off")?;
            return Ok(json!({"stopped":true,"status":runtime.status().map_err(|_| FAILED)?}));
        }
        stop(sys)?;
        system::remove(sys, BUTTON)?;
    } else if legacy {
        let key = saved(sys)?;
        let mut state = runtime.status().map_err(|_| FAILED)?;
        let explicit = matches!(command, Request::Install | Request::Start);
        let migrate = matches!(command, Request::Status)
            && key != "off"
            && (hook == Hook::Mapper || (hook == Hook::Legacy && state["config"] == json!({})));
        if !explicit && !migrate {
            if matches!(command, Request::Status) {
                state["installed"] = json!(hook == Hook::Mapper);
                return status(sys, &runtime, state, guard, prefetch, piccap);
            }
            return Err(BLOCKED.into());
        }
        // An orphaned preference must not reactivate a shortcut or displace a mapping.
        let orphan = hook == Hook::Missing && !busy(sys, WORKER)?;
        if orphan && state["config"].get(&key).is_some() {
            return Err("The button is already mapped.".into());
        }
        if !orphan && key != "off" {
            enable(sys, &runtime, Some(&key))?;
        }
    }
    if !owns_hook(sys)?
        && !matches!(
            command,
            Request::Status | Request::Install | Request::Start | Request::Logs | Request::Apps
        )
    {
        return Err("Set up the mapper first.".into());
    }
    match command {
        Request::Status => status(
            sys,
            &runtime,
            runtime.status().map_err(|_| FAILED)?,
            guard,
            prefetch,
            piccap,
        ),
        Request::Install
            if hook == Hook::Missing
                && !legacy
                && !system::exists(sys, format!("{STATE}/config.json")) =>
        {
            let fresh = !system::exists(sys, format!("{STATE}/settings.json"));
            let response = enable(sys, &runtime, None)?;
            let config = &response["status"]["config"];
            if config == &json!({}) {
                let next = super::switcher::Destination::Switcher
                    .change(config, super::switcher::DEFAULT)
                    .ok_or(INVALID)?;
                // The default switcher binding makes an empty new profile
                // indistinguishable from an existing one after this write.
                let mut reply = runtime.configure(&next).map_err(|_| FAILED)?;
                reply["firstSetup"] = json!(fresh);
                return Ok(reply);
            }
            Ok(response)
        }
        Request::Start | Request::Install => enable(sys, &runtime, None),
        Request::Stop => {
            let mut response = runtime.stop().map_err(|_| FAILED)?;
            runtime.luma_shortcut("off").map_err(|_| FAILED)?;
            release(sys)?;
            response["status"] = runtime.status().map_err(|_| FAILED)?;
            Ok(response)
        }
        Request::Configure(v)
            if super::switcher::Destination::ALL
                .iter()
                .any(|d| v.get(d.field()).is_some()) =>
        {
            let dest = super::switcher::Destination::edit(&v).ok_or(INVALID)?;
            let value = v[dest.field()]
                .as_str()
                .filter(|s| super::switcher::valid(s))
                .ok_or(INVALID)?;
            let state = runtime.status().map_err(|_| FAILED)?;
            if state["active"] != true || state["installed"] != true {
                return Err("Set up the mapper first.".into());
            }
            let config = &state["config"];
            if v["previous"] != dest.current(config) {
                return Ok(json!({"stale":true,"status":state}));
            }
            let Some(next) = dest.change(config, value) else {
                return Ok(json!({"switcherConflict":true,"status":state}));
            };
            runtime.configure(&next).map_err(|_| FAILED.into())
        }
        Request::Configure(v) => {
            let key = v["key"].as_str().ok_or(INVALID)?;
            let previous = v.get("previous").ok_or(INVALID)?;
            let binding = v.get("binding").ok_or(INVALID)?;
            // Older clients sent an inverse edit that could restore a moved shortcut.
            if v.get("undoDigest").is_some() {
                return Err(INVALID.into());
            }
            runtime
                .edit(key, previous, binding)
                .map_err(|_| FAILED.into())
        }
        Request::Settings(v) => runtime.configure_settings(&v).map_err(|_| FAILED.into()),
        Request::Export => runtime.export().map_err(|_| FAILED.into()),
        Request::Import(digest) => {
            check_digest(&digest)?;
            runtime.import(&digest).map_err(|_| FAILED.into())
        }
        Request::Discover { .. } => {
            drop(guard);
            discover(&runtime)
        }
        Request::Test(v) => {
            drop(guard);
            runtime
                .test_action(&v)
                .map_err(|_| "The action failed.".into())
        }
        Request::Apps => Ok(json!({"apps":runtime.apps().map_err(|_| FAILED)?})),
        Request::Logs => Ok(json!({"log":runtime.logs().map_err(|_| FAILED)?})),
        Request::Uninstall => unreachable!(),
    }
}

fn check_digest(digest: &str) -> Result<()> {
    if digest.len() != 12 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(INVALID.into());
    }
    Ok(())
}

/// Snapshot confirmed by the user, never a patch supplied by the caller.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reset {
    digest: String,
    block_mouse: bool,
    ir_input_enabled: bool,
}

impl Reset {
    pub fn from_status(status: &Value) -> Option<Self> {
        Some(Self {
            digest: status["configDigest"].as_str()?.to_owned(),
            block_mouse: status["settings"]["block_mouse"] == true,
            ir_input_enabled: status["settings"]["ir_input_enabled"] == true,
        })
    }

    fn apply(self, sys: &impl System) -> Result<Value> {
        check_digest(&self.digest)?;
        let _guard = guard(sys)?;
        if !owns_mapper(sys)?
            || !matches!(owner(sys)?, Owner::Local)
            || saved(sys)? != "off"
            || busy(sys, WORKER)?
        {
            return Err(BLOCKED.into());
        }
        let runtime = connect(sys)?;
        let state = runtime.status().map_err(|_| FAILED)?;
        if state["installed"] != true || state["active"] != true || state["embedded"] != true {
            return Err("Set up the mapper first.".into());
        }
        if Self::from_status(&state).as_ref() != Some(&self) {
            return Ok(json!({"stale":true,"status":state}));
        }

        // The runtime rolls back one file per call. Clear mappings last and
        // undo the settings change if that restart fails, without using Export.
        let defaults = Settings::default();
        let changed = self.block_mouse != defaults.block_mouse;
        if changed {
            runtime
                .configure_settings(&json!({"block_mouse":defaults.block_mouse}))
                .map_err(|_| FAILED)?;
        }
        let result = runtime.configure(&json!({}));
        if result.is_err() && changed {
            runtime
                .configure_settings(&json!({"block_mouse":self.block_mouse}))
                .map_err(|_| FAILED)?;
        }
        result.map_err(|_| FAILED.into())
    }
}

#[derive(serde::Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Command {
    Editor(Request),
    Prefetch { prefetch: bool },
    Startup { startup: String },
    Reset { reset: Reset },
    Capture { capture: String },
}

fn decode(encoded: &str) -> Result<Command> {
    if encoded.len() > 96 * 1024 {
        return Err(INVALID.into());
    }
    let raw = STANDARD.decode(encoded).map_err(|_| INVALID)?;
    let command = serde_json::from_slice(&raw).map_err(|_| INVALID)?;
    // Serde also accepts positional arrays for named structs. Require the
    // explicit field names for a destructive confirmation.
    if matches!(command, Command::Reset { .. })
        && !serde_json::from_slice::<Value>(&raw).is_ok_and(|v| v["reset"].is_object())
    {
        return Err(INVALID.into());
    }
    Ok(command)
}

pub fn reply_to(sys: &impl System, encoded: &str) -> Value {
    // Never echo raw requests, serde errors or service replies on failure.
    match system::root(sys)
        .and_then(|_| decode(encoded))
        .and_then(|cmd| match cmd {
            Command::Editor(requested) => request(sys, requested, false),
            Command::Prefetch { prefetch: true } => request(sys, Request::Status, true),
            Command::Prefetch { prefetch: false } => Err(INVALID.into()),
            Command::Reset { reset } => reset.apply(sys),
            Command::Capture { capture: id } => {
                if !id.starts_with("luma-")
                    || id.len() > 100
                    || !id[5..].bytes().all(|b| b.is_ascii_digit() || b == b'-')
                {
                    return Err(INVALID.into());
                }
                if !owns_mapper(sys)? || !matches!(owner(sys)?, Owner::Local) {
                    return Err(BLOCKED.into());
                }
                capture(&connect(sys)?, &id, false)
            }
            Command::Startup { startup } => {
                let _guard = guard(sys)?;
                if super::standalone_installed(sys) {
                    return Err(BLOCKED.into());
                }
                legacy::change_startup(sys, &startup)?;
                Ok(json!({}))
            }
        }) {
        Ok(mut v) => {
            // An inactive daemon cannot report its host. Check the script
            // itself before offering to remove Luma's startup hook.
            if v["status"]["installed"] == true && v["status"]["active"] == false {
                v["status"]["lumaStartup"] = json!(owns_hook(sys).unwrap_or(false));
            }
            v["returnValue"] = json!(true);
            v["ok"] = json!(true);
            v
        }
        Err(error) => {
            let message = match error.as_str() {
                BLOCKED
                | INVALID
                | "Run the TV helper as root"
                | "Set up the mapper first."
                | "Uninstall is unavailable in Luma."
                | "The action failed."
                | "The button is already mapped."
                | "Start the mapper before discovering a button."
                | "Another shortcut change is in progress"
                | "cancelled"
                | "remote_missing"
                | "unsupported"
                | "ir_busy"
                | "timeout" => error.as_str(),
                _ => FAILED,
            };
            json!({"returnValue":false,"ok":false,"error":message,"errorText":message})
        }
    }
}
