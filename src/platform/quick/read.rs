//! One values/description pair per category and scope, not per row.
use super::{Control, Setting, Snapshot, badges, enabled, invoke};
use crate::platform::hbchannel_exec_luna;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const GET: &str = "luna://com.webos.settingsservice/getSystemSettings";
const DESCRIBE: &str = "luna://com.webos.settingsservice/getSystemSettingDesc";
const FOREGROUND: &str = "luna://com.webos.applicationManager/getForegroundAppInfo";

pub(super) fn page(controls: &[Control], signal: bool) -> Snapshot {
    let start = Instant::now();
    let read = |uri: &'static str, payload: &Value| {
        // Do not compound a service timeout across the remaining categories.
        if start.elapsed() >= Duration::from_secs(4) {
            return None;
        }
        match uri {
            GET | DESCRIBE => settings_reply(&hbchannel_exec_luna(uri, payload).ok()?),
            _ => invoke(uri, payload).ok(),
        }
    };
    let mut snapshot = load(controls, read);
    if signal
        && let Some(reply) = read("luna://com.webos.service.videooutput/getStatus", &json!({}))
    {
        snapshot.signal = badges(&reply);
    }
    snapshot
}

// A single unsupported key can make settingsservice return false alongside
// valid siblings. This exception is strictly for these two read methods; the
// Homebrew request and process must still succeed, and writes use command_reply.
fn settings_reply(envelope: &Value) -> Option<Value> {
    if envelope["returnValue"] != true
        || ["returnCode", "exitCode"].iter().any(|key| {
            envelope
                .get(key)
                .is_some_and(|code| code != 0 && code != "0")
        })
    {
        return None;
    }
    let stdout = envelope["stdoutString"]
        .as_str()
        .filter(|s| s.len() <= 256 * 1024)?;
    // As in command_reply, allow luna-send's surrounding timing text.
    let reply = serde_json::Deserializer::from_str(&stdout[stdout.find('{')?..])
        .into_iter::<Value>()
        .next()?
        .ok()?;
    reply["returnValue"].is_boolean().then_some(reply)
}

pub(super) fn load(
    controls: &[Control],
    mut read: impl FnMut(&'static str, &Value) -> Option<Value>,
) -> Snapshot {
    let mut snapshot = Snapshot::default();
    let mut game = None;
    // Read the picture mode before deciding which controls belong to `other`.
    for (category, per_app) in [
        ("picture", false),
        ("other", false),
        ("sound", false),
        ("time", false),
        ("option", false),
        ("network", false),
        ("picture", true),
    ] {
        let mut batch = Vec::new();
        for &control in controls {
            let target = match (game, control.game_setting()) {
                (Some(true), Some(target)) => target,
                _ => control.setting(),
            };
            if target.0 == category
                && (control == Control::TruMotion) == per_app
                && !batch.contains(&(control, target))
            {
                batch.push((control, target));
            }
        }
        if batch.is_empty() {
            continue;
        }
        let mut keys: Vec<_> = batch.iter().map(|(_, (_, key))| *key).collect();
        let needs_mode =
            batch.iter().any(|(c, _)| c.game_setting().is_some()) && category == "picture";
        if needs_mode && !keys.contains(&"pictureMode") {
            keys.push("pictureMode");
        }
        if batch.iter().any(|(c, _)| c.two_point()) {
            keys.push("whiteBalanceMethod");
        }
        let mut query = json!({"category":category, "keys":keys});
        if per_app {
            let Some(front) = read(FOREGROUND, &json!({})) else {
                continue;
            };
            let Some(id) = front["appId"]
                .as_str()
                .filter(|id| crate::model::valid_app_id(id))
            else {
                continue;
            };
            query["app_id"] = json!(id);
        }
        let Some(reply) = read(GET, &query) else {
            continue;
        };
        if reply.get("category").is_some_and(|v| v != category) {
            continue;
        }
        let current = &reply["settings"];
        if needs_mode {
            let mode = current
                .get("pictureMode")
                .unwrap_or(&reply["dimension"]["pictureMode"]);
            game = super::token(mode).map(|s| s.to_ascii_lowercase().contains("game"));
        }
        let two_point = current["whiteBalanceMethod"] == "2" || current["whiteBalanceMethod"] == 2;
        batch.retain(|(c, (_, key))| {
            current.get(key).is_some()
                && (!needs_mode || c.game_setting().is_none() || game == Some(false))
                && (!c.two_point() || two_point)
        });
        if batch.is_empty() {
            continue;
        }
        let Some(reply) = read(DESCRIBE, &query) else {
            continue;
        };
        let Some(results) = reply["results"].as_array().filter(|v| v.len() <= 128) else {
            continue;
        };
        for (control, target) in batch {
            let key = target.1;
            let mut matches = results.iter().filter(|desc| desc["key"] == key);
            let Some(desc) = matches.next() else { continue };
            if matches.next().is_some()
                || desc.get("category").is_some_and(|v| v != category)
                || desc.get("returnValue").is_some_and(|v| v != true)
                || desc.get("ui").is_some_and(|ui| !enabled(ui))
            {
                continue;
            }
            if let Some(setting) = Setting::parse(control, target, &current[key], &desc["values"]) {
                snapshot.settings.push(setting);
            }
        }
    }
    snapshot
}

#[cfg(test)]
mod tests {
    use super::{Control::*, *};

    #[test]
    fn one_batch_keeps_valid_siblings_even_on_a_partial_settings_reply() {
        let mut calls = 0;
        let mut page = load(&[Output, Balance, Atmos, Balance], |uri, query| {
            calls += 1;
            assert_eq!(
                *query,
                json!({"category":"sound","keys":["soundOutput","audioBalance","supportATMOS"]})
            );
            let reply = match uri {
                GET => {
                    json!({"returnValue":false,"settings":{"soundOutput":"tv_speaker","audioBalance":0}})
                }
                DESCRIBE => json!({"returnValue":false,"results":[
                    {"key":"audioBalance","values":{"range":{"min":-50,"max":50}}},
                    {"key":"soundOutput","values":{"array":["tv_speaker","bt_audio","external_arc","external_optical","headphone"]}},
                    {"key":"soundMode","values":{"array":["music"]}}
                ]}),
                _ => panic!("unexpected read: {uri}"),
            };
            let mut envelope = json!({"returnValue":true,"stdoutString":reply.to_string()});
            assert!(crate::platform::command_reply(&envelope).is_err());
            let result = settings_reply(&envelope);
            envelope["exitCode"] = json!(1);
            assert!(settings_reply(&envelope).is_none());
            result
        });
        assert_eq!(calls, 2);
        assert_eq!(page.value(Atmos), None);
        assert_eq!(page.value(Sound), None);
        assert_eq!(
            page.choices(Output),
            ["tv_speaker", "external_arc", "external_optical"]
        );
        assert!(page.set(Output, "bt_audio").is_none());
        assert_eq!(
            page.set(Balance, "-5").unwrap().request().1["settings"]["audioBalance"],
            -5
        );
    }

    #[test]
    fn game_mode_uses_only_active_game_keys_and_never_falls_back_to_normal_values() {
        let mut page = load(
            &[Contrast, BlackLevel, ColorDepth, Sharpness],
            |uri, query| {
                Some(match (uri, query["category"].as_str()?) {
                    (GET, "picture") => {
                        json!({"settings":{"pictureMode":"hdrGame","contrast":"50","brightness":40}})
                    }
                    (GET, "other") => {
                        assert_eq!(
                            query["keys"],
                            json!([
                                "gameAdjustContrast",
                                "gameBlackLevel",
                                "gameColorDepth",
                                "gameSharpness"
                            ])
                        );
                        json!({"settings":{"gameAdjustContrast":90,"gameBlackLevel":49}})
                    }
                    (DESCRIBE, "other") => json!({"results":[
                        {"key":"gameAdjustContrast","values":{"range":{"min":0,"max":100}}},
                        {"key":"gameBlackLevel","ui":{"active":false},"values":{"range":{"min":0,"max":100}}}
                    ]}),
                    _ => panic!("unexpected read: {uri} {query}"),
                })
            },
        );
        assert_eq!(page.value(Contrast), Some("90"));
        assert_eq!(page.value(BlackLevel), None);
        assert_eq!(
            page.set(Contrast, "81").unwrap().request().1,
            json!({"category":"other","settings":{"gameAdjustContrast":81}})
        );
    }

    #[test]
    fn only_a_known_non_game_mode_can_enable_normal_black_level() {
        for mode in [json!("cinema"), json!("invalid mode"), Value::Null] {
            let mut page = load(&[BlackLevel], |uri, _| {
                Some(match uri {
                    GET => json!({"settings":{"brightness":"40"},"dimension":{"pictureMode":mode}}),
                    DESCRIBE => {
                        json!({"results":[{"key":"brightness","values":{"range":{"min":0,"max":100}}}]})
                    }
                    _ => panic!(),
                })
            });
            let write = page.set(BlackLevel, "41").map(|cmd| cmd.request().1);
            assert_eq!(
                write,
                (mode == "cinema")
                    .then(|| json!({"category":"picture","settings":{"brightness":"41"}}))
            );
        }
    }

    #[test]
    fn two_point_sliders_require_the_current_method_and_an_active_descriptor() {
        for method in [json!("2"), json!("22"), Value::Null] {
            let mut page = load(&[RedGain, BlueOffset], |uri, query| {
                assert_eq!(
                    query["keys"],
                    json!([
                        "whiteBalanceRedGain",
                        "whiteBalanceBlueOffset",
                        "whiteBalanceMethod"
                    ])
                );
                Some(match uri {
                    GET => {
                        json!({"settings":{"whiteBalanceMethod":method,"whiteBalanceRedGain":"0","whiteBalanceBlueOffset":"0"}})
                    }
                    DESCRIBE => json!({"results":[
                        {"key":"whiteBalanceRedGain","values":{"range":{"min":-50,"max":50}}},
                        {"key":"whiteBalanceBlueOffset","ui":{"active":false},"values":{"range":{"min":-50,"max":50}}}
                    ]}),
                    _ => panic!(),
                })
            });
            assert_eq!(page.set(RedGain, "-20").is_some(), method == "2");
            assert_eq!(page.value(BlueOffset), None);
        }
    }

    #[test]
    fn motion_mode_is_read_and_written_only_for_the_current_app() {
        let mut page = load(&[TruMotion], |uri, query| {
            if uri == FOREGROUND {
                return Some(json!({"appId":"com.webos.app.hdmi1"}));
            }
            assert_eq!(query["app_id"], "com.webos.app.hdmi1");
            Some(match uri {
                GET => json!({"settings":{"truMotionMode":"off"}}),
                DESCRIBE => {
                    json!({"results":[{"key":"truMotionMode","values":{"array":["off","natural"]}}]})
                }
                _ => panic!(),
            })
        });
        assert_eq!(
            page.set(TruMotion, "natural").unwrap().request().1,
            json!({"category":"picture","settings":{"truMotionMode":"natural"},"current_app":true})
        );
        assert!(
            load(&[TruMotion], |uri, _| {
                assert_eq!(uri, FOREGROUND);
                Some(json!({"appId":"invalid!"}))
            })
            .empty()
        );
    }
}
