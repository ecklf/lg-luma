//! One switcher session's TV capabilities. All Luna calls here are blocking, worker-only.
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum Control {
    Brightness,
    Picture,
    Sound,
    Sleep,
}

impl Control {
    fn setting(self) -> (&'static str, &'static str) {
        match self {
            // LG's separate `brightness` key adjusts black level.
            Self::Brightness => ("picture", "backlight"),
            Self::Picture => ("picture", "pictureMode"),
            Self::Sound => ("sound", "soundMode"),
            Self::Sleep => ("time", "sleepTimer"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub signal: Vec<String>,
    settings: Vec<Setting>,
}

#[derive(Clone, Debug)]
struct Setting {
    control: Control,
    choices: Vec<String>,
    selected: usize,
    numeric: bool,
}

#[derive(Clone, Debug)]
pub enum Command {
    ScreenOff,
    Settings,
    Write(ValidatedWrite),
}

/// Only Snapshot::set can construct a write, never a caller-provided key or payload.
#[derive(Clone, Debug)]
pub struct ValidatedWrite {
    control: Control,
    value: Value,
}

fn invoke(uri: &'static str, payload: &Value) -> Result<Value, String> {
    super::command_reply(&super::hbchannel_exec_luna(uri, payload)?)
}

impl Command {
    fn request(self) -> (&'static str, Value) {
        match self {
            Self::ScreenOff => (
                "luna://com.webos.service.tvpower/power/turnOffScreen",
                json!({}),
            ),
            Self::Settings => (
                "luna://com.webos.applicationManager/launch",
                json!({"id":"com.palm.app.settings"}),
            ),
            Self::Write(write) => {
                let (category, key) = write.control.setting();
                (
                    "luna://com.webos.settingsservice/setSystemSettings",
                    json!({"category":category, "settings":{(key):write.value}}),
                )
            }
        }
    }

    pub fn execute(self) -> Result<(), String> {
        let (uri, payload) = self.request();
        // A timeout may mean the TV already applied the change. Never retry it.
        invoke(uri, &payload).map(drop)
    }
}

impl Snapshot {
    pub fn read() -> Self {
        // Don't compound a service timeout across the remaining reads.
        let start = Instant::now();
        Self::load(|uri, payload| {
            if start.elapsed() >= Duration::from_secs(4) {
                return None;
            }
            invoke(uri, payload).ok()
        })
    }

    fn load(mut read: impl FnMut(&'static str, &Value) -> Option<Value>) -> Self {
        use Control::*;
        // A missing key can fail an entire multi-key Luna reply. Ask independently
        // so e.g. a panel without backlight can still offer picture modes.
        let settings = [Brightness, Picture, Sound, Sleep]
            .into_iter()
            .filter_map(|control| {
                let (category, key) = control.setting();
                let query = json!({"category":category,"keys":[key]});
                let current = read("luna://com.webos.settingsservice/getSystemSettings", &query)?;
                let current = current["settings"].get(key)?;
                let descriptions = read(
                    "luna://com.webos.settingsservice/getSystemSettingDesc",
                    &query,
                )?;
                let [desc] = descriptions["results"].as_array()?.as_slice() else {
                    return None;
                };
                if desc["key"] != key
                    || desc.get("category").is_some_and(|v| v != category)
                    || desc.get("ui").is_some_and(|ui| !enabled(ui))
                {
                    return None;
                }
                Setting::parse(control, current, &desc["values"])
            })
            .collect();
        let signal = read("luna://com.webos.service.videooutput/getStatus", &json!({}))
            .map(|reply| badges(&reply))
            .unwrap_or_default();
        Self { settings, signal }
    }

    /// Explicit desktop fixture only. Failed reads never substitute these values.
    pub fn demo() -> Self {
        use Control::*;
        let settings = [
            (Brightness, json!(80), json!({"range":{"min":0,"max":100}})),
            (
                Picture,
                json!("cinema"),
                json!({"array":["vivid","normal","eco","cinema","sports","game","filmMaker","expert1","expert2"]}),
            ),
            (
                Sound,
                json!("standard"),
                json!({"array":["aiSoundPlus","standard","movie","news","sports","music","game"]}),
            ),
            (
                Sleep,
                json!("off"),
                json!({"array":["off","10","20","30","60","90","120","180","240"]}),
            ),
        ]
        .into_iter()
        .filter_map(|(control, current, values)| Setting::parse(control, &current, &values))
        .collect();
        Self {
            settings,
            signal: vec!["4K".into(), "60 Hz".into(), "HDR10".into()],
        }
    }

    pub fn empty(&self) -> bool {
        self.settings.is_empty()
    }

    pub fn value(&self, control: Control) -> Option<&str> {
        let setting = self.settings.iter().find(|s| s.control == control)?;
        Some(&setting.choices[setting.selected])
    }

    pub fn choices(&self, control: Control) -> &[String] {
        self.settings
            .iter()
            .find(|s| s.control == control)
            .map_or(&[], |s| s.choices.as_slice())
    }

    pub fn set(&mut self, control: Control, value: &str) -> Option<Command> {
        let setting = self.settings.iter_mut().find(|s| s.control == control)?;
        let selected = setting.choices.iter().position(|s| s == value)?;
        let value = if setting.numeric {
            json!(value.parse::<u16>().ok()?)
        } else {
            json!(value)
        };
        setting.selected = selected;
        Some(Command::Write(ValidatedWrite { control, value }))
    }
}

// Flags are optional on the firmware's plain choices. Reject malformed flags
// as well as options explicitly hidden or disabled for the current input.
fn enabled(item: &Value) -> bool {
    item.is_object()
        && ["visible", "active"]
            .iter()
            .all(|key| item.get(key).is_none_or(|v| v == true))
}

fn backlight(range: &Value) -> Option<Vec<String>> {
    let min = range["min"].as_u64()?;
    let max = range["max"].as_u64()?;
    let step = range
        .get("interval")
        .or_else(|| range.get("step"))
        .map_or(Some(1), Value::as_u64)?;
    if min > max || max > 100 || !(1..=100).contains(&step) {
        return None;
    }
    Some(
        (min..=max)
            .step_by(step as usize)
            .map(|n| n.to_string())
            .collect(),
    )
}

fn option(control: Control, item: &Value, numeric: bool) -> Option<String> {
    let value = if item.is_object() {
        if !enabled(item) {
            return None;
        }
        &item["value"]
    } else {
        item
    };
    if control == Control::Sleep {
        // The usual timer is "off" or a string containing minutes, not seconds.
        if !numeric && value == "off" {
            return Some("off".into());
        }
        let minutes = match value.as_str() {
            Some(s) => s.parse::<u64>().ok().filter(|n| s == n.to_string())?,
            None => value.as_u64()?,
        };
        return (minutes <= 1440).then(|| minutes.to_string());
    }
    let s = value.as_str()?;
    (!s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
    .then(|| s.to_owned())
}

impl Setting {
    fn parse(control: Control, current: &Value, values: &Value) -> Option<Self> {
        let numeric = current.is_u64() && matches!(control, Control::Brightness | Control::Sleep);
        let current = if numeric {
            current.to_string()
        } else {
            current.as_str().filter(|s| s.len() <= 64)?.to_owned()
        };
        let choices = if control == Control::Brightness {
            backlight(&values["range"])?
        } else {
            let options = values
                .get("arrayExt")
                .or_else(|| values.get("array"))?
                .as_array()?;
            if options.len() > 64 {
                return None;
            }
            let mut choices = Vec::new();
            for choice in options
                .iter()
                .filter_map(|item| option(control, item, numeric))
            {
                if !choices.contains(&choice) {
                    choices.push(choice);
                }
            }
            choices
        };
        let selected = choices.iter().position(|s| s == &current)?;
        Some(Self {
            control,
            choices,
            selected,
            numeric,
        })
    }
}

fn badges(reply: &Value) -> Vec<String> {
    let mut result = Vec::new();
    let Some(video) = reply["video"].as_array().and_then(|videos| {
        videos
            .iter()
            .take(16)
            .find(|v| v["sink"] == "MAIN" && v["connected"] == true)
    }) else {
        return result;
    };
    if let (Some(1..=8192), Some(height @ 1..=4320)) =
        (video["width"].as_u64(), video["height"].as_u64())
    {
        result.push(match height {
            2160 => "4K".into(),
            4320 => "8K".into(),
            _ => {
                let interlaced = video["scanType"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("interlaced"));
                format!("{height}{}", if interlaced { 'i' } else { 'p' })
            }
        });
    }
    if let Some(rate) = video["frameRate"]
        .as_f64()
        .filter(|r| (1.0..=500.0).contains(r))
    {
        result.push(format!("{} Hz", rate.round()));
    }
    let info = &video["videoInfo"];
    if let Some(hdr) = info["hdrType"].as_str().filter(|s| s.len() <= 32) {
        let label = match hdr.to_ascii_lowercase().as_str() {
            "none" | "sdr" => "SDR",
            "hdr" | "technicolorhdr" => "HDR",
            "hdr10" => "HDR10",
            "hdr10+" | "hdr10p" | "hdr10plus" | "hdr10_plus" => "HDR10+",
            "hlg" => "HLG",
            "dolby" | "dolbyhdr" | "dolbyvision" | "dolby_vision" => "Dolby Vision",
            _ => "",
        };
        if !label.is_empty() {
            result.push(label.into());
        }
    }
    if info["allmEnabled"] == true || info["allmEnabled"] == 1 {
        result.push("ALLM".into());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{Control::*, *};

    fn fixture(control: Control, value: Value, ui: Value, values: Value) -> Snapshot {
        let (category, key) = control.setting();
        Snapshot::load(|uri, query| {
            if query != &json!({"category":category,"keys":[key]}) {
                return None;
            }
            Some(match uri {
                "luna://com.webos.settingsservice/getSystemSettings" => {
                    json!({"settings":{(key):value}})
                }
                "luna://com.webos.settingsservice/getSystemSettingDesc" => {
                    json!({"results":[{"key":key,"ui":ui,"values":values}]})
                }
                _ => panic!("unexpected request: {uri}"),
            })
        })
    }

    #[test]
    fn only_reported_steps_are_writable_and_preserve_the_backlight_type() {
        for (current, expected) in [(json!(22), json!(24)), (json!("22"), json!("24"))] {
            let mut s = fixture(
                Brightness,
                current,
                json!({}),
                json!({"range":{"min":20,"max":24,"interval":2}}),
            );
            assert_eq!(s.choices(Brightness), ["20", "22", "24"]);
            for invalid in ["19", "23", "25", "024", "24.0"] {
                assert!(s.set(Brightness, invalid).is_none());
                assert_eq!(s.value(Brightness), Some("22"));
            }
            assert_eq!(
                s.set(Brightness, "24").unwrap().request(),
                (
                    "luna://com.webos.settingsservice/setSystemSettings",
                    json!({"category":"picture","settings":{"backlight":expected}})
                )
            );
            assert_eq!(s.value(Brightness), Some("24"));
        }
        for range in [
            json!({}),
            json!({"min":0,"max":101}),
            json!({"min":10,"max":0}),
            json!({"min":0,"max":10,"step":0}),
            json!({"min":6,"max":10}),
        ] {
            let s = fixture(Brightness, json!(5), json!({}), json!({"range":range}));
            assert_eq!(s.value(Brightness), None);
        }
    }

    #[test]
    fn unavailable_keys_and_choices_cannot_authorize_writes() {
        let values = json!({"array":["hidden"], "arrayExt":[
            {"value":"normal"}, {"value":"hidden","visible":false}, {"value":"cinema","active":false},
            {"value":"bad","active":"false"}, null, 4, "invalid;mode", "normal", "hdrGame"
        ]});
        let mut s = fixture(
            Picture,
            json!("normal"),
            json!({"visible":true,"active":true}),
            values.clone(),
        );
        assert_eq!(s.choices(Picture), ["normal", "hdrGame"]);
        assert!(s.choices(Brightness).is_empty());
        assert!(s.set(Sound, "normal").is_none());
        assert!(s.signal.is_empty());
        for mode in ["hidden", "cinema", "invalid;mode", "game"] {
            assert!(s.set(Picture, mode).is_none());
        }
        for ui in [
            json!({"visible":false}),
            json!({"active":false}),
            json!({"active":1}),
        ] {
            let mut hidden = fixture(Picture, json!("normal"), ui, values.clone());
            assert!(hidden.set(Picture, "hdrGame").is_none());
        }
        assert_eq!(
            fixture(Picture, json!("hidden"), json!({}), values).value(Picture),
            None
        );
    }

    #[test]
    fn timer_uses_firmware_options_not_demo_presets() {
        let mut timer = fixture(
            Sleep,
            json!("off"),
            json!({}),
            json!({"array":["off", "45", "45 min", "-1", "99999", null]}),
        );
        assert_eq!(timer.choices(Sleep), ["off", "45"]);
        assert!(timer.set(Sleep, "30").is_none());
        let (_, payload) = timer.set(Sleep, "45").unwrap().request();
        assert_eq!(payload["settings"]["sleepTimer"], "45");

        let mut numeric = fixture(Sleep, json!(0), json!({}), json!({"array":[0, 20]}));
        let (_, payload) = numeric.set(Sleep, "20").unwrap().request();
        assert_eq!(payload["settings"]["sleepTimer"], 20);
    }

    #[test]
    fn fixed_actions_and_single_key_writes_only() {
        let mut s = Snapshot::demo();
        assert_eq!(s.choices(Brightness).len(), 101);
        assert_eq!(s.value(Sleep), Some("off"));
        assert!(s.set(Sleep, "45").is_none());
        for (control, value, payload) in [
            (
                Sleep,
                "30",
                json!({"category":"time","settings":{"sleepTimer":"30"}}),
            ),
            (
                Sleep,
                "off",
                json!({"category":"time","settings":{"sleepTimer":"off"}}),
            ),
            (
                Picture,
                "filmMaker",
                json!({"category":"picture","settings":{"pictureMode":"filmMaker"}}),
            ),
            (
                Sound,
                "music",
                json!({"category":"sound","settings":{"soundMode":"music"}}),
            ),
        ] {
            assert_eq!(
                s.set(control, value).unwrap().request(),
                (
                    "luna://com.webos.settingsservice/setSystemSettings",
                    payload
                )
            );
        }
        assert_eq!(
            Command::ScreenOff.request(),
            (
                "luna://com.webos.service.tvpower/power/turnOffScreen",
                json!({})
            )
        );
        assert_eq!(
            Command::Settings.request(),
            (
                "luna://com.webos.applicationManager/launch",
                json!({"id":"com.palm.app.settings"})
            )
        );
    }

    #[test]
    fn badges_are_bounded_and_only_describe_the_connected_main_video() {
        let reply = json!({"video":[
            {"sink":"SUB","connected":true,"frameRate":24},
            {"sink":"MAIN","connected":false,"frameRate":30},
            {"sink":"MAIN","connected":true,"width":3840,"height":2160,"frameRate":119.88,
             "videoInfo":{"hdrType":"HDR10+","allmEnabled":1}}
        ]});
        assert_eq!(badges(&reply), ["4K", "120 Hz", "HDR10+", "ALLM"]);
        assert!(
            badges(
                &json!({"video":[{"sink":"MAIN","connected":true,"frameRate":999999,
            "videoInfo":{"hdrType":"unknown", "allmEnabled":"false"}}]})
            )
            .is_empty()
        );
    }
}
