//! Luma and Magic Mapper must never compete for the exclusive input grab.
mod legacy;
use crate::{
    APP, ROOTS, Result, shortcut,
    system::{self, System},
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io,
    os::{fd::AsRawFd, unix::net::UnixDatagram},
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
        "red"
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
    Managed(String),
    Conflict,
}
fn python_running(sys: &impl System) -> Result<bool> {
    // A manually started legacy mapper need not have an init.d hook.
    for entry in fs::read_dir(path(sys, "/proc"))
        .map_err(|e| e.to_string())?
        .flatten()
    {
        if entry.file_name().to_string_lossy().parse::<u32>().is_err() {
            continue;
        }
        let Ok(cmd) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        // A text editor or a copy command may also name a mapper script.
        // Match only the interpreter and its script argument.
        let mut args = cmd.split(|b| *b == 0);
        let Some(interpreter) = args.next().and_then(|a| a.rsplit(|b| *b == b'/').next()) else {
            continue;
        };
        let Some(version) = interpreter.strip_prefix(b"python") else {
            continue;
        };
        if !version.iter().all(|b| b.is_ascii_digit() || *b == b'.') {
            continue;
        }
        let script = args.find(|arg| !matches!(*arg, b"-u" | b"-B" | b"--"));
        if matches!(
            script.and_then(|s| s.rsplit(|b| *b == b'/').next()),
            Some(b"managed_mapper.py" | b"magic_mapper.py")
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn owner(sys: &impl System) -> Result<Owner> {
    if legacy::blocked(sys) {
        return Ok(Owner::Conflict);
    }
    if python_running(sys)? {
        return Ok(Owner::Conflict);
    }
    if let Some(script) = text(sys, MAPPER_HOOK)? {
        for root in ROOTS {
            let dir = format!("{root}/{MAPPER}");
            if script.lines().any(|line| line == format!("APP_DIR={dir}"))
                && script.lines().any(|line| {
                    line == r#"exec /bin/sh "$APP_DIR/runtime/mapperctl.sh" start >/dev/null 2>&1"#
                })
                && installed(sys, root, MAPPER, "runtime/mapperctl")
            {
                return Ok(Owner::Managed(format!("{dir}/runtime/mapperctl")));
            }
        }
        return Ok(Owner::Conflict);
    }
    let lock = "/var/lib/webosbrew/magic-mapper/daemon.lock";
    if regular(sys, lock) && busy(sys, lock)? {
        return Ok(Owner::Conflict);
    }
    Ok(Owner::Local)
}

fn delegate(sys: &impl System, exe: &str, value: &str) -> Result<Value> {
    let out = sys.run(
        exe,
        &["luma-shortcut".into(), value.into()],
        Duration::from_secs(14),
        4096,
    )?;
    let result: Value =
        serde_json::from_slice(&out.stdout).map_err(|_| "Invalid Magic Mapper response")?;
    let key = result["button"]
        .as_str()
        .ok_or("Missing shortcut response")?;
    let allowed = match key {
        "conflict" => true,
        "inactive" => value != "off",
        _ => (button(key) || key == "off") && (value == "status" || key == value),
    };
    if !out.success || result["ok"] != true || !allowed {
        return Err("Magic Mapper refused the shortcut".into());
    }
    Ok(reply(key))
}

// flock is shared with mapperctl. Rust's File::try_lock requires Rust 1.89,
// one release newer than the launcher's minimum toolchain.
fn lock(file: &File) -> io::Result<bool> {
    unsafe extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }
    // SAFETY: the live descriptor is borrowed. LOCK_EX | LOCK_NB is 2 | 4 on Linux and macOS.
    if unsafe { flock(file.as_raw_fd(), 2 | 4) } == 0 {
        return Ok(true);
    }
    let e = io::Error::last_os_error();
    if e.kind() == io::ErrorKind::WouldBlock {
        Ok(false)
    } else {
        Err(e)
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
    match File::open(path(sys, name)) {
        Ok(file) => lock(&file).map(|free| !free).map_err(|e| e.to_string()),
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
    system::mkdir(sys, "/var/lib/webosbrew")?;
    system::mkdir(sys, "/var/lib/webosbrew/init.d")?;
    system::mkdir(sys, DIR)?;
    let guard = File::open(path(sys, DIR)).map_err(|e| e.to_string())?;
    if !lock(&guard).map_err(|e| e.to_string())? {
        return Err("Another shortcut change is in progress".into());
    }
    if diagnostic {
        return legacy::dispatch(sys, value).map(reply);
    }
    let existing = text(sys, HOOK)?;
    if let Some(script) = &existing
        && !ROOTS
            .iter()
            .any(|r| *script == hook(&format!("{r}/{APP}/luma-helper")))
    {
        return Ok(reply("blocked"));
    }
    let old = saved(sys)?;
    let local = existing.is_some() || old != "off" || busy(sys, WORKER)?;
    if !(local && value == "off") {
        match owner(sys)? {
            Owner::Managed(exe) if !local => return delegate(sys, &exe, value),
            Owner::Managed(_) | Owner::Conflict => return Ok(reply("blocked")),
            Owner::Local => (),
        }
    }
    let key = if value == "status" {
        old.as_str()
    } else {
        value
    };
    if key == old && (!local || (key != "off" && existing.is_some() && busy(sys, READY)?)) {
        return Ok(reply(key));
    }
    if let Err(e) = apply(sys, key) {
        if old == key || (saved(sys)? == old && busy(sys, READY)?) {
            return Err(e);
        }
        if let Err(rollback) = apply(sys, &old) {
            return Err(format!("{e}. Cannot restore previous shortcut: {rollback}"));
        }
        return Err(e);
    }
    Ok(reply(key))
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
            let mut out = system::Output {
                success: true,
                stdout: vec![],
                stderr: vec![],
            };
            if exe == "/usr/bin/systemd-run" {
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
            } else {
                assert_eq!(exe, format!("{}/{MAPPER}/runtime/mapperctl", ROOTS[0]));
                assert_eq!(args[0], "luma-shortcut");
                let key = match args[1].as_str() {
                    "status" if self.root.join("stopped").is_file() => "inactive",
                    "status" => "blue",
                    "green" => "inactive",
                    "red" => "conflict",
                    "alexa" => "wrong",
                    key => key,
                };
                out.stdout = json!({"ok":true,"button":key,"config":{"ignored":true}})
                    .to_string()
                    .into_bytes();
            }
            Ok(out)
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

    #[test]
    fn shortcut_setting_changes_rolls_back_restarts_and_delegates() {
        let _no_spawn = crate::tests::PROCESS_SPAWN.read().unwrap();
        let host = Host {
            root: PathBuf::from(format!("/tmp/luma-test-{}", std::process::id())),
            starts: RefCell::new(vec![]),
        };
        fs::create_dir(&host.root).unwrap();
        host.put("/proc/self/stat", "");
        host.put("/var/lib/test", "");
        host.put("/usr/bin/systemd-run", "");
        host.app(APP, "luma-helper");
        let select = |s| setting(&host, s);
        assert_eq!(select("status").unwrap(), reply("off"));
        assert_eq!(select("red").unwrap(), reply("red"));
        assert_eq!(select("red").unwrap(), reply("red"));
        assert_eq!(select("blue").unwrap(), reply("blue"));
        assert!(select("green").is_err());
        assert_eq!(select("status").unwrap(), reply("blue"));
        assert_eq!(*host.starts.borrow(), ["red", "blue", "green", "blue"]);
        // Simulate process loss with the persisted boot hook still in place.
        UnixDatagram::unbound()
            .unwrap()
            .send_to(b"stop", path(&host, SOCKET))
            .unwrap();
        wait_for(|| Ok(!busy(&host, WORKER)?), 2).unwrap();
        assert_eq!(select("status").unwrap(), reply("blue"));
        assert_eq!(host.starts.borrow().len(), 5);
        assert_eq!(select("off").unwrap(), reply("off"));
        assert!(!system::exists(&host, HOOK));
        assert!(!system::exists(&host, BUTTON));
        host.app(MAPPER, "runtime/mapperctl");
        host.put(MAPPER_HOOK, "unrelated");
        assert_eq!(select("blue").unwrap(), reply("blocked"));
        host.put(MAPPER_HOOK,&format!("APP_DIR={}/{MAPPER}\nexec /bin/sh \"$APP_DIR/runtime/mapperctl.sh\" start >/dev/null 2>&1\n",ROOTS[0]));
        assert_eq!(select("status").unwrap(), reply("blue"));
        assert_eq!(select("red").unwrap(), reply("conflict"));
        assert_eq!(select("prime").unwrap(), reply("prime"));
        assert!(select("alexa").is_err());
        host.put("/stopped", "");
        assert_eq!(select("status").unwrap(), reply("inactive"));
        assert_eq!(select("green").unwrap(), reply("inactive"));
        assert_eq!(select("off").unwrap(), reply("off"));
        assert_eq!(host.starts.borrow().len(), 5);
        assert!(!system::exists(&host, HOOK));
    }
}
