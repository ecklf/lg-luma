//! Exchange details typed on the TV for a session, as the script describes it. Only the
//! host sees the details and replies. The details are dropped as soon as this returns.
use super::{
    Connection, Failure, Method, Request, Scheme,
    connection::{Values, only, reply_path, short},
    feed, invalid, valid_key,
};
use mlua::{Result, Table};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

const FIELDS: usize = 6;
const CHOICES: usize = 50;
const MAX_AGE: u64 = 400 * 86400;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoginKind {
    Text,
    Email,
    Password,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoginField {
    pub key: String,
    /// Luma has its own translated labels for email and password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub kind: LoginKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Accounts {
    request: Request,
    list: String,
    id: String,
    name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Login {
    pub fields: Vec<LoginField>,
    request: Request,
    token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expires: Option<String>,
    // Name in later requests -> field in the login reply, e.g. a user ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    keep: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    accounts: Option<Accounts>,
}

/// Follow a dotted path through nested reply objects.
pub(super) fn at<'a>(reply: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(reply, |value, key| value.get(key))
}

// Some services send the same code as a number in one reply and as text in another.
fn plain(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

pub(super) fn same(a: &Value, b: &Value) -> bool {
    plain(a).is_some_and(|a| Some(a) == plain(b))
}

pub(super) fn sha256(text: &str) -> String {
    use ring::digest::{SHA256, digest};
    digest(&SHA256, text.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// Kept values are identifiers, not documents.
fn identifier(value: &Value) -> bool {
    match value {
        Value::Number(_) => true,
        Value::String(s) => (1..=128).contains(&s.len()) && !s.contains(char::is_control),
        _ => false,
    }
}

impl Login {
    pub(super) fn parse(table: Table) -> Result<Self> {
        only(
            &table,
            &["fields", "request", "token", "expires", "keep", "accounts"],
        )?;
        let list = table.raw_get::<Table>("fields")?;
        if !(1..=FIELDS).contains(&list.raw_len()) {
            return Err(invalid("A login has 1..6 fields"));
        }
        let mut fields: Vec<LoginField> = Vec::new();
        for i in 1..=list.raw_len() {
            let entry: Table = list.raw_get(i)?;
            only(&entry, &["key", "label", "type"])?;
            let key = entry.raw_get::<String>("key")?;
            if !valid_key(&key) || fields.iter().any(|f| f.key == key) {
                return Err(invalid("Invalid or duplicate login field"));
            }
            let kind = match entry.raw_get::<Option<String>>("type")?.as_deref() {
                None | Some("text") => LoginKind::Text,
                Some("email") => LoginKind::Email,
                Some("password") => LoginKind::Password,
                _ => return Err(invalid("A login field is text, email or password")),
            };
            let label = entry
                .raw_get::<Option<String>>("label")?
                .map(short)
                .transpose()?;
            if label.is_none() && kind == LoginKind::Text {
                return Err(invalid("A text login field needs a label"));
            }
            fields.push(LoginField { key, label, kind });
        }
        let typed: Vec<_> = fields.iter().map(|f| f.key.as_str()).collect();
        let exchange = table.raw_get::<Table>("request")?;
        only(&exchange, &["path", "method", "query", "body"])?;
        let request = Request::parse(&exchange, Method::Post, &typed, true)?;
        let expires = match table.raw_get::<mlua::Value>("expires")? {
            mlua::Value::Nil => None,
            _ => Some(reply_path(&table, "expires")?),
        };
        let mut keep = BTreeMap::new();
        if let Some(names) = table.raw_get::<Option<Table>>("keep")? {
            names.for_each::<String, String>(|name, _| {
                if !valid_key(&name)
                    || matches!(name.as_str(), "account" | "token")
                    || keep.len() == 4
                {
                    return Err(invalid(
                        "keep names up to 4 values, but not account or token",
                    ));
                }
                keep.insert(name.clone(), reply_path(&names, &name)?);
                Ok(())
            })?;
        }
        let accounts = table
            .raw_get::<Option<Table>>("accounts")?
            .map(|table| {
                only(&table, &["request", "list", "id", "name"])?;
                let entry = table.raw_get::<Table>("request")?;
                only(&entry, &["path", "method", "query", "body"])?;
                let known: Vec<_> = keep.keys().map(String::as_str).collect();
                Ok::<_, mlua::Error>(Accounts {
                    request: Request::parse(&entry, Method::Get, &known, false)?,
                    list: reply_path(&table, "list")?,
                    id: reply_path(&table, "id")?,
                    name: reply_path(&table, "name")?,
                })
            })
            .transpose()?;
        Ok(Self {
            token: reply_path(&table, "token")?,
            fields,
            request,
            expires,
            keep,
            accounts,
        })
    }

    pub(super) fn kept(&self) -> Vec<&str> {
        self.keep
            .keys()
            .map(String::as_str)
            .chain(self.accounts.as_ref().map(|_| "account"))
            .collect()
    }
}

/// What the TV may save. No Debug, so the token cannot reach a log.
pub struct Session {
    pub token: String,
    pub expires: Option<i64>,
    pub values: Values,
}

pub struct Choice {
    pub id: Value,
    pub name: String,
}

/// Reasons come from the server, if it gave one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInError {
    /// Something typed is missing or cannot be right. Nothing was sent.
    Invalid,
    Rejected(Option<String>),
    /// The sign-in worked, but there is no account to choose.
    Empty,
    Unavailable(Option<String>),
}

impl Connection {
    /// Run on a worker, only after the owner pressed OK on the TV.
    pub fn sign_in(
        &self,
        server: &str,
        typed: &BTreeMap<String, String>,
        now: i64,
    ) -> std::result::Result<(Session, Vec<Choice>), SignInError> {
        if !self.accepts(server) {
            return Err(SignInError::Invalid);
        }
        self.sign_in_with(typed, now, |request, values, token| {
            let bytes = request.send(server, self.lan(), values, token, feed::Kind::Login)?;
            serde_json::from_slice(&bytes).map_err(|_| "Invalid JSON".into())
        })
    }

    fn sign_in_with(
        &self,
        typed: &BTreeMap<String, String>,
        now: i64,
        mut send: impl FnMut(
            &Request,
            &Values,
            Option<(Scheme, &str)>,
        ) -> std::result::Result<Value, Failure>,
    ) -> std::result::Result<(Session, Vec<Choice>), SignInError> {
        use SignInError::*;
        let login = self.login.as_ref().ok_or(Invalid)?;
        let mut details = Values::new();
        for field in &login.fields {
            let text = typed.get(&field.key).map_or("", String::as_str);
            // Spaces can be part of a password, but not around an address or key.
            let text = if field.kind == LoginKind::Password {
                text
            } else {
                text.trim()
            };
            let address = || {
                !text.contains(char::is_whitespace)
                    && text.split_once('@').is_some_and(|(user, host)| {
                        !user.is_empty() && !host.is_empty() && !host.contains('@')
                    })
            };
            if text.trim().is_empty()
                || text.len() > 1024
                || text.contains(char::is_control)
                || (field.kind == LoginKind::Email && !address())
            {
                return Err(Invalid);
            }
            details.insert(field.key.clone(), text.into());
        }
        let failed = |failure| match failure {
            Failure::Denied => Rejected(None),
            Failure::Offline => Unavailable(None),
            Failure::Failed(reason) => Unavailable(Some(reason)),
        };
        let unusable = || Unavailable(None);
        let reply = send(&login.request, &details, None).map_err(failed)?;
        if self.check(&reply).is_err() {
            // Some services repeat what was sent. Never show a password again.
            let secrets = login
                .fields
                .iter()
                .filter(|field| field.kind == LoginKind::Password)
                .filter_map(|field| details[&field.key].as_str());
            let reason = self.explanation(&reply);
            return Err(Rejected(reason.filter(|reason| {
                !secrets.clone().any(|secret| reason.contains(secret.trim()))
            })));
        }
        drop(details);
        let token = at(&reply, &login.token)
            .and_then(Value::as_str)
            .filter(|token| feed::valid_token(token))
            .ok_or_else(unusable)?
            .to_owned();
        let expires = match &login.expires {
            None => None,
            Some(path) => {
                let seconds = at(&reply, path)
                    .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
                    .filter(|seconds| (120..=MAX_AGE).contains(seconds))
                    .ok_or_else(unusable)?;
                Some(now + seconds as i64)
            }
        };
        let mut values = Values::new();
        for (name, path) in &login.keep {
            match at(&reply, path) {
                None | Some(Value::Null) => {}
                Some(value) if identifier(value) => {
                    values.insert(name.clone(), value.clone());
                }
                _ => return Err(unusable()),
            }
        }
        let mut choices = Vec::new();
        if let Some(accounts) = &login.accounts {
            let credential = Some((self.scheme(), token.as_str()));
            let reply = send(&accounts.request, &values, credential).map_err(failed)?;
            self.check(&reply).map_err(failed)?;
            let list = match at(&reply, &accounts.list) {
                Some(Value::Array(list)) => list.as_slice(),
                Some(Value::Null) => &[],
                _ => return Err(unusable()),
            };
            for entry in list.iter().take(CHOICES) {
                let id = at(entry, &accounts.id)
                    .filter(|id| identifier(id))
                    .ok_or_else(unusable)?;
                if choices.iter().any(|c: &Choice| c.id == *id) {
                    return Err(unusable());
                }
                let name: String = at(entry, &accounts.name)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}'))
                    .take(48)
                    .collect();
                choices.push(Choice {
                    id: id.clone(),
                    name: if name.trim().is_empty() {
                        format!("#{}", choices.len() + 1)
                    } else {
                        name
                    },
                });
            }
            if choices.is_empty() {
                return Err(Empty);
            }
        }
        let session = Session {
            token,
            expires,
            values,
        };
        Ok((session, choices))
    }
}

impl Session {
    pub fn choose(&mut self, choice: &Choice) {
        self.values.insert("account".into(), choice.id.clone());
    }
}

#[cfg(test)]
mod tests;
