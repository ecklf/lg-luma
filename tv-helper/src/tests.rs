use super::*;
use crate::system::{Output, System};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
const DIR: &str = "/media/developer/apps/usr/palm/applications/com.ecklf.luma";
const EXE: &str = "/usr/bin/com.webos.app.home";
const FILTER_SOURCE: &str = include_str!("../../tv/home-filter.js");
// A child inherits open flock descriptors until exec, even with CLOEXEC. Keep
// process launches out of shortcut fixtures that release and reacquire locks.
pub(crate) static PROCESS_SPAWN: std::sync::RwLock<()> = std::sync::RwLock::new(());

struct Fixture {
    root: PathBuf,
    calls: RefCell<Vec<String>>,
    replies: RefCell<HashMap<String, VecDeque<Result<Value>>>>,
    mounts: RefCell<BTreeMap<String, String>>,
    front: RefCell<String>,
    launch_front: Cell<bool>,
    normal: Cell<bool>,
    close_normal: Cell<bool>,
    uid: Cell<u32>,
    pauses: Cell<usize>,
    fail_unmount: Cell<bool>,
    stuck: Cell<bool>,
    /// LG's com.webos.surfacemanager.keyFilters chain in com.webos.service.config.
    filters: RefCell<Vec<Value>>,
    /// general/lastInputApp in com.webos.settingsservice.
    last_input_app: RefCell<String>,
    fail_config: Cell<bool>,
    fail_ls_control: Cell<bool>,
}
impl Fixture {
    fn new() -> Self {
        Self::under(&std::env::temp_dir())
    }
    /// The root is canonical like the paths Home::install derives from it: macOS TMPDIR
    /// (/var/folders/...) is a symlinked parent of /private/var/folders/....
    fn under(parent: &Path) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = parent.join(format!(
            "luma-native-fixture-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let f = Self {
            root,
            calls: RefCell::new(vec![]),
            replies: RefCell::new(HashMap::new()),
            mounts: RefCell::new(BTreeMap::new()),
            front: RefCell::new("other.app".into()),
            launch_front: Cell::new(true),
            normal: Cell::new(false),
            close_normal: Cell::new(true),
            uid: Cell::new(0),
            pauses: Cell::new(0),
            fail_unmount: Cell::new(false),
            stuck: Cell::new(false),
            filters: RefCell::new(vec![
                json!({"handler":"handleScreenSaver","file":"/usr/lib/qt5/qml/KeyFilters/systemUi.js"}),
                json!({"handler":"handleSystemKeys","file":"/usr/lib/qt5/qml/KeyFilters/systemUi.js"}),
            ]),
            last_input_app: RefCell::new("com.webos.app.livetv".into()),
            fail_config: Cell::new(false),
            fail_ls_control: Cell::new(false),
        };
        for dir in [
            "/var/lib/luma-home/app",
            "/var/lib/webosbrew/init.d",
            "/var/run",
            "/proc/self",
        ] {
            fs::create_dir_all(f.p(dir)).unwrap();
        }
        f.put("/proc/self/mountinfo", b"");
        f.put("/etc/starfish-release", b"Rockhopper release 5.6.2-21");
        for id in [home::HOME, home::FULL_HOME] {
            f.put(&format!("/usr/bin/{id}"), format!("stock-{id}").as_bytes());
            f.put_json(
                &format!("/usr/palm/applications/{id}/appinfo.json"),
                stock(id),
            );
        }
        f.put_json(&format!("{DIR}/appinfo.json"),json!({"id":APP,"type":"native","main":"luma","icon":"app-icon.png","largeIcon":"app-icon-large.png","supportGIP":true}));
        f.put(&format!("{DIR}/luma"), b"native-luma");
        f.put(&format!("{DIR}/luma-helper"), b"native-helper");
        f.put(&format!("{DIR}/luma-early"), b"native-early");
        f.put(&format!("{DIR}/home-filter.js"), FILTER_SOURCE.as_bytes());
        f.put(&format!("{DIR}/home.sh"), b"#!/bin/sh\n");
        f.put_json(
            "/var/lib/eim/lastinput",
            json!({"type":"DTV","appId":"com.webos.app.livetv","physicalLastSourceId":"DTV","physicalLastSourceAppId":"com.webos.app.livetv"}),
        );
        f.put(&format!("{DIR}/home.sh"), b"#!/bin/sh\n");
        f.put(&format!("{DIR}/splash.png"), b"default");
        f
    }
    fn p(&self, path: &str) -> PathBuf {
        self.path(Path::new(path))
    }
    fn put(&self, path: &str, bytes: &[u8]) {
        let p = self.p(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }
    fn put_json(&self, path: &str, value: Value) {
        self.put(path, value.to_string().as_bytes());
    }
    fn config(&self, method: &str, id: &str) -> home::Config {
        home::Config {
            enabled: true,
            method: method.into(),
            app_dir: DIR.into(),
            stock: stock(id),
            home_id: id.into(),
            extra: BTreeMap::new(),
        }
    }
    fn reply(&self, method: &str, value: Result<Value>) {
        self.replies
            .borrow_mut()
            .entry(method.into())
            .or_default()
            .push_back(value);
    }
    fn sync_mounts(&self) {
        let data = self
            .mounts
            .borrow()
            .iter()
            .map(|(target, source)| format!("1 0 0:1 {source} {target} rw - ext4 /dev/test rw\n"))
            .collect::<String>();
        self.put("/proc/self/mountinfo", data.as_bytes());
    }
    fn mount(&self, source: &str, target: &str) {
        let p = self.p(target);
        let backup = p.with_file_name(format!(
            "{}.stock",
            p.file_name().unwrap().to_string_lossy()
        ));
        fs::rename(&p, &backup).unwrap();
        if self.p(source).is_dir() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(self.p(source), &p).unwrap();
        } else {
            fs::hard_link(self.p(source), &p).unwrap();
        }
        self.mounts
            .borrow_mut()
            .insert(target.into(), source.into());
        self.sync_mounts();
    }
    fn unmount(&self, target: &str) {
        let p = self.p(target);
        fs::remove_file(&p).unwrap();
        let backup = p.with_file_name(format!(
            "{}.stock",
            p.file_name().unwrap().to_string_lossy()
        ));
        fs::rename(backup, p).unwrap();
        self.mounts.borrow_mut().remove(target);
        self.sync_mounts();
    }
    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
    fn read(&self, path: &str) -> Vec<u8> {
        fs::read(self.p(path)).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
impl System for Fixture {
    fn path(&self, p: &Path) -> PathBuf {
        self.root.join(p.strip_prefix("/").unwrap_or(p))
    }
    fn uid(&self) -> u32 {
        self.uid.get()
    }
    fn pause(&self) {
        self.pauses.set(self.pauses.get() + 1);
    }
    fn terminate(&self, pid: u32) -> Result<()> {
        self.calls.borrow_mut().push(format!("kill {pid}"));
        if !self.stuck.get() {
            fs::remove_dir_all(self.p(&format!("/proc/{pid}"))).unwrap();
        }
        Ok(())
    }
    fn run(&self, program: &str, args: &[String], _: Duration, _: usize) -> Result<Output> {
        self.calls
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        if program == "/bin/mount" {
            self.mount(&args[1], &args[2]);
            return Ok(ok(json!({})));
        }
        if program == "/bin/umount" {
            if self.fail_unmount.replace(false) {
                return Ok(Output {
                    stdout: vec![],
                    stderr: b"busy".to_vec(),
                    success: false,
                });
            }
            self.unmount(args.last().unwrap());
            return Ok(ok(json!({})));
        }
        if program == "/bin/sh" || program == "/usr/sbin/ls-control" {
            let fail = program == "/usr/sbin/ls-control" && self.fail_ls_control.get();
            return Ok(Output {
                stdout: vec![],
                stderr: if fail {
                    b"ls-control failed".to_vec()
                } else {
                    vec![]
                },
                success: !fail,
            });
        }
        if program != "/usr/bin/luna-send" {
            panic!("Unexpected system command: {program}");
        }
        let uri = &args[args.len() - 2];
        let method = uri.rsplit('/').next().unwrap();
        let payload: Value = serde_json::from_str(args.last().unwrap()).unwrap();
        if let Some(reply) = self
            .replies
            .borrow_mut()
            .get_mut(method)
            .and_then(VecDeque::pop_front)
        {
            return reply.map(ok);
        }
        let reply = match method {
            "getForegroundAppInfo" => json!({"returnValue":true,"appId":*self.front.borrow()}),
            "launch" => {
                if self.launch_front.get() {
                    *self.front.borrow_mut() = payload["id"].as_str().unwrap().into();
                }
                json!({"returnValue":true})
            }
            "running" => {
                json!({"returnValue":true,"running":if self.normal.get(){vec![json!({"id":APP})]}else{vec![]}})
            }
            "closeByAppId" => {
                if self.close_normal.get() {
                    self.normal.set(false);
                    json!({"returnValue":true})
                } else {
                    json!({"returnValue":false,"errorText":"refused"})
                }
            }
            "getAppInfo" => {
                let app = system::json(
                    self,
                    format!(
                        "/usr/palm/applications/{}/appinfo.json",
                        payload["id"].as_str().unwrap()
                    ),
                )?;
                json!({"returnValue":true,"appInfo":app})
            }
            "getConfigs" if self.fail_config.get() => {
                json!({"returnValue":false,"errorText":"config service unavailable"})
            }
            "getConfigs" => {
                json!({"returnValue":true,"configs":{"com.webos.surfacemanager.keyFilters":*self.filters.borrow()}})
            }
            "setConfigs" => {
                *self.filters.borrow_mut() =
                    payload["configs"]["com.webos.surfacemanager.keyFilters"]
                        .as_array()
                        .unwrap()
                        .clone();
                json!({"returnValue":true})
            }
            "getSystemSettings" => {
                json!({"returnValue":true,"settings":{"lastInputApp":*self.last_input_app.borrow()}})
            }
            "setSystemSettings" => {
                *self.last_input_app.borrow_mut() =
                    payload["settings"]["lastInputApp"].as_str().unwrap().into();
                json!({"returnValue":true})
            }
            "blockSystemApp" | "releaseBlockSystemApp" | "addDevice" | "deleteDevice" => {
                json!({"returnValue":true})
            }
            _ => panic!("Unexpected Luna method: {method}"),
        };
        if args[0] == "-t" {
            return Ok(Output {
                stdout: vec![],
                stderr: format!("timingServiceResponse: {reply}\n").into_bytes(),
                success: true,
            });
        }
        Ok(ok(reply))
    }
}
fn ok(reply: Value) -> Output {
    Output {
        stdout: reply.to_string().into_bytes(),
        stderr: vec![],
        success: true,
    }
}
fn stock(id: &str) -> Value {
    json!({"id":id,"type":"native","main":format!("file:///usr/bin/{id}"),"nativeLifeCycleInterfaceVersion":2})
}

#[test]
fn home_methods_reject_unknown_firmware_or_lifecycle() {
    for release in [
        "Rockhopper release 5.6.2",
        "Rockhopper release 6.5.0",
        "Rockhopper release 9.2.4-48 (ombre-okapi)",
    ] {
        assert_eq!(
            home::method(release, &stock(home::HOME), home::HOME).unwrap(),
            "executable"
        );
    }
    for release in ["Rockhopper release 10.1.0", "Rockhopper release 11.2.0"] {
        assert_eq!(
            home::method(release, &Value::Null, home::HOME).unwrap(),
            "manifest"
        );
    }
    for release in ["Rockhopper release 4.10.2", "Rockhopper release 7.3.0"] {
        assert!(home::method(release, &stock(home::HOME), home::HOME).is_err());
    }
    // webOS 24 has the executable method only, so it still needs a native Home.
    let mut bad24 = stock(home::HOME);
    bad24["nativeLifeCycleInterfaceVersion"] = json!(1);
    assert!(home::method("release 9.2.4-48", &bad24, home::HOME).is_err());
    let mut bad = stock(home::HOME);
    bad["nativeLifeCycleInterfaceVersion"] = json!(1);
    assert!(home::method("release 5.6.2", &bad, home::HOME).is_err());
    assert!(home::method("release 10.1.0", &stock(home::FULL_HOME), home::FULL_HOME).is_err());
    assert!(home::Home::new(&Fixture::new(), "../other").is_err());
}
#[test]
fn only_luma_mounts_are_owned_even_after_package_replacement() {
    for root in [
        "/developer/apps/usr/palm/applications/com.ecklf.luma/luma",
        "/cryptofs/apps/usr/palm/applications/com.ecklf.luma/luma//deleted",
    ] {
        assert!(home::exe_owned(root));
    }
    assert!(!home::exe_owned("/var/lib/other/launcher"));
    assert!(!home::exe_owned("/com.ecklf.luma/luma/../other"));
}
#[test]
fn executable_apply_mounts_marks_and_launches_then_restore_unmounts() {
    let f = Fixture::new();
    let h = home::Home::new(&f, home::HOME).unwrap();
    let c = f.config("executable", home::HOME);
    h.apply(&c, true).unwrap();
    assert!(system::same_file(&f, EXE, format!("{DIR}/luma")));
    assert_eq!(f.read("/var/run/luma-home"), format!("{APP}\n").as_bytes());
    assert_eq!(f.front.borrow().as_str(), home::HOME);
    h.restore(&c).unwrap();
    assert!(!system::exists(&f, "/var/run/luma-home"));
    assert_eq!(f.read(EXE), format!("stock-{}", home::HOME).as_bytes());
}
#[test]
fn fullhome_round_trip_and_persisted_target_keep_their_identity() {
    let f = Fixture::new();
    home::dispatch(&f, "enable", Some(DIR), Some(home::FULL_HOME)).unwrap();
    let c = home::load(&f).unwrap().unwrap();
    assert_eq!(c.home_id, home::FULL_HOME);
    assert!(c.enabled);
    assert_eq!(
        f.read("/var/run/luma-home-target"),
        format!("{}\n", home::FULL_HOME).as_bytes()
    );
    let status = home::dispatch(&f, "status", None, None).unwrap();
    assert_eq!(status["homeId"], home::FULL_HOME);
    assert_eq!(status["mounted"], true);
    home::dispatch(&f, "disable", None, None).unwrap();
    assert_eq!(
        f.read("/usr/bin/com.webos.app.fullhome"),
        b"stock-com.webos.app.fullhome"
    );
    assert!(!system::exists(&f, "/var/run/luma-home-target"));
}
#[test]
fn installation_under_a_symlinked_temporary_parent_stays_inside_the_root() {
    let real = std::env::temp_dir().join(format!("luma-native-real-{}", std::process::id()));
    let link = std::env::temp_dir().join(format!("luma-native-link-{}", std::process::id()));
    fs::create_dir_all(&real).unwrap();
    let _ = fs::remove_file(&link);
    std::os::unix::fs::symlink(&real, &link).unwrap();
    {
        let f = Fixture::under(&link);
        home::dispatch(&f, "enable", Some(DIR), None).unwrap();
        assert_eq!(home::load(&f).unwrap().unwrap().app_dir, DIR);
        home::dispatch(&f, "disable", None, None).unwrap();
    }
    fs::remove_file(&link).unwrap();
    fs::remove_dir_all(&real).unwrap();
}
#[test]
fn copied_recovery_binary_and_shell_survive_package_removal() {
    let f = Fixture::new();
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    assert_eq!(f.read("/var/lib/luma-home/luma-helper"), b"native-helper");
    fs::remove_dir_all(f.p(DIR)).unwrap();
    home::dispatch(&f, "disable", None, None).unwrap();
    assert_eq!(f.read(EXE), b"stock-com.webos.app.home");
}
#[test]
fn boot_apply_does_not_take_another_apps_screen() {
    let f = Fixture::new();
    home::Home::new(&f, home::HOME)
        .unwrap()
        .apply(&f.config("executable", home::HOME), false)
        .unwrap();
    assert_eq!(f.front.borrow().as_str(), "other.app");
    assert!(!f.calls().iter().any(|s| s.contains("/launch ")));
}
#[test]
fn package_update_replaces_the_old_bound_inode() {
    let f = Fixture::new();
    let h = home::Home::new(&f, home::HOME).unwrap();
    let c = f.config("executable", home::HOME);
    h.apply(&c, false).unwrap();
    let changed = f.p(&format!("{DIR}/luma.new"));
    fs::write(&changed, b"updated").unwrap();
    fs::rename(changed, f.p(&format!("{DIR}/luma"))).unwrap();
    h.apply(&c, false).unwrap();
    assert_eq!(f.read(EXE), b"updated");
    assert!(f.calls().iter().any(|s| s == &format!("/bin/umount {EXE}")));
}
#[test]
fn foreign_mounts_are_left_untouched() {
    let f = Fixture::new();
    f.put("/var/lib/other/launcher", b"foreign");
    f.mount("/var/lib/other/launcher", EXE);
    let h = home::Home::new(&f, home::HOME).unwrap();
    assert!(
        h.apply(&f.config("executable", home::HOME), true)
            .unwrap_err()
            .contains("Another integration")
    );
    assert_eq!(f.read(EXE), b"foreign");
    assert!(!f.calls().iter().any(|s| s.contains("umount")));
}
#[test]
fn failed_launch_retries_once_then_restores_stock_files() {
    let f = Fixture::new();
    f.launch_front.set(false);
    let h = home::Home::new(&f, home::HOME).unwrap();
    assert!(
        h.apply(&f.config("executable", home::HOME), true)
            .unwrap_err()
            .contains("did not come")
    );
    assert_eq!(f.read(EXE), b"stock-com.webos.app.home");
    assert!(!system::exists(&f, "/var/run/luma-home"));
    assert_eq!(
        f.calls().iter().filter(|s| s.contains("/launch ")).count(),
        2
    );
}
#[test]
fn restoration_works_even_when_foreground_query_fails() {
    let f = Fixture::new();
    let h = home::Home::new(&f, home::HOME).unwrap();
    let c = f.config("executable", home::HOME);
    h.apply(&c, true).unwrap();
    f.reply("getForegroundAppInfo", Err("offline".into()));
    h.restore(&c).unwrap();
    assert_eq!(f.read(EXE), b"stock-com.webos.app.home");
}
#[test]
fn busy_mounts_use_lazy_unmount_and_restore_reports_stuck_processes() {
    let f = Fixture::new();
    let h = home::Home::new(&f, home::HOME).unwrap();
    let c = f.config("executable", home::HOME);
    h.apply(&c, true).unwrap();
    f.fail_unmount.set(true);
    h.restore(&c).unwrap();
    assert!(
        f.calls()
            .iter()
            .any(|s| s == &format!("/bin/umount -l {EXE}"))
    );
}
#[test]
fn changing_an_enabled_target_or_using_a_foreign_hook_is_rejected() {
    let f = Fixture::new();
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    assert!(
        home::dispatch(&f, "enable", Some(DIR), Some(home::FULL_HOME))
            .unwrap_err()
            .contains("Disable")
    );
    home::dispatch(&f, "disable", None, None).unwrap();
    system::link(
        &f,
        "/other/home.sh",
        "/var/lib/webosbrew/init.d/64-luma-home",
    )
    .unwrap();
    assert!(
        home::dispatch(&f, "enable", Some(DIR), None)
            .unwrap_err()
            .contains("already in use")
    );
}
#[test]
fn old_configuration_without_method_or_target_is_readable() {
    let f = Fixture::new();
    f.put_json(
        "/var/lib/luma-home/state.json",
        json!({"enabled":false,"appDir":DIR,"stock":stock(home::HOME),"futureFlag":42}),
    );
    let c = home::load(&f).unwrap().unwrap();
    assert_eq!(c.method, "manifest");
    assert_eq!(c.home_id, home::HOME);
    assert_eq!(c.extra["futureFlag"], 42);
}
#[test]
#[cfg(unix)]
fn manifest_takeover_preserves_public_modes_under_updater_umask() {
    use std::os::unix::fs::PermissionsExt;
    // umask is process-wide. Run only this fixture in a child with the
    // self-updater's mask so other tests can create files concurrently.
    const CHILD: &str = "LUMA_TEST_HOME_UMASK";
    if std::env::var_os(CHILD).is_none() {
        let _exclusive = PROCESS_SPAWN.write().unwrap();
        let status = std::process::Command::new("/bin/sh")
            .args(["-c", "umask 077\nexec \"$@\"", "sh"])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }

    let f = Fixture::new();
    f.put("/etc/starfish-release", b"Rockhopper release 10.3.1");
    let stage = f.p("/var/lib/luma-home/app");
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    let modes = ["appinfo.json", ".luma-home", "splash.png"].map(|name| mode(&stage.join(name)));
    assert_eq!(modes, [0o644; 3]);
    assert_eq!(mode(&stage), 0o755);
    assert_eq!(mode(&f.p("/var/lib/luma-home/state.json")), 0o600);
}

#[test]
fn manifest_takeover_rereads_staged_metadata_and_restores_the_stock_manifest() {
    let f = Fixture::new();
    f.put("/etc/starfish-release", b"Rockhopper release 11.2.0");
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    assert_eq!(
        system::json(&f, "/usr/palm/applications/com.webos.app.home/appinfo.json").unwrap()["main"],
        "luma"
    );
    home::dispatch(&f, "disable", None, None).unwrap();
    assert_eq!(
        system::json(&f, "/usr/palm/applications/com.webos.app.home/appinfo.json").unwrap()["main"],
        format!("file://{EXE}")
    );
}
#[test]
fn staged_home_manifest_drops_the_lifecycle_v2_key() {
    let f = Fixture::new();
    f.put("/etc/starfish-release", b"Rockhopper release 10.3.1");
    let mut manifest = system::json(&f, format!("{DIR}/appinfo.json")).unwrap();
    manifest["nativeLifeCycleInterfaceVersion"] = json!(2);
    f.put_json(&format!("{DIR}/appinfo.json"), manifest);
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    let staged =
        system::json(&f, "/usr/palm/applications/com.webos.app.home/appinfo.json").unwrap();
    assert_eq!(staged["main"], "luma");
    assert!(staged.get("nativeLifeCycleInterfaceVersion").is_none());
}
#[test]
fn release_is_attempted_even_when_the_block_request_times_out() {
    let f = Fixture::new();
    f.put("/etc/starfish-release", b"Rockhopper release 11.2.0");
    f.reply("blockSystemApp", Err("timeout after block".into()));
    assert!(home::dispatch(&f, "enable", Some(DIR), None).is_err());
    assert!(
        f.calls()
            .iter()
            .any(|s| s.contains("/releaseBlockSystemApp "))
    );
    assert!(
        !f.mounts
            .borrow()
            .contains_key("/usr/palm/applications/com.webos.app.home")
    );
}
#[test]
fn normal_tile_is_closed_by_app_id_and_an_exiting_instance_is_tolerated() {
    let f = Fixture::new();
    f.normal.set(true);
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    assert!(
        f.calls()
            .iter()
            .any(|s| s.contains("/closeByAppId ") && s.contains(APP))
    );
    assert!(!f.normal.get());
}
#[test]
fn normal_close_denials_and_stuck_instances_prevent_mounting() {
    let f = Fixture::new();
    f.normal.set(true);
    f.close_normal.set(false);
    assert!(home::dispatch(&f, "enable", Some(DIR), None).is_err());
    assert!(f.mounts.borrow().is_empty());
}
#[test]
fn process_matching_never_kills_a_normal_luma_or_unrelated_native_app() {
    let f = Fixture::new();
    let args = |main: &str, meta: Value| vec![main.into(), meta.to_string()];
    let exe = f.p(&format!("{DIR}/luma"));
    assert!(home::home_process(
        &args(EXE, json!({})),
        None,
        DIR,
        home::HOME,
        &f
    ));
    assert!(home::home_process(
        &args("luma", json!({"nid":home::HOME})),
        Some(&exe),
        DIR,
        home::HOME,
        &f
    ));
    assert!(!home::home_process(
        &args("luma", json!({"nid":APP})),
        Some(&exe),
        DIR,
        home::HOME,
        &f
    ));
    assert!(!home::home_process(
        &args("/usr/bin/com.webos.app.livetv", json!({})),
        None,
        DIR,
        home::HOME,
        &f
    ));
}

#[test]
fn icon_discovery_uses_live_installation_then_manifest_and_default_fallbacks() {
    let f = Fixture::new();
    let dir = "/mnt/otncabi/usr/palm/applications/sample";
    f.put_json(
        &format!("{dir}/appinfo.json"),
        json!({"id":"sample","largeIcon":"large.webp","icon":"normal.png"}),
    );
    f.put(&format!("{dir}/large.webp"), &vec![1; 512 * 1024 + 1]);
    f.put(&format!("{dir}/normal.png"), b"normal");
    f.put(&format!("{dir}/icon.png"), b"default");
    let source = files::IconSource {
        id: "sample".into(),
        directory: Some(dir.into()),
        large_icon: None,
        icon: None,
    };
    let reply = files::read_icons(&f, &source).unwrap();
    assert_eq!(reply["icons"], json!(["6e6f726d616c", "64656661756c74"]));
}
#[test]
fn icon_limits_are_aggregate_and_duplicate_paths_are_not_read_twice() {
    let f = Fixture::new();
    let dir = "/usr/palm/applications/sample";
    f.put_json(
        &format!("{dir}/appinfo.json"),
        json!({"id":"sample","largeIcon":"big.png","icon":"big.png"}),
    );
    f.put(&format!("{dir}/big.png"), &vec![7; 512 * 1024]);
    f.put(&format!("{dir}/icon.png"), b"not included");
    let source = files::IconSource {
        id: "sample".into(),
        directory: None,
        large_icon: None,
        icon: None,
    };
    let reply = files::read_icons(&f, &source).unwrap();
    assert_eq!(reply["icons"].as_array().unwrap().len(), 1);
    assert_eq!(reply["icons"][0].as_str().unwrap().len(), 1024 * 1024);
}
#[test]
fn icon_paths_cannot_escape_but_shell_punctuation_remains_literal() {
    let f = Fixture::new();
    let dir = "/usr/palm/applications/sample";
    let name = "safe;$(touch no).png";
    f.put(&format!("{dir}/{name}"), b"safe");
    for icon in [
        "../../etc/a.png",
        "file:///etc/a.png",
        "https://evil/a.png",
        "bad\n.png",
    ] {
        let source = files::IconSource {
            id: "sample".into(),
            directory: None,
            large_icon: None,
            icon: Some(icon.into()),
        };
        assert_eq!(files::read_icons(&f, &source).unwrap()["icons"], json!([]));
    }
    let source = files::IconSource {
        id: "sample".into(),
        directory: None,
        large_icon: None,
        icon: Some(name.into()),
    };
    assert_eq!(
        files::read_icons(&f, &source).unwrap()["icons"],
        json!(["73616665"])
    );
    assert!(f.calls().is_empty());
}
#[test]
fn invalid_ids_and_unrelated_manifests_cannot_select_private_artwork() {
    let f = Fixture::new();
    let mut s = files::IconSource {
        id: "../etc".into(),
        directory: None,
        large_icon: None,
        icon: None,
    };
    assert!(files::read_icons(&f, &s).is_err());
    s.id = "sample".into();
    f.put_json(
        "/usr/palm/applications/sample/appinfo.json",
        json!({"id":"other","icon":"private.png"}),
    );
    f.put("/usr/palm/applications/sample/private.png", b"private");
    assert_eq!(files::read_icons(&f, &s).unwrap()["icons"], json!([]));
}

#[test]
fn static_splash_ignores_wallpaper_and_legacy_splash_preferences() {
    let f = Fixture::new();
    f.put_json(
        &format!("/media/developer/{APP}/preferences.json"),
        json!({"background":"prism","splash_background":"forest"}),
    );
    f.put("/var/lib/luma-home/app/splash.png", b"old");
    files::stage_splash(&f, Path::new(DIR)).unwrap();
    assert_eq!(f.read(&format!("{DIR}/splash.png")), b"default");
    assert_eq!(f.read("/var/lib/luma-home/app/splash.png"), b"default");
    let before = fs::metadata(f.p(&format!("{DIR}/splash.png")))
        .unwrap()
        .modified()
        .unwrap();
    files::stage_splash(&f, Path::new(DIR)).unwrap();
    assert_eq!(
        fs::metadata(f.p(&format!("{DIR}/splash.png")))
            .unwrap()
            .modified()
            .unwrap(),
        before
    );
}
#[test]
fn missing_or_invalid_static_splash_sources_preserve_staged_image() {
    let f = Fixture::new();
    f.put("/var/lib/luma-home/app/splash.png", b"old");
    assert!(files::stage_splash(&f, Path::new("/tmp/com.ecklf.luma")).is_err());
    fs::remove_file(f.p(&format!("{DIR}/splash.png"))).unwrap();
    assert!(files::stage_splash(&f, Path::new(DIR)).is_err());
    assert_eq!(f.read("/var/lib/luma-home/app/splash.png"), b"old");
}
#[test]
fn failed_atomic_write_cleans_its_private_temporary_file() {
    let f = Fixture::new();
    fs::create_dir_all(f.p("/directory/destination")).unwrap();
    assert!(system::write(&f, "/directory/destination", b"bytes", 0o644).is_err());
    assert!(fs::read_dir(f.p("/directory")).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with('.')
    }));
}
#[test]
fn stage_uses_static_splash_without_per_wallpaper_images() {
    let f = Fixture::new();
    f.put_json(
        &format!("/media/developer/{APP}/preferences.json"),
        json!({"background":"prism","splash_background":"forest"}),
    );
    files::stage_splash(&f, Path::new(DIR)).unwrap();
    assert_eq!(f.read("/var/lib/luma-home/app/splash.png"), b"default");
}
#[test]
fn null_legacy_splash_selection_does_not_change_static_splash() {
    let f = Fixture::new();
    f.put_json(
        &format!("/media/developer/{APP}/preferences.json"),
        json!({"background":"prism","splash_background":null}),
    );
    files::stage_splash(&f, Path::new(DIR)).unwrap();
    assert_eq!(f.read("/var/lib/luma-home/app/splash.png"), b"default");
}
#[test]
fn malformed_missing_and_unavailable_preferences_use_package_splash() {
    for preferences in [
        b"not-json".as_slice(),
        b"{}",
        b"{\"background\":\"missing\"}",
        b"{\"background\":\"../bad\"}",
    ] {
        let f = Fixture::new();
        f.put(
            &format!("/media/developer/{APP}/preferences.json"),
            preferences,
        );
        files::stage_splash(&f, Path::new(DIR)).unwrap();
        assert_eq!(f.read("/var/lib/luma-home/app/splash.png"), b"default");
    }
}
#[test]
fn symlink_storage_directories_are_not_used_as_root_preferences() {
    let f = Fixture::new();
    f.put_json("/other/preferences.json", json!({"background":"prism"}));
    system::link(&f, "/other", format!("/media/developer/{APP}")).unwrap();
    f.put_json(
        &format!("/media/developer/temp/{APP}/preferences.json"),
        json!({"background":"forest"}),
    );
    files::stage_splash(&f, Path::new(DIR)).unwrap();
    assert_eq!(f.read("/var/lib/luma-home/app/splash.png"), b"default");
}

#[test]
fn uninstall_requires_matching_completion_not_just_acceptance() {
    let mut s = uninstall::Stream::default();
    assert!(!s.feed(br#"{"returnValue":true}"#, false, "sample").unwrap());
    assert!(s.feed(br#"{"returnValue":true,"statusValue":31,"id":"sample","details":{"packageId":"sample"}}"#,false,"sample").unwrap());
    assert_eq!(s.replies.len(), 2);
}
#[test]
fn uninstall_parser_handles_split_pretty_unicode_and_braces_in_strings() {
    let text = "{\n\"returnValue\":true,\"text\":\"Ä {quoted}\\\"\"}\n{\"statusValue\":31,\"id\":\"sample\"}";
    let mut s = uninstall::Stream::default();
    let mut done = false;
    for byte in text.bytes() {
        done = s.feed(&[byte], false, "sample").unwrap();
    }
    assert!(done);
    assert_eq!(s.replies.len(), 2);
}
#[test]
fn uninstall_rejects_failures_wrong_identity_and_resource_exhaustion() {
    for reply in [
        json!({"returnValue":false}),
        json!({"statusValue":25}),
        json!({"details":{"errorCode":1}}),
        json!({"statusValue":31,"id":"other"}),
        json!({"statusValue":31,"id":"sample","details":{"packageId":"other"}}),
    ] {
        assert!(uninstall::completed(&reply, "sample").is_err());
    }
    let mut s = uninstall::Stream::default();
    assert!(s.feed(&vec![0; 65537], true, "sample").is_err());
    let mut s = uninstall::Stream::default();
    for _ in 0..64 {
        s.feed(br#"{}"#, false, "sample").unwrap();
    }
    assert!(s.feed(br#"{}"#, false, "sample").is_err());
}
#[test]
fn uninstall_protects_system_apps_and_does_not_spawn_when_denied() {
    for id in [
        APP,
        "com.webos.app.home",
        "org.webosbrew.hbchannel",
        "org.webosbrew.homechooser",
        "bad/id",
        "",
    ] {
        assert!(!uninstall::allowed(id));
        assert_eq!(uninstall::remove(id, 0)["returnValue"], false);
    }
    assert!(uninstall::allowed("org.example.app"));
    assert_eq!(uninstall::remove("sample", 1000)["returnValue"], false);
}
#[test]
fn input_verification_failure_rolls_back_and_existing_registration_is_preserved() {
    let f = Fixture::new();
    f.reply(
        "getAllInputStatus",
        Ok(json!({"returnValue":true,"devices":[]})),
    );
    f.reply(
        "getAllInputStatus",
        Ok(json!({"returnValue":true,"devices":[]})),
    );
    assert!(
        input::configure(&f, "enable", Path::new(DIR))
            .unwrap_err()
            .contains("registration removed")
    );
    assert!(f.calls().iter().any(|s| s.contains("/deleteDevice ")));
    let f = Fixture::new();
    f.reply(
        "getAllInputStatus",
        Ok(json!({"returnValue":true,"devices":[{"appId":APP}]})),
    );
    assert_eq!(
        input::configure(&f, "enable", Path::new(DIR)).unwrap()["registered"],
        true
    );
    assert!(!f.calls().iter().any(|s| s.contains("/addDevice ")));
}
#[test]
fn root_mutations_reject_non_root_callers() {
    let f = Fixture::new();
    f.uid.set(1000);
    assert!(home::dispatch(&f, "enable", Some(DIR), None).is_err());
    assert!(input::configure(&f, "enable", Path::new(DIR)).is_err());
    assert!(f.calls().is_empty());
}
#[test]
fn process_runner_enforces_combined_output_and_deadline() {
    let _exclusive = PROCESS_SPAWN.write().unwrap();
    let out = system::run_bounded(
        "/bin/sh",
        &["-c".into(), "printf good; printf error >&2".into()],
        Duration::from_secs(2),
        32,
    )
    .unwrap();
    assert_eq!(out.stdout, b"good");
    assert_eq!(out.stderr, b"error");
    assert!(
        system::run_bounded(
            "/bin/sh",
            &["-c".into(), "printf 123456789".into()],
            Duration::from_secs(2),
            3
        )
        .is_err()
    );
    assert!(
        system::run_bounded("/bin/sleep", &["2".into()], Duration::from_millis(30), 32).is_err()
    );
}

#[test]
fn restoring_a_background_home_never_opens_over_another_app() {
    let f = Fixture::new();
    let h = home::Home::new(&f, home::HOME).unwrap();
    let c = f.config("executable", home::HOME);
    h.apply(&c, false).unwrap();
    h.restore(&c).unwrap();
    assert_eq!(f.front.borrow().as_str(), "other.app");
    assert!(!f.calls().iter().any(|s| s.contains("/launch ")));
}
#[test]
fn a_stuck_home_process_is_reported_after_unmount_recovery() {
    let f = Fixture::new();
    f.put("/proc/777/cmdline", format!("{EXE}\0{{}}\0").as_bytes());
    f.stuck.set(true);
    let error = home::Home::new(&f, home::HOME)
        .unwrap()
        .apply(&f.config("executable", home::HOME), true)
        .unwrap_err();
    assert!(error.contains("Restore also failed"));
    assert_eq!(f.read(EXE), b"stock-com.webos.app.home");
    assert!(!system::exists(&f, "/var/run/luma-home"));
}
#[test]
fn accepted_close_waits_boundedly_and_a_close_race_can_succeed() {
    let f = Fixture::new();
    f.normal.set(true);
    f.reply("closeByAppId", Ok(json!({"returnValue":true})));
    assert!(
        home::dispatch(&f, "enable", Some(DIR), None)
            .unwrap_err()
            .contains("Close Luma")
    );
    assert_eq!(f.pauses.get(), 5);
    assert!(f.mounts.borrow().is_empty());
    let f = Fixture::new();
    f.reply(
        "running",
        Ok(json!({"returnValue":true,"running":[{"id":APP}]})),
    );
    f.reply("running", Ok(json!({"returnValue":true,"running":[]})));
    f.reply("closeByAppId", Ok(json!({"returnValue":false})));
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
}
#[test]
fn developer_and_production_staging_use_their_own_static_splash() {
    let f = Fixture::new();
    f.put_json(
        &format!("/media/developer/{APP}/preferences.json"),
        json!({"background":"forest"}),
    );
    f.put_json(
        &format!("/media/internal/.{APP}/preferences.json"),
        json!({"background":"prism"}),
    );
    files::stage_splash(&f, Path::new(DIR)).unwrap();
    assert_eq!(f.read("/var/lib/luma-home/app/splash.png"), b"default");
    let production = format!("/media/cryptofs/apps/usr/palm/applications/{APP}");
    f.put_json(
        &format!("{production}/appinfo.json"),
        json!({"id":APP,"type":"native","main":"luma"}),
    );
    f.put(&format!("{production}/splash.png"), b"production-logo");
    files::stage_splash(&f, Path::new(&production)).unwrap();
    assert_eq!(
        f.read("/var/lib/luma-home/app/splash.png"),
        b"production-logo"
    );
}
#[test]
fn active_home_stages_refresh_static_splash_from_package_not_preferences() {
    let f = Fixture::new();
    f.put("/etc/starfish-release", b"Rockhopper release 11.2.0");
    f.put_json(
        &format!("{DIR}/preferences.json"),
        json!({"background":"prism"}),
    );
    f.put_json(
        &format!("/media/developer/{APP}/preferences.json"),
        json!({"background":"forest"}),
    );
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    assert_eq!(
        f.read("/usr/palm/applications/com.webos.app.home/splash.png"),
        b"default"
    );
    f.put_json(
        &format!("/media/developer/{APP}/preferences.json"),
        json!({"background":"prism"}),
    );
    f.put(&format!("{DIR}/splash.png"), b"updated-logo");
    home::dispatch(&f, "apply", None, None).unwrap();
    assert_eq!(
        f.read("/usr/palm/applications/com.webos.app.home/splash.png"),
        b"updated-logo"
    );
}
const LS2_SERVICE: &str = "/var/luna-service2/services.d/com.webos.service.lumahome.service";
fn ours(f: &Fixture) -> usize {
    f.filters
        .borrow()
        .iter()
        .filter(|e| e["file"] == home::FILTER)
        .count()
}
#[test]
fn the_early_helper_is_a_dynamic_ls2_service_only_the_key_filter_may_call() {
    let files = home::early_files();
    let ls2 = "/var/luna-service2";
    let name = home::EARLY;
    assert_eq!(
        files.keys().cloned().collect::<Vec<_>>(),
        vec![
            format!("{ls2}/api-permissions.d/{name}.json"),
            format!("{ls2}/manifests.d/{name}.json"),
            format!("{ls2}/roles.d/{name}.json"),
            format!("{ls2}/services.d/{name}.service"),
        ]
    );
    assert_eq!(
        files[&format!("{ls2}/services.d/{name}.service")],
        format!("[D-BUS Service]\nName={name}\nExec=/var/lib/luma-home/luma-early\nType=dynamic\n")
    );
    let role: Value = serde_json::from_str(&files[&format!("{ls2}/roles.d/{name}.json")]).unwrap();
    // Not under /media/developer: ls-hubd would treat it as a developer-mode service.
    assert_eq!(role["exeName"], "/var/lib/luma-home/luma-early");
    assert_eq!(role["allowedNames"], json!([name]));
    assert_eq!(
        role["permissions"],
        json!([{"service":name,"inbound":["com.webos.starfish.keyfilters"],"outbound":[]}])
    );
    // "all" is the only API group LG grants the key filter.
    let api: Value =
        serde_json::from_str(&files[&format!("{ls2}/api-permissions.d/{name}.json")]).unwrap();
    assert_eq!(api, json!({"all":[format!("{name}/prepare")]}));
    let manifest: Value =
        serde_json::from_str(&files[&format!("{ls2}/manifests.d/{name}.json")]).unwrap();
    // ls-hubd ignores the whole manifest unless its version is x.y.z.
    let version = manifest["version"].as_str().unwrap();
    assert_eq!(version.split('.').count(), 3);
    assert!(version.split('.').all(|p| p.parse::<u32>().is_ok()));
    let mut listed: Vec<String> = ["serviceFiles", "roleFiles", "apiPermissionFiles"]
        .iter()
        .flat_map(|k| manifest[*k].as_array().unwrap().clone())
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    listed.sort();
    let mut expected: Vec<String> = files
        .keys()
        .filter(|f| !f.contains("/manifests.d/"))
        .cloned()
        .collect();
    expected.sort();
    assert_eq!(listed, expected);
}
#[test]
fn the_key_filter_is_appended_once_to_lg_filter_chain_and_removed_again() {
    let ours = json!({"file":home::FILTER,"handler":"lumaHomeKey"});
    let lg = vec![
        json!({"file":"/usr/lib/qml/filters/screensaver.js","handler":"handleScreenSaver"}),
        json!({"file":"/usr/lib/qml/filters/magic.js","handler":"handleMagic"}),
    ];
    let with = [lg.clone(), vec![ours.clone()]].concat();
    assert_eq!(home::key_filters(&lg, true), with);
    assert_eq!(home::key_filters(&with, true), with);
    assert_eq!(
        home::key_filters(&[vec![ours.clone()], lg.clone()].concat(), false),
        lg
    );
}
#[test]
fn enable_installs_the_early_start_and_disable_removes_it_again() {
    let f = Fixture::new();
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    assert_eq!(f.read("/var/lib/luma-home/luma-early"), b"native-early");
    assert!(system::exists(&f, LS2_SERVICE));
    assert_eq!(ours(&f), 1);
    assert!(
        f.calls()
            .iter()
            .any(|c| c.contains("ls-control scan-volatile-dirs"))
    );
    assert!(!system::exists(&f, "/var/lib/luma-home/home.cjs"));
    let filter = String::from_utf8(f.read(home::FILTER)).unwrap();
    assert!(filter.contains("var lumaHomeTarget = 'com.webos.app.home';"));
    assert!(filter.contains("var lumaHomeInputOverride = false;"));
    assert!(!system::exists(&f, "/var/lib/luma-home/boot-logo.png"));
    let status = home::dispatch(&f, "status", None, None).unwrap();
    assert_eq!(status["earlyStart"], true);
    assert_eq!(status["startupHome"], false);
    home::dispatch(&f, "disable", None, None).unwrap();
    assert!(!system::exists(&f, LS2_SERVICE));
    assert!(!system::exists(&f, "/var/lib/luma-home/luma-early"));
    assert_eq!(ours(&f), 0);
    assert_eq!(f.filters.borrow().len(), 2);
}
#[test]
fn a_failed_early_install_still_leaves_luma_as_home() {
    let f = Fixture::new();
    f.fail_ls_control.set(true);
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    assert!(home::load(&f).unwrap().unwrap().enabled);
    assert!(system::same_file(&f, EXE, format!("{DIR}/luma")));
}
#[test]
fn disable_restores_lg_home_and_removes_the_hook_and_helper_even_when_ls2_cleanup_fails() {
    let f = Fixture::new();
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    f.fail_config.set(true);
    f.fail_ls_control.set(true);
    home::dispatch(&f, "disable", None, None).unwrap();
    assert_eq!(f.read(EXE), b"stock-com.webos.app.home");
    assert!(!system::exists(
        &f,
        "/var/lib/webosbrew/init.d/64-luma-home"
    ));
    assert!(!system::exists(&f, "/var/lib/luma-home/luma-early"));
    for file in home::early_files().keys() {
        assert!(!system::exists(&f, file));
    }
}
#[test]
fn a_boot_apply_opens_home_over_an_empty_screen_as_lastinput_no_longer_opens_live_tv() {
    let f = Fixture::new();
    *f.front.borrow_mut() = String::new();
    let h = home::Home::new(&f, home::HOME).unwrap();
    h.apply(&f.config("executable", home::HOME), false).unwrap();
    assert_eq!(f.front.borrow().as_str(), home::HOME);
    assert!(
        f.calls()
            .iter()
            .any(|c| c == "/bin/sh /var/lib/luma-home/home.sh pin")
    );
}
#[test]
fn startup_home_pins_the_selected_target_and_off_restores_the_saved_input() {
    for id in [home::HOME, home::FULL_HOME] {
        let f = Fixture::new();
        home::dispatch(&f, "enable", Some(DIR), Some(id)).unwrap();
        *f.last_input_app.borrow_mut() = "com.webos.app.hdmi2".into();
        home::dispatch(&f, "startup-home", Some("on"), None).unwrap();
        let pinned = system::json(&f, "/var/lib/luma-home/lastinput").unwrap();
        assert_eq!(pinned["physicalLastSourceAppId"], id);
        assert_eq!(pinned["appId"], "com.webos.app.livetv");
        let filter = String::from_utf8(f.read(home::FILTER)).unwrap();
        assert!(filter.contains("var lumaHomeInputOverride = true;"));
        assert!(filter.contains(&format!("var lumaHomeTarget = '{id}';")));
        assert!(
            f.calls()
                .iter()
                .any(|c| c == "/bin/sh /var/lib/luma-home/home.sh pin")
        );
        assert_eq!(
            home::dispatch(&f, "status", None, None).unwrap()["startupHome"],
            true
        );
        // What bootd and Back/Exit see while the policy is on.
        f.put_json(
            "/var/lib/eim/lastinput",
            json!({"appId":"com.webos.app.livetv","physicalLastSourceAppId":id}),
        );
        *f.last_input_app.borrow_mut() = id.into();
        home::dispatch(&f, "startup-home", Some("off"), None).unwrap();
        let restored = system::json(&f, "/var/lib/eim/lastinput").unwrap();
        assert_eq!(restored["physicalLastSourceAppId"], "com.webos.app.livetv");
        assert_eq!(*f.last_input_app.borrow(), "com.webos.app.hdmi2");
        for file in ["startup-home", "input-policy.json", "lastinput"] {
            assert!(!system::exists(&f, format!("/var/lib/luma-home/{file}")));
        }
        let filter = String::from_utf8(f.read(home::FILTER)).unwrap();
        assert!(filter.contains("var lumaHomeInputOverride = false;"));
        assert_eq!(ours(&f), 1);
    }
}
#[test]
fn startup_home_requires_executable_takeover_and_a_real_tv_input() {
    let f = Fixture::new();
    assert!(home::dispatch(&f, "startup-home", Some("on"), None).is_err());
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    assert!(home::dispatch(&f, "startup-home", Some("maybe"), None).is_err());
    *f.last_input_app.borrow_mut() = "youtube.leanback.v4".into();
    let error = home::dispatch(&f, "startup-home", Some("on"), None).unwrap_err();
    assert!(error.contains("Select a TV input"));
    assert!(!system::exists(&f, "/var/lib/luma-home/startup-home"));
}
#[test]
fn reinstall_removes_legacy_boot_overlay_files_and_preserves_input_policy() {
    let f = Fixture::new();
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    home::dispatch(&f, "startup-home", Some("on"), None).unwrap();
    f.put("/var/lib/luma-home/boot-logo.png", b"legacy-logo");
    f.put("/var/lib/luma-home/no-loading-screen", b"off\n");
    f.put(home::FILTER, b"var lumaHomeLoadingScreen = true;");
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    let filter = String::from_utf8(f.read(home::FILTER)).unwrap();
    assert!(filter.contains("var lumaHomeInputOverride = true;"));
    assert!(!filter.contains("lumaHomeLoadingScreen"));
    assert!(!filter.contains("createQmlObject"));
    assert!(!system::exists(&f, "/var/lib/luma-home/boot-logo.png"));
    assert!(!system::exists(&f, "/var/lib/luma-home/no-loading-screen"));
    assert_eq!(ours(&f), 1);
    let status = home::dispatch(&f, "status", None, None).unwrap();
    assert_eq!(status["earlyStart"], true);
    assert_eq!(status["startupHome"], true);
    assert!(status.get("loadingScreen").is_none());
    assert!(home::dispatch(&f, "loading-screen", Some("on"), None).is_err());
    home::dispatch(&f, "startup-home", Some("off"), None).unwrap();
    assert!(
        String::from_utf8(f.read(home::FILTER))
            .unwrap()
            .contains("var lumaHomeInputOverride = false;")
    );
}
#[test]
fn restoration_parses_arbitrary_json_and_restores_only_while_owned() {
    for input in ["com.webos.app.hdmi2", "com.webos.app.livetv"] {
        for pretty in [false, true] {
            let f = Fixture::new();
            let pinned = json!({"appId":input,"physicalLastSourceAppId":home::HOME});
            let text = if pretty {
                serde_json::to_vec_pretty(&pinned).unwrap()
            } else {
                serde_json::to_vec(&pinned).unwrap()
            };
            f.put("/var/lib/eim/lastinput", &text);
            f.put("/var/lib/luma-home/lastinput", &text);
            f.put("/var/lib/luma-home/startup-home", b"enabled\n");
            f.put_json(
                "/var/lib/luma-home/input-policy.json",
                json!({"lastinput":{"physicalLastSourceAppId":input},"lastInputApp":input}),
            );
            *f.last_input_app.borrow_mut() = home::HOME.into();
            let h = home::Home::new(&f, home::HOME).unwrap();
            h.restore_input_policy().unwrap();
            let file = system::json(&f, "/var/lib/eim/lastinput").unwrap();
            assert_eq!(file["physicalLastSourceAppId"], input);
            assert_eq!(*f.last_input_app.borrow(), input);
            assert!(!system::exists(&f, "/var/lib/luma-home/input-policy.json"));
            // An intentional change by the owner or another integration wins.
            f.put("/var/lib/luma-home/lastinput", &text);
            f.put_json(
                "/var/lib/eim/lastinput",
                json!({"appId":input,"physicalLastSourceAppId":"com.webos.app.hdmi3"}),
            );
            *f.last_input_app.borrow_mut() = "com.webos.app.hdmi3".into();
            h.restore_input_policy().unwrap();
            assert_eq!(*f.last_input_app.borrow(), "com.webos.app.hdmi3");
            assert_eq!(
                system::json(&f, "/var/lib/eim/lastinput").unwrap()["physicalLastSourceAppId"],
                "com.webos.app.hdmi3"
            );
        }
    }
}
#[test]
fn input_restoration_failure_still_detaches_home_so_recovery_can_be_retried() {
    let f = Fixture::new();
    home::dispatch(&f, "enable", Some(DIR), None).unwrap();
    // Recovery data without any input to return to.
    f.put_json(
        "/var/lib/eim/lastinput",
        json!({"appId":"youtube.leanback.v4","physicalLastSourceAppId":home::HOME}),
    );
    f.put_json("/var/lib/luma-home/lastinput", json!({}));
    let error = home::dispatch(&f, "disable", None, None).unwrap_err();
    assert!(error.contains("previous TV input"));
    assert_eq!(f.read(EXE), b"stock-com.webos.app.home");
    assert!(system::exists(&f, "/var/lib/luma-home/lastinput"));
}
#[test]
fn installed_filter_templates_are_strict() {
    let installed = home::filter_source(FILTER_SOURCE, home::FULL_HOME, true).unwrap();
    assert!(installed.contains("var lumaHomeTarget = 'com.webos.app.fullhome';"));
    assert!(installed.contains("var lumaHomeInputOverride = true;"));
    assert!(home::filter_source("var other = 1;", home::HOME, false).is_err());
    assert!(home::filter_source(FILTER_SOURCE, "com.webos.app.livetv", false).is_err());
    for id in [
        "com.webos.app.livetv",
        "com.webos.app.hdmi1",
        "com.webos.app.externalinput.av1",
    ] {
        assert!(home::valid_input(id), "{id}");
    }
    for id in [
        "com.webos.app.home",
        "com.webos.app.hdmi",
        "com.webos.app.externalinput.",
        "youtube.leanback.v4",
        "com.webos.app.hdmi1;reboot",
    ] {
        assert!(!home::valid_input(id), "{id}");
    }
}

fn remote_event(ms: i32, kind: u16, code: u16, value: i32) -> [u8; 16] {
    let mut event = [0; 16];
    event[..4].copy_from_slice(&(ms / 1000).to_le_bytes());
    event[4..8].copy_from_slice(&(ms % 1000 * 1000).to_le_bytes());
    event[8..10].copy_from_slice(&kind.to_le_bytes());
    event[10..12].copy_from_slice(&code.to_le_bytes());
    event[12..].copy_from_slice(&value.to_le_bytes());
    event
}

fn listen_blue(f: &Fixture) -> std::io::Result<()> {
    shortcut::listen(
        f,
        shortcut::Shortcut::parse("hold", "blue").unwrap(),
        |_| panic!("hold must not grab"),
        |notice| {
            if notice == shortcut::Notice::Launch {
                let _ = shortcut::launch(f);
            }
            Ok(())
        },
    )
}

#[test]
fn shortcut_launches_only_on_a_complete_hold_and_recovers_from_service_failures() {
    let f = Fixture::new();
    f.put(
        "/sys/class/input/event7/device/name",
        b"LGE M-RCU - Builtin [0]\n",
    );
    f.reply("launch", Ok(json!({"returnValue":false})));
    f.reply("launch", Err("deadline exceeded".into()));
    let mut events = vec![
        remote_event(0, 1, 401, 0),
        remote_event(10, 1, 401, 1),
        remote_event(1009, 1, 401, 0),
        remote_event(1200, 1, 398, 1),
        remote_event(2500, 1, 398, 0),
        remote_event(2700, 1, 401, 1),
        remote_event(2900, 0, 3, 0),
        remote_event(3000, 1, 401, 1),
        remote_event(3100, 0, 0, 0),
        remote_event(4200, 1, 401, 0),
    ];
    for ms in [4500, 6500, 8500] {
        events.extend([
            remote_event(ms, 1, 401, 1),
            remote_event(ms + 800, 1, 401, 2),
            remote_event(ms + 1000, 1, 401, 0),
            remote_event(ms + 1100, 1, 401, 0),
        ]);
    }
    f.put("/dev/input/event7", &events.concat());
    assert_eq!(
        listen_blue(&f).unwrap_err().kind(),
        std::io::ErrorKind::UnexpectedEof
    );
    assert_eq!(f.calls().len(), 3);
    assert_eq!(*f.front.borrow(), APP);
}

#[test]
fn shortcut_ignores_replay_nodes_and_discards_holds_on_disconnect() {
    let f = Fixture::new();
    assert!(shortcut::run(&f, "hold", "home").is_err());
    f.uid.set(1000);
    assert!(shortcut::run(&f, "hold", "blue").is_err());
    f.uid.set(0);
    f.put(
        "/sys/class/input/event1/device/name",
        b"LGE M-RCU - Builtin [1]",
    );
    assert_eq!(
        listen_blue(&f).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    f.put(
        "/sys/class/input/event2/device/name",
        b"LGE M-RCU - Builtin [0]",
    );
    f.put("/dev/input/event2", &remote_event(0, 1, 401, 1));
    assert!(listen_blue(&f).is_err());
    fs::remove_dir_all(f.p("/sys/class/input/event2")).unwrap();
    f.put(
        "/sys/class/input/event12/device/name",
        b"LGE M-RCU - Builtin [0]",
    );
    f.put("/dev/input/event12", &remote_event(1500, 1, 401, 0));
    assert_eq!(
        listen_blue(&f).unwrap_err().kind(),
        std::io::ErrorKind::UnexpectedEof
    );
    assert!(f.calls().is_empty());
}

fn evdev(f: &Fixture, number: u8, name: &str, events: &[[u8; 16]]) {
    f.put(
        &format!("/sys/class/input/event{number}/device/name"),
        name.as_bytes(),
    );
    f.put(&format!("/dev/input/event{number}"), &events.concat());
}

#[test]
fn shortcut_replaces_only_the_requested_button_on_bluetooth_or_ir() {
    for (mode, source, release, output) in [
        ("replace", "LGE M-RCU - Builtin [0]", "release 10.3.1", 1),
        ("replace-ir", "LGE RCU", "release 6.5.3", 2),
    ] {
        let f = Fixture::new();
        f.put("/etc/starfish-release", release.as_bytes());
        evdev(&f, 1, "LGE M-RCU - Builtin [1]", &[]);
        evdev(&f, 2, "LGE M-RCU - Builtin [2]", &[]);
        let back = remote_event(1, 1, 412, 1);
        let release = remote_event(5, 1, 412, 0);
        let wheel = remote_event(6, 2, 8, -1);
        let sync = remote_event(7, 0, 0, 0);
        evdev(
            &f,
            8,
            source,
            &[
                remote_event(0, 1, 1037, 1),
                back,
                remote_event(2, 1, 1037, 2),
                remote_event(3, 1, 1037, 0),
                release,
                wheel,
                sync,
            ],
        );
        let mut grabs = 0;
        let mut launches = 0;
        let result = shortcut::listen(
            &f,
            shortcut::Shortcut::parse(mode, "netflix").unwrap(),
            |_| {
                grabs += 1;
                Ok(())
            },
            |notice| {
                if notice == shortcut::Notice::Launch {
                    launches += 1;
                }
                Ok(())
            },
        );
        assert_eq!(
            result.unwrap_err().kind(),
            std::io::ErrorKind::UnexpectedEof
        );
        assert_eq!((grabs, launches), (1, 1));
        assert_eq!(
            fs::read(f.p(&format!("/dev/input/event{output}"))).unwrap(),
            [back, release, wheel, sync].concat()
        );
        assert_eq!(
            fs::metadata(f.p(&format!("/dev/input/event{}", 3 - output)))
                .unwrap()
                .len(),
            0
        );
    }
}

#[test]
fn shortcut_never_grabs_without_safe_replay_or_launches_after_a_refused_grab() {
    let f = Fixture::new();
    let mapping = shortcut::Shortcut::parse("replace", "prime").unwrap();
    evdev(
        &f,
        0,
        "LGE M-RCU - Builtin [0]",
        &[remote_event(0, 1, 1038, 1)],
    );
    evdev(&f, 2, "LGE M-RCU - Builtin [2]", &[]);
    f.put("/etc/starfish-release", b"release 10.3.1");
    assert!(shortcut::listen(&f, mapping, |_| panic!("wrong replay node"), |_| panic!()).is_err());
    evdev(&f, 1, "LGE M-RCU - Builtin [1]", &[]);
    let busy = shortcut::listen(
        &f,
        mapping,
        |_| Err(std::io::ErrorKind::ResourceBusy.into()),
        |_| panic!(),
    );
    assert_eq!(busy.unwrap_err().kind(), std::io::ErrorKind::ResourceBusy);
    assert!(shortcut::Shortcut::parse("replace", "power").is_err());
    assert!(shortcut::Shortcut::parse("replace", "code_1040").is_err());
    assert!(shortcut::Shortcut::parse("replace", "code-1040").is_err());
    assert!(shortcut::Shortcut::parse("anything", "red").is_err());
}

#[test]
fn shortcut_stops_forwarding_on_queue_overflow() {
    let f = Fixture::new();
    evdev(
        &f,
        0,
        "LGE M-RCU - Builtin [0]",
        &[remote_event(0, 0, 3, 0), remote_event(1, 1, 773, 1)],
    );
    evdev(&f, 1, "LGE M-RCU - Builtin [1]", &[]);
    let result = shortcut::listen(
        &f,
        shortcut::Shortcut::parse("replace", "home").unwrap(),
        |_| Ok(()),
        |notice| {
            assert_eq!(notice, shortcut::Notice::Ready);
            Ok(())
        },
    );
    assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::Other);
}

#[test]
fn shortcut_keeps_forwarding_while_luna_is_stalled_and_stops_if_worker_exits() {
    let f = Fixture::new();
    let back = remote_event(7, 1, 412, 1);
    evdev(
        &f,
        0,
        "LGE M-RCU - Builtin [0]",
        &[remote_event(0, 1, 773, 1), back],
    );
    evdev(&f, 1, "LGE M-RCU - Builtin [1]", &[]);
    let pending = std::sync::atomic::AtomicBool::new(false);
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let listen = || {
        shortcut::listen(
            &f,
            shortcut::Shortcut::parse("replace", "home").unwrap(),
            |_| Ok(()),
            |event| shortcut::enqueue(&tx, &pending, event),
        )
    };
    assert_eq!(
        listen().unwrap_err().kind(),
        std::io::ErrorKind::UnexpectedEof
    );
    assert_eq!(
        fs::read(f.p("/dev/input/event1")).unwrap(),
        [back, remote_event(0, 1, 412, 0), remote_event(0, 0, 0, 0)].concat()
    );
    drop(rx);
    assert_eq!(listen().unwrap_err().kind(), std::io::ErrorKind::BrokenPipe);
}

#[test]
fn shortcut_releases_forwarded_volume_on_disconnect_and_overflow() {
    for overflow in [false, true] {
        let f = Fixture::new();
        let press = remote_event(7, 1, 115, 1);
        let mut events = vec![press];
        if overflow {
            events.push(remote_event(8, 0, 3, 0));
        }
        evdev(&f, 0, "LGE M-RCU - Builtin [0]", &events);
        evdev(&f, 1, "LGE M-RCU - Builtin [1]", &[]);
        assert!(
            shortcut::listen(
                &f,
                shortcut::Shortcut::parse("replace", "home").unwrap(),
                |_| Ok(()),
                |_| Ok(())
            )
            .is_err()
        );
        assert_eq!(
            fs::read(f.p("/dev/input/event1")).unwrap(),
            [press, remote_event(0, 1, 115, 0), remote_event(0, 0, 0, 0)].concat()
        );
    }
}

#[test]
fn shortcut_coalesces_presses_until_the_worker_finishes() {
    use shortcut::Notice::Launch;
    use std::sync::atomic::{AtomicBool, Ordering};
    let pending = AtomicBool::new(false);
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    shortcut::enqueue(&tx, &pending, Launch).unwrap();
    shortcut::enqueue(&tx, &pending, Launch).unwrap();
    assert_eq!(rx.try_recv().unwrap(), Launch);
    shortcut::enqueue(&tx, &pending, Launch).unwrap();
    assert!(rx.try_recv().is_err());
    pending.store(false, Ordering::Relaxed);
    shortcut::enqueue(&tx, &pending, Launch).unwrap();
    assert_eq!(rx.try_recv().unwrap(), Launch);
}

#[test]
fn shortcut_flushes_the_last_release_when_the_remote_disconnects_before_sync() {
    let f = Fixture::new();
    let events = [
        remote_event(7, 1, 115, 1),
        remote_event(8, 0, 0, 0),
        remote_event(9, 1, 115, 0),
    ];
    evdev(&f, 0, "LGE M-RCU - Builtin [0]", &events);
    evdev(&f, 1, "LGE M-RCU - Builtin [1]", &[]);
    assert!(
        shortcut::listen(
            &f,
            shortcut::Shortcut::parse("replace", "home").unwrap(),
            |_| Ok(()),
            |_| Ok(())
        )
        .is_err()
    );
    let mut expected = events.concat();
    expected.extend([0; 16]);
    assert_eq!(fs::read(f.p("/dev/input/event1")).unwrap(), expected);
}

#[test]
fn shortcut_accepts_every_shared_button_and_reads_both_devices() {
    for (_, name) in magic_mapper_webos::core::BUTTONS {
        shortcut::Shortcut::parse("replace-both", name).unwrap();
    }
    let f = Fixture::new();
    evdev(
        &f,
        0,
        "LGE M-RCU - Builtin [0]",
        &[remote_event(0, 1, 1083, 1), remote_event(2, 1, 1083, 0)],
    );
    evdev(&f, 1, "LGE M-RCU - Builtin [1]", &[]);
    evdev(
        &f,
        2,
        "LGE RCU",
        &[remote_event(1, 1, 1083, 1), remote_event(3, 1, 1083, 0)],
    );
    let mut presses = 0;
    let mut grabs = 0;
    let result = shortcut::listen(
        &f,
        shortcut::Shortcut::parse("replace-both", "search").unwrap(),
        |_| {
            grabs += 1;
            Ok(())
        },
        |event| {
            if event == shortcut::Notice::Launch {
                presses += 1;
            }
            Ok(())
        },
    );
    assert_eq!(
        result.unwrap_err().kind(),
        std::io::ErrorKind::UnexpectedEof
    );
    assert_eq!((grabs, presses), (2, 2));
}

#[test]
fn shortcut_launch_uses_timing_mode_on_webos_10_and_newer() {
    for (major, flag) in [(6, "-n"), (10, "-t"), (11, "-t")] {
        let f = Fixture::new();
        f.put(
            "/etc/starfish-release",
            format!("Rockhopper release {major}.3.1").as_bytes(),
        );
        shortcut::launch(&f).unwrap();
        let calls = f.calls();
        let probe = if major == 10 { 2 } else { 0 };
        assert_eq!(calls.len(), 1 + probe);
        if major == 10 {
            assert!(
                calls[0].ends_with("luna://com.webos.applicationManager/getForegroundAppInfo {}")
            );
            assert!(calls[1].ends_with("luna://com.webos.applicationManager/running {}"));
        }
        assert!(
            calls[probe].starts_with(&format!("/usr/bin/luna-send {flag} 1 ")),
            "{calls:?}"
        );
        assert!(calls[probe].ends_with(&format!(
            "luna://com.webos.applicationManager/launch {}",
            json!({"id":APP})
        )));
    }
}

#[test]
fn shortcut_cancellation_releases_the_held_key_before_processing_more_input() {
    use std::sync::atomic::AtomicBool;
    let f = Fixture::new();
    let stop = AtomicBool::new(false);
    let press = remote_event(1, 1, 115, 1);
    evdev(
        &f,
        0,
        "LGE M-RCU - Builtin [0]",
        &[
            press,
            remote_event(2, 1, 773, 1),
            remote_event(3, 1, 114, 1),
        ],
    );
    evdev(&f, 1, "LGE M-RCU - Builtin [1]", &[]);
    shortcut::listen_until(
        &f,
        shortcut::Shortcut::parse("replace", "home").unwrap(),
        |_| Ok(()),
        |notice| {
            if notice == shortcut::Notice::Launch {
                stop.store(true, Ordering::Relaxed);
            }
            Ok(())
        },
        &stop,
        Duration::from_secs(2),
    )
    .unwrap();
    assert_eq!(
        f.read("/dev/input/event1"),
        [press, remote_event(0, 1, 115, 0), remote_event(0, 0, 0, 0)].concat()
    );
}

#[test]
fn shortcut_retries_ir_during_continuous_bluetooth_input() {
    use std::sync::atomic::AtomicBool;
    let f = Fixture::new();
    let stop = AtomicBool::new(false);
    evdev(
        &f,
        0,
        "LGE M-RCU - Builtin [0]",
        &[remote_event(0, 2, 8, 1); 8],
    );
    evdev(&f, 1, "LGE M-RCU - Builtin [1]", &[]);
    let mut grabs = 0;
    let result = shortcut::listen_until(
        &f,
        shortcut::Shortcut::parse("replace-both", "home").unwrap(),
        |_| {
            grabs += 1;
            // The IR receiver is still busy on the first retry.
            if grabs == 2 {
                return Err(std::io::ErrorKind::ResourceBusy.into());
            }
            Ok(())
        },
        |notice| {
            match notice {
                shortcut::Notice::Ready => evdev(&f, 2, "LGE RCU", &[remote_event(1, 1, 773, 1)]),
                shortcut::Notice::Launch => stop.store(true, Ordering::Relaxed),
            }
            Ok(())
        },
        &stop,
        Duration::ZERO,
    );
    assert_eq!(grabs, 3);
    assert!(stop.load(Ordering::Relaxed));
    result.unwrap();
}

#[cfg(all(unix, feature = "webos"))]
#[test]
fn shortcut_signals_release_forwarded_keys() {
    // Installing signal handlers and requesting shutdown affect the whole process.
    const CHILD: &str = "LUMA_SHORTCUT_TEST_SIGNAL";
    let Ok(signal) = std::env::var(CHILD) else {
        let _exclusive = PROCESS_SPAWN.write().unwrap();
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "tests::shortcut_signals_release_forwarded_keys"])
                .env(CHILD, signal.to_string())
                .status()
                .unwrap();
            assert!(status.success(), "signal {signal}: {status}");
        }
        return;
    };
    let signal = signal.parse::<i32>().unwrap();
    assert!(matches!(
        signal,
        libc::SIGINT | libc::SIGTERM | libc::SIGHUP
    ));
    shortcut::install_stop_handlers().unwrap();
    let f = Fixture::new();
    let press = remote_event(1, 1, 115, 1);
    evdev(
        &f,
        0,
        "LGE M-RCU - Builtin [0]",
        &[press, remote_event(2, 1, 773, 1)],
    );
    evdev(&f, 1, "LGE M-RCU - Builtin [1]", &[]);
    shortcut::listen(
        &f,
        shortcut::Shortcut::parse("replace", "home").unwrap(),
        |_| Ok(()),
        |notice| {
            if notice == shortcut::Notice::Launch {
                // SAFETY: this test process installed its handler for the selected signal.
                assert_eq!(unsafe { libc::raise(signal) }, 0);
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(
        f.read("/dev/input/event1"),
        [press, remote_event(0, 1, 115, 0), remote_event(0, 0, 0, 0)].concat()
    );
}

#[test]
fn shortcut_guards_only_a_young_luma_and_never_retries_launch() {
    for (uptime, first, second, launches) in [
        ("3.15", "mapper", "mapper", 1),
        ("3.15", "mapper", "other", 0),
        ("3.15", APP, APP, 0),
        ("3.15", "mapper", "", 0),
        ("4.00", "mapper", "other", 1),
    ] {
        let f = Fixture::new();
        f.put("/etc/starfish-release", b"Rockhopper release 10.3.1");
        f.put("/proc/uptime", uptime.as_bytes());
        f.put(
            "/proc/42/stat",
            format!("42 (Luma ) test) S {}0 1234", "0 ".repeat(18)).as_bytes(),
        );
        f.reply(
            "running",
            Ok(json!({"running":[{"id":APP,"processid":"42"}]})),
        );
        *f.front.borrow_mut() = second.to_owned();
        for app in [first, second] {
            f.reply(
                "getForegroundAppInfo",
                if app.is_empty() {
                    Err("deadline".into())
                } else {
                    Ok(json!({"appId":app}))
                },
            );
        }
        let result = shortcut::launch(&f);
        assert_eq!(result.is_ok(), !second.is_empty());
        assert_eq!(
            f.calls().iter().filter(|s| s.contains("/launch ")).count(),
            launches
        );
    }
}

#[cfg(unix)]
#[test]
fn shortcut_setting_waits_for_a_short_press_on_the_same_remote() {
    let f = Fixture::new();
    evdev(&f, 1, "LGE M-RCU - Builtin [1]", &[]);
    evdev(
        &f,
        0,
        "LGE M-RCU - Builtin [0]",
        &[
            remote_event(0, 1, 398, 0),
            remote_event(1, 1, 398, 1),
            remote_event(999, 1, 398, 2),
            remote_event(1002, 1, 398, 0),
            remote_event(1003, 1, 398, 1),
            remote_event(1004, 1, 398, 0),
            remote_event(1005, 1, 398, 1),
        ],
    );
    let mut launches = 0;
    let mut key = shortcut::Shortcut::parse("replace-both", "red").unwrap();
    key.short_only = true;
    let result = shortcut::listen(
        &f,
        key,
        |_| Ok(()),
        |event| {
            if event == shortcut::Notice::Launch {
                launches += 1
            }
            Ok(())
        },
    );
    assert_eq!(
        result.unwrap_err().kind(),
        std::io::ErrorKind::UnexpectedEof
    );
    assert_eq!(launches, 1);
}

#[cfg(unix)]
#[test]
fn shortcut_setting_refuses_unowned_hooks_and_legacy_readers() {
    let _no_spawn = PROCESS_SPAWN.read().unwrap();
    let f = Fixture::new();
    let select = |s| shortcut_setting::setting(&f, s);
    f.uid.set(1);
    assert!(select("blue").is_err());
    f.uid.set(0);
    for s in ["back", "red;echo", "", "conflict", "off extra"] {
        assert!(select(s).is_err());
    }
    let hook = "/var/lib/webosbrew/init.d/66-luma-shortcut";
    f.put(hook, b"foreign");
    assert_eq!(select("off").unwrap()["button"], "blocked");
    assert_eq!(f.read(hook), b"foreign");
    fs::remove_file(f.p(hook)).unwrap();
    f.put(
        "/proc/45/cmdline",
        b"/usr/bin/python3\0/home/root/magic_mapper.py\0",
    );
    assert_eq!(select("red").unwrap()["button"], "blocked");
    assert!(f.calls().is_empty());
}

#[cfg(unix)]
#[test]
fn shortcut_legacy_pause_preserves_native_and_requires_reboot() {
    let _no_spawn = PROCESS_SPAWN.read().unwrap();
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let action = |s| {
        shortcut_setting::setting(&f, s).unwrap()["button"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let startup = "/var/lib/webosbrew/init.d/start_magic_mapper";
    let input = "/var/lib/webosbrew/init.d/inputhook";
    let native = "/var/lib/webosbrew/init.d/z-magic-mapper";
    let boot = "/proc/sys/kernel/random/boot_id";
    let python=b"#!/bin/bash\n  nohup /usr/bin/python3 -u /home/root/magic_mapper.py > /tmp/magic_mapper.log 2>&1 &\n";
    let hook = br#"#!/bin/sh
output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')
"#;
    f.put(boot, b"boot-1");
    assert_eq!(action("diagnose"), "clear");
    let process = "/proc/123/cmdline";
    for cmd in [
        b"vi\0/home/root/magic_mapper.py\0".as_slice(),
        b"python3\0other.py\0/home/root/magic_mapper.py\0",
        b"python3\0-c\0managed_mapper.py\0",
    ] {
        f.put(process, cmd);
        assert_eq!(action("diagnose"), "clear");
    }
    for cmd in [
        b"/usr/bin/python3\0-u\0/home/root/magic_mapper.py\0".as_slice(),
        b"python3\0-u\0managed_mapper.py\0",
        b"/opt/bin/python3.11\0./managed_mapper.py\0",
    ] {
        f.put(process, cmd);
        assert_eq!(action("diagnose"), "live-python");
    }
    assert_eq!(action("status"), "blocked");
    f.put("/tmp/inputhook", b"");
    assert_eq!(action("diagnose"), "live-both");
    fs::remove_file(f.p(process)).unwrap();
    assert_eq!(action("status"), "blocked");
    assert_eq!(action("diagnose"), "live-inputhook");
    fs::remove_file(f.p("/tmp/inputhook")).unwrap();
    f.put(input, hook);
    assert_eq!(action("diagnose"), "inputhook");
    assert_eq!(action("status"), "blocked");
    f.put(startup, python);
    fs::set_permissions(f.p(startup), fs::Permissions::from_mode(0o751)).unwrap();
    f.put(native, b"untouched");
    assert_eq!(action("diagnose"), "both");
    assert_eq!(action("pause-inputhook"), "both");
    assert_eq!(action("pause-python"), "both");
    assert!(shortcut_setting::setting(&f, "pause").is_err());
    assert_eq!(f.read(input), hook);
    assert_eq!(f.read(startup), python);
    assert_eq!(action("pause-both"), "paused");
    assert_eq!(action("pause-both"), "paused");
    assert_eq!(action("diagnose"), "paused");
    assert_eq!(action("restore"), "inuse");
    assert_eq!(f.read(native), b"untouched");
    fs::remove_file(f.p(native)).unwrap();
    assert_eq!(action("status"), "blocked");
    f.put(boot, b"boot-2");
    assert_eq!(action("status"), "off");
    f.put("/var/lib/webosbrew/luma-shortcut/button", b"red");
    assert_eq!(action("restore"), "inuse");
    fs::remove_file(f.p("/var/lib/webosbrew/luma-shortcut/button")).unwrap();
    assert_eq!(action("diagnose"), "paused");
    assert!(!f.p(input).exists() && !f.p(startup).exists());
    f.put(input, b"unrelated");
    assert_eq!(action("restore"), "blocked");
    assert_eq!(f.read(input), b"unrelated");
    assert!(!f.p(startup).exists());
    fs::remove_file(f.p(input)).unwrap();
    assert_eq!(action("restore"), "both");
    assert_eq!(f.read(input), hook);
    assert_eq!(f.read(startup), python);
    assert_eq!(
        fs::metadata(f.p(startup)).unwrap().permissions().mode() & 0o777,
        0o751
    );
    assert!(f.calls().is_empty());
}

#[cfg(unix)]
#[test]
fn shortcut_legacy_refuses_foreign_symlinks_and_modified_backups() {
    let _no_spawn = PROCESS_SPAWN.read().unwrap();
    let f = Fixture::new();
    let action = |s| {
        shortcut_setting::setting(&f, s).unwrap()["button"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let old = "/var/lib/webosbrew/init.d/70-magic-mapper";
    let other = "/var/lib/webosbrew/init.d/50-magic-mapper";
    let data =
        br#"APP_DIR=/media/developer/apps/usr/palm/applications/com.github.afonsojramos.magicmapper
/usr/bin/python3 "$APP_DIR/runtime/mapperctl.py" start >/dev/null 2>&1
"#;
    f.put("/proc/sys/kernel/random/boot_id", b"now");
    f.put(old, data);
    assert_eq!(action("diagnose"), "python");
    std::os::unix::fs::symlink(f.p(old), f.p(other)).unwrap();
    assert_eq!(action("pause-python"), "blocked");
    assert_eq!(f.read(old), data);
    fs::remove_file(f.p(other)).unwrap();
    f.put(other, b"echo magic_mapper.py");
    assert_eq!(action("pause-python"), "blocked");
    fs::remove_file(f.p(other)).unwrap();
    assert_eq!(action("pause-python"), "paused");
    f.put(
        "/var/lib/webosbrew/luma-shortcut/paused/70-magic-mapper",
        b"changed",
    );
    assert_eq!(action("restore"), "blocked");
    assert!(!f.p(old).exists());
}

#[cfg(unix)]
#[test]
fn shortcut_legacy_distinguishes_python_from_native_at_the_same_path() {
    let _no_spawn = PROCESS_SPAWN.read().unwrap();
    let f = Fixture::new();
    let action = |s| {
        shortcut_setting::setting(&f, s).unwrap()["button"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let hook = "/var/lib/webosbrew/init.d/z-magic-mapper";
    let dir = "/media/developer/apps/usr/palm/applications/com.github.afonsojramos.magicmapper";
    f.put("/proc/sys/kernel/random/boot_id", b"now");
    let python = format!(
        r#"#!/bin/sh
APP_DIR={dir}
STATE_DIR=/var/lib/webosbrew/magic-mapper
if [ ! -f "$APP_DIR/runtime/mapperctl.py" ]; then
  rm -rf "$STATE_DIR"
  rm -f "$0"
  exit 0
fi
/bin/sh "$APP_DIR/runtime/mapperctl.sh" start >/dev/null 2>&1
"#
    );
    f.put(hook, python.as_bytes());
    assert_eq!(action("diagnose"), "python");
    assert_eq!(action("pause-python"), "paused");
    assert_eq!(action("restore"), "blocked");
    f.put(&format!("{dir}/runtime/mapperctl.py"), b"managed");
    f.put(&format!("{dir}/runtime/mapperctl"), b"native");
    assert_eq!(action("restore"), "blocked");
    fs::remove_file(f.p(&format!("{dir}/runtime/mapperctl"))).unwrap();
    assert_eq!(action("restore"), "python");
    assert_eq!(f.read(hook), python.as_bytes());
    let lg = "/var/lib/webosbrew/init.d/inputhook";
    let script = br#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#;
    f.put(lg, script);
    assert_eq!(action("pause-both"), "paused");
    fs::remove_file(f.p(&format!("{dir}/runtime/mapperctl.py"))).unwrap();
    assert_eq!(action("restore"), "inputhook");
    assert_eq!(f.read(lg), script);
    assert!(!f.p(hook).exists());
    assert_eq!(action("diagnose"), "inputhook");
    assert_eq!(action("pause-inputhook"), "paused");
    f.put(&format!("{dir}/runtime/mapperctl.py"), b"managed");
    assert_eq!(action("restore"), "both");
    assert_eq!(f.read(hook), python.as_bytes());
    fs::remove_file(f.p(lg)).unwrap();
    let native = format!(
        "APP_DIR={dir}\nexec /bin/sh \"$APP_DIR/runtime/mapperctl.sh\" start >/dev/null 2>&1\n"
    );
    f.put(hook, native.as_bytes());
    assert_eq!(action("pause-python"), "clear");
    assert_eq!(f.read(hook), native.as_bytes());
}

#[cfg(unix)]
#[test]
fn shortcut_legacy_restores_interrupted_moves_without_diagnostic_writes() {
    let _no_spawn = PROCESS_SPAWN.read().unwrap();
    for phase in ["active", "linked", "mixed"] {
        let f = Fixture::new();
        let action = |s| {
            shortcut_setting::setting(&f, s).unwrap()["button"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let src = "/var/lib/webosbrew/init.d";
        let dst = "/var/lib/webosbrew/luma-shortcut/paused";
        f.put("/proc/sys/kernel/random/boot_id", b"now");
        f.put(
            &format!("{src}/start_magic_mapper"),
            b"/usr/bin/python3 -u /home/root/magic_mapper.py",
        );
        f.put(
            &format!("{src}/inputhook"),
            br#"output=$(luna-send -n 1 "luna://org.webosbrew.inputhook.service/start" '{}')"#,
        );
        assert_eq!(action("pause-both"), "paused");
        let (a, b) = (
            f.p(&format!("{src}/inputhook")),
            f.p(&format!("{dst}/inputhook")),
        );
        fs::hard_link(&b, &a).unwrap();
        if phase != "linked" {
            fs::remove_file(&b).unwrap();
        }
        if phase == "active" {
            fs::rename(
                f.p(&format!("{dst}/start_magic_mapper")),
                f.p(&format!("{src}/start_magic_mapper")),
            )
            .unwrap();
        }
        assert_eq!(action("diagnose"), "paused");
        assert_eq!(action("status"), "blocked");
        assert_eq!(b.exists(), phase == "linked");
        assert!(a.exists());
        assert_eq!(action("restore"), "both");
        assert!(!b.exists());
        assert!(a.exists());
        assert_eq!(action("diagnose"), "both");
    }
}

#[test]
fn breezyfin_manifest_marker_requires_exact_number_one_and_matching_id() {
    let f = Fixture::new();
    let dir = "/media/developer/apps/usr/palm/applications/com.breezyfin.app";
    let source = |directory: Option<&str>| files::IconSource {
        id: BREEZYFIN_APP_ID.into(),
        directory: directory.map(str::to_owned),
        large_icon: None,
        icon: None,
    };
    f.put_json(
        &format!("{dir}/appinfo.json"),
        json!({"id": BREEZYFIN_APP_ID, "breezyfinLaunchVersion": 1}),
    );
    let reply = files::read_breezyfin_launch_v1(&f, &source(Some(dir))).unwrap();
    assert_eq!(
        reply,
        json!({"returnValue": true, "breezyfinLaunchV1": true})
    );

    for marker in [
        json!(2),
        json!("1"),
        json!(1.0),
        json!(true),
        json!(null),
        json!([1]),
    ] {
        f.put_json(
            &format!("{dir}/appinfo.json"),
            json!({"id": BREEZYFIN_APP_ID, "breezyfinLaunchVersion": marker}),
        );
        assert_eq!(
            files::read_breezyfin_launch_v1(&f, &source(Some(dir))).unwrap()["breezyfinLaunchV1"],
            json!(false),
            "marker {marker} must not enable item launch"
        );
    }
    f.put_json(
        &format!("{dir}/appinfo.json"),
        json!({"id": BREEZYFIN_APP_ID}),
    );
    assert_eq!(
        files::read_breezyfin_launch_v1(&f, &source(Some(dir))).unwrap()["breezyfinLaunchV1"],
        json!(false)
    );
    f.put_json(
        &format!("{dir}/appinfo.json"),
        json!({"id": "com.example.other", "breezyfinLaunchVersion": 1}),
    );
    assert_eq!(
        files::read_breezyfin_launch_v1(&f, &source(Some(dir))).unwrap()["breezyfinLaunchV1"],
        json!(false),
        "a mismatched manifest id must not select the marker"
    );

    // Standard app roots work without an explicit directory hint.
    let root_dir = "/usr/palm/applications/com.breezyfin.app";
    f.put_json(
        &format!("{root_dir}/appinfo.json"),
        json!({"id": BREEZYFIN_APP_ID, "breezyfinLaunchVersion": 1}),
    );
    assert_eq!(
        files::read_breezyfin_launch_v1(&f, &source(None)).unwrap()["breezyfinLaunchV1"],
        json!(true)
    );

    // Only the Breezyfin app ID and validated roots are eligible.
    assert!(
        files::read_breezyfin_launch_v1(
            &f,
            &files::IconSource {
                id: "com.example.other".into(),
                directory: None,
                large_icon: None,
                icon: None,
            }
        )
        .is_err()
    );
    let outside = "/etc/com.breezyfin.app";
    f.put_json(
        &format!("{outside}/appinfo.json"),
        json!({"id": BREEZYFIN_APP_ID, "breezyfinLaunchVersion": 1}),
    );
    assert_eq!(
        files::read_breezyfin_launch_v1(&f, &source(Some(outside))).unwrap()["breezyfinLaunchV1"],
        json!(true),
        "outside directory hint is ignored; the standard root remains readable"
    );
    f.put_json(
        &format!("{root_dir}/appinfo.json"),
        json!({"id": BREEZYFIN_APP_ID, "breezyfinLaunchVersion": 2}),
    );
    assert_eq!(
        files::read_breezyfin_launch_v1(&f, &source(Some(outside))).unwrap()["breezyfinLaunchV1"],
        json!(false),
        "outside directory hint must not be read"
    );
}

#[test]
fn inside_root_wrong_folder_hints_are_rejected() {
    let f = Fixture::new();
    let apps = "/media/developer/apps/usr/palm/applications";
    let wrong_icon = format!("{apps}/wrong-folder");
    f.put_json(
        &format!("{wrong_icon}/appinfo.json"),
        json!({"id":"sample", "icon":"icon.png"}),
    );
    f.put(&format!("{wrong_icon}/icon.png"), b"wrong");
    let source = files::IconSource {
        id: "sample".into(),
        directory: Some(wrong_icon),
        large_icon: None,
        icon: None,
    };
    assert_eq!(files::read_icons(&f, &source).unwrap()["icons"], json!([]));

    let wrong_breezyfin = format!("{apps}/other-folder");
    f.put_json(
        &format!("{wrong_breezyfin}/appinfo.json"),
        json!({"id": BREEZYFIN_APP_ID, "breezyfinLaunchVersion": 1}),
    );
    let source = files::IconSource {
        id: BREEZYFIN_APP_ID.into(),
        directory: Some(wrong_breezyfin),
        large_icon: None,
        icon: None,
    };
    assert_eq!(
        files::read_breezyfin_launch_v1(&f, &source).unwrap()["breezyfinLaunchV1"],
        json!(false)
    );
}
