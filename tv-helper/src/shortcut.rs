//! Optional Magic Remote shortcut. Only replacement mode owns a remote. The
//! reader must never wait for Luna, a log writer or a full launch queue.
use crate::{
    APP, Result, accepted,
    system::{self, System},
};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use magic_mapper_webos::{
    Error,
    core::{code, name as button_name},
    input::{self, Devices, Event, Inputs, Mode, Readout},
};

fn device_error(e: Error) -> io::Error {
    match e {
        Error::Io(kind) => kind.into(),
        Error::Missing => io::ErrorKind::NotFound.into(),
        other => io::Error::other(other),
    }
}

#[derive(Default)]
struct Hold {
    down: Option<i64>,
    dropped: bool,
}

impl Hold {
    // Use kernel timestamps so queued events retain their actual press duration.
    fn released(&mut self, button: u16, event: Event) -> bool {
        let kind = event.kind();
        let code = event.code();
        if kind == 0 {
            match code {
                3 => {
                    self.down = None;
                    self.dropped = true;
                } // SYN_DROPPED
                0 => self.dropped = false, // SYN_REPORT
                _ => {}
            }
            return false;
        }
        if self.dropped || kind != 1 || code != button {
            return false;
        }
        let time = event.timestamp_us();
        match event.value() {
            1 => self.down = Some(time),
            0 => {
                return self
                    .down
                    .take()
                    .is_some_and(|start| time - start >= 1_000_000);
            }
            _ => {} // autorepeat
        }
        false
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Shortcut {
    inputs: Inputs,
    button: u16,
    replace: bool,
    pub(crate) short_only: bool,
}

impl Shortcut {
    pub(crate) fn parse(mode: &str, name: &str) -> Result<Self> {
        let (bluetooth, infrared) = match mode {
            "hold" if matches!(name, "red" | "green" | "yellow" | "blue") => {
                (Mode::Observe, Mode::Off)
            }
            "hold" => return Err("Choose red, green, yellow or blue".into()),
            "replace" => (Mode::Replace, Mode::Off),
            "replace-ir" => (Mode::Off, Mode::Replace),
            "replace-both" => (Mode::Replace, Mode::Replace),
            _ => return Err("Choose hold, replace, replace-ir or replace-both".into()),
        };
        // The helper accepts only names advertised by `shortcut buttons`.
        let button = code(&name.replace('-', "_"))
            .filter(|&key| button_name(key).is_some())
            .ok_or("Unknown shortcut button")?;
        Ok(Self {
            inputs: Inputs {
                bluetooth,
                infrared,
            },
            button,
            replace: mode != "hold",
            short_only: false,
        })
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Notice {
    Ready,
    Launch,
}

pub(crate) static STOP: AtomicBool = AtomicBool::new(false);

#[cfg(all(unix, feature = "webos"))]
pub(crate) fn install_stop_handlers() -> Result<()> {
    extern "C" fn stop(_: libc::c_int) {
        STOP.store(true, Ordering::Relaxed);
    }

    // The helper owns this process. Leave device cleanup to the input loop,
    // since closing the replay descriptor alone leaves forwarded keys pressed.
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // SAFETY: the handler has the C signal ABI and only sets an atomic flag.
        if unsafe { libc::signal(signal, stop as *const () as libc::sighandler_t) } == libc::SIG_ERR
        {
            return Err(io::Error::last_os_error().to_string());
        }
    }
    Ok(())
}

pub(crate) fn listen(
    system: &impl System,
    shortcut: Shortcut,
    acquire: impl FnMut(&fs::File) -> io::Result<()>,
    notify: impl FnMut(Notice) -> io::Result<()>,
) -> io::Result<()> {
    listen_until(
        system,
        shortcut,
        acquire,
        notify,
        &STOP,
        Duration::from_secs(2),
    )
}

pub(crate) fn listen_until(
    system: &impl System,
    shortcut: Shortcut,
    mut acquire: impl FnMut(&fs::File) -> io::Result<()>,
    mut notify: impl FnMut(Notice) -> io::Result<()>,
    stop: &AtomicBool,
    refresh: Duration,
) -> io::Result<()> {
    let major = if shortcut.replace {
        release_major(system)?
    } else {
        0
    };
    let mut devices = Devices::at(
        &system.path(Path::new("/")),
        major,
        shortcut.inputs,
        |file| acquire(file).map_err(Error::from),
    )
    .map_err(device_error)?;
    notify(Notice::Ready)?;
    let mut hold = Hold::default();
    let mut down = std::collections::BTreeMap::new();
    let retry_ir =
        shortcut.inputs.infrared == Mode::Replace && shortcut.inputs.bluetooth == Mode::Replace;
    let mut next_retry = Instant::now() + refresh;
    while !stop.load(Ordering::Relaxed) {
        // Bluetooth traffic can keep poll ready indefinitely. Retry optional IR
        // on the clock, even when the previous read returned an event.
        if retry_ir && Instant::now() >= next_retry {
            let _ =
                devices.reconnect_ir_with(Mode::Replace, |file| acquire(file).map_err(Error::from));
            next_retry = Instant::now() + refresh;
        }
        let event = match devices
            .read(Duration::from_millis(100))
            .map_err(device_error)?
        {
            Readout::Idle => continue,
            Readout::Detached(source) => {
                down.remove(&source);
                continue;
            }
            Readout::Event(event) => event,
        };
        if shortcut.replace {
            if event.kind() == 1 && event.code() == shortcut.button {
                // Keep manual replace commands immediate. Persistent settings
                // match Magic Mapper's one-second short press on release.
                if shortcut.short_only {
                    match event.value() {
                        1 => {
                            down.entry(event.source).or_insert(event.timestamp_us());
                        }
                        0 if down.remove(&event.source).is_some_and(|start| {
                            (0..=1_000_000).contains(&(event.timestamp_us() - start))
                        }) =>
                        {
                            notify(Notice::Launch)?
                        }
                        _ => (),
                    }
                } else if event.value() == 1 {
                    notify(Notice::Launch)?;
                }
            } else {
                devices.forward(event).map_err(device_error)?;
            }
        } else if hold.released(shortcut.button, event) {
            notify(Notice::Launch)?;
        }
    }
    Ok(())
}

fn release_major(system: &impl System) -> io::Result<u32> {
    let release = fs::read_to_string(system.path(Path::new("/etc/starfish-release")))?;
    crate::home::release_major(&release).ok_or_else(|| io::Error::other("Unknown webOS release"))
}

pub(crate) fn launch(system: &impl System) -> Result<()> {
    // Older releases use Luma's normal bounded invocation. webOS 10+ can
    // silently ignore -n, and timing mode may reply on stderr.
    let payload = json!({"id":APP});
    let reply = if let Ok(major @ 10..) = release_major(system) {
        let call = |endpoint: &str, body: &Value, timeout| {
            let args = magic_mapper_webos::luna_args(major, endpoint, body);
            let output = system.run("/usr/bin/luna-send", &args, timeout, 2 * 1024 * 1024)?;
            magic_mapper_webos::luna_reply(output.success, &output.stdout, &output.stderr)
                .map_err(|e| e.to_string())
        };
        if major == 10
            && !magic_mapper_webos::prepare_luma_launch(
                &system.path(Path::new("/")),
                &STOP,
                |endpoint| call(endpoint, &json!({}), Duration::from_millis(250)).ok(),
            )
            .map_err(|e| e.to_string())?
        {
            return Ok(());
        }
        call(
            "com.webos.applicationManager/launch",
            &payload,
            Duration::from_secs(8),
        )?
    } else {
        system::luna(system, "com.webos.applicationManager", "launch", &payload)?
    };
    accepted(reply).map(|_| ())
}

pub fn run(system: &impl System, mode: &str, name: &str) -> Result<Value> {
    run_with_ready(system, mode, name, false, |_| Ok(()))
}

pub(crate) fn run_with_ready(
    system: &impl System,
    mode: &str,
    name: &str,
    short_only: bool,
    mut ready: impl FnMut(bool) -> io::Result<()>,
) -> Result<Value> {
    system::root(system)?;
    let mut shortcut = Shortcut::parse(mode, name)?;
    shortcut.short_only = short_only;
    #[cfg(all(unix, feature = "webos"))]
    install_stop_handlers()?;
    let (tx, rx) = mpsc::sync_channel(2);
    let pending = Arc::new(AtomicBool::new(false));
    let in_flight = pending.clone();
    let description = format!("{mode} {name}");
    std::thread::Builder::new()
        .spawn(move || {
            let mut failed = false;
            while let Ok(notice) = rx.recv() {
                if STOP.load(Ordering::Relaxed) {
                    break;
                }
                if notice == Notice::Ready {
                    eprintln!("Luma shortcut ready: {description}. Press Ctrl+C to stop.");
                    continue;
                }
                let error = launch(&system::Tv).is_err();
                in_flight.store(false, Ordering::Relaxed);
                if error && !failed {
                    eprintln!("Luma shortcut: launch failed. Try the button again.");
                }
                failed = error;
            }
        })
        .map_err(|e| e.to_string())?;
    let mut announce = true;
    let mut retry = 1;
    while !STOP.load(Ordering::Relaxed) {
        let started = Instant::now();
        let result = listen(
            system,
            shortcut,
            |file| input::grab(file).map_err(device_error),
            |notice| {
                if notice == Notice::Ready {
                    ready(true)?;
                    if !std::mem::take(&mut announce) {
                        return Ok(());
                    }
                }
                enqueue(&tx, &pending, notice)
            },
        );
        ready(false).map_err(|e| e.to_string())?;
        if STOP.load(Ordering::Relaxed) {
            break;
        }
        if let Err(error) = result {
            if error.kind() == io::ErrorKind::BrokenPipe {
                return Err("Shortcut worker stopped".into());
            }
            // Each failed attempt drops both descriptors before logging or waiting.
            if started.elapsed().as_secs() >= 30 {
                retry = 1;
            }
            if retry == 1 {
                announce = true;
                eprintln!("Luma shortcut: {error}. Retrying.");
            }
        }
        for _ in 0..retry {
            if STOP.load(Ordering::Relaxed) {
                break;
            }
            system.pause();
        }
        retry = (retry * 2).min(8);
    }
    Ok(json!({"returnValue":true}))
}

pub(crate) fn enqueue(
    tx: &mpsc::SyncSender<Notice>,
    pending: &AtomicBool,
    notice: Notice,
) -> io::Result<()> {
    // A second press while Luna is busy must not reopen Luma later.
    if notice == Notice::Launch && pending.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    match tx.try_send(notice) {
        Ok(()) => Ok(()),
        Err(mpsc::TrySendError::Full(notice)) => {
            if notice == Notice::Launch {
                pending.store(false, Ordering::Relaxed);
            }
            Ok(())
        }
        Err(mpsc::TrySendError::Disconnected(_)) => Err(io::ErrorKind::BrokenPipe.into()),
    }
}
