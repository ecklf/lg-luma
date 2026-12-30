//! One switcher session's TV capabilities. All Luna calls here are blocking, worker-only.
use serde_json::{Value, json};
use std::time::{Duration, Instant};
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
    // When a running sleep timer turns the TV off.
    ends: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wire {
    Text,
    Number,
    Boolean,
    Minutes,
}

#[derive(Clone, Debug)]
pub enum Command {
    ScreenOff,
    Settings,
    NetworkSettings,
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
            Self::NetworkSettings => (
                "luna://com.webos.applicationManager/launch",
                json!({"id":"com.palm.app.settings","params":{"target":"network"}}),
            ),
            // webOS stores time.sleepTimer but never acts on it. LG's own menus
            // start this countdown instead, and zero cancels it.
            Self::Write(write) if write.target == Control::Sleep.setting() => (
                "luna://com.webos.service.tvReservationAgent/timer/sleep/add",
                json!({"sleepTimeMinute":write.value}),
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
        read::page(QUICK)
    }

    pub fn read_controls(controls: &[Control]) -> Self {
        read::page(controls)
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
        Self { settings }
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

    /// Whole minutes until the TV turns off, or `None` without a running timer.
    pub fn sleep_left(&self) -> Option<u64> {
        let ends = self
            .settings
            .iter()
            .find(|s| s.control == Control::Sleep)?
            .ends?;
        let left = ends.saturating_duration_since(Instant::now());
        Some((left.as_millis() as u64).div_ceil(60_000).max(1))
    }

    #[cfg(test)]
    pub fn run_sleep_timer(&mut self, seconds: u64) {
        let timer = self
            .settings
            .iter_mut()
            .find(|s| s.control == Control::Sleep)
            .unwrap();
        timer.ends = ends(seconds);
    }

    pub fn set(&mut self, control: Control, value: &str) -> Option<Command> {
        let setting = self.settings.iter_mut().find(|s| s.control == control)?;
        let selected = setting.choices.iter().position(|s| s == value)?;
        let value = match setting.wire {
            Wire::Number => json!(value.parse::<i64>().ok()?),
            Wire::Boolean => json!(value.parse::<bool>().ok()?),
            Wire::Text => json!(value),
            Wire::Minutes => {
                let minutes = minutes(value)?;
                setting.ends = ends(minutes * 60);
                json!(minutes)
            }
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

// The TV's presets spell zero minutes as "off".
fn minutes(value: &str) -> Option<u64> {
    if value == "off" {
        Some(0)
    } else {
        value.parse().ok()
    }
}

fn ends(seconds: u64) -> Option<Instant> {
    (seconds > 0).then(|| Instant::now() + Duration::from_secs(seconds))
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
        // The usual presets are "off" or a string containing minutes, not seconds.
        if value == "off" {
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

fn presets(control: Control, values: &Value, wire: Wire) -> Option<Vec<String>> {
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
    Some(choices)
}

impl Setting {
    /// The TV's presets with the countdown that is actually running. The time left
    /// rarely matches a preset, so select the shortest one that covers it.
    fn sleep(seconds: u64, values: &Value) -> Option<Self> {
        let control = Control::Sleep;
        let choices = presets(control, values, Wire::Minutes)?;
        let presets = || {
            choices
                .iter()
                .enumerate()
                .filter_map(|(i, s)| Some((minutes(s)?, i)))
        };
        let (_, selected) = if seconds == 0 {
            presets().find(|(minutes, _)| *minutes == 0)
        } else {
            presets()
                .filter(|(minutes, _)| minutes * 60 >= seconds)
                .min()
                .or_else(|| presets().max())
        }?;
        Some(Self {
            control,
            target: control.setting(),
            choices,
            selected,
            wire: Wire::Minutes,
            ends: ends(seconds),
        })
    }

    fn parse(control: Control, target: Target, current: &Value, values: &Value) -> Option<Self> {
        let (wire, current) = match current {
            Value::String(s) if s.len() <= 64 => (Wire::Text, s.clone()),
            Value::Number(n) if control.is_slider() => (Wire::Number, n.as_i64()?.to_string()),
            Value::Bool(b) if control.accepts_boolean() => (Wire::Boolean, b.to_string()),
            _ => return None,
        };
        let choices = if let Some(bounds) = control.bounds() {
            slider(&values["range"], bounds)?
        } else {
            presets(control, values, wire)?
        };
        let selected = choices.iter().position(|s| s == &current)?;
        Some(Self {
            control,
            target,
            choices,
            selected,
            wire,
            ends: None,
        })
    }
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

    const SLEEP_ADD: &str = "luna://com.webos.service.tvReservationAgent/timer/sleep/add";

    fn timer(left: Option<Value>, values: Value) -> Snapshot {
        read::load(&[Sleep], |uri, query| match uri {
            "luna://com.webos.service.tvReservationAgent/timer/sleep/getRemainTime" => {
                assert_eq!(*query, json!({}));
                left.clone()
            }
            "luna://com.webos.settingsservice/getSystemSettingDesc" => {
                assert_eq!(*query, json!({"category":"time","keys":["sleepTimer"]}));
                Some(json!({"results":[{"key":"sleepTimer","values":values}]}))
            }
            // The stored setting does not reflect a running timer.
            _ => panic!("unexpected request: {uri}"),
        })
    }

    #[test]
    fn timer_uses_firmware_options_not_demo_presets() {
        let off = || Some(json!({"returnValue":true,"sleepTimeSecond":0}));
        let mut firmware = timer(
            off(),
            json!({"array":["off", "45", "45 min", "-1", "99999", null]}),
        );
        assert_eq!(firmware.choices(Sleep), ["off", "45"]);
        assert_eq!(firmware.value(Sleep), Some("off"));
        assert_eq!(firmware.sleep_left(), None);
        assert!(firmware.set(Sleep, "30").is_none());
        assert_eq!(
            firmware.set(Sleep, "45").unwrap().request(),
            (SLEEP_ADD, json!({"sleepTimeMinute":45}))
        );
        assert_eq!(firmware.sleep_left(), Some(45));

        let mut numeric = timer(off(), json!({"array":[0, 20]}));
        assert_eq!(numeric.value(Sleep), Some("0"));
        assert_eq!(
            numeric.set(Sleep, "20").unwrap().request(),
            (SLEEP_ADD, json!({"sleepTimeMinute":20}))
        );
    }

    #[test]
    fn a_running_timer_shows_the_time_left_and_can_be_canceled() {
        let values = json!({"array":["off", "10", "30", "60"]});
        for (reply, left, covering) in [
            (json!({"sleepTimeMinute":9,"sleepTimeSecond":58}), 10, "10"),
            (
                json!({"sleepTimeMinute":"21","sleepTimeSecond":"5"}),
                22,
                "30",
            ),
            (json!({"sleepTimeMinute":30,"sleepTimeSecond":0}), 30, "30"),
            (json!({"sleepTimeSecond":12}), 1, "10"),
            // Set for longer from LG's own menu.
            (json!({"sleepTimeMinute":95}), 95, "60"),
        ] {
            let mut running = timer(Some(reply), values.clone());
            assert_eq!(running.sleep_left(), Some(left));
            assert_eq!(running.value(Sleep), Some(covering));
            assert_eq!(
                running.set(Sleep, "off").unwrap().request(),
                (SLEEP_ADD, json!({"sleepTimeMinute":0}))
            );
            assert_eq!(running.sleep_left(), None);
        }
        for unusable in [
            None, // No timer service, as on webOS 4.
            Some(json!({"returnValue":true})),
            Some(json!({"sleepTimeMinute":-1,"sleepTimeSecond":0})),
            Some(json!({"sleepTimeMinute":i64::MAX,"sleepTimeSecond":0})),
            Some(json!({"sleepTimeSecond":"soon"})),
        ] {
            assert!(timer(unusable, values.clone()).empty());
        }
    }

    #[test]
    fn fixed_actions_and_single_key_writes_only() {
        let mut s = Snapshot::demo_controls(QUICK);
        assert_eq!(s.choices(Brightness).len(), 101);
        assert_eq!(s.value(Sleep), Some("off"));
        assert!(s.set(Sleep, "45").is_none());
        for (control, value, payload) in [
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
        for (value, minutes) in [("30", 30), ("off", 0)] {
            assert_eq!(
                s.set(Sleep, value).unwrap().request(),
                (SLEEP_ADD, json!({"sleepTimeMinute":minutes}))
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
        assert_eq!(
            Command::NetworkSettings.request(),
            (
                "luna://com.webos.applicationManager/launch",
                json!({"id":"com.palm.app.settings","params":{"target":"network"}})
            )
        );
    }
}
