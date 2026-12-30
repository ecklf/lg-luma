//! Read only the public luma/*.lua entry points of installed packages.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Script {
    pub app: String,
    pub file: String,
    pub code: String,
}

pub fn filename(name: &str) -> bool {
    name.len() <= 64 && name.strip_suffix(".lua").is_some_and(crate::valid_app_id)
}

pub fn scan(ids: &[String]) -> Vec<Script> {
    #[cfg(target_os = "linux")]
    return linux::scan(&crate::ROOTS, ids);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = ids;
        Vec::new()
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::{
        fs::{File, OpenOptions, read_dir},
        io::Read,
        os::{
            fd::AsRawFd,
            unix::fs::{MetadataExt, OpenOptionsExt},
        },
        path::{Path, PathBuf},
    };

    // Keep each directory pinned while opening its children. Package names and
    // filenames are single components, never paths provided by a client.
    fn pinned(dir: &File) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()))
    }

    fn directory(path: &Path) -> Option<File> {
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(path)
            .ok()
    }

    fn text(parent: &File, name: &str, limit: u64) -> Option<String> {
        let file = OpenOptions::new()
            .read(true)
            // Pin first without opening a device or FIFO for reading.
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(pinned(parent).join(name))
            .ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.nlink() != 1 || meta.len() > limit {
            return None;
        }
        let mut data = String::new();
        File::open(pinned(&file))
            .ok()?
            .take(limit + 1)
            .read_to_string(&mut data)
            .ok()?;
        (data.len() as u64 <= limit && !data.trim().is_empty()).then_some(data)
    }

    fn package(root: &str, id: &str) -> Option<File> {
        let app = directory(&Path::new(root).join(id))?;
        let manifest: serde_json::Value =
            serde_json::from_str(&text(&app, "appinfo.json", 65536)?).ok()?;
        (manifest["id"] == id).then_some(app)
    }

    pub(super) fn scan(roots: &[&str], ids: &[String]) -> Vec<Script> {
        let mut scripts = Vec::new();
        let mut remaining = 256 * 1024;
        for id in ids.iter().take(512).filter(|id| crate::valid_app_id(id)) {
            let Some(app) = roots.iter().find_map(|root| package(root, id)) else {
                continue;
            };
            let Some(dir) = directory(&pinned(&app).join("luma")) else {
                continue;
            };
            let Ok(entries) = read_dir(pinned(&dir)) else {
                continue;
            };
            let mut names: Vec<_> = entries
                .take(128)
                .flatten()
                .filter_map(|entry| entry.file_name().into_string().ok())
                .filter(|name| filename(name))
                .collect();
            names.sort();
            for file in names.into_iter().take(8) {
                let Some(code) = text(&dir, &file, remaining.min(32768)) else {
                    continue;
                };
                remaining -= code.len() as u64;
                scripts.push(Script {
                    app: id.clone(),
                    file,
                    code,
                });
                if scripts.len() == 64 || remaining == 0 {
                    return scripts;
                }
            }
        }
        scripts
    }

    #[test]
    fn only_direct_regular_scripts_from_matching_packages() {
        use std::{fs, os::unix::fs::symlink};
        let root = std::env::temp_dir().join(format!("luma-scan-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let app = root.join("org.app");
        let dir = app.join("luma");
        fs::create_dir_all(dir.join("nested")).unwrap();
        let ids = ["../org.app".into(), "org.app".into()];
        let run = || scan(&[root.to_str().unwrap()], &ids);
        fs::write(dir.join("a.lua"), "not even valid Lua").unwrap();
        fs::write(dir.join("b.lua"), "return {}").unwrap();
        fs::write(dir.join("nested/c.lua"), "hidden").unwrap();
        fs::write(dir.join("huge.lua"), vec![b'a'; 32769]).unwrap();
        fs::write(dir.join("invalid.lua"), [255]).unwrap();
        symlink("a.lua", dir.join("link.lua")).unwrap();
        fs::write(app.join("appinfo.json"), r#"{"id":"other"}"#).unwrap();
        assert!(run().is_empty());
        fs::write(app.join("appinfo.json"), r#"{"id":"org.app"}"#).unwrap();
        let entries = run();
        assert_eq!(
            entries.iter().map(|s| s.file.as_str()).collect::<Vec<_>>(),
            ["a.lua", "b.lua"]
        );
        fs::rename(&dir, app.join("other")).unwrap();
        symlink("other", &dir).unwrap();
        assert!(run().is_empty());
        fs::remove_dir_all(root).unwrap();
    }
}
