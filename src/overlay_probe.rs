//! Temporary #575 diagnostic build. Never log launch JSON, mapper data or service replies.
use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Instant,
};

pub const ENABLED: bool = option_env!("LUMA_575_PROBE").is_some();
const LIMIT: u64 = 128 * 1024;
static TRACE: OnceLock<Trace> = OnceLock::new();

struct Trace {
    file: Mutex<File>,
    marker: PathBuf,
    start: Instant,
}

impl Trace {
    fn open(preferences: &Path) -> Option<Self> {
        let path = preferences.with_file_name("luma-575.log");
        let mut options = File::options();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
            #[cfg(feature = "webos")]
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = options.open(path).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        #[cfg(all(feature = "webos", unix))]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: geteuid takes no arguments and cannot fail.
            if meta.uid() != unsafe { libc::geteuid() } || meta.nlink() != 1 {
                return None;
            }
        }
        Some(Self {
            file: Mutex::new(file),
            marker: preferences.with_file_name("luma-575-fullscreen"),
            start: Instant::now(),
        })
    }

    fn record(&self, message: std::fmt::Arguments<'_>) {
        let Ok(mut file) = self.file.lock() else {
            return;
        };
        let line = format!(
            "{} +{}ms {message}\n",
            std::process::id(),
            self.start.elapsed().as_millis()
        );
        if file
            .metadata()
            .is_ok_and(|m| m.len() + line.len() as u64 <= LIMIT)
        {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

pub fn init(preferences: &Path) {
    if ENABLED
        && let Some(trace) = Trace::open(preferences)
        && TRACE.set(trace).is_ok()
    {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Some(location) = info.location() {
                record(format_args!(
                    "panic {}:{}",
                    location.file(),
                    location.line()
                ));
            }
            previous(info);
        }));
    }
}

pub fn fullscreen() -> bool {
    ENABLED && TRACE.get().is_some_and(|t| t.marker.is_file())
}

pub fn record(message: std::fmt::Arguments<'_>) {
    if ENABLED && let Some(trace) = TRACE.get() {
        trace.record(message);
    }
}

#[test]
fn trace_is_bounded_and_marker_is_installation_local() {
    let dir = std::env::temp_dir().join(format!("luma-575-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let trace = Trace::open(&dir.join("preferences.json")).unwrap();
    assert_eq!(trace.marker, dir.join("luma-575-fullscreen"));
    trace.record(format_args!("first swap"));
    trace.record(format_args!("{}", "x".repeat(LIMIT as usize)));
    let text = std::fs::read_to_string(dir.join("luma-575.log")).unwrap();
    assert!(text.ends_with("first swap\n"));
    std::fs::remove_dir_all(dir).unwrap();
}
