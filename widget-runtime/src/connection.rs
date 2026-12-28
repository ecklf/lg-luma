//! One server and its read-only requests, declared by the script. The owner approves the
//! server and types its token on the TV. Lua never sees the token or picks another host.
use super::{
    Scheme,
    feed::{self, CheckedResolver},
    invalid, valid_key, validate_url,
};
use mlua::{Result, Table, Value as LuaValue};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, fmt::Write};
use ureq::http::Uri;

/// The newest manifest this runtime understands. Raise it with each field scripts rely on.
pub const SDK: u32 = 2;
const JSON: usize = 3;
const IMAGES: usize = 2;
const QUERY: usize = 16;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Server {
    /// A private IPv4 address typed on the TV, never part of the script or its export.
    Lan,
    /// A public HTTPS origin named by the script.
    Fixed(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    pub server: Server,
    /// An `X-` header carrying the bare token. Without it, `Authorization: Bearer`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
}

// A misspelled option must not silently change what the owner is asked to approve.
fn only(table: &Table, keys: &[&str]) -> Result<()> {
    table.for_each::<LuaValue, LuaValue>(|key, _| match &key {
        LuaValue::String(name) if keys.iter().any(|k| name.as_bytes() == k.as_bytes()) => Ok(()),
        _ => Err(invalid(&format!("Expected only {}", keys.join(", ")))),
    })
}

/// `https://host[:port]`, or a private `http(s)://ipv4[:port]` whose scheme may be omitted.
pub fn origin(text: &str, lan: bool) -> Option<String> {
    let text = text.trim();
    let url = if lan && !text.contains("://") {
        format!("http://{text}")
    } else {
        text.to_owned()
    };
    if !validate_url(&url, lan) {
        return None;
    }
    let uri = url.parse::<Uri>().ok()?;
    if !matches!(uri.path(), "" | "/") || uri.query().is_some() {
        return None;
    }
    let host = uri.authority()?.as_str().to_ascii_lowercase();
    Some(format!("{}://{host}", uri.scheme_str()?))
}

impl Connection {
    pub(super) fn parse(widget: &Table) -> Result<Option<Self>> {
        let sdk = widget.raw_get::<Option<u32>>("sdk")?.unwrap_or(1);
        if !(1..=SDK).contains(&sdk) {
            return Err(invalid(&format!(
                "This widget needs SDK {sdk}. This Luma supports up to {SDK}"
            )));
        }
        let Some(table) = widget.raw_get::<Option<Table>>("connection")? else {
            if !widget.raw_get::<LuaValue>("requests")?.is_nil() {
                return Err(invalid("requests need a connection"));
            }
            return Ok(None);
        };
        // Older versions ignore unknown fields, so make every such script say what it needs.
        if sdk < 2 {
            return Err(invalid("A connection needs sdk = 2"));
        }
        only(&table, &["server", "token"])?;
        let server = table.raw_get::<String>("server")?;
        let server = if server == "lan" {
            Server::Lan
        } else if origin(&server, false).as_ref() == Some(&server) {
            Server::Fixed(server)
        } else {
            return Err(invalid(
                "server must be \"lan\" or a public https://host without a path",
            ));
        };
        let header = match table.raw_get::<LuaValue>("token")? {
            LuaValue::String(kind) if kind.as_bytes() == b"bearer" => None,
            LuaValue::Table(token) => {
                only(&token, &["header"])?;
                let name = token.raw_get::<String>("header")?;
                if !Scheme::Header(&name).valid() {
                    return Err(invalid("The token header must be a plain X- name"));
                }
                Some(name)
            }
            _ => {
                return Err(invalid(
                    "token must be \"bearer\" or {header = \"X-Api-Key\"}",
                ));
            }
        };
        Ok(Some(Self { server, header }))
    }

    pub fn lan(&self) -> bool {
        self.server == Server::Lan
    }

    pub fn scheme(&self) -> Scheme<'_> {
        self.header
            .as_deref()
            .map_or(Scheme::Bearer, Scheme::Header)
    }

    /// Whether a server approved earlier is still the one this script asks for.
    pub fn accepts(&self, server: &str) -> bool {
        match &self.server {
            Server::Lan => origin(server, true).as_deref() == Some(server),
            Server::Fixed(fixed) => fixed == server,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    // Path and encoded query only. The host prepends the approved server.
    target: String,
    pub refresh: Option<u32>,
    pub image: bool,
}

fn encode(text: &str, url: &mut String) {
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            url.push(byte as char);
        } else {
            write!(url, "%{byte:02X}").unwrap();
        }
    }
}

fn target(request: &Table) -> Result<String> {
    let mut target = request.raw_get::<String>("path")?;
    if !target.starts_with('/') || target.contains('?') {
        return Err(invalid(
            "path must start with / and leave the query to query",
        ));
    }
    if let Some(table) = request.raw_get::<Option<Table>>("query")? {
        let mut query = BTreeMap::new();
        table.for_each::<String, LuaValue>(|key, value| {
            let value = match value {
                LuaValue::String(s) => s.to_str()?.to_owned(),
                LuaValue::Integer(n) => n.to_string(),
                LuaValue::Number(n) if n.is_finite() => n.to_string(),
                LuaValue::Boolean(b) => b.to_string(),
                _ => return Err(invalid("Query values are strings, numbers or booleans")),
            };
            query.insert(key, value);
            if query.len() > QUERY {
                return Err(invalid("Use at most 16 query values"));
            }
            Ok(())
        })?;
        for (i, (key, value)) in query.iter().enumerate() {
            target.push(if i == 0 { '?' } else { '&' });
            encode(key, &mut target);
            target.push('=');
            encode(value, &mut target);
        }
    }
    // Any public host works here: only the path and query are being checked.
    if !validate_url(&format!("https://example.org{target}"), false) {
        return Err(invalid("Invalid path or query"));
    }
    Ok(target)
}

pub(super) fn requests(table: Table) -> Result<BTreeMap<String, Request>> {
    let mut requests = BTreeMap::new();
    let mut images = 0;
    table.for_each::<String, Table>(|name, request| {
        only(&request, &["path", "query", "refresh", "image"])?;
        let refresh = request.raw_get::<Option<u32>>("refresh")?;
        if !valid_key(&name) || !refresh.is_none_or(|s| (60..=86400).contains(&s)) {
            return Err(invalid(
                "Name each request with letters, digits or _ and refresh it every 60..86400 seconds",
            ));
        }
        let image = request.raw_get::<Option<bool>>("image")?.unwrap_or(false);
        images += usize::from(image);
        let target = target(&request)?;
        requests.insert(
            name,
            Request {
                target,
                refresh,
                image,
            },
        );
        if images > IMAGES || requests.len() - images > JSON {
            return Err(invalid("Declare at most 3 JSON and 2 image requests"));
        }
        Ok(())
    })?;
    Ok(requests)
}

/// Built by the host from private storage for one request. No Debug, so no token in logs.
pub struct Access<'a> {
    pub server: &'a str,
    pub lan: bool,
    pub scheme: Scheme<'a>,
    pub token: &'a str,
}

impl Access<'_> {
    fn url(&self, request: &Request) -> std::result::Result<String, &'static str> {
        let url = format!("{}{}", self.server, request.target);
        // Without the leading slash, a target could extend the host name.
        if request.target.starts_with('/')
            && origin(self.server, self.lan).as_deref() == Some(self.server)
            && self.scheme.valid()
            && feed::valid_token(self.token)
            && validate_url(&url, self.lan)
        {
            Ok(url)
        } else {
            Err("Invalid connection")
        }
    }

    pub fn json(&self, request: &Request) -> std::result::Result<Value, &'static str> {
        let resolver = CheckedResolver(self.lan);
        feed::authorized(&self.url(request)?, resolver, self.scheme, self.token)
    }

    pub fn image(&self, request: &Request) -> std::result::Result<Vec<u8>, &'static str> {
        let resolver = CheckedResolver(self.lan);
        feed::image(
            &self.url(request)?,
            resolver,
            Some((self.scheme, self.token)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(target: &str) -> Request {
        Request {
            target: target.into(),
            refresh: None,
            image: false,
        }
    }

    #[test]
    fn servers_are_bare_origins_and_lan_addresses_are_private() {
        for (text, lan, expected) in [
            (
                "https://api.example.org",
                false,
                Some("https://api.example.org"),
            ),
            (
                "https://API.example.org:8443/",
                false,
                Some("https://api.example.org:8443"),
            ),
            (
                " 192.168.1.10:8989 ",
                true,
                Some("http://192.168.1.10:8989"),
            ),
            ("https://10.0.0.2/", true, Some("https://10.0.0.2")),
            ("http://api.example.org", false, None),
            ("https://api.example.org/v1", false, None),
            ("https://api.example.org?x=1", false, None),
            ("https://user@api.example.org", false, None),
            ("https://192.168.1.10", false, None),
            ("8.8.8.8", true, None),
            ("127.0.0.1:80", true, None),
            ("plex.local:32400", true, None),
            ("192.168.1.10/api", true, None),
            ("", true, None),
            ("", false, None),
        ] {
            assert_eq!(origin(text, lan).as_deref(), expected, "{text}");
        }
    }

    #[test]
    fn a_request_never_leaves_the_approved_server() {
        let access = |server, lan, scheme, token| Access {
            server,
            lan,
            scheme,
            token,
        };
        let queue = request("/api/v3/queue?pageSize=20");
        let sonarr = Scheme::Header("X-Api-Key");
        let server = "http://192.168.1.10:8989";
        assert_eq!(
            access(server, true, sonarr, "test-only")
                .url(&queue)
                .unwrap(),
            "http://192.168.1.10:8989/api/v3/queue?pageSize=20"
        );
        // A target cannot extend the host, even if one bypassed the parser.
        let public = access(
            "https://api.example.org",
            false,
            Scheme::Bearer,
            "test-only",
        );
        assert!(public.url(&request("/@evil.example/")).is_ok());
        for target in [
            "",
            "@evil.example/",
            ".evil.example/",
            ":8443/",
            "/a#b",
            "/a\\b",
        ] {
            assert!(public.url(&request(target)).is_err(), "{target}");
        }
        for invalid in [
            access(server, false, sonarr, "test-only"),
            access("https://api.example.org", true, sonarr, "test-only"),
            access("http://192.168.1.10:8989/", true, sonarr, "test-only"),
            access(server, true, Scheme::Header("Cookie"), "test-only"),
            access(server, true, sonarr, ""),
            access(server, true, sonarr, "a\r\nHost: evil"),
        ] {
            assert_eq!(invalid.url(&queue), Err("Invalid connection"));
        }
    }
}
