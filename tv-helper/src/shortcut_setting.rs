//! Luma and Magic Mapper must never compete for the exclusive input grab.
mod legacy;
pub mod mapper;
pub mod switcher;
use crate::{
    APP, ROOTS, Result, shortcut,
    system::{self, System},
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io,
    os::unix::net::UnixDatagram,
    path::Path,
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};

const HOOK: &str = "/var/lib/webosbrew/init.d/66-luma-shortcut";
const DIR: &str = "/var/lib/webosbrew/luma-shortcut";
const BUTTON: &str = "/var/lib/webosbrew/luma-shortcut/button";
const WORKER: &str = "/var/lib/webosbrew/luma-shortcut/worker.lock";
const READY: &str = "/var/lib/webosbrew/luma-shortcut/ready.lock";
const SOCKET: &str = "/var/lib/webosbrew/luma-shortcut/control.sock";
const MAPPER: &str = "com.github.afonsojramos.magicmapper";
const MAPPER_HOOK: &str = "/var/lib/webosbrew/init.d/z-magic-mapper";

fn button(value: &str) -> bool {
    matches!(
        value,
        "home"
            | "red"
            | "green"
            | "yellow"
            | "blue"
            | "netflix"
            | "prime"
            | "disney"
            | "lg_channels"
            | "rakuten"
            | "alexa"
    )
}
fn reply(value: &str) -> Value {
    json!({"returnValue":true,"button":value})
}

fn path(sys: &impl System, name: &str) -> std::path::PathBuf {
    sys.path(Path::new(name))
}

fn regular(sys: &impl System, name: &str) -> bool {
    fs::symlink_metadata(path(sys, name)).is_ok_and(|m| m.is_file())
}

fn text(sys: &impl System, name: &str) -> Result<Option<String>> {
    match fs::symlink_metadata(path(sys, name)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Ok(m) if m.is_file() => String::from_utf8(system::read(sys, name, 16384)?)
            .map(Some)
            .map_err(|_| "Invalid shortcut file".into()),
        _ => Err(format!("Cannot use {name}")),
    }
}

fn saved(sys: &impl System) -> Result<String> {
    match text(sys, BUTTON)? {
        None => Ok("off".into()),
        Some(s) if button(&s) => Ok(s),
        _ => Err("Invalid saved shortcut".into()),
    }
}

fn hook(helper: &str) -> String {
    format!(
        "#!/bin/sh\nif [ -x {helper} ]; then\n  exec {helper} shortcut-setting status >/dev/null 2>&1\nfi\nrm -f \"$0\"\n"
    )
}

// Only fixed package locations are executable. Neither hook contents nor
// appinfo.json supply an executable path or an argument.
fn installed(sys: &impl System, root: &str, id: &str, exe: &str) -> bool {
    let dir = format!("{root}/{id}");
    regular(sys, &format!("{dir}/{exe}"))
        && system::json(sys, format!("{dir}/appinfo.json")).is_ok_and(|v| v["id"] == id)
}

fn helper(sys: &impl System) -> Result<String> {
    ROOTS
        .into_iter()
        .find(|r| installed(sys, r, APP, "luma-helper"))
        .map(|r| format!("{r}/{APP}/luma-helper"))
        .ok_or_else(|| "Cannot locate installed Luma helper".into())
}

enum Owner {
    Local,
    Standalone,
    Conflict,
}
fn python_running(sys: &impl System) -> Result<bool> {
    magic_mapper_runtime::diagnostics::python_running(&path(sys, "/proc"))
        .map_err(|e| e.to_string())
}

fn standalone_installed(sys: &impl System) -> bool {
    // A standalone installation shares the mapping store even when its
    // startup hook is off. Never rely on a script alone to identify the app.
    ROOTS.into_iter().any(|root| {
        installed(sys, root, MAPPER, "runtime/mapperctl")
            || installed(sys, root, MAPPER, "runtime/mapperctl.py")
    })
}

fn owner(sys: &impl System) -> Result<Owner> {
    if legacy::blocked(sys) {
        return Ok(Owner::Conflict);
    }
    if python_running(sys)? {
        return Ok(Owner::Conflict);
    }
    if standalone_installed(sys) {
        return Ok(Owner::Standalone);
    }
    if text(sys, MAPPER_HOOK)?.is_some() {
        return Ok(Owner::Conflict);
    }
    let lock = "/var/lib/webosbrew/magic-mapper/daemon.lock";
    if regular(sys, lock)
        && busy(sys, lock)?
        && !(text(sys, lock)?.as_deref() == Some("66-luma-shortcut") && mapper::owns_hook(sys)?)
    {
        return Ok(Owner::Conflict);
    }
    Ok(Owner::Local)
}

fn lock(file: &File) -> io::Result<bool> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(fs::TryLockError::WouldBlock) => Ok(false),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

fn open_lock(sys: &impl System, name: &str) -> Result<File> {
    let file = path(sys, name);
    if file.is_symlink() {
        return Err("Invalid shortcut lock".into());
    }
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(file)
        .map_err(|e| e.to_string())
}

fn busy(sys: &impl System, name: &str) -> Result<bool> {
    if system::exists(sys, name) && !regular(sys, name) {
        return Err("Invalid shortcut lock".into());
    }
    match File::open(path(sys, name)) {
        Ok(file) => {
            if !lock(&file).map_err(|e| e.to_string())? {
                return Ok(true);
            }
            file.unlock().map_err(|e| e.to_string())?;
            Ok(false)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

fn wait_for(mut condition: impl FnMut() -> Result<bool>, seconds: u64) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !condition()? {
        if Instant::now() >= deadline {
            return Err("Shortcut worker timed out".into());
        }
        thread::sleep(Duration::from_millis(40));
    }
    Ok(())
}

fn stop(sys: &impl System) -> Result<()> {
    wait_for(
        || {
            if !busy(sys, WORKER)? {
                return Ok(true);
            }
            let socket = UnixDatagram::unbound().map_err(|e| e.to_string())?;
            socket.set_nonblocking(true).map_err(|e| e.to_string())?;
            let _ = socket.send_to(b"stop", path(sys, SOCKET));
            Ok(false)
        },
        3,
    )?;
    system::remove(sys, SOCKET)
}

fn spawn(sys: &impl System, exe: &str, key: &str) -> Result<()> {
    for runner in ["/usr/bin/systemd-run", "/bin/systemd-run"] {
        if system::exists(sys, runner) {
            let args = ["--collect", exe, "shortcut-worker", key].map(String::from);
            if sys
                .run(runner, &args, Duration::from_secs(3), 4096)?
                .success
            {
                return Ok(());
            }
            return Err("Could not start Luma shortcut service".into());
        }
    }
    // Upstart TVs have no systemd service scope. Detach from Homebrew's session
    // and close its pipes so the exec request finishes as soon as we are ready.
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    {
        use std::{
            os::unix::process::CommandExt,
            process::{Command, Stdio},
        };
        let mut cmd = Command::new(exe);
        cmd.args(["shortcut-worker", key])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: setsid is async-signal-safe and touches no Rust shared state.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
        cmd.spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
    Err("Detached shortcut requires webOS".into())
}

fn apply(sys: &impl System, key: &str) -> Result<()> {
    // Invalidate queued starts before stopping the old reader. Atomic replacement
    // preserves the working selection if the volume cannot accept a new file.
    if key == "off" {
        system::remove(sys, BUTTON)?;
        stop(sys)?;
        return system::remove(sys, HOOK);
    }
    let exe = helper(sys)?;
    if saved(sys)? != key {
        system::write(sys, BUTTON, key.as_bytes(), 0o600)?;
    }
    let script = hook(&exe);
    if text(sys, HOOK)?.as_ref() != Some(&script) {
        system::write(sys, HOOK, script.as_bytes(), 0o755)?;
    }
    stop(sys)?;
    spawn(sys, &exe, key)?;
    wait_for(|| busy(sys, READY), 4)
}

pub fn setting(sys: &impl System, value: &str) -> Result<Value> {
    system::root(sys)?;
    let diagnostic = matches!(
        value,
        "diagnose" | "pause-python" | "pause-inputhook" | "pause-both" | "restore"
    );
    if !(diagnostic || button(value) || matches!(value, "status" | "off")) {
        return Err("Invalid shortcut".into());
    }
    if value == "diagnose" {
        for dir in ["/var/lib/webosbrew", "/var/lib/webosbrew/init.d", DIR] {
            if system::exists(sys, dir)
                && !fs::symlink_metadata(path(sys, dir)).is_ok_and(|m| m.is_dir())
            {
                return Ok(reply("blocked"));
            }
        }
        if !system::exists(sys, DIR) {
            return legacy::dispatch(sys, value).map(reply);
        }
    }
    let _guard = guard(sys)?;
    if diagnostic {
        return legacy::dispatch(sys, value).map(reply);
    }
    mapper::shortcut(sys, value)
}

// Another thread can fork during an operation. Closing the parent descriptor
// alone leaves the child holding this flock until exec.
struct Guard(File);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn guard(sys: &impl System) -> Result<Guard> {
    system::mkdir(sys, "/var/lib/webosbrew")?;
    system::mkdir(sys, "/var/lib/webosbrew/init.d")?;
    system::mkdir(sys, DIR)?;
    let guard = File::open(path(sys, DIR)).map_err(|e| e.to_string())?;
    if !lock(&guard).map_err(|e| e.to_string())? {
        return Err("Another shortcut change is in progress".into());
    }
    Ok(Guard(guard))
}

// Wait on the control socket outside the input loop. An upgrade temporarily
// removes the package, so count consecutive misses and reset on reappearance.
fn monitor(socket: &UnixDatagram, limit: usize, mut installed: impl FnMut() -> bool) -> bool {
    let mut misses = 0;
    let mut msg = [0; 5];
    loop {
        match socket.recv(&mut msg) {
            Ok(n) if &msg[..n] == b"stop" => return false,
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return false,
        }
        if installed() {
            misses = 0;
        } else {
            misses += 1;
            if misses >= limit {
                return true;
            }
        }
    }
}

pub fn worker(sys: &impl System, key: &str) -> Result<Value> {
    system::root(sys)?;
    let guard = open_lock(sys, WORKER)?;
    if !lock(&guard).map_err(|e| e.to_string())? {
        return Err("Shortcut already running".into());
    }
    let exe = helper(sys)?;
    let installed = path(sys, &exe);
    let script = hook(&exe);
    if !button(key)
        || saved(sys)? != key
        || !matches!(owner(sys)?, Owner::Local)
        || text(sys, HOOK)?.as_ref() != Some(&script)
    {
        return Err("Shortcut selection changed".into());
    }
    system::remove(sys, SOCKET)?;
    let socket = UnixDatagram::bind(path(sys, SOCKET)).map_err(|e| e.to_string())?;
    fs::set_permissions(
        path(sys, SOCKET),
        <fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o600),
    )
    .map_err(|e| e.to_string())?;
    socket
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    let removed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let uninstalled = removed.clone();
    thread::Builder::new()
        .spawn(move || {
            let gone = monitor(&socket, 8, || installed.is_file());
            uninstalled.store(gone, Ordering::Release);
            shortcut::STOP.store(true, Ordering::Relaxed);
        })
        .map_err(|e| e.to_string())?;
    let mut ready = None;
    let result = shortcut::run_with_ready(sys, "replace-both", key, true, |active| {
        if active {
            let file = open_lock(sys, READY).map_err(io::Error::other)?;
            if !lock(&file)? {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            ready = Some(file);
        } else {
            ready = None
        }
        Ok(())
    });
    // The reader has dropped both grabs. Remove only our own hook so a
    // future Magic Mapper installation need not wait for a reboot.
    if removed.load(Ordering::Acquire) {
        let control = File::open(path(sys, DIR)).map_err(|e| e.to_string())?;
        if lock(&control).map_err(|e| e.to_string())?
            && !system::exists(sys, &exe)
            && text(sys, HOOK)?.as_ref() == Some(&script)
            && saved(sys)? == key
        {
            system::remove(sys, HOOK)?;
            system::remove(sys, BUTTON)?;
            system::remove(sys, SOCKET)?;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, path::PathBuf};
    pub(super) struct Host {
        pub(super) root: PathBuf,
        pub(super) starts: RefCell<Vec<String>>,
    }

    impl Host {
        pub(super) fn put(&self, file: &str, data: &str) {
            let path = path(self, file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        }

        fn app(&self, id: &str, binary: &str) {
            self.put(
                &format!("{}/{id}/appinfo.json", ROOTS[0]),
                &json!({"id":id}).to_string(),
            );
            self.put(&format!("{}/{id}/{binary}", ROOTS[0]), "test fixture");
        }
    }

    impl Drop for Host {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
    impl System for Host {
        fn path(&self, p: &Path) -> PathBuf {
            self.root.join(p.strip_prefix("/").unwrap())
        }
        fn uid(&self) -> u32 {
            0
        }
        fn terminate(&self, _: u32) -> Result<()> {
            panic!("must not signal another process")
        }
        fn run(&self, exe: &str, args: &[String], _: Duration, _: usize) -> Result<system::Output> {
            assert_eq!(exe, "/usr/bin/systemd-run");
            assert_eq!(&args[..3], ["--collect", &helper(self)?, "shortcut-worker"]);
            let key = &args[3];
            self.starts.borrow_mut().push(key.clone());
            if key == "green" {
                return Err("refused".into());
            }
            assert_eq!(saved(self)?, *key);
            let worker = open_lock(self, WORKER)?;
            let ready = open_lock(self, READY)?;
            assert!(lock(&worker).unwrap());
            assert!(lock(&ready).unwrap());
            let socket = UnixDatagram::bind(path(self, SOCKET)).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            thread::spawn(move || {
                let mut msg = [0; 4];
                socket.recv(&mut msg).unwrap();
                assert_eq!(&msg, b"stop");
                drop((ready, worker));
            });
            Ok(system::Output {
                success: true,
                stdout: vec![],
                stderr: vec![],
            })
        }
    }

    #[test]
    fn shortcut_setting_releases_after_uninstall_but_survives_an_upgrade() {
        let (control, worker) = UnixDatagram::pair().unwrap();
        worker
            .set_read_timeout(Some(Duration::from_millis(2)))
            .unwrap();
        let mut installed = [false, false, true, false, false, false].into_iter();
        assert!(monitor(&worker, 3, || installed
            .next()
            .expect("uninstall should stop the worker")));
        assert!(installed.next().is_none());
        control.send(b"stop").unwrap();
        assert!(!monitor(&worker, 3, || panic!("stop must be immediate")));
    }

    const STATE: &str = "/var/lib/webosbrew/magic-mapper";

    fn preview(name: &str) -> Host {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let host = Host {
            root: PathBuf::from(format!("/tmp/lm-{}-{name}", std::process::id())),
            starts: RefCell::new(vec![]),
        };
        fs::create_dir(&host.root).unwrap();
        host.put("/proc/self/stat", "");
        host.put("/var/lib/test", "");
        host.put("/usr/bin/systemd-run", "");
        host.app(APP, "luma-helper");
        fs::create_dir_all(path(&host, STATE)).unwrap();
        fs::create_dir_all(path(&host, "/var/lib/webosbrew/init.d")).unwrap();
        symlink("../init.d", path(&host, STATE).join("init.d")).unwrap();
        fs::copy(std::env::current_exe().unwrap(), host.root.join("test-bin")).unwrap();
        host.put(
            "/test-helper",
            r#"#!/bin/sh
set -eu
[ "$1" = --preview ]
export LUMA_FIXTURE_MODE="$3"
cd "$2"
exec ../../../../test-bin --exact shortcut_setting::tests::preview_child
"#,
        );
        fs::set_permissions(
            host.root.join("test-helper"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        host
    }

    #[test]
    fn preview_child() {
        let Ok(cmd) = std::env::var("LUMA_FIXTURE_MODE") else {
            return;
        };
        assert!(matches!(cmd.as_str(), "daemon" | "mapper-daemon"));
        if Path::new("reject-empty").exists() && fs::read("config.json").unwrap() == b"{}" {
            return;
        }
        magic_mapper_runtime::run_controller(Some(std::env::current_dir().unwrap()), &cmd, None)
            .unwrap();
    }

    fn request(host: &Host, value: Value) -> Value {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        mapper::reply_to(host, &STANDARD.encode(value.to_string()))
    }

    fn ok(host: &Host, value: Value) -> Value {
        let v = request(host, value);
        assert_eq!(v["returnValue"], true, "{}", v["error"]);
        assert_eq!(v["ok"], true);
        v
    }

    #[test]
    fn shortcut_guard_releases_with_an_inherited_descriptor() {
        let host = preview("guard");
        let operation = guard(&host).unwrap();
        let inherited = operation.0.try_clone().unwrap();
        assert!(guard(&host).is_err());
        drop(operation);
        let _next = guard(&host).unwrap();
        drop(inherited);
    }

    #[test]
    fn mapper_embedded_editor_and_discovery_round_trip() {
        let host = preview("editor");
        let run = |cmd| ok(&host, cmd);
        let status = run(json!("Status"));
        assert_eq!(status["status"]["installed"], false);
        assert_eq!(status["status"]["active"], false);
        assert_eq!(status["piccap"], true);
        assert!(!system::exists(&host, HOOK));
        let first = run(json!("Install"));
        assert_eq!(first["status"]["embedded"], true);
        assert_eq!(first["firstSetup"], true);
        assert_eq!(first["status"]["irInputDevice"], "preview");
        assert_eq!(first["status"]["settings"]["ir_input_enabled"], true);
        assert_ne!(run(json!("Install"))["firstSetup"], true);
        {
            let config = run(json!("Status"))["status"]["config"].clone();
            assert_eq!(
                switcher::Destination::Switcher.current(&config),
                "back_long"
            );
            let change = |previous: &str, value: &str| {
                run(json!({"Configure":{"switcher":value,"previous":previous}}))
            };
            let moved = change("back_long", "red_double");
            assert_eq!(
                switcher::Destination::Switcher.current(&moved["status"]["config"]),
                "red_double"
            );
            assert_eq!(change("back_long", "off")["stale"], true);
            let quick = |previous: &str, value: &str| {
                run(json!({"Configure":{"quick":value,"previous":previous}}))
            };
            assert_eq!(quick("off", "red_double")["switcherConflict"], true);
            for value in ["settings_short", "code_241_short"] {
                let updated = quick("off", value);
                assert_eq!(
                    switcher::Destination::Quick.current(&updated["status"]["config"]),
                    value
                );
                assert_eq!(quick("off", "off")["stale"], true);
                assert_eq!(
                    quick(value, "off")["status"]["config"],
                    moved["status"]["config"]
                );
            }
            assert_eq!(change("red_double", "off")["status"]["config"], json!({}));
        }
        let settings = run(json!({"Settings":{"block_mouse":true}}));
        assert_eq!(settings["status"]["irInputDevice"], "preview");
        assert_eq!(settings["settings"]["block_mouse"], true);
        assert_eq!(run(json!("Apps"))["apps"][0]["id"], APP);
        let action = json!({"function":"screen_off"});
        assert_eq!(run(json!({"Test":action}))["preview"], true);
        let edit = json!({"Configure":{"key":"blue","previous":null,"binding":{"long":action}}});
        assert_eq!(
            run(edit.clone())["status"]["config"]["blue"]["long"],
            action
        );
        assert_eq!(run(edit)["stale"], true);
        assert_eq!(run(json!("Export"))["count"], 1);
        let digest = run(json!("Status"))["status"]["configDigest"].clone();
        assert_eq!(run(json!({"Import":"000000000000"}))["stale"], true);
        assert_eq!(
            run(json!({"Import":digest}))["status"]["config"]["blue"]["long"],
            action
        );
        assert!(
            run(json!("Logs"))["log"]
                .as_str()
                .unwrap()
                .contains("Starting Magic Mapper")
        );
        let discover = |code| {
            let state = path(&host, STATE);
            let armed = run(json!({"Discover":{"target":false}}));
            assert_eq!(armed["armed"], true);
            let socket = UnixDatagram::unbound().unwrap();
            // The very first press after the prompt must be captured.
            for value in [1, 0] {
                let msg = format!("key {code} {value}");
                socket
                    .send_to(msg.as_bytes(), state.join("control.sock"))
                    .unwrap();
            }
            request(&host, json!({"capture":armed["requestId"]}))
        };
        assert_eq!(discover(1037)["button"], "netflix");
        let cancelled = discover(412);
        assert_eq!(cancelled["returnValue"], false);
        assert_eq!(cancelled["ok"], false);
        assert_eq!(cancelled["errorText"], "cancelled");
        assert_eq!(setting(&host, "red").unwrap(), reply("red"));
        assert_eq!(setting(&host, "off").unwrap(), reply("off"));
        assert!(mapper::owns_hook(&host).unwrap());
        assert_eq!(setting(&host, "red").unwrap(), reply("red"));
        let stopped = run(json!("Stop"));
        assert_eq!(stopped["status"]["active"], false);
        assert_eq!(stopped["status"]["installed"], false);
        assert_eq!(stopped["status"]["config"], json!({"blue":{"long":action}}));
        assert!(!system::exists(&host, HOOK));
        assert_eq!(setting(&host, "status").unwrap(), reply("off"));
        assert_eq!(run(json!("Status"))["status"]["active"], false);
        assert!(mapper::boot(&host).is_err());
        assert_eq!(
            run(json!("Start"))["status"]["settings"]["block_mouse"],
            true
        );
        run(json!("Stop"));
        assert!(!system::exists(&host, MAPPER_HOOK));
    }

    #[test]
    fn mapper_rejects_legacy_undo_after_reassigning_the_shortcut() {
        let host = preview("undo");
        assert_eq!(setting(&host, "red").unwrap(), reply("red"));
        let shortcut = ok(&host, json!("Status"))["status"]["config"]["red"].clone();
        let app = json!({"function":"launch_app","inputs":{"app_id":"browser"}});
        let saved = ok(
            &host,
            json!({"Configure":{"key":"red","previous":shortcut,"binding":app}}),
        );
        let undo = json!({"Configure":{"key":"red","previous":app,"binding":shortcut,"undoDigest":saved["status"]["configDigest"]}});
        assert_eq!(setting(&host, "green").unwrap(), reply("green"));
        assert_eq!(
            request(&host, undo)["error"],
            "Invalid button mapper request."
        );
        assert_eq!(ok(&host, json!("Status"))["status"]["config"]["red"], app);
        assert_eq!(setting(&host, "status").unwrap(), reply("green"));
        ok(&host, json!("Stop"));
    }

    #[test]
    fn mapper_reset_rejects_malformed_confirmations() {
        let host = preview("reset-bad");
        let digest = "012345abcdef";
        let snapshot = json!({"digest":digest,"block_mouse":true,"ir_input_enabled":true});
        for bad in [
            json!({"reset":snapshot,"startup":"unexpected"}),
            json!({"reset":{"digest":digest,"block_mouse":true}}),
            json!({"reset":{"digest":digest,"block_mouse":0,"ir_input_enabled":true}}),
            json!({"reset":{"digest":digest,"block_mouse":true,"ir_input_enabled":true,"config":{}}}),
            json!({"reset":{"digest":"0000","block_mouse":true,"ir_input_enabled":true}}),
            json!({"reset":{"digest":"012345abcdeg","block_mouse":true,"ir_input_enabled":true}}),
            json!({"reset":[digest,true,true]}),
            json!([snapshot]),
        ] {
            assert_eq!(
                request(&host, bad.clone())["error"],
                "Invalid button mapper request.",
                "{bad}"
            );
        }
    }

    #[test]
    fn mapper_reset_requires_a_current_confirmation_and_preserves_backups() {
        let host = preview("reset");
        let run = |cmd| ok(&host, cmd);
        assert_eq!(setting(&host, "red").unwrap(), reply("red"));
        run(json!("Export"));
        let backup = path(&host, STATE).join("mappings.json");
        let saved = fs::read(&backup).unwrap();
        let earlier = run(json!({"Settings":{"block_mouse":true,"ir_exclusive_mode":false}}));
        let edit = run(json!({"Configure":{"key":"blue","previous":null,"binding":"disabled"}}));
        let before = &edit["status"];
        let command = json!({"reset":mapper::Reset::from_status(before).unwrap()});
        assert_eq!(
            command,
            json!({"reset":{
                "digest":before["configDigest"],"block_mouse":true,"ir_input_enabled":true
            }})
        );
        for (field, value) in [
            ("digest", earlier["status"]["configDigest"].clone()),
            ("block_mouse", json!(false)),
            ("ir_input_enabled", json!(false)),
        ] {
            let mut stale = command.clone();
            stale["reset"][field] = value;
            let reply = run(stale);
            assert_eq!(reply["stale"], true);
            for key in ["configDigest", "config", "settings", "pid"] {
                assert_eq!(reply["status"][key], before[key]);
            }
        }
        let held = guard(&host).unwrap();
        assert_eq!(request(&host, command.clone())["ok"], false);
        drop(held);
        let after = run(command);
        assert!(after.get("stale").is_none());
        let state = &after["status"];
        assert_eq!(state["active"], true);
        assert_eq!(state["installed"], true);
        assert_eq!(state["config"], json!({}));
        assert_eq!(
            state["settings"],
            json!({
                "block_mouse":false,"ir_input_enabled":true,"ir_exclusive_mode":false
            })
        );
        assert_eq!(setting(&host, "status").unwrap(), reply("off"));
        assert_eq!(fs::read(backup).unwrap(), saved);
        run(json!("Stop"));
    }

    #[test]
    fn mapper_reset_restores_settings_when_the_empty_config_cannot_start() {
        let host = preview("reset-fail");
        assert_eq!(setting(&host, "red").unwrap(), reply("red"));
        let before = ok(&host, json!("Status"));
        let command = json!({"reset":mapper::Reset::from_status(&before["status"]).unwrap()});
        host.put(&format!("{STATE}/reject-empty"), "");
        assert_eq!(request(&host, command)["ok"], false);
        let after = ok(&host, json!("Status"));
        assert_eq!(after["status"]["active"], true);
        for key in ["config", "settings"] {
            assert_eq!(after["status"][key], before["status"][key]);
        }
        ok(&host, json!("Stop"));
    }

    #[test]
    fn mapper_can_release_its_grab_when_input_hook_appears_after_start() {
        for command in ["Stop", "off"] {
            let host = preview(command);
            assert_eq!(setting(&host, "red").unwrap(), reply("red"));
            let marker = format!("{STATE}/inputhook");
            // Luma and the runtime each map the TV's /tmp/inputhook into their fixture directory.
            host.put("/tmp/inputhook", "LG");
            host.put(&marker, "LG");
            let status = ok(&host, json!("Status"));
            assert_eq!(status["status"]["conflict"], "live-inputhook");
            assert_eq!(status["status"]["lumaStartup"], true);
            assert_eq!(request(&host, json!("Start"))["returnValue"], false);
            if command == "Stop" {
                let response = ok(&host, json!("Stop"));
                assert_eq!(response["status"]["active"], false);
                assert_eq!(response["status"]["installed"], false);
            } else {
                assert_eq!(setting(&host, "off").unwrap(), reply("off"));
            }
            assert!(!busy(&host, &format!("{STATE}/daemon.lock")).unwrap());
            assert!(!system::exists(&host, HOOK));
            assert_eq!(
                text(&host, "/tmp/inputhook").unwrap().as_deref(),
                Some("LG")
            );
            assert_eq!(text(&host, &marker).unwrap().as_deref(), Some("LG"));
            assert!(mapper::boot(&host).is_err());
        }
    }

    #[test]
    fn mapper_conflict_does_not_stop_a_foreign_daemon_or_remove_its_hook() {
        let host = preview("foreign");
        ok(&host, json!("Install"));
        let script = text(&host, HOOK).unwrap().unwrap();
        ok(&host, json!("Stop"));
        let standalone = magic_mapper_runtime::Runtime::preview(
            path(&host, STATE),
            host.root.join("test-helper"),
        )
        .unwrap();
        let pid = standalone.install().unwrap()["pid"].clone();
        let standalone_hook = text(&host, MAPPER_HOOK).unwrap();
        host.put(HOOK, &script);
        host.put("/tmp/inputhook", "LG");
        assert_eq!(request(&host, json!("Stop"))["returnValue"], false);
        assert_eq!(setting(&host, "off").unwrap(), reply("blocked"));
        assert_eq!(standalone.status().unwrap()["pid"], pid);
        assert_eq!(text(&host, MAPPER_HOOK).unwrap(), standalone_hook);
        assert_eq!(text(&host, HOOK).unwrap(), Some(script));
        standalone.stop().unwrap();
    }

    #[test]
    fn shortcut_home_preserves_other_actions() {
        let host = preview("home-local");
        let runtime = magic_mapper_runtime::Runtime::embedded_preview(
            path(&host, STATE),
            host.root.join("test-helper"),
        )
        .unwrap();
        let select = |value| setting(&host, value).unwrap();
        let config = || runtime.status().unwrap()["config"].clone();
        assert_eq!(select("home"), reply("home"));
        assert_eq!(select("status"), reply("home"));
        let tagged = config()["home"].clone();
        assert_eq!(tagged["inputs"]["app_id"], APP);
        assert!(system::exists(&host, HOOK));
        assert!(!system::exists(&host, MAPPER_HOOK));
        assert_eq!(select("red"), reply("red"));
        assert_eq!(config(), json!({"red":tagged}));
        runtime
            .edit("home", &Value::Null, &json!("disabled"))
            .unwrap();
        assert_eq!(select("home"), reply("conflict"));
        assert_eq!(select("status"), reply("red"));
        assert_eq!(config(), json!({"home":"disabled","red":tagged}));
        let hold = json!({"long":{"function":"screen_off"}});
        runtime.edit("home", &json!("disabled"), &hold).unwrap();
        assert_eq!(select("home"), reply("home"));
        assert_eq!(select("home"), reply("home"));
        assert_eq!(
            config(),
            json!({"home":{"short":tagged,"long":hold["long"]}})
        );
        assert_eq!(select("off"), reply("off"));
        assert_eq!(config(), json!({"home":hold}));
        assert_eq!(runtime.status().unwrap()["active"], true);
        runtime.stop().unwrap();
    }

    #[test]
    fn inactive_mapper_can_release_startup_and_keep_mappings() {
        let host = preview("inactive");
        let run = |cmd| ok(&host, cmd);
        run(json!("Install"));
        run(json!({"Configure":{"key":"blue","previous":null,"binding":"disabled"}}));
        UnixDatagram::unbound()
            .unwrap()
            .send_to(b"stop", path(&host, STATE).join("control.sock"))
            .unwrap();
        wait_for(|| Ok(!busy(&host, &format!("{STATE}/daemon.lock"))?), 2).unwrap();
        let status = run(json!("Status"));
        assert_eq!(status["status"]["active"], false);
        assert_eq!(status["status"]["lumaStartup"], true);
        let reset = mapper::Reset::from_status(&status["status"]).unwrap();
        assert_eq!(
            request(&host, json!({"reset":reset}))["error"],
            "Set up the mapper first."
        );
        assert_eq!(run(json!("Status"))["status"]["active"], false);
        let stopped = run(json!("Stop"));
        assert_eq!(stopped["status"]["config"]["blue"], "disabled");
        assert_eq!(stopped["status"]["installed"], false);
        assert!(!system::exists(&host, HOOK));
    }

    #[test]
    fn mapper_standalone_requires_removal_and_never_edits_another_controller() {
        let host = preview("managed");
        host.app(MAPPER, "runtime/mapperctl");
        let mapper = magic_mapper_runtime::Runtime::preview(
            path(&host, STATE),
            host.root.join("test-helper"),
        )
        .unwrap();
        mapper.install().unwrap();
        let startup = text(&host, MAPPER_HOOK).unwrap();
        for active in [true, false] {
            let status = ok(&host, json!("Status"));
            assert_eq!(status["status"]["conflict"], "native");
            assert_eq!(status["status"]["lumaStartup"], false);
            assert!(status["status"].get("config").is_none());
            for command in [
                json!("Install"),
                json!("Stop"),
                json!("Start"),
                json!("Uninstall"),
                json!({"Configure":{"key":"green","previous":null,"binding":"disabled"}}),
                json!({"reset":mapper::Reset::from_status(&mapper.status().unwrap()).unwrap()}),
            ] {
                assert_eq!(request(&host, command)["returnValue"], false);
            }
            assert_eq!(setting(&host, "red").unwrap(), reply("blocked"));
            assert_eq!(mapper.status().unwrap()["active"], active);
            assert_eq!(text(&host, MAPPER_HOOK).unwrap(), startup);
            assert!(!system::exists(&host, HOOK));
            if active {
                mapper.stop().unwrap();
            }
        }
        system::remove(&host, MAPPER_HOOK).unwrap();
        assert_eq!(ok(&host, json!("Status"))["status"]["conflict"], "native");
        assert_eq!(request(&host, json!("Install"))["returnValue"], false);
        system::remove(&host, format!("{}/{MAPPER}/runtime/mapperctl", ROOTS[0])).unwrap();
        let status = ok(&host, json!("Status"));
        assert!(status["status"]["conflict"].is_null());
        assert_eq!(status["status"]["installed"], false);
    }

    #[test]
    fn mapper_requires_uninstall_before_changing_leftover_startup() {
        let host = preview("uninstall-first");
        host.put("/proc/sys/kernel/random/boot_id", "boot-1");
        host.put(MAPPER_HOOK, "#!/bin/sh\n# old version\n");
        let status = || ok(&host, json!("Status"))["status"].clone();
        let digest = status()["startup"]["digest"].clone();
        assert!(digest.is_string());
        // Installing the standalone app must invalidate an open confirmation,
        // even when the script itself did not change.
        for exe in ["runtime/mapperctl", "runtime/mapperctl.py"] {
            host.app(MAPPER, exe);
            let installed = status();
            assert_eq!(installed["conflict"], "native");
            assert!(installed["startup"].is_null());
            assert_eq!(request(&host, json!({"startup":digest}))["ok"], false);
            assert!(system::exists(&host, MAPPER_HOOK));
            system::remove(&host, format!("{}/{MAPPER}/{exe}", ROOTS[0])).unwrap();
        }
        assert_eq!(status()["startup"]["digest"], digest);
        ok(&host, json!({"startup":digest}));
        assert_eq!(status()["conflict"], "paused");
    }

    #[test]
    fn mapper_startup_confirmation_binds_files_and_preserves_unknown_backups() {
        let host = preview("startup");
        let boot = "/proc/sys/kernel/random/boot_id";
        host.put(boot, "boot-1");
        let script = "#!/bin/sh\n# unfamiliar Magic Mapper version\n";
        host.put(MAPPER_HOOK, script);
        let status = || ok(&host, json!("Status"))["status"].clone();
        let action = status()["startup"].clone();
        assert_eq!(action["files"], "z-magic-mapper");
        assert!(!action.to_string().contains("unfamiliar"));
        let command = json!({"startup":action["digest"]});
        host.put(MAPPER_HOOK, "#!/bin/sh\n# changed");
        assert_eq!(request(&host, command.clone())["ok"], false);
        assert!(system::exists(&host, MAPPER_HOOK));
        host.put(MAPPER_HOOK, script);
        ok(&host, command.clone());
        assert_eq!(request(&host, command)["ok"], false);
        assert_eq!(status()["conflict"], "paused");
        assert!(status()["startup"].is_null());
        assert_eq!(setting(&host, "restore").unwrap(), reply("blocked"));
        assert!(!system::exists(&host, MAPPER_HOOK));
        assert_eq!(
            text(
                &host,
                "/var/lib/webosbrew/luma-shortcut/paused/z-magic-mapper"
            )
            .unwrap()
            .as_deref(),
            Some(script)
        );
        host.put(boot, "boot-2");
        assert_eq!(status()["installed"], false);
    }

    #[test]
    fn mapper_snapshot_restart_releases_local_and_shared_pauses() {
        use std::os::unix::fs::PermissionsExt;

        for (name, hook, script) in [
            ("local", MAPPER_HOOK, "#!/bin/sh\n# another mapper\n"),
            (
                "shared",
                "/var/lib/webosbrew/init.d/inputhook",
                r#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#,
            ),
        ] {
            let host = preview(name);
            host.put("/proc/sys/kernel/random/boot_id", "snapshot");
            // Model trusted TV paths even when the test runner uses umask 002.
            let run = path(&host, "/run");
            let create_run = || {
                fs::create_dir(&run).unwrap();
                fs::set_permissions(&run, fs::Permissions::from_mode(0o755)).unwrap();
            };
            create_run();
            host.put(hook, script);
            fs::set_permissions(path(&host, hook), fs::Permissions::from_mode(0o755)).unwrap();
            let status = || ok(&host, json!("Status"))["status"].clone();
            ok(&host, json!({"startup":status()["startup"]["digest"]}));
            assert_eq!(status()["conflict"], "paused");
            assert_eq!(request(&host, json!("Start"))["ok"], false);
            // Snapshot resume replaces /run but restores the same kernel boot ID.
            fs::remove_dir_all(&run).unwrap();
            assert_eq!(request(&host, json!("Start"))["ok"], false);
            create_run();
            assert!(status()["conflict"].is_null());
            assert_eq!(setting(&host, "status").unwrap(), reply("off"));
            host.put("/tmp/inputhook", "running");
            assert_eq!(request(&host, json!("Install"))["ok"], false);
            system::remove(&host, "/tmp/inputhook").unwrap();
            assert_eq!(ok(&host, json!("Install"))["status"]["active"], true);
            ok(&host, json!("Stop"));
            assert!(!system::exists(&host, hook));
        }
    }

    #[test]
    fn pause_works_when_run_is_a_symlink_like_on_webos() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let host = preview("run-symlink");
        host.put("/proc/sys/kernel/random/boot_id", "boot");
        let real = path(&host, "/tmp/var/run");
        fs::create_dir_all(&real).unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o755)).unwrap();
        symlink(&real, path(&host, "/run")).unwrap();
        let hook = "/var/lib/webosbrew/init.d/inputhook";
        host.put(
            hook,
            r#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#,
        );
        fs::set_permissions(path(&host, hook), fs::Permissions::from_mode(0o755)).unwrap();
        let digest = ok(&host, json!("Status"))["status"]["startup"]["digest"].clone();
        ok(&host, json!({"startup":digest}));
        assert!(!system::exists(&host, hook));
    }

    #[test]
    fn pause_works_when_run_is_not_trusted() {
        use std::os::unix::fs::PermissionsExt;

        let host = preview("run-untrusted");
        host.put("/proc/sys/kernel/random/boot_id", "boot");
        let run = path(&host, "/run");
        fs::create_dir(&run).unwrap();
        fs::set_permissions(&run, fs::Permissions::from_mode(0o777)).unwrap();
        let hook = "/var/lib/webosbrew/init.d/inputhook";
        host.put(
            hook,
            r#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#,
        );
        fs::set_permissions(path(&host, hook), fs::Permissions::from_mode(0o755)).unwrap();
        let digest = ok(&host, json!("Status"))["status"]["startup"]["digest"].clone();
        ok(&host, json!({"startup":digest}));
        assert!(!system::exists(&host, hook));
        assert!(!system::exists(&host, "/run/luma-mapper-paused"));
    }

    #[test]
    fn old_native_pause_still_checks_installed_app_and_daemon_lock() {
        let host = preview("snapshot-upgrade");
        host.put("/proc/sys/kernel/random/boot_id", "snapshot");
        let mapper = magic_mapper_runtime::Runtime::preview(
            path(&host, STATE),
            host.root.join("test-helper"),
        )
        .unwrap();
        mapper.install().unwrap();
        mapper.stop().unwrap();
        let startup = text(&host, MAPPER_HOOK).unwrap().unwrap();
        let status = || ok(&host, json!("Status"))["status"].clone();
        ok(&host, json!({"startup":status()["startup"]["digest"]}));
        assert_eq!(status()["conflict"], "paused");
        assert_eq!(request(&host, json!("Start"))["ok"], false);
        let file = "/var/lib/webosbrew/luma-shortcut/paused/hooks.json";
        let record = system::json(&host, file).unwrap();
        host.put(
            file,
            &json!({"boot":"snapshot","scripts":record["scripts"]}).to_string(),
        );
        host.app(MAPPER, "runtime/mapperctl");
        assert_eq!(status()["conflict"], "native");
        assert_eq!(request(&host, json!("Install"))["ok"], false);
        system::remove(&host, format!("{}/{MAPPER}/runtime/mapperctl", ROOTS[0])).unwrap();
        let lock = File::open(path(&host, STATE).join("daemon.lock")).unwrap();
        lock.try_lock().unwrap();
        assert_eq!(request(&host, json!("Start"))["ok"], false);
        // A concurrent test can fork and retain the descriptor until exec.
        lock.unlock().unwrap();
        assert!(status()["conflict"].is_null());
        assert_eq!(ok(&host, json!("Install"))["status"]["active"], true);
        ok(&host, json!("Stop"));
        assert_eq!(
            text(
                &host,
                "/var/lib/webosbrew/luma-shortcut/paused/z-magic-mapper"
            )
            .unwrap(),
            Some(startup)
        );
    }

    #[test]
    fn mapper_busy_runtime_does_not_leave_a_restart_requirement() {
        let host = preview("shared-busy");
        host.put("/proc/sys/kernel/random/boot_id", "boot-1");
        let hook = "/var/lib/webosbrew/init.d/start_magic_mapper";
        host.put(hook, "/usr/bin/python3 -u /home/root/magic_mapper.py");
        let status = || ok(&host, json!("Status"))["status"].clone();
        let digest = status()["startup"]["digest"].clone();
        assert!(digest.is_string());
        let lock = File::open(path(&host, STATE)).unwrap();
        lock.try_lock().unwrap();
        assert_eq!(request(&host, json!({"startup":digest}))["ok"], false);
        drop(lock);
        assert!(system::exists(&host, hook));
        system::remove(&host, hook).unwrap();
        assert!(status()["conflict"].is_null());
        assert_eq!(setting(&host, "diagnose").unwrap(), reply("clear"));
    }

    #[test]
    fn mapper_second_pause_cannot_displace_a_shared_backup() {
        let host = preview("shared-second");
        host.put("/proc/sys/kernel/random/boot_id", "boot-1");
        let hook = "/var/lib/webosbrew/init.d/start_magic_mapper";
        let input = "/var/lib/webosbrew/init.d/inputhook";
        let script = "/usr/bin/python3 -u /home/root/magic_mapper.py";
        host.put(hook, script);
        let action = || ok(&host, json!("Status"))["status"]["startup"].clone();
        ok(&host, json!({"startup":action()["digest"]}));
        let restore = action()["digest"].clone();
        host.put("/proc/sys/kernel/random/boot_id", "boot-2");
        host.put(
            input,
            r#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#,
        );
        assert!(action().is_null());
        assert_eq!(setting(&host, "pause-inputhook").unwrap(), reply("blocked"));
        host.put(MAPPER_HOOK, "#!/bin/sh\n# another script");
        assert!(action().is_null());
        system::remove(&host, MAPPER_HOOK).unwrap();
        system::remove(&host, input).unwrap();
        ok(&host, json!({"startup":restore}));
        assert_eq!(text(&host, hook).unwrap().as_deref(), Some(script));
    }

    #[test]
    fn mapper_releases_stale_pause_after_external_restore_and_reboot() {
        use std::os::unix::fs::PermissionsExt;
        let host = preview("shared-external");
        let boot = "/proc/sys/kernel/random/boot_id";
        host.put(boot, "boot-1");
        let hook = "/var/lib/webosbrew/init.d/start_magic_mapper";
        host.put(hook, "/usr/bin/python3 -u /home/root/magic_mapper.py");
        let action = || ok(&host, json!("Status"))["status"]["startup"].clone();
        ok(&host, json!({"startup":action()["digest"]}));

        // Another controller restores the script, then its installer removes it.
        let runtime = mapper::connect(&host).unwrap();
        runtime
            .change_startup(action()["digest"].as_str().unwrap())
            .unwrap();
        assert_eq!(action()["files"], "start_magic_mapper");
        system::remove(&host, hook).unwrap();
        host.put(
            "/var/lib/webosbrew/init.d/inputhook",
            r#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#,
        );
        assert!(action().is_null());
        assert_eq!(setting(&host, "pause-inputhook").unwrap(), reply("blocked"));
        host.put(boot, "boot-2");
        let dir = path(&host, STATE).join("paused-startup");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(setting(&host, "pause-inputhook").unwrap(), reply("blocked"));
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let lock = runtime
            .inspect_startup_backup("start_magic_mapper")
            .unwrap();
        assert!(action().is_null());
        assert_eq!(setting(&host, "pause-inputhook").unwrap(), reply("blocked"));
        drop(lock);
        assert_eq!(action()["files"], "inputhook");
        assert_eq!(setting(&host, "pause-inputhook").unwrap(), reply("paused"));
        assert_eq!(setting(&host, "restore").unwrap(), reply("inputhook"));
    }

    #[test]
    fn mapper_shared_pause_keeps_the_restart_gate_and_supports_cli_restore() {
        let host = preview("shared-pause");
        let boot = "/proc/sys/kernel/random/boot_id";
        host.put(boot, "boot-1");
        let hook = "/var/lib/webosbrew/init.d/inputhook";
        let script =
            r#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#;
        host.put(hook, script);
        let status = || ok(&host, json!("Status"))["status"].clone();
        let digest = status()["startup"]["digest"].clone();
        ok(&host, json!({"startup":digest}));
        assert_eq!(status()["conflict"], "paused");
        assert_eq!(setting(&host, "diagnose").unwrap(), reply("paused"));
        assert_eq!(request(&host, json!("Start"))["ok"], false);
        assert!(path(&host, STATE).join("paused-startup").is_dir());
        assert!(!system::exists(&host, hook));
        let restore = status()["startup"]["digest"].clone();
        assert!(restore.is_string());
        host.put(boot, "boot-2");
        assert_eq!(status()["installed"], false);
        host.put(HOOK, "other launcher");
        assert_eq!(request(&host, json!({"startup":restore}))["ok"], false);
        assert_eq!(setting(&host, "restore").unwrap(), reply("inuse"));
        system::remove(&host, HOOK).unwrap();
        assert_eq!(setting(&host, "restore").unwrap(), reply("inputhook"));
        assert_eq!(text(&host, hook).unwrap().as_deref(), Some(script));
    }

    #[test]
    fn mapper_refuses_unsafe_shared_scripts_without_falling_back() {
        use std::os::unix::fs::PermissionsExt;
        let host = preview("unsafe-shared");
        host.put("/proc/sys/kernel/random/boot_id", "boot-1");
        let hook = "/var/lib/webosbrew/init.d/start_magic_mapper";
        host.put(hook, "/usr/bin/python3 -u /home/root/magic_mapper.py");
        let action = || ok(&host, json!("Status"))["status"]["startup"].clone();
        let digest = action()["digest"].clone();
        assert!(digest.is_string());
        fs::set_permissions(path(&host, hook), fs::Permissions::from_mode(0o666)).unwrap();
        assert!(action().is_null());
        assert_eq!(request(&host, json!({"startup":digest}))["ok"], false);
        assert!(system::exists(&host, hook));
    }

    #[test]
    fn mapper_startup_restores_known_hooks_and_rejects_missing_or_linked_files() {
        let host = preview("startup-known");
        host.put("/proc/sys/kernel/random/boot_id", "boot-1");
        let script = "/usr/bin/python3 -u /home/root/magic_mapper.py";
        let hook = "/var/lib/webosbrew/init.d/start_magic_mapper";
        host.put(hook, script);
        let action = || ok(&host, json!("Status"))["status"]["startup"].clone();
        let pause = action();
        assert_eq!(pause["restore"], false);
        ok(&host, json!({"startup":pause["digest"]}));
        assert!(!system::exists(&host, hook));
        let restore = action();
        assert_eq!(restore["restore"], true);
        assert_ne!(pause["digest"], restore["digest"]);
        ok(&host, json!({"startup":restore["digest"]}));
        assert_eq!(text(&host, hook).unwrap().as_deref(), Some(script));
        system::remove(&host, hook).unwrap();
        host.put("/tmp/inputhook", "session");
        assert!(action().is_null());
        std::os::unix::fs::symlink(path(&host, "/tmp/inputhook"), path(&host, hook)).unwrap();
        assert!(action().is_null());
        assert_eq!(
            request(&host, json!({"startup":pause["digest"]}))["ok"],
            false
        );
        assert_eq!(
            text(&host, "/tmp/inputhook").unwrap().as_deref(),
            Some("session")
        );
    }

    #[test]
    fn mapper_diagnostics_distinguish_processes_from_startup_hooks() {
        let host = preview("shared-diagnostics");
        let status = || ok(&host, json!("Status"))["status"]["conflict"].clone();
        let process = "/proc/123/cmdline";
        let startup = "/var/lib/webosbrew/init.d/start_magic_mapper";
        host.put(process, "vim\0/home/root/magic_mapper.py\0");
        assert!(status().is_null());
        host.put(
            process,
            "/usr/bin/python3\0-B\0/home/root/magic_mapper.py\0",
        );
        assert_eq!(status(), "live-python");
        host.put(startup, "/usr/bin/python3 -u /home/root/magic_mapper.py");
        assert_eq!(status(), "python");
        assert_eq!(request(&host, json!("Install"))["returnValue"], false);
        assert!(system::exists(&host, startup));
        system::remove(&host, startup).unwrap();
        assert_eq!(status(), "live-python");
        system::remove(&host, process).unwrap();
        assert!(status().is_null());
    }

    #[test]
    fn mapper_rejects_malformed_requests_foreign_hooks_and_legacy_conflicts() {
        let host = preview("blocked");
        for bad in ["%%%", "AAAA", "Zg==;", &"x".repeat(96 * 1024 + 1)] {
            let response = mapper::reply_to(&host, bad);
            assert_eq!(response["returnValue"], false);
            assert!(!response.to_string().contains(bad));
        }
        for bad in [
            json!("Uninstall"),
            json!({"Configure":{"key":"../bad"}}),
            json!({"Import":"../config.json"}),
        ] {
            assert_eq!(request(&host, bad)["returnValue"], false);
        }
        host.put(HOOK, "foreign");
        assert_eq!(ok(&host, json!("Status"))["status"]["conflict"], "blocked");
        assert_eq!(request(&host, json!("Install"))["returnValue"], false);
        assert_eq!(text(&host, HOOK).unwrap().as_deref(), Some("foreign"));
        system::remove(&host, HOOK).unwrap();
        host.put("/tmp/inputhook", "");
        assert_eq!(
            ok(&host, json!("Status"))["status"]["conflict"],
            "live-inputhook"
        );
        assert_eq!(request(&host, json!("Install"))["returnValue"], false);
        assert!(!system::exists(&host, HOOK));
        system::remove(&host, "/tmp/inputhook").unwrap();
        host.put(&format!("{STATE}/config.json"), r#"{"blue":"disabled"}"#);
        assert_eq!(setting(&host, "red").unwrap(), reply("conflict"));
        assert_eq!(ok(&host, json!("Status"))["status"]["active"], false);
        assert!(!system::exists(&host, HOOK));
    }

    #[test]
    fn slow_piccap_probe_does_not_block_another_remote_read() {
        let host = preview("slow-probe");
        let runtime = mapper::connect(&host).unwrap();
        let lock = guard(&host).unwrap();
        // The speculative caller has timed out. Its PicCap query is still
        // outstanding when the user enters Remote for a normal status read.
        let result = mapper::status(
            &host,
            &runtime,
            runtime.status().unwrap(),
            lock,
            false,
            |_| {
                assert_eq!(ok(&host, json!("Status"))["status"]["active"], false);
                false
            },
        )
        .unwrap();
        assert_eq!(result["piccap"], false);
    }

    #[test]
    fn remote_visit_upgrades_the_active_mapper_after_prefetch() {
        let host = preview("ir-upgrade");
        let runtime = mapper::connect(&host).unwrap();
        let mut old = ok(&host, json!("Install"))["status"].clone();
        old["version"] = json!("1.4.0");
        host.put(
            &format!("{STATE}/settings.json"),
            r#"{"block_mouse":true,"ir_exclusive_mode":true,"ir_input_enabled":false}"#,
        );
        let visit = |state, prefetch| {
            mapper::status(
                &host,
                &runtime,
                state,
                guard(&host).unwrap(),
                prefetch,
                |_| false,
            )
            .unwrap()
        };
        let prefetch = visit(old.clone(), true);
        let untouched = runtime.status().unwrap();
        let after = visit(old.clone(), false)["status"].take();
        let current = ok(&host, json!("Status"));
        ok(&host, json!("Stop"));
        assert!(prefetch["status"].is_null());
        assert_eq!(untouched["pid"], old["pid"]);
        assert_eq!(untouched["settings"]["ir_input_enabled"], false);
        assert_ne!(after["pid"], old["pid"]);
        assert_eq!(after["config"], old["config"]);
        assert_eq!(after["settings"]["block_mouse"], true);
        assert_eq!(after["irInputDevice"], "preview");
        assert_eq!(current["status"]["pid"], after["pid"]);
    }

    #[test]
    fn settings_preview_leaves_legacy_shortcuts_alone_and_reads_the_live_shortcut() {
        let host = preview("prefetch");
        host.put(BUTTON, "red");
        let script = hook(&helper(&host).unwrap());
        host.put(HOOK, &script);
        let deferred = ok(&host, json!({"prefetch":true}));
        assert!(deferred["status"].is_null());
        assert_eq!(text(&host, HOOK).unwrap(), Some(script));
        assert_eq!(saved(&host).unwrap(), "red");
        assert!(!busy(&host, &format!("{STATE}/daemon.lock")).unwrap());
        assert_eq!(ok(&host, json!("Status"))["status"]["active"], true);
        let live = ok(&host, json!({"prefetch":true}));
        assert_eq!(live["status"]["active"], true);
        assert_eq!(live["shortcut"], "red");
        ok(&host, json!("Stop"));
    }

    #[test]
    fn mapper_recovers_interrupted_upgrade_and_ignores_orphaned_preferences() {
        let host = preview("recover");
        host.put(BUTTON, "red");
        assert_eq!(setting(&host, "status").unwrap(), reply("off"));
        assert_eq!(ok(&host, json!("Status"))["status"]["active"], false);
        assert!(!system::exists(&host, HOOK));
        host.put(HOOK, &hook(&helper(&host).unwrap()));
        let report = ok(&host, json!("Status"));
        assert_eq!(report["status"]["active"], true);
        assert_eq!(report["status"]["settings"]["ir_input_enabled"], true);
        assert!(!system::exists(&host, BUTTON));
        // Recreate an interrupted migration just after the hook was updated.
        let state = path(&host, STATE);
        UnixDatagram::unbound()
            .unwrap()
            .send_to(b"stop", state.join("control.sock"))
            .unwrap();
        wait_for(|| Ok(!busy(&host, &format!("{STATE}/daemon.lock"))?), 2).unwrap();
        host.put(BUTTON, "red");
        host.put(&format!("{STATE}/config.json"), "{}");
        mapper::boot(&host).unwrap();
        assert_eq!(setting(&host, "status").unwrap(), reply("red"));
        assert!(!system::exists(&host, BUTTON));
        ok(&host, json!("Stop"));
    }

    #[test]
    fn mapper_failed_install_never_arms_an_orphaned_shortcut() {
        let host = preview("orphan");
        host.put(BUTTON, "red");
        host.put(&format!("{STATE}/config.json"), r#"{"red":"disabled"}"#);
        assert_eq!(request(&host, json!("Install"))["returnValue"], false);
        assert!(!system::exists(&host, HOOK));
        assert!(host.starts.borrow().is_empty());
        assert!(!busy(&host, WORKER).unwrap());
        assert!(!busy(&host, &format!("{STATE}/daemon.lock")).unwrap());
        assert_eq!(saved(&host).unwrap(), "red");
        assert_eq!(
            system::json(&host, format!("{STATE}/config.json")).unwrap(),
            json!({"red":"disabled"})
        );
    }

    #[test]
    fn mapper_failed_upgrade_restores_a_paused_legacy_hook_without_starting_it() {
        let host = preview("paused");
        let original = hook(&helper(&host).unwrap());
        host.put(HOOK, &original);
        host.put(BUTTON, "red");
        host.put("/test-helper", "#!/bin/sh\nexit 1\n");
        assert_eq!(request(&host, json!("Install"))["returnValue"], false);
        assert!(host.starts.borrow().is_empty());
        assert_eq!(text(&host, HOOK).unwrap(), Some(original));
        assert_eq!(saved(&host).unwrap(), "red");
        assert!(!busy(&host, WORKER).unwrap());
    }

    #[test]
    fn mapper_failed_upgrade_restores_previous_shortcut_worker() {
        let host = preview("failed");
        setting(&host, "status").unwrap();
        apply(&host, "red").unwrap();
        let original = text(&host, HOOK).unwrap();
        host.put("/test-helper", "#!/bin/sh\nexit 1\n");
        assert!(setting(&host, "status").is_err());
        assert_eq!(text(&host, HOOK).unwrap(), original);
        assert_eq!(saved(&host).unwrap(), "red");
        assert!(busy(&host, READY).unwrap());
        assert_eq!(*host.starts.borrow(), ["red", "red"]);
        assert_eq!(setting(&host, "off").unwrap(), reply("off"));
    }

    #[test]
    fn shortcut_setting_migrates_restarts_and_rejects_foreign_hooks() {
        let host = preview("old");
        let select = |s| setting(&host, s);
        assert_eq!(select("status").unwrap(), reply("off"));
        // Simulate upgrading while the old worker owns the remote.
        apply(&host, "red").unwrap();
        assert!(busy(&host, READY).unwrap());
        assert_eq!(select("status").unwrap(), reply("red"));
        assert!(!busy(&host, WORKER).unwrap());
        assert_eq!(select("red").unwrap(), reply("red"));
        assert_eq!(select("blue").unwrap(), reply("blue"));
        assert_eq!(select("status").unwrap(), reply("blue"));
        assert_eq!(*host.starts.borrow(), ["red"]);
        let state = |key| path(&host, STATE).join(key);
        assert!(
            system::json(&host, format!("{STATE}/settings.json")).unwrap()["ir_input_enabled"]
                == true
        );
        // Simulate process loss with the persisted boot hook still in place.
        UnixDatagram::unbound()
            .unwrap()
            .send_to(b"stop", state("control.sock"))
            .unwrap();
        wait_for(|| Ok(!busy(&host, &format!("{STATE}/daemon.lock"))?), 2).unwrap();
        assert_eq!(select("status").unwrap(), reply("inactive"));
        mapper::boot(&host).unwrap();
        assert_eq!(select("status").unwrap(), reply("blue"));
        assert_eq!(select("off").unwrap(), reply("off"));
        assert!(mapper::owns_hook(&host).unwrap());
        ok(&host, json!("Stop"));
        assert!(!system::exists(&host, HOOK));
        assert!(!system::exists(&host, BUTTON));
        host.app(MAPPER, "runtime/mapperctl");
        host.put(MAPPER_HOOK, "unrelated");
        assert_eq!(select("blue").unwrap(), reply("blocked"));
        assert_eq!(host.starts.borrow().len(), 1);
        assert!(!system::exists(&host, HOOK));
    }
}
