//! LG's scaler keeps the frame rate of the last video it showed: after 50 Hz broadcast TV, the
//! panel and with it every Home frame stay at 50 Hz. A short, hidden 60 fps decode routed to the
//! main video plane makes the scaler adopt 60 Hz again, and it keeps that rate once released.
use crate::{
    Result, accepted,
    system::{self, System, luna, root},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

const CLIP: &[u8] = include_bytes!("../../tv/panel-60hz.mp4");
/// Only root can write here, unlike /tmp.
const CLIP_PATH: &str = "/var/run/luma-panel-60hz.mp4";
const LOCK_PATH: &str = "/var/run/luma-panel-60hz.lock";
const CONTEXT: &str = "luma-panel-60hz";
const MEDIA: &str = "com.webos.media";
const OUTPUT: &str = "com.webos.service.videooutput";
/// A decoder normally arrives within 0.3 s. Now and then a pipeline never gets one, so the clip
/// is loaded again instead of waiting longer.
const READY_TIMEOUT: Duration = Duration::from_millis(800);
const LOADS: usize = 3;
/// The error when another app came to the front first; nothing is wrong then.
pub const LEFT_FRONT: &str = "Home left the front";
const READY_POLL: Duration = Duration::from_millis(30);
/// The scaler switches while the window is set; a margin before the plane is released.
const SETTLE: Duration = Duration::from_millis(100);

/// Decodes the bundled black 60 fps clip and routes it to the main plane under the opaque
/// surface of `app_id`, then releases plane and pipeline. Takes about half a second.
pub fn restore_60hz(sys: &impl System, app_id: &str) -> Result<Value> {
    root(sys)?;
    if !crate::valid_app_id(app_id) {
        return Err("Invalid app ID".into());
    }
    supported(sys)?;
    // One run at a time: a caller that timed out may ask again while this one still works.
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(sys.path(Path::new(LOCK_PATH)))
        .map_err(|error| format!("{LOCK_PATH}: {error}"))?;
    lock.try_lock()
        .map_err(|error| format!("{LOCK_PATH}: {error}"))?;
    if system::read(sys, CLIP_PATH, CLIP.len()).ok().as_deref() != Some(CLIP) {
        system::write(sys, CLIP_PATH, CLIP, 0o644)?;
    }
    let (media, port) = start(sys, app_id)?;
    let routed = route(sys, app_id, port);
    // Release whatever was acquired, even after a failed step. The output service only releases
    // this context, never another app's.
    let released = release_plane(sys);
    let unloaded = unload(sys, &media);
    routed.and(released).and(unloaded)
}

/// These output calls are undocumented; they are only verified on webOS 6.
fn supported(sys: &impl System) -> Result<()> {
    let release = system::read(sys, "/etc/starfish-release", 4096)?;
    let release = String::from_utf8_lossy(&release);
    let major = release
        .split_once("release ")
        .and_then(|(_, version)| version.split('.').next());
    if major == Some("6") {
        Ok(())
    } else {
        Err("Restoring 60 Hz is only supported on webOS 6".into())
    }
}

/// An app opened meanwhile owns the decoder and the main plane.
fn in_front(sys: &impl System, app_id: &str) -> Result<()> {
    let front = luna(
        sys,
        "com.webos.applicationManager",
        "getForegroundAppInfo",
        &json!({}),
    )?;
    if front["appId"] == json!(app_id) {
        Ok(())
    } else {
        Err(LEFT_FRONT.into())
    }
}

/// Loads and plays the clip; returns its media ID and the video output's source port for it.
fn start(sys: &impl System, app_id: &str) -> Result<(String, u64)> {
    // Clips of a killed run can still hold the decoder.
    for stale in stale_clips(&pipelines(sys)?) {
        unload(sys, stale)?;
    }
    let mut load = 1;
    loop {
        in_front(sys, app_id)?;
        let loaded = accepted(luna(
            sys,
            MEDIA,
            "load",
            &json!({
                "uri": format!("file://{CLIP_PATH}"),
                "type": "media",
                "payload": {"option": {"appId": app_id}},
            }),
        )?)?;
        let media = loaded["mediaId"].as_str().ok_or("load: no mediaId")?;
        match decoder(sys, media) {
            Ok(port) => return Ok((media.to_owned(), port)),
            Err(error) => {
                let _ = unload(sys, media);
                if load == LOADS {
                    return Err(error);
                }
                load += 1;
            }
        }
    }
}

fn route(sys: &impl System, app_id: &str, port: u64) -> Result<()> {
    let output = |method: &str, payload: Value| accepted(luna(sys, OUTPUT, method, &payload)?);
    let register = || output("register", json!({"context": CONTEXT, "appId": app_id}));
    if register().is_err() {
        // A run that was killed leaves its context registered, perhaps not yet connected.
        let _ = release_plane(sys);
        register()?;
    }
    in_front(sys, app_id)?;
    output(
        "connect",
        json!({
            "context": CONTEXT,
            "source": "VDEC",
            "sourcePort": port,
            "sink": "MAIN",
            "outputMode": "DISPLAY",
        }),
    )?;
    output(
        "setVideoData",
        json!({
            "context": CONTEXT,
            "contentType": "media",
            "sink": "MAIN",
            "width": 1920,
            "height": 1080,
            "frameRate": 60,
            "scanType": "progressive",
            "adaptive": false,
        }),
    )?;
    in_front(sys, app_id)?;
    output(
        "display/setDisplayWindow",
        json!({
            "context": CONTEXT,
            "sink": "MAIN",
            "fullScreen": true,
            "displayOutput": {"x": 0, "y": 0, "width": 1920, "height": 1080},
        }),
    )?;
    thread::sleep(SETTLE);
    Ok(())
}

/// Starts the clip and returns the video output's source port for it. `load` replies before the
/// pipeline is ready: `play` is refused until then, and the decoder is assigned after it.
fn decoder(sys: &impl System, media: &str) -> Result<u64> {
    let deadline = Instant::now() + READY_TIMEOUT;
    let mut played = false;
    loop {
        if !played {
            played = luna(sys, MEDIA, "play", &json!({"mediaId": media}))?["returnValue"] == true;
        }
        if played {
            let pipelines = pipelines(sys)?;
            if let Some(port) = decoder_port(&pipelines, media) {
                return Ok(port);
            }
        }
        if Instant::now() > deadline {
            return Err(if played {
                "the clip got no video decoder"
            } else {
                "the clip could not be played"
            }
            .into());
        }
        thread::sleep(READY_POLL);
    }
}

/// Unregisters even when disconnecting fails.
fn release_plane(sys: &impl System) -> Result<()> {
    let disconnected = luna(
        sys,
        OUTPUT,
        "disconnect",
        &json!({"context": CONTEXT, "sink": "MAIN"}),
    )
    .and_then(accepted);
    luna(sys, OUTPUT, "unregister", &json!({"context": CONTEXT})).and_then(accepted)?;
    disconnected.map(drop)
}

fn unload(sys: &impl System, media: &str) -> Result<Value> {
    accepted(luna(sys, MEDIA, "unload", &json!({"mediaId": media}))?)
}

/// The reply is a bare array, which `luna` does not accept.
fn pipelines(sys: &impl System) -> Result<Value> {
    let uri = format!("luna://{MEDIA}/getActivePipelines");
    let reply = sys.run(
        "/usr/bin/luna-send",
        &["-n", "1", "-w", "2000", &uri, "{}"].map(str::to_owned),
        Duration::from_secs(4),
        2 * 1024 * 1024,
    )?;
    if !reply.success {
        return Err(format!("{uri}: failed"));
    }
    serde_json::from_slice(&reply.stdout).map_err(|error| format!("{uri}: {error}"))
}

fn stale_clips(pipelines: &Value) -> Vec<&str> {
    let uri = format!("file://{CLIP_PATH}");
    pipelines
        .as_array()
        .into_iter()
        .flatten()
        .filter(|pipeline| pipeline["uri"] == json!(uri))
        .filter_map(|pipeline| pipeline["id"].as_str())
        .collect()
}

/// The video output's source port is the lowest decoder the pipeline holds.
fn decoder_port(pipelines: &Value, media: &str) -> Option<u64> {
    pipelines
        .as_array()?
        .iter()
        .find(|pipeline| pipeline["id"] == json!(media))?["resource"]
        .as_array()?
        .iter()
        .filter(|resource| resource["resource"] == json!("VDEC"))
        .filter_map(|resource| resource["index"].as_u64())
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Output;
    use std::{
        cell::{Cell, RefCell},
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    const HOME: &str = "com.ecklf.luma";

    struct Fake {
        root: PathBuf,
        calls: RefCell<Vec<String>>,
        /// Home is in front for this many checks.
        front: Cell<usize>,
        /// This many loads get no decoder.
        stuck: Cell<usize>,
        loads: Cell<usize>,
        stale: Cell<bool>,
        /// This method is refused.
        refused: Cell<&'static str>,
    }
    impl Fake {
        fn new(release: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "luma-panel-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(root.join("var/run")).unwrap();
            fs::create_dir_all(root.join("etc")).unwrap();
            fs::write(root.join("etc/starfish-release"), release).unwrap();
            Self {
                root,
                calls: RefCell::default(),
                front: Cell::new(usize::MAX),
                stuck: Cell::new(0),
                loads: Cell::new(0),
                stale: Cell::new(false),
                refused: Cell::new(""),
            }
        }
        fn called(&self, method: &str) -> usize {
            self.calls.borrow().iter().filter(|c| *c == method).count()
        }
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
    impl System for Fake {
        fn path(&self, path: &Path) -> PathBuf {
            self.root.join(path.strip_prefix("/").unwrap())
        }
        fn run(&self, _: &str, args: &[String], _: Duration, _: usize) -> Result<Output> {
            let uri = args.iter().find(|a| a.starts_with("luna://")).unwrap();
            let method = uri.rsplit('/').next().unwrap();
            self.calls.borrow_mut().push(method.into());
            let clip = format!("file://{CLIP_PATH}");
            let reply = match method {
                method if method == self.refused.get() => json!({"returnValue": false}),
                "getForegroundAppInfo" => {
                    let left = self.front.get();
                    self.front.set(left.saturating_sub(1));
                    json!({"returnValue": true, "appId": if left > 0 { HOME } else { "tv" }})
                }
                "load" => {
                    self.loads.set(self.loads.get() + 1);
                    json!({"returnValue": true, "mediaId": format!("clip{}", self.loads.get())})
                }
                "getActivePipelines" => {
                    let mut list = vec![];
                    if self.stale.get() {
                        list.push(json!({"id": "old", "uri": clip, "resource": []}));
                    }
                    if self.loads.get() > self.stuck.get() {
                        list.push(json!({
                            "id": format!("clip{}", self.loads.get()),
                            "uri": clip,
                            "resource": [{"resource": "VDEC", "index": 2}],
                        }));
                    }
                    Value::Array(list)
                }
                _ => json!({"returnValue": true}),
            };
            Ok(Output {
                stdout: reply.to_string().into_bytes(),
                stderr: vec![],
                success: true,
            })
        }
        fn terminate(&self, _: u32) -> Result<()> {
            Ok(())
        }
        fn uid(&self) -> u32 {
            0
        }
    }

    const WEBOS_6: &str = "Rockhopper release 6.6.0-2001 (kisscurl-kolovesi)";

    #[test]
    fn the_clip_is_routed_and_everything_is_released() {
        let tv = Fake::new(WEBOS_6);
        tv.stale.set(true);
        restore_60hz(&tv, HOME).unwrap();
        assert_eq!(tv.called("setDisplayWindow"), 1);
        assert_eq!(tv.called("disconnect"), 1);
        assert_eq!(tv.called("unregister"), 1);
        // The clip of a killed run and the own one.
        assert_eq!(tv.called("unload"), 2);
    }

    #[test]
    fn a_clip_without_a_decoder_is_loaded_again() {
        let tv = Fake::new(WEBOS_6);
        tv.stuck.set(1);
        restore_60hz(&tv, HOME).unwrap();
        assert_eq!(tv.called("load"), 2);
        assert_eq!(tv.called("unload"), 2);
        assert_eq!(tv.called("setDisplayWindow"), 1);
    }

    #[test]
    fn an_app_opened_meanwhile_keeps_the_main_plane() {
        // Left before the clip is loaded, before it is connected, before the window is set.
        for (checks, loads, connects) in [(0, 0, 0), (1, 1, 0), (2, 1, 1)] {
            let tv = Fake::new(WEBOS_6);
            tv.front.set(checks);
            assert_eq!(restore_60hz(&tv, HOME).unwrap_err(), LEFT_FRONT);
            assert_eq!(tv.called("load"), loads);
            assert_eq!(tv.called("connect"), connects);
            assert_eq!(tv.called("setDisplayWindow"), 0);
            assert_eq!(tv.called("unload"), loads);
            assert_eq!(tv.called("unregister"), loads);
        }
    }

    #[test]
    fn a_failed_release_is_reported_and_the_rest_is_still_released() {
        for refused in ["disconnect", "unregister", "unload"] {
            let tv = Fake::new(WEBOS_6);
            tv.refused.set(refused);
            assert!(restore_60hz(&tv, HOME).is_err());
            for method in ["disconnect", "unregister", "unload"] {
                assert_eq!(tv.called(method), 1, "{method} with {refused} refused");
            }
        }
    }

    #[test]
    fn a_second_run_and_unverified_webos_versions_touch_nothing() {
        let tv = Fake::new(WEBOS_6);
        let held = fs::File::create(tv.path(Path::new(LOCK_PATH))).unwrap();
        held.lock().unwrap();
        assert!(restore_60hz(&tv, HOME).is_err());
        assert!(tv.calls.borrow().is_empty());
        for release in [
            "Rockhopper release 5.6.2-21",
            "Rockhopper release 10.3.1",
            "",
        ] {
            let tv = Fake::new(release);
            assert!(restore_60hz(&tv, HOME).is_err());
            assert!(tv.calls.borrow().is_empty());
        }
    }

    #[test]
    fn the_source_port_is_the_lowest_decoder_of_the_own_pipeline() {
        let clip = format!("file://{CLIP_PATH}");
        let pipelines = json!([
            {"id": "tv", "resource": [{"resource": "VDEC", "index": 0}]},
            {"id": "clip", "uri": clip, "resource": [
                {"resource": "VBM_HANDLE", "index": 1},
                {"resource": "VDEC", "index": 3},
                {"resource": "VDEC", "index": 2},
            ]},
            {"id": "old", "uri": clip, "resource": []},
        ]);
        assert_eq!(decoder_port(&pipelines, "clip"), Some(2));
        assert_eq!(decoder_port(&pipelines, "old"), None);
        assert_eq!(decoder_port(&pipelines, "gone"), None);
        assert_eq!(stale_clips(&pipelines), ["clip", "old"]);
    }
}
