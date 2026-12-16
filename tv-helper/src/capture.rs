//! One bounded display capture. No caller-supplied path, service, size or capture method.
use crate::{
    Result, accepted,
    system::{self, System},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub const MAX_JPEG: usize = 512 * 1024;
pub const WIDTH: u32 = 1024;
pub const HEIGHT: u32 = 576;

struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("display.jpg"));
        let _ = fs::remove_dir(&self.0);
    }
}

fn temporary(system: &impl System) -> Result<Temporary> {
    let mut random = [0; 16];
    fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut random))
        .map_err(|e| e.to_string())?;
    let name = random
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let directory = system
        .path(Path::new("/tmp"))
        .join(format!("luma-capture-{name}"));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&directory).map_err(|e| e.to_string())?;
    Ok(Temporary(directory))
}

pub fn display(system: &impl System) -> Result<Value> {
    system::root(system)?;
    let temporary = temporary(system)?;
    let path = temporary.0.join("display.jpg");
    let reply = accepted(system::luna(
        system,
        "com.webos.service.capture",
        "executeOneShot",
        &json!({
            "path": path, "method": "DISPLAY", "format": "JPG",
            "width": WIDTH, "height": HEIGHT,
        }),
    )?)?;
    if reply["capturedWidth"] != WIDTH || reply["capturedHeight"] != HEIGHT {
        return Err("Unexpected display capture dimensions".into());
    }
    // The path is inside our newly created private directory, not supplied by the browser.
    let file = fs::File::open(&path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_JPEG as u64 {
        return Err("Display capture exceeds its size limit".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_JPEG as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_JPEG || !bytes.starts_with(&[0xff, 0xd8]) {
        return Err("Invalid display capture JPEG".into());
    }
    let alphabet = b"0123456789abcdef";
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push(alphabet[(byte >> 4) as usize] as char);
        hex.push(alphabet[(byte & 15) as usize] as char);
    }
    Ok(json!({"returnValue": true, "jpeg": hex}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::{Output, Tv};
    use std::{cell::RefCell, time::Duration};

    struct Fixture {
        directory: Temporary,
        reply: Value,
        bytes: Vec<u8>,
        uid: u32,
        failure: bool,
        payloads: RefCell<Vec<Value>>,
    }
    impl Fixture {
        fn new() -> Self {
            Self {
                directory: temporary(&Tv).unwrap(),
                reply: json!({"returnValue": true, "capturedWidth": WIDTH, "capturedHeight": HEIGHT}),
                bytes: vec![0xff, 0xd8, 0xff, 0xd9],
                uid: 0,
                failure: false,
                payloads: RefCell::new(Vec::new()),
            }
        }
        fn clean(&self) {
            assert_eq!(fs::read_dir(&self.directory.0).unwrap().count(), 0);
        }
    }
    impl System for Fixture {
        fn path(&self, path: &Path) -> PathBuf {
            assert_eq!(path, Path::new("/tmp"));
            self.directory.0.clone()
        }
        fn run(
            &self,
            program: &str,
            args: &[String],
            timeout: Duration,
            limit: usize,
        ) -> Result<Output> {
            assert_eq!(program, "/usr/bin/luna-send");
            assert_eq!(args[4], "luna://com.webos.service.capture/executeOneShot");
            assert!(timeout <= Duration::from_secs(8));
            assert!(limit <= 2 * 1024 * 1024);
            let payload: Value = serde_json::from_str(&args[5]).unwrap();
            assert_eq!(payload["method"], "DISPLAY");
            assert_eq!(payload["format"], "JPG");
            assert_eq!(payload["width"], WIDTH);
            assert_eq!(payload["height"], HEIGHT);
            let path = PathBuf::from(payload["path"].as_str().unwrap());
            assert_eq!(path.parent().unwrap().parent().unwrap(), self.directory.0);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(
                    fs::metadata(path.parent().unwrap())
                        .unwrap()
                        .permissions()
                        .mode()
                        & 0o777,
                    0o700
                );
            }
            fs::write(path, &self.bytes).unwrap();
            self.payloads.borrow_mut().push(payload);
            if self.failure {
                return Err("capture timeout".into());
            }
            Ok(Output {
                stdout: self.reply.to_string().into_bytes(),
                stderr: vec![],
                success: true,
            })
        }
        fn uid(&self) -> u32 {
            self.uid
        }
        fn terminate(&self, _: u32) -> Result<()> {
            panic!("capture never signals processes")
        }
    }

    #[test]
    fn capture_is_fixed_bounded_private_and_removed_after_reading() {
        let system = Fixture::new();
        assert_eq!(display(&system).unwrap()["jpeg"], "ffd8ffd9");
        system.clean();
        assert_eq!(display(&system).unwrap()["jpeg"], "ffd8ffd9");
        let payloads = system.payloads.borrow();
        assert_ne!(payloads[0]["path"], payloads[1]["path"]);
        system.clean();
    }

    #[test]
    fn capture_failures_never_leave_files_or_return_pixels() {
        for scenario in 0..5 {
            let mut system = Fixture::new();
            match scenario {
                0 => system.failure = true,
                1 => system.reply = json!({"returnValue": false, "errorText": "not supported"}),
                2 => system.reply["capturedWidth"] = json!(1920),
                3 => system.bytes = vec![0; MAX_JPEG + 1],
                4 => system.bytes = b"not a jpeg".to_vec(),
                _ => unreachable!(),
            }
            assert!(display(&system).is_err());
            system.clean();
        }
    }

    #[test]
    fn capture_requires_root_before_creating_files_or_calling_services() {
        let mut system = Fixture::new();
        system.uid = 1000;
        assert!(display(&system).unwrap_err().contains("root"));
        assert!(system.payloads.borrow().is_empty());
        system.clean();
    }
}
