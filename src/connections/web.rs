//! The same form on a paired page. What is typed there travels to this TV once. Nothing here
//! ever answers with a token, a password or the identifiers of an account.
use super::{Connections, Field, Form, Status};
use crate::state::{State, Subpage};
use luma_widget_runtime::{Connection, LoginKind, Server};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Instant};

const TEXT: usize = 2048;

/// Each names the widget by revision, so nothing typed for one script reaches another.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum WebConnection {
    Read {
        revision: String,
    },
    Connect {
        revision: String,
        fields: BTreeMap<String, String>,
    },
    Choose {
        revision: String,
        index: usize,
    },
    Cancel {
        revision: String,
    },
    Disconnect {
        revision: String,
    },
}

impl WebConnection {
    fn revision(&self) -> &str {
        match self {
            Self::Read { revision }
            | Self::Connect { revision, .. }
            | Self::Choose { revision, .. }
            | Self::Cancel { revision }
            | Self::Disconnect { revision } => revision,
        }
    }
}

impl Field {
    fn key(self) -> String {
        match self {
            Self::Server => "server".into(),
            Self::Username => "username".into(),
            Self::Token => "token".into(),
            Self::Login(index) => index.to_string(),
        }
    }
}

impl Connections {
    fn web_form(&self, id: u32) -> Option<&Form> {
        self.form
            .as_ref()
            .filter(|form| form.id == id && form.web.is_some())
    }
}

impl State {
    /// A paired device connects or disconnects a widget, or asks how it stands. Approving a
    /// changed script stays on the TV: it would lend a saved token to code nobody here saw.
    pub fn web_connection(&mut self, change: WebConnection) -> Result<Value, &'static str> {
        const RELOAD: &str = "Reload the page.";
        let (id, widget) = self
            .preferences
            .lua_widgets
            .iter()
            .find(|(_, w)| w.revision == change.revision() && w.manifest.connection.is_some())
            .map(|(&id, w)| (id, w.clone()))
            .ok_or(RELOAD)?;
        // Whoever holds the TV's own form goes first.
        if matches!(self.subpage, Some(Subpage::Connection(_))) {
            return Err("Busy");
        }
        self.connections.sync(&self.preferences.lua_widgets);
        if let Some(form) = &mut self.connections.form
            && form.id == id
            && form.web.is_some()
        {
            form.web = Some(Instant::now());
        }
        match change {
            WebConnection::Read { .. } => {}
            WebConnection::Connect { fields, .. } => {
                if self.connections.busy() {
                    return Err("Busy");
                }
                let known = self.connection_fields(id);
                let expected = |key: &String| known.iter().any(|field| field.key() == *key);
                if self.connections.status(id) == Status::Ready
                    || !fields.keys().all(expected)
                    || fields.values().any(|text| text.len() > TEXT)
                {
                    return Err(RELOAD);
                }
                self.connections.form = Some(Form {
                    id,
                    revision: widget.revision.clone(),
                    web: Some(Instant::now()),
                    ..Default::default()
                });
                for field in known {
                    let typed = fields.get(&field.key()).map_or("", String::as_str);
                    // Signing in again rarely means the server moved.
                    let saved = self.connections.server(id).unwrap_or_default().to_owned();
                    let text = match field {
                        Field::Server if typed.trim().is_empty() => &saved,
                        _ => typed,
                    };
                    self.connections.set_field(field, text);
                }
                let login = widget
                    .manifest
                    .connection
                    .as_ref()
                    .and_then(|c| c.login.as_ref());
                if login.is_some() {
                    self.connections.reason = None;
                    self.connections.submit();
                } else if self.connections.connect(id, &widget) {
                    self.connections.form = None;
                } else {
                    self.connections.forget_typed();
                }
            }
            WebConnection::Choose { index, .. } => {
                if self.connections.web_form(id).is_none() {
                    return Err(RELOAD);
                }
                if self.connections.choose(id, &widget, index) {
                    self.connections.form = None;
                }
            }
            WebConnection::Cancel { .. } => {
                if self.connections.web_form(id).is_some() {
                    self.connections.form = None;
                    self.connections.error = None;
                }
            }
            WebConnection::Disconnect { .. } => {
                self.connections.disconnect(id, &widget);
                // Keep a form only to say that the file could not be removed.
                self.connections.form = self.connections.error.map(|_| Form {
                    id,
                    revision: widget.revision.clone(),
                    web: Some(Instant::now()),
                    ..Default::default()
                });
            }
        }
        self.dirty = true;
        let connection = widget.manifest.connection.as_ref().ok_or(RELOAD)?;
        Ok(self.web_connection_view(id, &widget.manifest.name, connection))
    }

    fn web_connection_view(&self, id: u32, name: &str, connection: &Connection) -> Value {
        let language = self.preferences.language;
        let account = &self.connections;
        let status = account.status(id);
        let form = account.web_form(id);
        let choices: Vec<_> = form
            .and_then(|form| form.choices.as_ref())
            .map_or(&[][..], |(_, choices)| choices)
            .iter()
            .map(|choice| choice.name.as_str())
            .collect();
        let server = account.server(id).unwrap_or(match &connection.server {
            Server::Fixed(server) => server,
            Server::Lan => "",
        });
        let t = |key| language.t(key).replace("{server}", server);
        let busy = form.is_some() && account.busy();
        let mut notes = Vec::new();
        if busy {
            notes.push(t("connectionChecking"));
        } else if !choices.is_empty() {
            notes.push(t("connectionAccount"));
        } else {
            match status {
                Status::Ready => {}
                Status::Changed => {
                    let steps = [
                        language.t("settings"),
                        language.t("widgets"),
                        name,
                        language.t("configure"),
                        language.t("advConnection"),
                    ];
                    let arrow = if language.is_rtl() { " ← " } else { " → " };
                    notes.push(t("connectionWebChanged").replace("{path}", &steps.join(arrow)));
                }
                Status::Expired => notes.push(t("connectionExpired")),
                Status::Missing if connection.login.is_some() => {
                    notes.push(t("connectionLoginInfo"));
                }
                Status::Missing if connection.mqtt() => notes.push(t("connectionMqttInfo")),
                Status::Missing if connection.lan() => notes.push(t("connectionLanInfo")),
                Status::Missing => {}
            }
            if status != Status::Ready {
                notes.push(t("connectionWebInfo"));
            }
        }
        // Only an attempt from a page is explained there.
        let error = account.error.filter(|_| form.is_some());
        let error = error.map(|key| match &account.reason {
            Some(reason) => format!("{} ({reason})", t(key)),
            None => t(key),
        });
        let fields: Vec<_> = self
            .connection_fields(id)
            .into_iter()
            .map(|field| {
                let kind = match field {
                    Field::Server | Field::Username => "text",
                    Field::Token => "password",
                    Field::Login(index) => match connection
                        .login
                        .as_ref()
                        .and_then(|login| Some(login.fields.get(index)?.kind))
                    {
                        Some(LoginKind::Text) => "text",
                        Some(LoginKind::Email) => "email",
                        _ => "password",
                    },
                };
                json!({"key":field.key(),"label":self.connection_label(id, field),"type":kind})
            })
            .collect();
        json!({
            "status": match status {
                Status::Missing => "missing",
                Status::Changed => "changed",
                Status::Expired => "expired",
                Status::Ready => "ready",
            },
            "server": server,
            "busy": busy,
            "choices": choices,
            "fields": fields,
            "submit": language.t(if connection.login.is_some() {
                "connectionSignIn"
            } else {
                "connectionConnect"
            }),
            "note": notes.join("\n\n"),
            "error": error,
        })
    }
}
