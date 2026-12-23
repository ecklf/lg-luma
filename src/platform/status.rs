//! Read-only advanced Information and Network details. Call `info` and `network` on the worker only.
use super::quick;
use serde_json::{Value, json};
use std::{
    net::IpAddr,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub model: Option<String>,
    pub software: Option<String>,
    pub source: Option<String>,
    pub signal: Vec<String>,
    pub network: Option<Network>,
}

#[derive(Clone, Debug, Default)]
pub struct Network {
    pub wireless: bool,
    pub name: Option<String>,
    pub internet: Option<bool>,
    pub address: Option<String>,
    pub dns: Option<String>,
}

impl Status {
    pub fn info() -> Self {
        let start = Instant::now();
        Self::read_info(|uri, payload| {
            // Don't stack another service timeout on top of the first one.
            if start.elapsed() >= Duration::from_secs(4) {
                return None;
            }
            quick::invoke(uri, &payload).ok()
        })
    }

    fn read_info(mut get: impl FnMut(&'static str, Value) -> Option<Value>) -> Self {
        let system = get(
            "luna://com.webos.service.tv.systemproperty/getSystemInfo",
            json!({"keys":["modelName", "firmwareVersion"]}),
        )
        .unwrap_or_default();
        let foreground = get(
            "luna://com.webos.applicationManager/getForegroundAppInfo",
            json!({}),
        )
        .unwrap_or_default();
        let source = foreground["appId"]
            .as_str()
            .and_then(super::physical_port)
            .map(|(kind, port)| format!("{kind} {port}"));
        let signal = get("luna://com.webos.service.videooutput/getStatus", json!({}))
            .map(|reply| badges(&reply))
            .unwrap_or_default();
        Self {
            model: label(&system["modelName"], 64),
            software: label(&system["firmwareVersion"], 64),
            source,
            signal,
            network: None,
        }
    }

    pub fn network() -> Self {
        // Command errors can include private output. Never log or forward them.
        let network = quick::invoke(
            "luna://com.webos.service.connectionmanager/getStatus",
            &json!({}),
        )
        .ok()
        .and_then(|reply| Network::parse(&reply));
        Self {
            network,
            ..Self::default()
        }
    }

    /// Offline preview only; never used to fill gaps in a TV reply.
    pub fn demo() -> Self {
        // Exercise the real video status parser in desktop captures. Never
        // substitute this fixture for an unavailable or missing TV signal.
        let hdr = std::env::var("PROBE_HDR").unwrap_or_else(|_| "hdr10".into());
        let signal = badges(&json!({"video":[{
            "sink":"MAIN", "connected":true, "width":3840, "height":2160,
            "frameRate":60, "videoInfo":{"hdrType":hdr}
        }]}));
        Self {
            model: Some("Demo OLED TV".into()),
            software: Some("01.02.03".into()),
            source: Some("HDMI 1".into()),
            signal,
            network: Some(Network {
                wireless: true,
                name: Some("Demo Wi-Fi".into()),
                internet: Some(true),
                address: Some("192.0.2.24".into()),
                dns: Some("192.0.2.1".into()),
            }),
        }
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

fn label(value: &Value, max_bytes: usize) -> Option<String> {
    let text = value.as_str()?;
    // Keep untrusted names on one line and reject hidden direction overrides.
    let unsafe_char = |c: char| {
        c.is_control()
            || matches!(
                c,
                '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
                | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
            )
    };
    if text.len() > max_bytes || text.chars().any(unsafe_char) {
        return None;
    }
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn ip(value: &Value) -> Option<String> {
    let ip = value.as_str()?.parse::<IpAddr>().ok()?;
    (!ip.is_unspecified()).then(|| ip.to_string())
}

impl Network {
    fn parse(reply: &Value) -> Option<Self> {
        // Prefer wired if both are connected. Never mix fields from different links.
        let (wireless, link) = [(false, &reply["wired"]), (true, &reply["wifi"])]
            .into_iter()
            .find(|(_, link)| link["state"] == "connected")?;
        Some(Self {
            wireless,
            name: if wireless {
                label(&link["ssid"], 32)
            } else {
                None
            },
            internet: match link["onInternet"].as_str() {
                Some("yes") => Some(true),
                Some("no") => Some(false),
                _ => link["onInternet"].as_bool(),
            },
            address: ip(&link["ipAddress"]),
            dns: ip(&link["dns1"]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_reads_only_requested_keys_and_exact_physical_sources() {
        for (app, expected) in [
            ("com.webos.app.hdmi2", Some("HDMI 2")),
            ("other.hdmi2", None),
        ] {
            let info = Status::read_info(|uri, payload| match uri {
                "luna://com.webos.service.tv.systemproperty/getSystemInfo" => {
                    assert_eq!(payload, json!({"keys":["modelName", "firmwareVersion"]}));
                    Some(json!({"modelName":" OLED ", "firmwareVersion":"02.03.04"}))
                }
                "luna://com.webos.applicationManager/getForegroundAppInfo" => {
                    assert_eq!(payload, json!({}));
                    Some(json!({"appId":app}))
                }
                "luna://com.webos.service.videooutput/getStatus" => {
                    assert_eq!(payload, json!({}));
                    Some(json!({"video":[{"sink":"MAIN", "connected":true, "frameRate":60}]}))
                }
                _ => panic!("unexpected request: {uri}"),
            });
            assert_eq!(info.source.as_deref(), expected);
            assert_eq!(info.signal, ["60 Hz"]);
            assert_eq!(info.model.as_deref(), Some("OLED"));
            assert_eq!(info.software.as_deref(), Some("02.03.04"));
            assert!(info.network.is_none());
        }
        let missing = Status::read_info(|_, _| None);
        assert!(missing.model.is_none() && missing.software.is_none());
        assert!(missing.source.is_none() && missing.signal.is_empty());
    }

    #[test]
    fn network_reports_one_connected_link_only() {
        let mut reply = json!({"wired":{"state":"disconnected"}, "wifi":{
            "state":"connected", "ssid":"寝室", "onInternet":"yes",
            "ipAddress":"192.0.2.8", "dns1":"192.0.2.1"
        }});
        let wifi = Network::parse(&reply).unwrap();
        assert!(wifi.wireless);
        assert_eq!(wifi.name.as_deref(), Some("寝室"));
        assert_eq!(wifi.internet, Some(true));
        assert_eq!(wifi.address.as_deref(), Some("192.0.2.8"));
        assert_eq!(wifi.dns.as_deref(), Some("192.0.2.1"));
        reply["wired"] = json!({"state":"connected", "ssid":"ignored", "onInternet":"no"});
        let wired = Network::parse(&reply).unwrap();
        assert!(!wired.wireless);
        assert_eq!(wired.internet, Some(false));
        assert!(wired.name.is_none() && wired.address.is_none() && wired.dns.is_none());
        reply["wired"] = Value::Null;
        reply["wifi"]["state"] = json!("disconnected");
        assert!(Network::parse(&reply).is_none());
    }

    #[test]
    fn malformed_metadata_is_absent() {
        for ssid in [
            "line\nbreak",
            "bidi\u{202e}",
            "\u{200b}",
            " ",
            &"x".repeat(33),
        ] {
            let link = Network::parse(&json!({"wifi":{
                "state":"connected", "ssid":ssid, "onInternet":"unknown",
                "ipAddress":"0.0.0.0", "dns1":"not an IP"
            }}))
            .unwrap();
            assert!(link.name.is_none() && link.internet.is_none());
            assert!(link.address.is_none() && link.dns.is_none());
        }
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
