//! One server and the requests a script makes to it. The owner approves the server and
//! signs in on the TV. Lua never sees a token or typed secret, or picks another host.
use super::{
    Live, Message, Method, Scheme,
    feed::{self, CheckedResolver, Failure},
    invalid, label,
    login::{Login, at, same},
    valid_key, validate_url,
};
use mlua::{Result, Table, Value as LuaValue};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fmt::Write,
    hash::{DefaultHasher, Hash, Hasher},
    net::SocketAddrV4,
    ops::RangeInclusive,
};
use ureq::http::Uri;

/// The newest manifest this runtime understands. Raise it at most once per release, with the
/// first field that scripts rely on.
pub const SDK: u32 = 1;
const JSON: usize = 8;
const IMAGES: usize = 6;
const QUERY: usize = 16;
const BODY: usize = 8 * 1024;
const REFRESH: RangeInclusive<u32> = 60..=30 * 86400;

/// Values only the host knows, such as the chosen account. Requests name them as `"{name}"`.
pub type Values = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Server {
    /// A private IPv4 address typed on the TV, never part of the script or its export.
    Lan,
    /// A public HTTPS origin named by the script.
    Fixed(String),
}

/// How to talk to the server, if not over HTTP and WebSockets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Mqtt,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    pub server: Server,
    /// An MQTT broker needs a username and password each time, so the TV keeps both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    protocol: Option<Protocol>,
    /// An `X-` header carrying the bare token instead of `Authorization`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    /// The word before the token in `Authorization`, if not `Bearer`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheme: Option<String>,
    /// Exchange typed details for a session. Without it, the owner types a token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<Box<Login>>,
    // Some services report failures inside a successful reply.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    accept: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    expired: BTreeMap<String, Vec<Value>>,
    // Where such a reply explains itself, for the viewer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

// A misspelled option must not silently change what the owner is asked to approve.
pub(super) fn only(table: &Table, keys: &[&str]) -> Result<()> {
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

// Bounded in depth and size, so a script cannot exhaust the host's stack or memory.
pub(super) fn json(value: LuaValue, depth: usize, left: &mut usize) -> Result<Value> {
    *left = left
        .checked_sub(1)
        .ok_or_else(|| invalid("Too many values for a request, message or ctx.live"))?;
    Ok(match value {
        // JSON's null stays what it is on the way through a script.
        LuaValue::LightUserData(null) if null.0.is_null() => Value::Null,
        LuaValue::Boolean(b) => b.into(),
        LuaValue::Integer(i) => i.into(),
        LuaValue::Number(n) if n.is_finite() => n.into(),
        LuaValue::String(s) => s.to_str()?.to_owned().into(),
        LuaValue::Table(table) if depth > 0 => {
            let len = table.raw_len();
            if len == 0 {
                let mut map = serde_json::Map::new();
                table.for_each::<LuaValue, LuaValue>(|key, value| {
                    let LuaValue::String(key) = key else {
                        return Err(invalid("Tables are lists or have text keys"));
                    };
                    map.insert(key.to_str()?.to_owned(), json(value, depth - 1, left)?);
                    Ok(())
                })?;
                Value::Object(map)
            } else {
                super::layout::keys(&table, len, &[])?;
                (1..=len)
                    .map(|i| json(table.raw_get(i)?, depth - 1, left))
                    .collect::<Result<_>>()?
            }
        }
        _ => {
            return Err(invalid(
                "Values are text, numbers, booleans or shallow tables",
            ));
        }
    })
}

pub(super) fn scalar(value: LuaValue) -> Result<Value> {
    json(value, 0, &mut 1)
}

pub(super) fn path(text: &str) -> bool {
    text.len() <= 128 && text.split('.').all(|part| !part.is_empty()) && !text.contains(' ')
}

pub(super) fn reply_path(table: &Table, key: &str) -> Result<String> {
    let text = table.raw_get::<String>(key)?;
    if !path(&text) {
        return Err(invalid(&format!("{key} must name a field in the reply")));
    }
    Ok(text)
}

/// A reason from outside, as one short line of plain text for the card.
pub(super) fn one_line(text: &str) -> Option<String> {
    let text: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}'))
        .take(80)
        .collect();
    (!text.is_empty()).then_some(text)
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
            for key in ["requests", "live", "update"] {
                if !widget.raw_get::<LuaValue>(key)?.is_nil() {
                    return Err(invalid(&format!("{key} need a connection")));
                }
            }
            return Ok(None);
        };
        if let Some(protocol) = table.raw_get::<Option<String>>("protocol")? {
            return Self::broker(&table, &protocol).map(Some);
        }
        only(
            &table,
            &["server", "token", "login", "accept", "expired", "message"],
        )?;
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
        let (mut header, mut scheme) = (None, None);
        match table.raw_get::<LuaValue>("token")? {
            LuaValue::String(kind) if kind.as_bytes() == b"bearer" => {}
            LuaValue::Table(token) => {
                only(&token, &["header", "authorization"])?;
                header = token.raw_get::<Option<String>>("header")?;
                scheme = token.raw_get::<Option<String>>("authorization")?;
                if header.is_some() == scheme.is_some() {
                    return Err(invalid("token needs either header or authorization"));
                }
            }
            _ => {
                return Err(invalid(
                    "token must be \"bearer\", {header = \"X-Api-Key\"} or {authorization = \"Token\"}",
                ));
            }
        }
        let mut accept = BTreeMap::new();
        if let Some(rules) = table.raw_get::<Option<Table>>("accept")? {
            rules.for_each::<String, LuaValue>(|key, value| {
                accept.insert(key, scalar(value)?);
                Ok(())
            })?;
        }
        let mut expired = BTreeMap::new();
        if let Some(rules) = table.raw_get::<Option<Table>>("expired")? {
            rules.for_each::<String, Table>(|key, values| {
                let values = (1..=values.raw_len().min(33))
                    .map(|i| scalar(values.raw_get(i)?))
                    .collect::<Result<Vec<_>>>()?;
                if !(1..=32).contains(&values.len()) {
                    return Err(invalid("expired lists 1..32 values per reply field"));
                }
                expired.insert(key, values);
                Ok(())
            })?;
        }
        if accept.len() + expired.len() > 8
            || !accept.keys().chain(expired.keys()).all(|key| path(key))
        {
            return Err(invalid("accept and expired name up to 8 reply fields"));
        }
        let connection = Self {
            server,
            protocol: None,
            header,
            scheme,
            login: table
                .raw_get::<Option<Table>>("login")?
                .map(|table| Login::parse(table).map(Box::new))
                .transpose()?,
            accept,
            expired,
            message: match table.raw_get::<LuaValue>("message")? {
                LuaValue::Nil => None,
                _ => Some(reply_path(&table, "message")?),
            },
        };
        if !connection.scheme().valid() {
            return Err(invalid(
                "The token needs a plain X- header or a plain authorization word",
            ));
        }
        Ok(Some(connection))
    }

    fn broker(table: &Table, protocol: &str) -> Result<Self> {
        only(table, &["server", "protocol"])?;
        if protocol != "mqtt" || table.raw_get::<String>("server")? != "lan" {
            return Err(invalid(
                "Use {server = \"lan\", protocol = \"mqtt\"} for an MQTT broker",
            ));
        }
        Ok(Self {
            server: Server::Lan,
            protocol: Some(Protocol::Mqtt),
            header: None,
            scheme: None,
            login: None,
            accept: BTreeMap::new(),
            expired: BTreeMap::new(),
            message: None,
        })
    }

    pub fn mqtt(&self) -> bool {
        self.protocol == Some(Protocol::Mqtt)
    }

    pub fn lan(&self) -> bool {
        self.server == Server::Lan
    }

    pub fn scheme(&self) -> Scheme<'_> {
        match (&self.header, &self.scheme) {
            (Some(name), _) => Scheme::Header(name),
            (_, Some(word)) => Scheme::Authorization(word),
            _ => Scheme::Bearer,
        }
    }

    /// The server as it is saved, from what the owner typed if the script leaves it to them.
    pub fn address(&self, typed: &str) -> Option<String> {
        match &self.server {
            Server::Fixed(server) => Some(server.clone()),
            Server::Lan if self.mqtt() => {
                let typed = typed.trim().trim_start_matches("mqtt://");
                let broker = typed
                    .parse::<SocketAddrV4>()
                    .or_else(|_| typed.parse().map(|ip| SocketAddrV4::new(ip, 1883)))
                    .ok()?;
                (broker.ip().is_private() && broker.port() != 0).then(|| format!("mqtt://{broker}"))
            }
            Server::Lan => origin(typed, true),
        }
    }

    /// Whether a server approved earlier is still the one this script asks for.
    pub fn accepts(&self, server: &str) -> bool {
        self.address(server).as_deref() == Some(server)
    }

    /// Whether this reply or message says that the session is over.
    pub(super) fn over(&self, reply: &Value) -> bool {
        self.expired.iter().any(|(path, values)| {
            at(reply, path).is_some_and(|found| values.iter().any(|value| same(found, value)))
        })
    }

    /// Apply the script's rules for failures inside a successful reply.
    pub(super) fn check(&self, reply: &Value) -> std::result::Result<(), Failure> {
        if self.over(reply) {
            return Err(Failure::Denied);
        }
        let accepted = self
            .accept
            .iter()
            .all(|(path, value)| at(reply, path).is_some_and(|found| same(found, value)));
        if accepted {
            Ok(())
        } else {
            let reason = self.explanation(reply);
            Err(Failure::Failed(
                reason.unwrap_or_else(|| "Request refused".into()),
            ))
        }
    }

    /// The service's own words.
    pub(super) fn explanation(&self, reply: &Value) -> Option<String> {
        one_line(at(reply, self.message.as_ref()?)?.as_str()?)
    }

    // Values a data request may name. Typed sign-in details are never among them.
    fn known(&self) -> Vec<&str> {
        self.login
            .as_ref()
            .map_or_else(Vec::new, |login| login.kept())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    // The host prepends the approved server and fills in placeholders.
    path: String,
    method: Method,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    query: Values,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    body: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub image: bool,
}

/// Where a script declares a request, which decides what it may do.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Purpose {
    /// Sent without anyone asking, so it must not change or delete anything.
    Load,
    /// Like `Load`, with what the owner typed.
    Login,
    /// Sent when the viewer presses OK.
    Press,
}

/// A whole string `"{name}"`, or `"{name:sha256}"` for its lowercase hex SHA-256.
fn placeholder(value: &Value) -> Option<(&str, bool)> {
    let inner = value.as_str()?.strip_prefix('{')?.strip_suffix('}')?;
    let (name, hash) = inner
        .strip_suffix(":sha256")
        .map_or((inner, false), |name| (name, true));
    valid_key(name).then_some((name, hash))
}

pub(super) fn names(value: &Value, known: &[&str], hashes: bool) -> bool {
    if let Some((name, hash)) = placeholder(value) {
        return known.contains(&name) && (hashes || !hash);
    }
    match value {
        Value::Object(map) => map.values().all(|v| names(v, known, hashes)),
        Value::Array(items) => items.iter().all(|v| names(v, known, hashes)),
        _ => true,
    }
}

// An absent value removes its field, e.g. an optional user ID the service did not return.
pub(super) fn fill(value: &Value, values: &Values) -> Option<Value> {
    if let Some((name, hash)) = placeholder(value) {
        let found = values.get(name).filter(|v| !v.is_null())?;
        return Some(if hash {
            super::login::sha256(found.as_str()?).into()
        } else {
            found.clone()
        });
    }
    Some(match value {
        Value::Object(map) => map
            .iter()
            .filter_map(|(key, v)| Some((key.clone(), fill(v, values)?)))
            .collect(),
        Value::Array(items) => items.iter().filter_map(|v| fill(v, values)).collect(),
        other => other.clone(),
    })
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

impl Request {
    /// `known` lists the placeholders this request may use. Only a login may hash one.
    pub(super) fn parse(table: &Table, purpose: Purpose, known: &[&str]) -> Result<Self> {
        let method = match table.raw_get::<Option<String>>("method")? {
            Some(name) => Method::parse(&name)
                .ok_or_else(|| invalid("method is GET, HEAD, POST, PUT, PATCH, DELETE or QUERY"))?,
            None if purpose == Purpose::Load => Method::Get,
            None => Method::Post,
        };
        if purpose != Purpose::Press
            && !matches!(method, Method::Get | Method::Post | Method::Query)
        {
            return Err(invalid(
                "Loading data takes GET, POST or QUERY. The other methods need a button",
            ));
        }
        let path = table.raw_get::<String>("path")?;
        if !path.starts_with('/') || path.contains('?') {
            return Err(invalid(
                "path must start with / and leave the query to query",
            ));
        }
        let mut query = Values::new();
        if let Some(entries) = table.raw_get::<Option<Table>>("query")? {
            entries.for_each::<String, LuaValue>(|key, value| {
                query.insert(key, scalar(value)?);
                if query.len() > QUERY {
                    return Err(invalid("Use at most 16 query values"));
                }
                Ok(())
            })?;
        }
        let body = table
            .raw_get::<Option<Table>>("body")?
            .map(|body| json(LuaValue::Table(body), 6, &mut 256))
            .transpose()?;
        if body.is_some() && matches!(method, Method::Get | Method::Head) {
            return Err(invalid("GET and HEAD have no body. Use query"));
        }
        if body.is_none() && method == Method::Query {
            return Err(invalid("QUERY needs a body"));
        }
        if body.as_ref().is_some_and(|b| b.to_string().len() > BODY) {
            return Err(invalid("A request body allows at most 8 KiB"));
        }
        if !query
            .values()
            .chain(body.as_ref())
            .all(|v| names(v, known, purpose == Purpose::Login))
        {
            return Err(invalid(&format!(
                "Unknown placeholder. This request knows {}",
                if known.is_empty() {
                    "none".into()
                } else {
                    known.join(", ")
                }
            )));
        }
        let request = Self {
            path,
            method,
            query,
            body,
            refresh: None,
            image: false,
        };
        // Any public host works here: only the path and query are being checked.
        if request
            .url("https://example.org", false, &Values::new())
            .is_none()
        {
            return Err(invalid("Invalid path or query"));
        }
        Ok(request)
    }

    /// Two requests with the same identity share a reply, whatever the script calls them.
    pub fn identity(&self) -> String {
        serde_json::json!([self.method, self.path, self.query, self.body, self.image]).to_string()
    }

    pub(super) fn url(&self, server: &str, lan: bool, values: &Values) -> Option<String> {
        // Without the leading slash, a path could extend the host name.
        if !self.path.starts_with('/') || origin(server, lan).as_deref() != Some(server) {
            return None;
        }
        let mut url = format!("{server}{}", self.path);
        let mut separator = '?';
        for (key, value) in &self.query {
            let Some(value) = fill(value, values) else {
                continue;
            };
            url.push(separator);
            separator = '&';
            encode(key, &mut url);
            url.push('=');
            encode(value.as_str().unwrap_or(&value.to_string()), &mut url);
        }
        validate_url(&url, lan).then_some(url)
    }

    #[cfg(test)]
    pub(super) fn filled(&self, server: &str, values: &Values) -> (String, Value) {
        let body = self.body.as_ref().and_then(|body| fill(body, values));
        let url = self.url(server, false, values).unwrap();
        (url, body.unwrap_or_default())
    }

    pub(super) fn send(
        &self,
        server: &str,
        lan: bool,
        values: &Values,
        token: Option<(Scheme, &str)>,
        kind: feed::Kind,
    ) -> std::result::Result<Vec<u8>, Failure> {
        let url = self.url(server, lan, values).ok_or("Invalid request")?;
        let body = self.body.as_ref().and_then(|body| fill(body, values));
        feed::Call {
            url: &url,
            method: self.method,
            body: body.map(|b| b.to_string()),
            token,
            kind,
        }
        .send(CheckedResolver(lan))
    }
}

/// What a button sends once the viewer presses OK on it.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Request(Request),
    /// Sent over the open connection.
    Message(Message),
}

impl Command {
    pub(super) fn parse(connection: &Connection, entry: &Table) -> Result<Self> {
        let known = connection.known();
        let mqtt = connection.mqtt();
        if mqtt || !entry.raw_get::<LuaValue>("message")?.is_nil() {
            only(entry, &["topic", "message"])?;
            Message::parse(entry, mqtt, &known).map(Self::Message)
        } else {
            only(entry, &["path", "method", "query", "body"])?;
            Request::parse(entry, Purpose::Press, &known).map(Self::Request)
        }
    }

    /// Tells two commands apart without showing what they send.
    pub(super) fn key(&self) -> String {
        let mut hash = DefaultHasher::new();
        format!("{self:?}").hash(&mut hash);
        format!(":{:016x}", hash.finish())
    }
}

/// What a connected script wants now: named requests and a live connection.
#[derive(Default)]
pub struct Plan {
    pub requests: BTreeMap<String, Request>,
    pub live: Option<Live>,
    /// `ctx.live` with the new messages applied.
    pub state: Value,
    /// Why the script gave up on the connection, such as an unknown device.
    pub refused: Option<String>,
}

pub(super) fn named(name: &str) -> Result<()> {
    if valid_key(name) {
        Ok(())
    } else {
        Err(invalid(
            "Name each request with up to 32 letters, digits or _, starting with a letter",
        ))
    }
}

impl Plan {
    pub(super) fn parse(
        connection: &Connection,
        requests: Option<Table>,
        live: Option<Table>,
    ) -> Result<Self> {
        let known = connection.known();
        let mqtt = connection.mqtt();
        if mqtt && requests.is_some() {
            return Err(invalid("An MQTT connection has live topics, not requests"));
        }
        let mut plan = Self::default();
        let mut images = 0;
        if let Some(table) = requests {
            table.for_each::<String, Table>(|name, entry| {
                named(&name)?;
                only(
                    &entry,
                    &["path", "method", "query", "body", "refresh", "image"],
                )?;
                let mut request = Request::parse(&entry, Purpose::Load, &known)?;
                request.refresh = entry.raw_get("refresh")?;
                request.image = entry.raw_get::<Option<bool>>("image")?.unwrap_or(false);
                if !request.refresh.is_none_or(|s| REFRESH.contains(&s)) {
                    return Err(invalid("refresh allows 60..2592000 seconds"));
                }
                images += usize::from(request.image);
                plan.requests.insert(name, request);
                if images > IMAGES || plan.requests.len() - images > JSON {
                    return Err(invalid("Declare at most 8 JSON and 6 image requests"));
                }
                Ok(())
            })?;
        }
        plan.live = live
            .map(|table| Live::parse(connection, &table, &known))
            .transpose()?;
        Ok(plan)
    }
}

/// Built by the host from private storage for one request. No Debug, so no token in logs.
pub struct Access<'a> {
    pub connection: &'a Connection,
    pub server: &'a str,
    pub token: &'a str,
    /// Only for MQTT, whose password is the token.
    pub username: Option<&'a str>,
    pub values: &'a Values,
}

impl Access<'_> {
    fn send(&self, request: &Request, kind: feed::Kind) -> std::result::Result<Vec<u8>, Failure> {
        if !self.connection.accepts(self.server) || !feed::valid_token(self.token) {
            return Err("Invalid connection".into());
        }
        let token = Some((self.connection.scheme(), self.token));
        request.send(self.server, self.connection.lan(), self.values, token, kind)
    }

    pub fn json(&self, request: &Request) -> std::result::Result<Value, Failure> {
        let bytes = self.send(request, feed::Kind::Json)?;
        let reply = feed::parse(&bytes, self.token)?;
        self.connection.check(&reply)?;
        Ok(reply)
    }

    pub fn image(&self, request: &Request) -> std::result::Result<Vec<u8>, Failure> {
        self.send(request, feed::Kind::Image)
    }

    /// Only for a row the viewer activated. A reply is checked but never reaches Lua.
    pub fn act(&self, request: &Request) -> bool {
        self.send(request, feed::Kind::Any).is_ok_and(|bytes| {
            request.method == Method::Head
                || self.connection.accept.is_empty() && self.connection.expired.is_empty()
                || serde_json::from_slice(&bytes)
                    .is_ok_and(|reply| self.connection.check(&reply).is_ok())
        })
    }
}

pub(super) fn short(value: String) -> Result<String> {
    label(value, 48)
}

#[cfg(test)]
mod tests;
