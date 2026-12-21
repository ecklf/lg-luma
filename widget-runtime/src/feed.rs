//! Owner-selected, immutable requests. No Lua-supplied URLs or headers.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    net::{IpAddr, Ipv4Addr},
    time::Duration,
};
use ureq::{
    config::Config,
    http::Uri,
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};

fn public(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0)
        || (a == 198 && (18..=19).contains(&b)))
}

pub fn validate_url(url: &str, lan: bool) -> bool {
    if url.is_empty() {
        return !lan;
    }
    if url.len() > 2048 || url.contains(['#', '\\']) || !url.is_ascii() {
        return false;
    }
    let Ok(uri) = url.parse::<Uri>() else {
        return false;
    };
    let Some(authority) = uri.authority() else {
        return false;
    };
    if authority.as_str().contains('@') || uri.port_u16() == Some(0) {
        return false;
    }
    let host = authority.host();
    if lan {
        return matches!(uri.scheme_str(), Some("http" | "https"))
            && host.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_private());
    }
    uri.scheme_str() == Some("https")
        && !host.is_empty()
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
        && host.contains('.')
        && host.parse::<Ipv4Addr>().map_or(true, public)
}

#[derive(Debug)]
struct CheckedResolver(bool);

impl Resolver for CheckedResolver {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let addresses = DefaultResolver::default().resolve(uri, config, timeout)?;
        // Check the actual addresses passed to the connector, not a separate DNS lookup.
        if addresses.iter().all(|addr| match addr.ip() {
            IpAddr::V4(ip) if self.0 => {
                ip.is_private() && uri.host() == Some(ip.to_string().as_str())
            }
            IpAddr::V4(ip) => public(ip),
            _ => false,
        }) {
            Ok(addresses)
        } else {
            Err(ureq::Error::HostNotFound)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    Get,
    Post,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Action {
    App {
        app: String,
    },
    Endpoint {
        url: String,
        #[serde(default)]
        lan: bool,
        method: Method,
    },
}

impl Action {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::App { app } => {
                (1..=128).contains(&app.len())
                    && app.split(['.', '_', '-']).all(|part| {
                        !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric())
                    })
            }
            Self::Endpoint { url, lan, .. } => !url.is_empty() && validate_url(url, *lan),
        }
    }

    /// Called by the launcher on deliberate activation only. No response body enters Lua.
    pub fn invoke(&self) -> bool {
        match self {
            Self::Endpoint { url, lan, method } if self.valid() => {
                invoke(url, *method, CheckedResolver(*lan))
            }
            _ => false,
        }
    }
}

fn invoke(url: &str, method: Method, resolver: impl Resolver) -> bool {
    let agent = client(resolver);
    match method {
        Method::Get => agent.get(url).call(),
        Method::Post => agent.post(url).send_empty(),
    }
    .is_ok_and(|reply| reply.status().is_success())
}

pub fn fetch(source: &super::Source) -> Result<Value, &'static str> {
    if !source.bounded() || source.mirror {
        return Err("Invalid feed");
    }
    if source.url.is_empty() {
        return Ok(Value::Null);
    }
    request(&source.url, CheckedResolver(source.lan))
}

impl super::Feed {
    pub fn image_bytes(&self) -> Result<Vec<u8>, &'static str> {
        if self.url.is_empty() || !validate_url(&self.url, self.lan) {
            return Err("Invalid image URL");
        }
        download(
            &self.url,
            CheckedResolver(self.lan),
            "image/png,image/jpeg,image/webp",
            512 * 1024,
            None,
        )
    }

    pub fn fetch(&self) -> Result<Value, &'static str> {
        if self.auth.is_some() || self.url.is_empty() || !validate_url(&self.url, self.lan) {
            return Err("Invalid feed");
        }
        request(&self.url, CheckedResolver(self.lan))
    }

    /// Approved URL comes from private host storage, never the widget configuration.
    pub fn fetch_authorized(&self, approved: &str, token: &str) -> Result<Value, &'static str> {
        if self.auth.is_none()
            || self.lan
            || self.url != approved
            || approved.is_empty()
            || !validate_url(approved, false)
            || !(1..=2048).contains(&token.len())
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
        {
            return Err("Invalid credential");
        }
        authorized(approved, CheckedResolver(false), token)
    }
}

fn authorized(url: &str, resolver: impl Resolver, token: &str) -> Result<Value, &'static str> {
    let bytes = download(url, resolver, "application/json", 64 * 1024, Some(token))?;
    let response: Value = serde_json::from_slice(&bytes).map_err(|_| "Invalid JSON")?;
    // Don't forward a reflected Authorization header to the VM, even if
    // the server escaped characters in the JSON string.
    if response.to_string().contains(token) {
        return Err("Invalid response");
    }
    Ok(response)
}

fn request(url: &str, resolver: impl Resolver) -> Result<Value, &'static str> {
    let bytes = download(url, resolver, "application/json", 64 * 1024, None)?;
    serde_json::from_slice(&bytes).map_err(|_| "Invalid JSON")
}

fn client(resolver: impl Resolver) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .ip_family(ureq::config::IpFamily::Ipv4Only)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(5)))
        .build();
    ureq::Agent::with_parts(config, DefaultConnector::default(), resolver)
}

fn download(
    url: &str,
    resolver: impl Resolver,
    accept: &str,
    limit: u64,
    bearer: Option<&str>,
) -> Result<Vec<u8>, &'static str> {
    let agent = client(resolver);
    let mut request = agent.get(url).header("Accept", accept);
    if let Some(token) = bearer {
        let mut header = ureq::http::HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| "Invalid credential")?;
        header.set_sensitive(true);
        request = request.header("Authorization", header);
    }
    let mut reply = request.call().map_err(|_| "Feed unavailable")?;
    if !reply.status().is_success() {
        return Err("Feed unavailable");
    }
    reply
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|_| "Feed too large or incomplete")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    #[test]
    fn actions_send_only_the_bound_method_and_reject_redirects() {
        for (method, verb, status, expected) in [
            (Method::Post, "POST", "204 No Content", true),
            (Method::Get, "GET", "302 Found", false),
            (Method::Post, "POST", "503 Busy", false),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/switch", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut client, _) = listener.accept().unwrap();
                client
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = Vec::new();
                let mut one = [0];
                while !bytes.ends_with(b"\r\n\r\n") {
                    client.read_exact(&mut one).unwrap();
                    bytes.push(one[0]);
                }
                let headers = String::from_utf8(bytes).unwrap();
                assert!(headers.starts_with(&format!("{verb} /switch HTTP/1.1\r\n")));
                assert!(!headers.to_lowercase().contains("authorization"));
                write!(
                    client,
                    "HTTP/1.1 {status}\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n"
                )
                .unwrap();
            });
            assert_eq!(invoke(&url, method, DefaultResolver::default()), expected);
            server.join().unwrap();
        }
    }

    #[test]
    fn only_approved_json_gets_attach_a_bearer_and_reflections_are_rejected() {
        for (body, expected) in [
            (r#"{"total":3}"#, Ok(serde_json::json!({"total":3}))),
            (
                r#"{"debug":"Bearer test\u002donly"}"#,
                Err("Invalid response"),
            ),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/metrics", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut client, _) = listener.accept().unwrap();
                client
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = vec![];
                let mut one = [0];
                while !bytes.ends_with(b"\r\n\r\n") {
                    client.read_exact(&mut one).unwrap();
                    bytes.push(one[0]);
                }
                let headers = String::from_utf8(bytes).unwrap();
                assert!(headers.starts_with("GET /metrics HTTP/1.1\r\n"));
                assert!(
                    headers
                        .to_lowercase()
                        .contains("authorization: bearer test-only\r\n")
                );
                write!(
                    client,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            });
            // Only the loopback fixture bypasses the public HTTPS checks.
            let result = authorized(&url, DefaultResolver::default(), "test-only");
            server.join().unwrap();
            assert_eq!(result, expected);
        }
    }

    #[test]
    fn authorization_is_destination_locked_and_fails_closed() {
        let feed = crate::Feed {
            url: "https://example.invalid/reading".into(),
            auth: Some("private".into()),
            ..Default::default()
        };
        assert_eq!(feed.fetch(), Err("Invalid feed"));
        for url in [
            "https://another.invalid/reading",
            "https://example.invalid/reading?other=1",
            "https://example.invalid/other",
        ] {
            assert_eq!(
                feed.fetch_authorized(url, "test-only"),
                Err("Invalid credential")
            );
        }
        assert_eq!(
            feed.fetch_authorized(&feed.url, "a\nb"),
            Err("Invalid credential")
        );
    }

    #[test]
    fn feed_is_one_bounded_json_get() {
        for (status, body, expected) in [
            (
                "200 OK",
                r#"{"lights":3}"#.to_owned(),
                Ok(serde_json::json!({"lights":3})),
            ),
            ("302 Found", "{}".to_owned(), Err("Feed unavailable")),
            (
                "200 OK",
                "x".repeat(65537),
                Err("Feed too large or incomplete"),
            ),
            ("200 OK", "<html>".to_owned(), Err("Invalid JSON")),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/status?room=1", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut client, _) = listener.accept().unwrap();
                client
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut buf = [0; 2048];
                let mut n = 0;
                while !buf[..n].ends_with(b"\r\n\r\n") {
                    let read = client.read(&mut buf[n..]).unwrap();
                    assert_ne!(read, 0);
                    n += read;
                }
                assert!(buf.starts_with(b"GET /status?room=1 HTTP/1.1\r\n"));
                write!(
                    client,
                    "HTTP/1.1 {status}\r\nLocation: /other\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            });
            // Only the mock bypasses the production resolver's loopback restriction.
            let actual = request(&url, DefaultResolver::default());
            server.join().unwrap();
            assert_eq!(actual, expected);
        }
    }
}
