//! Owner-selected, immutable GETs. No Lua-supplied URLs or headers.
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

pub fn fetch(source: &super::Source) -> Result<Value, &'static str> {
    if !source.bounded() {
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
        )
    }

    pub fn fetch(&self) -> Result<Value, &'static str> {
        if self.url.is_empty() || !validate_url(&self.url, self.lan) {
            return Err("Invalid feed");
        }
        request(&self.url, CheckedResolver(self.lan))
    }
}

fn request(url: &str, resolver: impl Resolver) -> Result<Value, &'static str> {
    let bytes = download(url, resolver, "application/json", 64 * 1024)?;
    serde_json::from_slice(&bytes).map_err(|_| "Invalid JSON")
}

fn download(
    url: &str,
    resolver: impl Resolver,
    accept: &str,
    limit: u64,
) -> Result<Vec<u8>, &'static str> {
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .ip_family(ureq::config::IpFamily::Ipv4Only)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(5)))
        .build();
    let agent = ureq::Agent::with_parts(config, DefaultConnector::default(), resolver);
    let mut reply = agent
        .get(url)
        .header("Accept", accept)
        .call()
        .map_err(|_| "Feed unavailable")?;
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
