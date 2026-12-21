//! Automatic background cycling in gallery order.
use crate::i18n::Language;
use serde::{Deserialize, Deserializer};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(try_from = "u16")]
pub struct Interval(u16);

impl Default for Interval {
    fn default() -> Self {
        Self(15)
    }
}

impl TryFrom<u16> for Interval {
    type Error = &'static str;

    fn try_from(minutes: u16) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|i| i.0 == minutes)
            .ok_or("Unsupported wallpaper interval")
    }
}

impl Interval {
    pub const ALL: [Self; 8] = [
        Self(1),
        Self(5),
        Self(15),
        Self(30),
        Self(60),
        Self(180),
        Self(360),
        Self(1440),
    ];

    pub fn choices() -> impl Iterator<Item = Option<Self>> {
        std::iter::once(None).chain(Self::ALL.map(Some))
    }

    pub fn label(self, language: Language) -> String {
        let (key, value) = if self.0 < 60 {
            ("rotationMinutes", self.0)
        } else {
            ("rotationHours", self.0 / 60)
        };
        language.t(key).replace("{n}", &value.to_string())
    }

    pub fn due(self, enabled: bool, changed: u64, now: u64) -> bool {
        enabled && now.saturating_sub(changed) >= u64::from(self.0) * 60
    }
}

// A damaged local preference must not discard the rest of the settings.
pub fn deserialize_interval<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Interval, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(deserializer)?).unwrap_or_default())
}

pub fn startup_due(enabled: bool, pending: bool, catalog_ready: bool, elapsed: Duration) -> bool {
    enabled && pending && (catalog_ready || elapsed >= Duration::from_secs(3))
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Bool(enabled) => enabled,
        // Preserve enabled preferences from the former duration-based UI.
        serde_json::Value::String(mode) => matches!(
            mode.as_str(),
            "on" | "launch" | "quarter" | "hourly" | "daily"
        ),
        _ => false,
    })
}

/// Advance in gallery order and wrap; unavailable images are absent from `ids`.
pub fn next(ids: &[String], current: &str) -> Option<String> {
    let start = ids
        .iter()
        .position(|id| id == current)
        .map_or(0, |index| index + 1);
    (0..ids.len())
        .map(|offset| &ids[(start + offset) % ids.len()])
        .find(|id| *id != current)
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_available_background_participates_in_order_and_wraps() {
        let ids = vec!["slate".into(), "dunes".into(), "custom-id".into()];
        assert_eq!(next(&ids, "slate").as_deref(), Some("dunes"));
        assert_eq!(next(&ids, "dunes").as_deref(), Some("custom-id"));
        assert_eq!(next(&ids, "custom-id").as_deref(), Some("slate"));
        assert_eq!(next(&ids, "missing").as_deref(), Some("slate"));
        assert_eq!(next(&["slate".into()], "slate"), None);
        assert_eq!(next(&[], "slate"), None);
    }

    #[test]
    fn cycling_respects_the_selected_interval() {
        assert_eq!(Interval::default(), Interval(15));
        for interval in Interval::ALL {
            let end = 100 + u64::from(interval.0) * 60;
            assert!(!interval.due(false, 0, u64::MAX));
            assert!(!interval.due(true, 100, end - 1));
            assert!(interval.due(true, 100, end));
            assert!(!interval.due(true, 100, 99));
        }
    }

    #[test]
    fn enabled_rotation_advances_once_after_startup_catalog_or_timeout() {
        assert!(!startup_due(false, true, true, Duration::ZERO));
        assert!(!startup_due(true, false, true, Duration::ZERO));
        assert!(!startup_due(true, true, false, Duration::from_secs(2)));
        assert!(startup_due(true, true, true, Duration::ZERO));
        assert!(startup_due(true, true, false, Duration::from_secs(3)));
    }

    #[test]
    fn on_off_preferences_default_off_round_trip_and_load_legacy_modes() {
        assert!(!crate::model::Preferences::default().wallpaper_cycle);
        for enabled in [false, true] {
            let preferences: crate::model::Preferences =
                serde_json::from_value(serde_json::json!({"wallpaper_cycle": enabled})).unwrap();
            assert_eq!(preferences.wallpaper_cycle, enabled);
            assert_eq!(
                serde_json::to_value(preferences).unwrap()["wallpaper_cycle"],
                enabled
            );
        }
        for mode in ["on", "launch", "quarter", "hourly", "daily"] {
            let preferences: crate::model::Preferences =
                serde_json::from_value(serde_json::json!({"wallpaper_cycle": mode})).unwrap();
            assert!(preferences.wallpaper_cycle);
        }
        for value in [
            serde_json::json!("off"),
            serde_json::json!("weekly"),
            serde_json::json!(3),
            serde_json::Value::Null,
        ] {
            let preferences: crate::model::Preferences = serde_json::from_value(
                serde_json::json!({"wallpaper_cycle": value, "show_greeting": false}),
            )
            .unwrap();
            assert!(!preferences.wallpaper_cycle);
            assert!(!preferences.show_greeting);
        }
    }
}
