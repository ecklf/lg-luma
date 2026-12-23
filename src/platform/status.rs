//! Read-only Quick Settings details. Call `info` and `network` on the worker only.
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
            .map(|reply| quick::badges(&reply))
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
        Self {
            model: Some("Demo OLED TV".into()),
            software: Some("01.02.03".into()),
            source: Some("HDMI 1".into()),
            signal: quick::Snapshot::demo_controls(&[]).signal,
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
}
