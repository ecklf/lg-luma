//! Read only luma-launcher/widgets/<name>/default.lua in installed packages.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Script {
    pub app: String,
    pub widget: String,
    pub code: String,
}

pub fn valid_widget_name(name: &str) -> bool {
    name.len() <= 64 && crate::valid_app_id(name)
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
            let Some(launcher) = directory(&pinned(&app).join("luma-launcher")) else {
                continue;
            };
            let Some(dir) = directory(&pinned(&launcher).join("widgets")) else {
                continue;
            };
            let Ok(entries) = read_dir(pinned(&dir)) else {
                continue;
            };
            let mut names: Vec<_> = entries
                .take(128)
                .flatten()
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .filter_map(|entry| entry.file_name().into_string().ok())
                .filter(|name| valid_widget_name(name))
                .collect();
            names.sort();
            let start = scripts.len();
            for widget in names {
                let Some(folder) = directory(&pinned(&dir).join(&widget)) else {
                    continue;
                };
                let Some(code) = text(&folder, "default.lua", remaining.min(32768)) else {
                    continue;
                };
                remaining -= code.len() as u64;
                scripts.push(Script {
                    app: id.clone(),
                    widget,
                    code,
                });
                if scripts.len() == 64 || remaining == 0 {
                    return scripts;
                }
                if scripts.len() - start == 8 {
                    break;
                }
            }
        }
        scripts
    }

    #[test]
    fn only_default_lua_in_direct_widget_subdirectories_of_matching_packages() {
        use std::{fs, os::unix::fs::symlink};
        let root = std::env::temp_dir().join(format!("luma-scan-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let app = root.join("org.app");
        let launcher = app.join("luma-launcher");
        let dir = launcher.join("widgets");
        for name in [
            "a",
            "b",
            "huge",
            "invalid",
            "linked",
            "nested/deeper",
            "a/assets",
        ] {
            fs::create_dir_all(dir.join(name)).unwrap();
        }
        let ids = ["../org.app".into(), "org.app".into()];
        let run = || scan(&[root.to_str().unwrap()], &ids);
        fs::write(dir.join("a/default.lua"), "not even valid Lua").unwrap();
        fs::write(dir.join("b/default.lua"), "return {}").unwrap();
        for file in [
            "default.lua",
            "clock.lua",
            "a/helper.lua",
            "a/assets/default.lua",
            "nested/deeper/default.lua",
        ] {
            fs::write(dir.join(file), "ignored").unwrap();
        }
        fs::write(dir.join("huge/default.lua"), vec![b'a'; 32769]).unwrap();
        fs::write(dir.join("invalid/default.lua"), [255]).unwrap();
        symlink("../a/default.lua", dir.join("linked/default.lua")).unwrap();
        symlink("a", dir.join("alias")).unwrap();
        fs::write(app.join("appinfo.json"), r#"{"id":"other"}"#).unwrap();
        assert!(run().is_empty());
        fs::write(app.join("appinfo.json"), r#"{"id":"org.app"}"#).unwrap();
        let entries = run();
        assert_eq!(
            entries
                .iter()
                .map(|s| s.widget.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
        fs::rename(&dir, launcher.join("other")).unwrap();
        symlink("other", &dir).unwrap();
        assert!(run().is_empty());
        fs::remove_file(&dir).unwrap();
        fs::rename(launcher.join("other"), &dir).unwrap();
        fs::rename(&launcher, app.join("other")).unwrap();
        symlink("other", &launcher).unwrap();
        assert!(run().is_empty());
        fs::remove_dir_all(root).unwrap();
    }
}
