//! One switcher session's TV capabilities. All Luna calls here are blocking, worker-only.
use serde_json::{Value, json};
mod control;
mod read;
pub use control::Control;
use control::Target;

const QUICK: &[Control] = &[
    Control::Brightness,
    Control::Picture,
    Control::Sound,
    Control::Sleep,
];

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub signal: Vec<String>,
    settings: Vec<Setting>,
}

#[derive(Clone, Debug)]
struct Setting {
    control: Control,
    // Game Optimizer can expose a different category and key for this row.
    target: Target,
    choices: Vec<String>,
    selected: usize,
    wire: Wire,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wire {
    Text,
    Number,
    Boolean,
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
    target: Target,
    value: Value,
}

pub(super) fn invoke(uri: &'static str, payload: &Value) -> Result<Value, String> {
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
                let (category, key) = write.target;
                let mut payload = json!({"category":category, "settings":{(key):write.value}});
                if write.target == Control::TruMotion.setting() {
                    payload["current_app"] = json!(true);
                }
                (
                    "luna://com.webos.settingsservice/setSystemSettings",
                    payload,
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
        read::page(QUICK, true)
    }

    pub fn read_controls(controls: &[Control]) -> Self {
        read::page(controls, false)
    }

    /// Explicit desktop fixture only. Failed reads never substitute these values.
    pub fn demo_controls(controls: &[Control]) -> Self {
        let mut settings = Vec::new();
        for &control in controls {
            if !settings.iter().any(|s: &Setting| s.control == control)
                && let Some(setting) = control.demo()
            {
                settings.push(setting);
            }
        }
        // Exercise the real video status parser in desktop captures. Never
        // substitute this fixture for an unavailable or missing TV signal.
        let hdr = std::env::var("PROBE_HDR").unwrap_or_else(|_| "hdr10".into());
        let signal = badges(&json!({"video":[{
            "sink":"MAIN", "connected":true, "width":3840, "height":2160,
            "frameRate":60, "videoInfo":{"hdrType":hdr}
        }]}));
        Self { settings, signal }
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
        let value = match setting.wire {
            Wire::Number => json!(value.parse::<i64>().ok()?),
            Wire::Boolean => json!(value.parse::<bool>().ok()?),
            Wire::Text => json!(value),
        };
        setting.selected = selected;
        Some(Command::Write(ValidatedWrite {
            target: setting.target,
            value,
        }))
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

fn integer(value: &Value) -> Option<i64> {
    match value.as_str() {
        Some(s) if s.len() <= 5 => s.parse::<i64>().ok().filter(|n| s == n.to_string()),
        _ => value.as_i64(),
    }
}

fn slider(range: &Value, (low, high): (i64, i64)) -> Option<Vec<String>> {
    let min = integer(&range["min"])?;
    let max = integer(&range["max"])?;
    let step = range
        .get("interval")
        .or_else(|| range.get("step"))
        .map_or(Some(1), integer)?;
    if min > max
        || min < low
        || max > high
        || !(1..=high - low).contains(&step)
        || range.get("step").is_some_and(|v| integer(v) != Some(step))
    {
        return None;
    }
    Some(
        (min..=max)
            .step_by(step as usize)
            .map(|n| n.to_string())
            .collect(),
    )
}

fn option(control: Control, item: &Value, wire: Wire) -> Option<String> {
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
        if wire == Wire::Text && value == "off" {
            return Some("off".into());
        }
        let minutes = integer(value)?;
        return (0..=1440).contains(&minutes).then(|| minutes.to_string());
    }
    if control == Control::Output {
        let s = value.as_str()?;
        return matches!(s, "tv_speaker" | "external_arc" | "external_optical")
            .then(|| s.to_owned());
    }
    if let Some(b) = value.as_bool() {
        return control.accepts_boolean().then(|| b.to_string());
    }
    let s = token(value)?;
    (wire != Wire::Boolean || matches!(s, "true" | "false")).then(|| s.to_owned())
}

fn token(value: &Value) -> Option<&str> {
    let s = value.as_str()?;
    (!s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
    .then_some(s)
}

impl Setting {
    fn parse(control: Control, target: Target, current: &Value, values: &Value) -> Option<Self> {
        let (wire, current) = match current {
            Value::String(s) if s.len() <= 64 => (Wire::Text, s.clone()),
            Value::Number(n) if control.is_slider() || control == Control::Sleep => {
                (Wire::Number, n.as_i64()?.to_string())
            }
            Value::Bool(b) if control.accepts_boolean() => (Wire::Boolean, b.to_string()),
            _ => return None,
        };
        let choices = if let Some(bounds) = control.bounds() {
            slider(&values["range"], bounds)?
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
                .filter_map(|item| option(control, item, wire))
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
            target,
            choices,
            selected,
            wire,
        })
    }
}

pub(super) fn badges(reply: &Value) -> Vec<String> {
    let mut result = Vec::new();
    let Some(video) = reply["video"].as_array().and_then(|videos| {
        videos
            .iter()
            .take(16)
            .find(|v| v["sink"] == "MAIN" && v["connected"] == true)
    }) else {
        return result;
    };
    if let (Some(width @ 1..=8192), Some(height @ 1..=4320)) =
        (video["width"].as_u64(), video["height"].as_u64())
    {
        result.push(match height {
            2160 if matches!(width, 3840 | 4096) => "4K".into(),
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
        read::load(&[control], |uri, query| {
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
    fn signed_ranges_and_boolean_choices_keep_their_wire_types() {
        let mut temperature = fixture(
            Temperature,
            json!("0"),
            json!({}),
            json!({"range":{"min":"-4","max":"4","step":"2"}}),
        );
        assert_eq!(
            temperature.choices(Temperature),
            ["-4", "-2", "0", "2", "4"]
        );
        assert!(temperature.set(Temperature, "-1").is_none());
        assert_eq!(
            temperature.set(Temperature, "-2").unwrap().request().1,
            json!({"category":"picture","settings":{"colorTemperature":"-2"}})
        );
        for range in [
            json!({"min":-51,"max":0}),
            json!({"min":-1,"max":1,"interval":-1}),
        ] {
            assert!(fixture(Tint, json!(0), json!({}), json!({"range":range})).empty());
        }
        assert!(
            fixture(
                Picture,
                json!(true),
                json!({}),
                json!({"array":[true,false]})
            )
            .empty()
        );
        for (current, choices, expected) in [
            (json!(true), json!([true, false]), json!(false)),
            (json!("true"), json!(["true", "false"]), json!("false")),
            (json!("true"), json!([true, false]), json!("false")),
        ] {
            let mut page = fixture(WakeOnLan, current, json!({}), json!({"array":choices}));
            assert_eq!(
                page.set(WakeOnLan, "false").unwrap().request().1,
                json!({"category":"network","settings":{"wolwowlOnOff":expected}})
            );
        }
    }

    #[test]
    fn the_desktop_preview_supports_mixed_pages_without_inventing_other_controls() {
        let controls = [
            Brightness,
            Picture,
            Sound,
            Sleep,
            Temperature,
            GameGenre,
            BlueOffset,
            WakeOnLan,
        ];
        let page = Snapshot::demo_controls(&controls);
        for control in controls {
            assert!(page.value(control).is_some() && page.choices(control).len() > 1);
        }
        assert!(page.choices(Gamma).is_empty());
        assert!(BlueOffset.is_slider());
        assert!(!WhitePoint.is_slider());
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
        let mut s = Snapshot::demo_controls(QUICK);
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
    fn video_formats_do_not_upgrade_generic_hdr_or_partial_resolution() {
        for (raw, normalized) in [
            ("hdr", "HDR"),
            ("hdr10", "HDR10"),
            ("hdr10plus", "HDR10+"),
            ("dolbyHDR", "Dolby Vision"),
            ("hlg", "HLG"),
            ("none", "SDR"),
        ] {
            let reply = json!({"video":[{"sink":"MAIN","connected":true,"width":1920,"height":2160,"videoInfo":{"hdrType":raw}}]});
            assert_eq!(badges(&reply), ["2160p", normalized]);
        }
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
