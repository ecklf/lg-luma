//! Change only startup hooks. The current remappers run until the next boot.
use super::{BUTTON, HOOK, MAPPER, MAPPER_HOOK, WORKER, busy, path, text};
use crate::{
    Result,
    system::{self, System},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    os::unix::fs::{DirBuilderExt, MetadataExt},
};

const INIT: &str = "/var/lib/webosbrew/init.d";
const PAUSED: &str = "/var/lib/webosbrew/luma-shortcut/paused";
const RECORD: &str = "/var/lib/webosbrew/luma-shortcut/paused/hooks.json";
const BOOT: &str = "/proc/sys/kernel/random/boot_id";
const CURRENT: &str = "z-magic-mapper";
const NAMES: [&str; 5] = [
    CURRENT,
    "70-magic-mapper",
    "50-magic-mapper",
    "start_magic_mapper",
    "inputhook",
];

fn owned(name: &str, script: &str) -> bool {
    let has = |line: &str| script.lines().any(|s| s.trim() == line);
    match name {
        "inputhook" => {
            has(r#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#)
        }
        "start_magic_mapper" => {
            (has("SCRIPT=/home/root/magic_mapper.py")
                && has(r#""$PYTHON" -u "$SCRIPT" &"#)
                && has(r#"nohup "$0" run >> "$LOG" 2>&1 &"#))
                || script.lines().map(str::trim).any(|line| {
                    let mut args = line
                        .strip_prefix("nohup ")
                        .unwrap_or(line)
                        .split_whitespace();
                    matches!(args.next(), Some("/usr/bin/python" | "/usr/bin/python3"))
                        && args.find(|s| *s != "-u") == Some("/home/root/magic_mapper.py")
                })
        }
        CURRENT => {
            has(&format!(
                "APP_DIR=/media/developer/apps/usr/palm/applications/{MAPPER}"
            )) && has("STATE_DIR=/var/lib/webosbrew/magic-mapper")
                && has(r#"if [ ! -f "$APP_DIR/runtime/mapperctl.py" ]; then"#)
                && has(r#"/bin/sh "$APP_DIR/runtime/mapperctl.sh" start >/dev/null 2>&1"#)
        }
        "50-magic-mapper" | "70-magic-mapper" => {
            has(&format!(
                "APP_DIR=/media/developer/apps/usr/palm/applications/{MAPPER}"
            )) && script.lines().any(|line| {
                !line.trim_start().starts_with('#')
                    && (line.contains(r#""$APP_DIR/runtime/mapperctl.py" start"#)
                        || line.contains(r#""$APP_DIR/runtime/mapperctl.sh" start"#))
            })
        }
        _ => false,
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Script {
    name: String,
    body: String,
    mode: u32,
    inode: u64,
}
#[derive(Serialize, Deserialize)]
struct Record {
    boot: String,
    scripts: Vec<Script>,
}

fn scan(sys: &impl System, dir: &str) -> Result<Vec<Script>> {
    // Backups are checked against the full record, including the original
    // inode and bytes. Legacy CLI commands still require known active scripts.
    scan_hooks(sys, dir, dir == PAUSED)
}

fn scan_hooks(sys: &impl System, dir: &str, include_unknown: bool) -> Result<Vec<Script>> {
    let mut scripts = vec![];
    for name in NAMES {
        let file = format!("{dir}/{name}");
        let Some(body) = text(sys, &file)? else {
            continue;
        };
        let m = fs::symlink_metadata(path(sys, &file)).map_err(|e| e.to_string())?;
        // The native mapper reuses this filename. Only the Python-specific
        // removal guard and invocation identify the managed legacy version.
        if !include_unknown && name == CURRENT && !owned(name, &body) {
            continue;
        }
        let other = if dir == INIT { PAUSED } else { INIT };
        let twin = format!("{other}/{name}");
        let linked =
            m.nlink() == 2 && super::regular(sys, &twin) && system::same_file(sys, &file, &twin);
        if (!include_unknown && !owned(name, &body)) || !m.is_file() || (m.nlink() != 1 && !linked)
        {
            return Err("Unrecognized startup script".into());
        }
        scripts.push(Script {
            name: name.into(),
            body,
            mode: m.mode(),
            inode: m.ino(),
        });
    }
    Ok(scripts)
}

fn code(scripts: &[Script]) -> &'static str {
    match (
        scripts.iter().any(|s| s.name != "inputhook"),
        scripts.iter().any(|s| s.name == "inputhook"),
    ) {
        (false, false) => "clear",
        (false, true) => "inputhook",
        (true, false) => "python",
        (true, true) => "both",
    }
}

fn boot(sys: &impl System) -> Result<String> {
    text(sys, BOOT)?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Cannot identify TV boot".into())
}

fn record(sys: &impl System) -> Result<Option<Record>> {
    match fs::symlink_metadata(path(sys, PAUSED)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_dir() && m.mode() & 0o077 == 0 && m.uid() == system::Tv.uid() => (),
        _ => return Err("Invalid backup directory".into()),
    }
    let backup = scan(sys, PAUSED)?;
    if backup.is_empty() && !system::exists(sys, RECORD) {
        return Ok(None);
    }
    if !super::regular(sys, RECORD) {
        return Err("Missing backup record".into());
    }
    let saved: Record = serde_json::from_slice(&system::read(sys, RECORD, 512 * 1024)?)
        .map_err(|e| e.to_string())?;
    // A restart may interrupt either transfer between link and unlink.
    // Validate the union, without changing either directory on a read.
    let active = scan(sys, INIT)?;
    if saved.scripts.is_empty()
        || saved.scripts.len() > NAMES.len()
        || saved.scripts.iter().enumerate().any(|(i, s)| {
            saved.scripts[..i].iter().any(|prev| prev.name == s.name)
                || !(active.contains(s) || backup.contains(s))
        })
        || active
            .iter()
            .chain(&backup)
            .any(|s| !saved.scripts.contains(s))
    {
        return Err("Backup changed".into());
    }
    Ok(Some(saved))
}

pub(super) fn blocked(sys: &impl System) -> bool {
    // LG Input Hook leaves this marker until reboot, even after its
    // startup script has been removed.
    if system::exists(sys, "/tmp/inputhook")
        || !scan(sys, INIT).is_ok_and(|scripts| scripts.is_empty())
    {
        return true;
    }
    match record(sys) {
        Ok(None) => false,
        Ok(Some(saved)) => boot(sys).ok().is_none_or(|id| id == saved.boot),
        Err(_) => true,
    }
}

// Both directories live on /var/lib/webosbrew. Linking preserves permissions
// and ownership and fails atomically if another installer created the target.
fn transfer(sys: &impl System, script: &Script, from: &str, to: &str) -> Result<()> {
    let source = format!("{from}/{}", script.name);
    let src = path(sys, &source);
    let dst = path(sys, &format!("{to}/{}", script.name));
    let meta = fs::symlink_metadata(&src).map_err(|e| e.to_string())?;
    if meta.ino() != script.inode
        || meta.mode() != script.mode
        || meta.nlink() != 1
        || text(sys, &source)?.as_ref() != Some(&script.body)
    {
        return Err("Startup script changed".into());
    }
    fs::hard_link(&src, &dst).map_err(|e| e.to_string())?;
    if !fs::symlink_metadata(&dst).is_ok_and(|m| m.ino() == script.inode)
        || !system::same_file(sys, &source, format!("{to}/{}", script.name))
    {
        return Err("Startup script changed during transfer".into());
    }
    if let Err(e) = fs::remove_file(src) {
        fs::remove_file(dst).map_err(|e| e.to_string())?;
        return Err(e.to_string());
    }
    Ok(())
}

fn change(sys: &impl System, scripts: &[Script], pause: bool) -> Result<()> {
    change_subset(sys, scripts, pause, scripts, &[])
}

fn change_subset(
    sys: &impl System,
    scripts: &[Script],
    pause: bool,
    expected_to: &[Script],
    expected_from: &[Script],
) -> Result<()> {
    let (from, to) = if pause {
        (INIT, PAUSED)
    } else {
        (PAUSED, INIT)
    };
    let mut moved = Vec::new();
    let result = (|| {
        for script in scripts {
            let src = format!("{from}/{}", script.name);
            let dst = format!("{to}/{}", script.name);
            if !pause && system::exists(sys, &dst) {
                if !scan(sys, INIT)?.contains(script) {
                    return Err("Restored script changed".into());
                }
                if system::exists(sys, &src) {
                    if !system::same_file(sys, &src, &dst) {
                        return Err("Startup script collision".into());
                    }
                    system::remove(sys, &src)?;
                }
                continue;
            }
            transfer(sys, script, from, to)?;
            moved.push(script);
        }
        if scan(sys, to)? != expected_to || scan(sys, from)? != expected_from {
            return Err("Startup scripts changed".into());
        }
        if !pause && expected_from.is_empty() {
            system::remove(sys, RECORD)?
        }
        Ok(())
    })();
    if result.is_err() {
        for script in moved.into_iter().rev() {
            transfer(sys, script, to, from)?;
        }
        if pause && expected_to == scripts {
            system::remove(sys, RECORD)?
        }
    }
    result
}

// A managed Python hook can delete mapper state if its runtime is missing.
// Do not offer to restore it after an uninstall or a switch to native.
fn hold_python_hook(sys: &impl System, script: &Script) -> bool {
    if script.name != CURRENT
        && !script
            .body
            .contains(r#"[ ! -f "$APP_DIR/runtime/mapperctl.py" ]"#)
    {
        return false;
    }
    let runtime = format!("/media/developer/apps/usr/palm/applications/{MAPPER}/runtime");
    !super::regular(sys, &format!("{runtime}/mapperctl.py"))
        || system::exists(sys, format!("{runtime}/mapperctl"))
}

pub(super) fn dispatch(sys: &impl System, cmd: &str) -> Result<&'static str> {
    let (Ok(active), Ok(backup)) = (scan(sys, INIT), record(sys)) else {
        return Ok("blocked");
    };
    if let Some(mut record) = backup {
        let (held, restorable): (Vec<_>, Vec<_>) = record
            .scripts
            .iter()
            .partition(|s| hold_python_hook(sys, s));
        if !held.is_empty() && !restorable.is_empty() {
            if held.iter().any(|s| active.contains(s)) {
                return Ok("blocked");
            }
            let restored = restorable.iter().all(|s| {
                active.contains(s) && !system::exists(sys, format!("{PAUSED}/{}", s.name))
            });
            if restored {
                if cmd.strip_prefix("pause-") == Some(code(&active)) {
                    record.boot = boot(sys)?;
                    system::write(
                        sys,
                        RECORD,
                        &serde_json::to_vec(&record).map_err(|e| e.to_string())?,
                        0o600,
                    )?;
                    change_subset(sys, &active, true, &record.scripts, &[])?;
                    return Ok("paused");
                }
                return Ok(code(&active));
            }
        }
        if cmd != "restore" {
            return Ok("paused");
        }
        // Never enable an unrecognized boot script from a backup.
        if record.scripts.iter().any(|s| !owned(&s.name, &s.body)) {
            return Ok("blocked");
        }
        if restorable.is_empty() {
            return Ok("blocked");
        }
        if (system::exists(sys, MAPPER_HOOK) && !active.iter().any(|s| s.name == CURRENT))
            || [HOOK, BUTTON].iter().any(|name| system::exists(sys, name))
            || busy(sys, WORKER)?
            || busy(sys, "/var/lib/webosbrew/magic-mapper/daemon.lock")?
        {
            return Ok("inuse");
        }
        let ready: Vec<Script> = restorable.into_iter().cloned().collect();
        let held: Vec<Script> = held.into_iter().cloned().collect();
        change_subset(sys, &ready, false, &ready, &held)?;
        return Ok(code(&ready));
    }
    // A session-only mapper has no startup script for Luma to disable.
    if active.is_empty() {
        return Ok(
            match (
                super::python_running(sys)?,
                system::exists(sys, "/tmp/inputhook"),
            ) {
                (true, true) => "live-both",
                (true, false) => "live-python",
                (false, true) => "live-inputhook",
                (false, false) => "clear",
            },
        );
    }
    if cmd.strip_prefix("pause-") != Some(code(&active)) {
        return Ok(code(&active));
    }
    pause(sys, active)?;
    Ok("paused")
}

fn pause(sys: &impl System, active: Vec<Script>) -> Result<()> {
    if !system::exists(sys, PAUSED) {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(path(sys, PAUSED))
            .map_err(|e| e.to_string())?;
    }
    let saved = Record {
        boot: boot(sys)?,
        scripts: active,
    };
    let bytes = serde_json::to_vec(&saved).map_err(|e| e.to_string())?;
    system::write(sys, RECORD, &bytes, 0o600)?;
    change(sys, &saved.scripts, true)
}

// Interactive recovery can also move an unfamiliar version of a mapper
// hook out of init.d. Only inspect the five reserved filenames. No path,
// script contents or command from a client is ever used for a transfer.
struct StartupChange {
    scripts: Vec<Script>,
    restore: bool,
}

impl StartupChange {
    fn inspect(sys: &impl System) -> Result<Option<Self>> {
        let active = scan_hooks(sys, INIT, true)?;
        if let Some(saved) = record(sys)? {
            // Reuse the existing restore checks. Unknown scripts remain in
            // the private backup directory for manual review, never executed.
            if !active.is_empty()
                || saved
                    .scripts
                    .iter()
                    .any(|s| !owned(&s.name, &s.body) || hold_python_hook(sys, s))
                || [HOOK, BUTTON].iter().any(|file| system::exists(sys, file))
                || busy(sys, WORKER)?
                || busy(sys, "/var/lib/webosbrew/magic-mapper/daemon.lock")?
            {
                return Ok(None);
            }
            return Ok(Some(Self {
                scripts: saved.scripts,
                restore: true,
            }));
        }
        if active.is_empty()
            || active.iter().any(|s| {
                !s.body.trim().starts_with("#!")
                    && !owned(&s.name, &s.body)
                    && !s.body.contains(&format!("/applications/{MAPPER}"))
            })
        {
            return Ok(None);
        }
        // No restart acknowledgement is possible without the TV boot ID.
        boot(sys)?;
        Ok(Some(Self {
            scripts: active,
            restore: false,
        }))
    }

    fn digest(&self) -> Result<String> {
        let bytes =
            serde_json::to_vec(&(self.restore, &self.scripts)).map_err(|e| e.to_string())?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }
}

pub(super) fn startup_action(sys: &impl System) -> Option<Value> {
    let change = StartupChange::inspect(sys).ok()??;
    let files = change
        .scripts
        .iter()
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Some(json!({"digest":change.digest().ok()?, "files":files, "restore":change.restore}))
}

// Called under the same guard as Status. A second device, a reinstall or
// a changed script invalidates the confirmation instead of changing its target.
pub(super) fn change_startup(sys: &impl System, expected: &str) -> Result<()> {
    let change = StartupChange::inspect(sys)?.ok_or("No mapper startup script")?;
    if change.digest()? != expected {
        return Err("Startup script changed".into());
    }
    if change.restore {
        if !matches!(dispatch(sys, "restore")?, "python" | "inputhook" | "both") {
            return Err("Cannot restore mapper startup".into());
        }
        Ok(())
    } else {
        pause(sys, change.scripts)
    }
}

#[test]
fn shortcut_legacy_rolls_back_first_script_after_second_destination_changes() {
    let host = super::tests::Host {
        root: std::env::temp_dir().join(format!("legacy-rollback-{}", std::process::id())),
        starts: Default::default(),
    };
    fs::create_dir(&host.root).unwrap();
    let python = "/usr/bin/python3 -u /home/root/magic_mapper.py";
    let input = r#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#;
    host.put(&format!("{INIT}/start_magic_mapper"), python);
    host.put(&format!("{INIT}/inputhook"), input);
    let scripts = scan(&host, INIT).unwrap();
    host.put(RECORD, "placeholder");
    host.put(&format!("{PAUSED}/inputhook"), "external change");
    assert!(change(&host, &scripts, true).is_err());
    assert!(scan(&host, INIT).unwrap() == scripts);
    assert!(!system::exists(&host, RECORD));
    assert!(!system::exists(
        &host,
        format!("{PAUSED}/start_magic_mapper")
    ));
    assert_eq!(
        text(&host, &format!("{PAUSED}/inputhook"))
            .unwrap()
            .as_deref(),
        Some("external change")
    );
}
