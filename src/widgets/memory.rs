//! Private per-slot state, never part of preferences or a widget export.
use crate::storage;
use luma_widget_runtime::valid_state;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};

const FILE_BYTES: usize = 5 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record<T> {
    revision: String,
    state: T,
}

fn file(path: &Path, id: u32) -> PathBuf {
    path.with_extension(format!("widget-{id}.json"))
}

fn real_parent(path: &Path) -> bool {
    path.parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .is_none_or(|dir| fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()))
}

pub(super) fn read_private(path: &Path, limit: usize, owner: Option<u32>) -> Option<Vec<u8>> {
    if !real_parent(path) {
        return None;
    }
    let expected = fs::symlink_metadata(path).ok()?;
    if !expected.is_file() || expected.len() > limit as u64 {
        return None;
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(all(feature = "webos", unix))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let actual = file.metadata().ok()?;
        if (expected.dev(), expected.ino()) != (actual.dev(), actual.ino())
            || owner.is_some_and(|uid| uid != actual.uid() || actual.mode() & 0o077 != 0)
        {
            return None;
        }
    }
    let mut bytes = Vec::new();
    #[cfg(not(unix))]
    if owner.is_some() {
        return None;
    }
    file.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

pub(super) fn load(path: &Path, id: u32, revision: &str) -> Value {
    read_private(&file(path, id), FILE_BYTES, None)
        .and_then(|bytes| serde_json::from_slice::<Record<Value>>(&bytes).ok())
        .filter(|record| record.revision == revision && valid_state(&record.state))
        .map_or_else(|| json!({}), |record| record.state)
}

// Only the scheduler can authorize a job, never a (possibly delayed) worker.
// A hidden/re-enabled widget can get a new job without changing its revision.
struct Active {
    revision: String,
    generation: u64,
}

static ACTIVE: Mutex<BTreeMap<PathBuf, Active>> = Mutex::new(BTreeMap::new());

pub(super) fn activate(path: &Path, id: u32, revision: &str) -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let generation = NEXT.fetch_add(1, Ordering::Relaxed);
    let job = Active {
        revision: revision.to_owned(),
        generation,
    };
    ACTIVE.lock().unwrap().insert(file(path, id), job);
    generation
}

pub(super) fn deactivate(path: &Path, id: u32) {
    ACTIVE.lock().unwrap().remove(&file(path, id));
}

pub(super) fn save(path: &Path, id: u32, revision: &str, state: &Value, generation: u64) {
    let target = file(path, id);
    if !valid_state(state) || !real_parent(&target) {
        return;
    }
    let Ok(bytes) = serde_json::to_vec(&Record {
        revision: revision.to_owned(),
        state,
    }) else {
        return;
    };
    if bytes.len() > FILE_BYTES {
        return;
    }

    // Serialize workers using the same staging name, but never make SDL wait
    // for write_atomic's fsync. Only the final revision check + rename must
    // be indivisible with respect to clear and activation of a replacement.
    static WRITER: Mutex<()> = Mutex::new(());
    let _writer = WRITER.lock().unwrap();
    let current = |job: &Active| job.generation == generation && job.revision == revision;
    if !ACTIVE.lock().unwrap().get(&target).is_some_and(current) {
        return;
    }
    let staged = target.with_extension("pending");
    if storage::write_atomic(&staged, &bytes).is_ok() {
        let active = ACTIVE.lock().unwrap();
        if !active.get(&target).is_some_and(current) || fs::rename(&staged, &target).is_err() {
            let _ = fs::remove_file(staged);
        }
    }
}

pub(super) fn clear(path: &Path, id: u32) {
    let target = file(path, id);
    let mut active = ACTIVE.lock().unwrap();
    active.remove(&target);
    if real_parent(&target) {
        let _ = fs::remove_file(&target);
        let _ = fs::remove_file(target.with_extension("pending"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "luma-widget-state-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            Self(root.join("preferences.json"))
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            clear(&self.0, 0);
            clear(&self.0, 1);
            fs::remove_dir_all(self.0.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn private_files_are_isolated_by_slot_revision_and_preferences() {
        let a = Fixture::new();
        let b = Fixture::new();
        let path = &a.0;
        fs::write(path, "preferences").unwrap();
        assert_eq!(load(path, 0, "original"), json!({}));
        let state = json!({"samples":[1, false, "🍋"]});
        let generation = activate(path, 0, "original");
        save(path, 0, "original", &state, generation);
        assert_eq!(load(path, 0, "original"), state);
        assert_eq!(load(path, 0, "replaced"), json!({}));
        assert_eq!(load(path, 1, "original"), json!({}));
        assert_eq!(load(&b.0, 0, "original"), json!({}));
        assert_eq!(fs::read_to_string(path).unwrap(), "preferences");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(file(path, 0)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        save(path, 0, "original", &json!({"invalid": [null]}), generation);
        assert_eq!(load(path, 0, "original"), state);
        save(path, 0, "original", &json!({}), generation);
        assert_eq!(load(path, 0, "original"), json!({}));
    }

    #[test]
    fn late_workers_cannot_restore_cleared_state_or_overwrite_a_reused_slot() {
        let fixture = Fixture::new();
        let path = &fixture.0;
        let old = json!({"old": true});
        let new = json!({"new": true});
        let first = activate(path, 0, "original");
        save(path, 0, "original", &old, first);
        clear(path, 0);
        assert_eq!(load(path, 0, "original"), json!({}));
        save(path, 0, "original", &old, first);
        assert!(!file(path, 0).exists());
        let next = activate(path, 0, "replaced");
        save(path, 0, "replaced", &new, next);
        assert_eq!(load(path, 0, "original"), json!({}));
        save(path, 0, "original", &old, first);
        save(path, 0, "original", &old, next);
        assert_eq!(load(path, 0, "replaced"), new);
        assert!(!file(path, 0).with_extension("pending").exists());
    }

    #[test]
    fn deactivation_keeps_state_but_revokes_writers_even_after_reactivation() {
        let fixture = Fixture::new();
        let path = &fixture.0;
        let first = activate(path, 0, "original");
        save(path, 0, "original", &json!({"n": 1}), first);
        deactivate(path, 0);
        save(path, 0, "original", &json!({"n": 2}), first);
        assert_eq!(load(path, 0, "original"), json!({"n": 1}));
        let next = activate(path, 0, "original");
        save(path, 0, "original", &json!({"n": 3}), next);
        save(path, 0, "original", &json!({"n": 4}), first);
        assert_eq!(load(path, 0, "original"), json!({"n": 3}));
    }

    #[test]
    fn rejects_corruption_invalid_state_and_oversized_even_if_valid_json() {
        let fixture = Fixture::new();
        let path = &fixture.0;
        let target = file(path, 0);
        for bytes in [
            "{broken".to_owned(),
            json!({"state":{"x":1}}).to_string(),
            json!({"revision":"original", "state":{"x":[[1]]}}).to_string(),
            json!({"revision":"original", "state":{"x":vec![1; 33]}}).to_string(),
        ] {
            fs::write(&target, bytes).unwrap();
            assert_eq!(load(path, 0, "original"), json!({}));
        }
        let mut bytes = br#"{"revision":"original","state":{"x":1}}"#.to_vec();
        bytes.resize(FILE_BYTES, b' ');
        fs::write(&target, &bytes).unwrap();
        assert_eq!(load(path, 0, "original"), json!({"x":1}));
        bytes.push(b' ');
        fs::write(&target, &bytes).unwrap();
        assert_eq!(load(path, 0, "original"), json!({}));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_cannot_import_or_modify_other_files() {
        use std::os::unix::fs::symlink;
        let fixture = Fixture::new();
        let path = &fixture.0;
        let target = file(path, 0);
        let other = file(path, 1);
        let contents = r#"{"revision":"original","state":{"other":true}}"#;
        fs::write(&other, contents).unwrap();
        symlink(&other, &target).unwrap();
        assert_eq!(load(path, 0, "original"), json!({}));
        let generation = activate(path, 0, "original");
        save(path, 0, "original", &json!({"local":true}), generation);
        assert_eq!(load(path, 0, "original"), json!({"local":true}));
        clear(path, 0);
        assert_eq!(fs::read_to_string(&other).unwrap(), contents);
    }
}
