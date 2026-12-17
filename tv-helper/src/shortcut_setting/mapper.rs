//! Serialize launcher ownership changes with the previous shortcut worker.
//! The runtime takes its own transaction lock for each mapper operation.
use super::{
    APP, BUTTON, HOOK, Owner, ROOTS, WORKER, apply, busy, button, guard, helper, hook, owner,
    reply, saved, stop, text,
};
use crate::{
    Result,
    system::{self, System},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use magic_mapper_runtime::{Runtime, editor::Request};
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

fn connect(sys: &impl System, standalone: bool) -> Result<Runtime> {
    system::mkdir(sys, STATE)?;
    #[cfg(test)]
    let runtime = {
        let store = super::path(sys, STATE);
        let host = super::path(sys, "/test-helper");
        if standalone {
            Runtime::preview(store, host)
        } else {
            Runtime::embedded_preview(store, host)
        }
    };
    #[cfg(not(test))]
    let runtime = if standalone {
        Runtime::installed()
    } else {
        Runtime::embedded()
    };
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
    let runtime = connect(sys, false)?;
    let old = saved(sys)?;
    // A reboot may interrupt migration between replacing the startup hook
    // and committing the saved shortcut to the mapper.
    enable(sys, &runtime, (old != "off").then_some(old.as_str()))?;
    Ok(json!({"returnValue":true}))
}

// Only the old replace-both shortcut needs infrared by default. Preserve
// explicit mapper settings on every subsequent start.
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
        if key.is_some() && !system::exists(sys, format!("{STATE}/settings.json")) {
            runtime
                .configure_settings(&json!({"ir_input_enabled":true}))
                .map_err(|_| FAILED)?;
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
        Owner::Managed if hook == Hook::Missing && !legacy => {
            // Older standalone controllers can run Home bindings but do not
            // recognize Home in their shortcut command or ownership checks.
            let response = connect(sys, true)?
                .luma_shortcut(value)
                .map_err(|_| FAILED)?;
            return shortcut_reply(value, &response);
        }
        Owner::Managed | Owner::Conflict if value == "off" && owns_mapper(sys)? => {
            stop_during_conflict(sys, &connect(sys, false)?)?;
            return Ok(reply("off"));
        }
        Owner::Managed | Owner::Conflict => return Ok(reply("blocked")),
        Owner::Local => (),
    }
    if hook != Hook::Mapper && old == "off" && matches!(value, "off" | "status") {
        return Ok(reply("off"));
    }
    // A saved file without a hook or worker does not authorize a new grab.
    if value == "status" && hook == Hook::Missing && !busy(sys, WORKER)? {
        return Ok(reply("off"));
    }
    let runtime = connect(sys, false)?;
    if value == "off" {
        if old != "off" || busy(sys, WORKER)? {
            stop(sys)?;
            system::remove(sys, BUTTON)?;
        }
        let response = runtime.luma_shortcut("off").map_err(|_| FAILED)?;
        if response["button"] == "off"
            && runtime.status().map_err(|_| FAILED)?["config"] == json!({})
        {
            runtime.stop().map_err(|_| FAILED)?;
            release(sys)?;
        }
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
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(140));
        let result = runtime.discovery_result(&id).map_err(|_| FAILED)?;
        if result["pending"] != true {
            return match result["ok"].as_bool() {
                Some(true) => Ok(result),
                Some(false) if result["error"] == "cancelled" => Err("cancelled".into()),
                Some(false) if result["error"] == "timeout" => Err("timeout".into()),
                _ => Err(FAILED.into()),
            };
        }
    }
    Err("timeout".into())
}

fn status(runtime: &Runtime, state: Value) -> Value {
    json!({
        "status":state,
        "piccap":runtime.capabilities().is_ok_and(|v| v["piccap"] == true)
    })
}

fn request(sys: &impl System, command: Request) -> Result<Value> {
    if matches!(command, Request::Uninstall) {
        return Err("Uninstall is unavailable in Luma.".into());
    }
    let guard = guard(sys)?;
    let hook = startup(sys)?;
    let legacy = hook == Hook::Legacy || saved(sys)? != "off" || busy(sys, WORKER)?;
    if hook == Hook::Foreign {
        return Err(BLOCKED.into());
    }
    let standalone = match owner(sys)? {
        Owner::Managed if hook == Hook::Missing && !legacy => true,
        Owner::Local => false,
        _ if matches!(command, Request::Status | Request::Stop) && owns_mapper(sys)? => {
            let runtime = connect(sys, false)?;
            if matches!(command, Request::Stop) {
                return stop_during_conflict(sys, &runtime);
            }
            return Ok(status(&runtime, runtime.status().map_err(|_| FAILED)?));
        }
        _ => return Err(BLOCKED.into()),
    };
    let runtime = connect(sys, standalone)?;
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
                return Ok(status(&runtime, state));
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
    if !standalone
        && !owns_hook(sys)?
        && !matches!(
            command,
            Request::Status | Request::Install | Request::Start | Request::Logs | Request::Apps
        )
    {
        return Err("Set up the mapper first.".into());
    }
    match command {
        Request::Status => Ok(status(&runtime, runtime.status().map_err(|_| FAILED)?)),
        Request::Start | Request::Install if standalone => {
            runtime.start().map_err(|_| FAILED.into())
        }
        Request::Start | Request::Install => enable(sys, &runtime, None),
        Request::Stop => {
            let mut response = runtime.stop().map_err(|_| FAILED)?;
            if !standalone {
                runtime.luma_shortcut("off").map_err(|_| FAILED)?;
                release(sys)?;
                response["status"] = runtime.status().map_err(|_| FAILED)?;
            }
            Ok(response)
        }
        Request::Configure(v) => {
            let key = v["key"].as_str().ok_or(INVALID)?;
            let previous = v.get("previous").ok_or(INVALID)?;
            let binding = v.get("binding").ok_or(INVALID)?;
            runtime
                .edit(key, previous, binding)
                .map_err(|_| FAILED.into())
        }
        Request::Settings(v) => runtime.configure_settings(&v).map_err(|_| FAILED.into()),
        Request::Export => runtime.export().map_err(|_| FAILED.into()),
        Request::Import(digest) => {
            if digest.len() != 12 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) {
                return Err(INVALID.into());
            }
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

fn decode(encoded: &str) -> Result<Request> {
    if encoded.len() > 96 * 1024 {
        return Err(INVALID.into());
    }
    let raw = STANDARD.decode(encoded).map_err(|_| INVALID)?;
    serde_json::from_slice(&raw).map_err(|_| INVALID.into())
}

pub fn reply_to(sys: &impl System, encoded: &str) -> Value {
    // Never echo raw requests, serde errors or service replies on failure.
    match system::root(sys)
        .and_then(|_| decode(encoded))
        .and_then(|cmd| request(sys, cmd))
    {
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
                | "timeout" => error.as_str(),
                _ => FAILED,
            };
            json!({"returnValue":false,"ok":false,"error":message,"errorText":message})
        }
    }
}
