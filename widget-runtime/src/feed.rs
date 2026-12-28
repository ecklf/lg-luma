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

pub(super) fn public(ip: Ipv4Addr) -> bool {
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
pub(super) struct CheckedResolver(pub(super) bool);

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
        image(&self.url, CheckedResolver(self.lan))
    }

    pub fn fetch(&self) -> Result<Value, &'static str> {
        if self.auth.is_some() || self.url.is_empty() || !validate_url(&self.url, self.lan) {
            return Err("Invalid feed");
        }
        request(&self.url, CheckedResolver(self.lan))
    }

    /// Approved URL, LAN permission and scheme come from private host storage, never the
    /// widget configuration. A LAN grant must match a LAN feed and the reverse.
    pub fn fetch_authorized(
        &self,
        approved: &str,
        lan: bool,
        scheme: Scheme,
        token: &str,
    ) -> Result<Value, &'static str> {
        if !self.authorizes(approved, lan, scheme, token) {
            return Err("Invalid credential");
        }
        authorized(approved, CheckedResolver(lan), scheme, token)
    }

    fn authorizes(&self, approved: &str, lan: bool, scheme: Scheme, token: &str) -> bool {
        self.auth.is_some()
            && self.lan == lan
            && self.url == approved
            && !approved.is_empty()
            && validate_url(approved, lan)
            && scheme.valid()
            && valid_token(token)
    }
}

/// Characters a bearer token may use, so a token can never add another header.
pub fn valid_token(token: &str) -> bool {
    (1..=8192).contains(&token.len())
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))
}

/// Why a connected request gave nothing to use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The server refused the token or sign-in.
    Denied,
    /// No reply at all, so other requests to the same server would only wait as well.
    Offline,
    /// The server answered, but not with data. Short enough to show on the TV.
    Failed(String),
}

impl From<&str> for Failure {
    fn from(reason: &str) -> Self {
        Self::Failed(reason.into())
    }
}

const TOO_LARGE: &str = "Feed too large or incomplete";

// Feeds configured in the editor only report whether they worked.
fn plain(failure: Failure) -> &'static str {
    match failure {
        Failure::Failed(reason) if reason == TOO_LARGE => TOO_LARGE,
        _ => "Feed unavailable",
    }
}

/// How an owner-provisioned token is sent. Never selected by Lua or the paired editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme<'a> {
    /// `Authorization: Bearer <token>`.
    Bearer,
    /// `Authorization: <word> <token>`, for services that expect another word or case.
    Authorization(&'a str),
    /// A service-specific `X-` header carrying the bare token, such as `X-Plex-Token`.
    Header(&'a str),
}

impl Scheme<'_> {
    pub(super) fn header(&self, token: &str) -> (&str, String) {
        match self {
            Self::Bearer => ("Authorization", format!("Bearer {token}")),
            Self::Authorization(word) => ("Authorization", format!("{word} {token}")),
            Self::Header(name) => (name, token.to_owned()),
        }
    }

    pub(super) fn valid(self) -> bool {
        match self {
            Self::Bearer => true,
            Self::Authorization(word) => {
                (1..=32).contains(&word.len())
                    && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }
            // Only extension headers: never Host, Cookie, Authorization or framing headers.
            Self::Header(name) => {
                (3..=64).contains(&name.len())
                    && name.as_bytes()[..2].eq_ignore_ascii_case(b"x-")
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && !name.ends_with('-')
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Json,
    Image,
    /// Host-only. Account lists can be longer than a reply meant for Lua.
    Login,
    /// An activated row, whose reply is not shown.
    Any,
}

/// One bounded exchange without redirects, a proxy or shared connections.
pub(super) struct Call<'a> {
    pub url: &'a str,
    pub method: Method,
    pub body: Option<String>,
    pub token: Option<(Scheme<'a>, &'a str)>,
    pub kind: Kind,
}

fn get<'a>(url: &'a str, token: Option<(Scheme<'a>, &'a str)>, kind: Kind) -> Call<'a> {
    Call {
        url,
        method: Method::Get,
        body: None,
        token,
        kind,
    }
}

fn image(url: &str, resolver: impl Resolver) -> Result<Vec<u8>, &'static str> {
    get(url, None, Kind::Image).send(resolver).map_err(plain)
}

fn authorized(
    url: &str,
    resolver: impl Resolver,
    scheme: Scheme,
    token: &str,
) -> Result<Value, &'static str> {
    let bytes = get(url, Some((scheme, token)), Kind::Json)
        .send(resolver)
        .map_err(plain)?;
    parse(&bytes, token)
}

pub(super) fn parse(bytes: &[u8], token: &str) -> Result<Value, &'static str> {
    let response: Value = serde_json::from_slice(bytes).map_err(|_| "Invalid JSON")?;
    // Don't forward a reflected credential header to the VM, even if
    // the server escaped characters in the JSON string.
    if response.to_string().contains(token) {
        return Err("Invalid response");
    }
    Ok(response)
}

fn request(url: &str, resolver: impl Resolver) -> Result<Value, &'static str> {
    let bytes = get(url, None, Kind::Json).send(resolver).map_err(plain)?;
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

impl Call<'_> {
    pub(super) fn send(self, resolver: impl Resolver) -> Result<Vec<u8>, Failure> {
        let (accept, limit) = match self.kind {
            Kind::Json => ("application/json", 64 * 1024),
            Kind::Image => ("image/png,image/jpeg,image/webp", 512 * 1024),
            Kind::Login => ("application/json", 128 * 1024),
            Kind::Any => ("*/*", 64 * 1024),
        };
        let mut request = ureq::http::Request::builder()
            .method(match self.method {
                Method::Get => "GET",
                Method::Post => "POST",
            })
            .uri(self.url)
            .header("Accept", accept)
            .header("User-Agent", "LumaNative");
        if let Some((scheme, token)) = self.token {
            let (name, value) = scheme.header(token);
            let Ok(mut header) = ureq::http::HeaderValue::from_str(&value) else {
                return Err("Invalid credential".into());
            };
            header.set_sensitive(true);
            request = request.header(name, header);
        }
        let agent = client(resolver);
        let reply = match (self.method, self.body) {
            (Method::Get, _) => agent.run(request.body(()).map_err(|_| "Invalid request")?),
            (Method::Post, body) => {
                if body.is_some() {
                    request = request.header("Content-Type", "application/json");
                }
                let body = body.unwrap_or_default();
                agent.run(request.body(body).map_err(|_| "Invalid request")?)
            }
        };
        let mut reply = reply.map_err(|error| match error {
            ureq::Error::StatusCode(401) if self.token.is_some() => Failure::Denied,
            ureq::Error::StatusCode(400 | 401 | 403) if self.kind == Kind::Login => Failure::Denied,
            ureq::Error::StatusCode(code) => Failure::Failed(format!("HTTP {code}")),
            _ => Failure::Offline,
        })?;
        if !reply.status().is_success() {
            return Err(Failure::Failed(format!("HTTP {}", reply.status().as_u16())));
        }
        reply
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(|_| TOO_LARGE.into())
    }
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
    fn only_approved_json_gets_attach_a_credential_and_reflections_are_rejected() {
        for (scheme, sent) in [
            (Scheme::Bearer, "authorization: bearer test-only\r\n"),
            (Scheme::Header("X-Api-Key"), "x-api-key: test-only\r\n"),
        ] {
            for (body, expected) in [
                (r#"{"total":3}"#, Ok(serde_json::json!({"total":3}))),
                (
                    r#"{"debug":"Bearer test\u002donly"}"#,
                    Err("Invalid response"),
                ),
            ] {
                assert_eq!(credential_request(scheme, sent, body), expected);
            }
        }
    }

    fn credential_request(
        scheme: Scheme<'static>,
        sent: &'static str,
        body: &'static str,
    ) -> Result<Value, &'static str> {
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
            let headers = String::from_utf8(bytes).unwrap().to_lowercase();
            assert!(headers.starts_with("get /metrics http/1.1\r\n"));
            assert!(headers.contains(sent));
            // The token travels in exactly one header.
            assert_eq!(headers.matches("test-only").count(), 1);
            write!(
                client,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        // Only the loopback fixture bypasses the public HTTPS and LAN checks.
        let result = authorized(&url, DefaultResolver::default(), scheme, "test-only");
        server.join().unwrap();
        result
    }

    #[test]
    fn images_carry_the_token_and_only_a_refused_one_reports_denied() {
        for (status, credential, expected) in [
            ("200 OK", true, Ok(b"png".to_vec())),
            ("401 Unauthorized", true, Err(Failure::Denied)),
            ("403 Forbidden", true, Err("HTTP 403".into())),
            ("401 Unauthorized", false, Err("HTTP 401".into())),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/poster", listener.local_addr().unwrap());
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
                let headers = String::from_utf8(bytes).unwrap().to_lowercase();
                assert_eq!(headers.contains("x-plex-token: test-only\r\n"), credential);
                write!(client, "HTTP/1.1 {status}\r\nContent-Length: 3\r\n\r\npng").unwrap();
            });
            let credential = credential.then_some((Scheme::Header("X-Plex-Token"), "test-only"));
            let result = get(&url, credential, Kind::Image).send(DefaultResolver::default());
            server.join().unwrap();
            assert_eq!(result, expected, "{status}");
        }
    }

    #[test]
    fn a_post_carries_its_json_body_and_tells_refusals_from_outages() {
        for (status, kind, expected) in [
            ("200 OK", Kind::Json, Ok(b"{}".to_vec())),
            ("401 Unauthorized", Kind::Json, Err(Failure::Denied)),
            ("403 Forbidden", Kind::Json, Err("HTTP 403".into())),
            ("403 Forbidden", Kind::Login, Err(Failure::Denied)),
            ("500 Error", Kind::Login, Err("HTTP 500".into())),
            ("307 Moved", Kind::Json, Err("HTTP 307".into())),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/token?app=1", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut client, _) = listener.accept().unwrap();
                client
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut text = String::new();
                let mut one = [0];
                while !text.ends_with("{\"a\":1}") {
                    client.read_exact(&mut one).unwrap();
                    text.push(one[0] as char);
                }
                let lower = text.to_lowercase();
                assert!(lower.starts_with("post /token?app=1 http/1.1\r\n"));
                assert!(lower.contains("content-type: application/json\r\n"));
                assert!(lower.contains("content-length: 7\r\n"));
                assert!(text.contains(": bearer test-only\r\n"));
                write!(
                    client,
                    "HTTP/1.1 {status}\r\nLocation: /other\r\nContent-Length: 2\r\n\r\n{{}}"
                )
                .unwrap();
            });
            let call = Call {
                url: &url,
                method: Method::Post,
                body: Some("{\"a\":1}".into()),
                token: Some((Scheme::Authorization("bearer"), "test-only")),
                kind,
            };
            let result = call.send(DefaultResolver::default());
            server.join().unwrap();
            assert_eq!(result, expected, "{status}");
        }
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", closed.local_addr().unwrap());
        drop(closed);
        let result = get(&url, None, Kind::Json).send(DefaultResolver::default());
        assert_eq!(result, Err(Failure::Offline));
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
                feed.fetch_authorized(url, false, Scheme::Bearer, "test-only"),
                Err("Invalid credential")
            );
        }
        assert_eq!(
            feed.fetch_authorized(&feed.url, false, Scheme::Bearer, "a\nb"),
            Err("Invalid credential")
        );
        // A public grant cannot serve a LAN feed and a LAN grant cannot serve a public one.
        assert_eq!(
            feed.fetch_authorized(&feed.url, true, Scheme::Bearer, "test-only"),
            Err("Invalid credential")
        );
        for name in [
            "Authorization",
            "Host",
            "Cookie",
            "X-",
            "X-Plex-",
            "X-Plex Token",
            "X-Plex_Token",
            "X-Plex-Token\r\nHost",
            "X-Ünicode",
        ] {
            let (url, token) = (feed.url.clone(), "test-only");
            assert!(!feed.authorizes(&url, false, Scheme::Header(name), token));
        }
        let scheme = Scheme::Header("X-Plex-Token");
        assert!(feed.authorizes(&feed.url, false, scheme, "test-only"));
    }

    #[test]
    fn lan_grants_require_a_lan_feed_and_a_literal_private_address() {
        let mut feed = crate::Feed {
            url: "http://192.168.1.10:32400/hubs/continueWatching".into(),
            lan: true,
            auth: Some("plex".into()),
            ..Default::default()
        };
        let scheme = Scheme::Header("X-Plex-Token");
        assert!(feed.authorizes(&feed.url, true, scheme, "test-only"));
        assert!(!feed.authorizes(&feed.url, false, scheme, "test-only"));
        feed.lan = false;
        assert!(!feed.authorizes(&feed.url, true, scheme, "test-only"));
        feed.lan = true;
        for url in [
            "http://plex.local:32400/library",
            "https://1-2-3-4.example.plex.direct:32400/library",
            "http://8.8.8.8/library",
        ] {
            feed.url = url.into();
            assert!(!feed.authorizes(url, true, scheme, "test-only"), "{url}");
        }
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
