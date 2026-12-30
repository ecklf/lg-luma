//! A weather mirror is a literal endpoint, not a URL template. The host alone
//! supplies the coordinates and forecast parameters. The feed resolver also
//! checks the actual destination addresses before connecting.
use ureq::http::Uri;

pub fn validate_mirror(url: &str) -> bool {
    // Reserve room for the extended query within the feed's 2048-byte URL limit.
    if url.is_empty() || url.len() > 1024 || !crate::validate_url(url, false) {
        return false;
    }
    let Ok(uri) = url.parse::<Uri>() else {
        return false;
    };
    let Some(authority) = uri.authority() else {
        return false;
    };
    let host = authority.host();
    if authority.as_str() != host && authority.port_u16().is_none() {
        return false;
    }
    // Reject ambiguous numeric hosts and local-only names before DNS. Public
    // IPv4 literals have already been checked by the shared feed policy.
    if host.parse::<std::net::Ipv4Addr>().is_err() {
        let suffix = host.rsplit('.').next().unwrap_or_default();
        if !suffix.starts_with(|c: char| c.is_ascii_alphabetic())
            || ["localhost", "local", "lan", "internal"]
                .iter()
                .any(|s| suffix.eq_ignore_ascii_case(s))
            || host.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
            })
        {
            return false;
        }
    }
    let path = uri.path();
    uri.query().is_none()
        && !path.contains("//")
        && path.split('/').all(|part| {
            !matches!(part, "." | "..")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~'))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrors_require_an_explicit_weather_binding_and_public_endpoint() {
        let mut source = crate::Source {
            code: include_str!("../../assets/widgets/weather.lua").into(),
            url: "https://weather.example.org/v1/forecast".into(),
            mirror: true,
            ..Default::default()
        };
        assert!(source.inspect().is_ok());
        source.lan = true;
        assert!(source.inspect().is_err());
        source.lan = false;
        source.code = include_str!("../../assets/widgets/greeting.lua").into();
        assert!(source.inspect().is_err());
        source.mirror = false;
        assert!(source.inspect().is_ok());
    }

    #[test]
    fn mirrors_only_accept_fixed_public_https_endpoints() {
        for url in [
            "https://weather.example.org",
            "https://weather.example.org:8443/proxy/v1/forecast",
            "https://weather.example.org/a_b-v1.0/",
        ] {
            assert!(validate_mirror(url), "{url}");
        }
        for url in [
            "",
            "http://weather.example.org/v1/forecast",
            "https://user@weather.example.org/v1/forecast",
            "https://localhost/v1/forecast",
            "https://weather.local/v1/forecast",
            "https://weather.example.org:99999/v1/forecast",
            "https://127.1/v1/forecast",
            "https://127.0.0.1/v1/forecast",
            "https://192.168.1.8/v1/forecast",
            "https://[::1]/v1/forecast",
            "https://weather.example.org/v1/forecast?",
            "https://weather.example.org/v1/forecast?latitude=10",
            "https://weather.example.org/v1/forecast#fragment",
            "https://weather.example.org/v1/forecast;longitude=1",
            "https://weather.example.org/v1/%3Flatitude%3D1",
            "https://weather.example.org/${latitude}",
            "https://weather.example.org/../other",
            "https://weather.example.org//other",
        ] {
            assert!(!validate_mirror(url), "{url}");
        }
        assert!(!validate_mirror(&format!(
            "https://example.org/{}",
            "a".repeat(1024)
        )));
    }
}
