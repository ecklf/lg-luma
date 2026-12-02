//! Keyboard presence only: no input-device reads or grabs. Poll procfs off SDL.
use std::{
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

pub fn has_keyboard(devices: &str) -> bool {
    devices.split("\n\n").any(|device| {
        let bluetooth = device.lines().any(|line| line.starts_with("I: Bus=0005 "));
        let usb = device.lines().any(|line| line.starts_with("I: Bus=0003 "))
            && device.lines().any(|line| line.starts_with("P: Phys=usb-"));
        if !bluetooth && !usb {
            return false;
        }
        let Some(keys) = device.lines().find_map(|line| line.strip_prefix("B: KEY=")) else {
            return false;
        };
        let width = if keys.split_whitespace().any(|word| word.len() > 8) {
            64
        } else {
            32
        };
        let words: Vec<_> = keys
            .split_whitespace()
            .rev()
            .map(|word| u64::from_str_radix(word, 16).unwrap_or(0))
            .collect();
        // Linux KEY_A/E/Z, Space and Enter distinguish full keyboards from the
        // remote, mice and consumer/media-control interfaces on composite HIDs.
        [30, 18, 44, 57, 28].into_iter().all(|key| {
            words
                .get(key / width)
                .is_some_and(|word| word & (1u64 << (key % width)) != 0)
        })
    })
}

pub struct Devices {
    receiver: Receiver<bool>,
    stop: Sender<()>,
}

impl Devices {
    pub fn new(webos: bool) -> Self {
        let (sender, receiver) = mpsc::channel();
        let (stop, shutdown) = mpsc::channel();
        if webos {
            let _ = std::thread::Builder::new()
                .name("luma-keyboards".into())
                .spawn(move || {
                    let mut previous = None;
                    loop {
                        let connected = std::fs::read_to_string("/proc/bus/input/devices")
                            .is_ok_and(|text| has_keyboard(&text));
                        if previous != Some(connected) {
                            if sender.send(connected).is_err() {
                                break;
                            }
                            previous = Some(connected);
                        }
                        if !matches!(
                            shutdown.recv_timeout(Duration::from_secs(2)),
                            Err(mpsc::RecvTimeoutError::Timeout)
                        ) {
                            break;
                        }
                    }
                });
        }
        Self { receiver, stop }
    }

    pub fn latest(&self) -> Option<bool> {
        self.receiver.try_iter().last()
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}
