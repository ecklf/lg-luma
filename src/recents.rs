//! System recent history, deliberately independent of favorites and running apps.
use crate::{
    app_artwork::Source,
    model::{App, demo_inventory, valid_app_id},
    platform::{APP_ID, FULL_HOME_ID, HOME_ID},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Command {
    List,
    Launch(String),
    Close(String),
}

impl Command {
    /// Exact operations observed from stock Home. Never synthesize a kill-all.
    pub fn request(&self) -> Result<(&'static str, Value), String> {
        if let Self::Launch(id) | Self::Close(id) = self
            && (!valid_app_id(id) || excluded(id) || crate::scroll_preview::is_placeholder(id))
        {
            return Err("Invalid recent application identifier".into());
        }
        Ok(match self {
            Self::List => ("luna://com.webos.service.recent/listRecents", json!({})),
            Self::Close(id) => (
                "luna://com.webos.service.recent/removeRecent",
                json!({"appId": id}),
            ),
            Self::Launch(id) => (
                "luna://com.webos.service.applicationmanager/launch",
                json!({"id": id, "params": {}, "reason": "recent",
                    "checkUpdateOnLaunch": true, "autoInstallation": true}),
            ),
        })
    }
}

fn excluded(id: &str) -> bool {
    matches!(
        id,
        APP_ID
            | HOME_ID
            | FULL_HOME_ID
            | "com.luma.native"
            | "com.luma.launcher"
            | "com.luma.launcher.native"
    )
}

#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub app: App,
}

pub fn normalize(reply: &Value) -> Result<Vec<Entry>, String> {
    if reply.get("ready") == Some(&json!(false)) {
        return Err("Recent apps are not ready".into());
    }
    let entries = reply
        .get("recentsAppList")
        .and_then(Value::as_array)
        .filter(|entries| entries.len() <= 1000)
        .ok_or("Invalid recent apps reply")?;
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for entry in entries {
        let Some(id) = entry
            .get("appId")
            .and_then(Value::as_str)
            .filter(|id| valid_app_id(id) && !excluded(id) && seen.insert(*id))
        else {
            continue;
        };
        let title: String = entry
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect();
        let mut app = App::new(
            id,
            if title.trim().is_empty() {
                id
            } else {
                title.trim()
            },
        );
        app.icon = Some(Source::new(id, &json!({})));
        result.push(Entry { app });
    }
    Ok(result)
}

/// Desktop-only sample history. Never substituted for failed TV reads.
pub fn demo() -> Vec<Entry> {
    // A stable sample for the guide and desktop captures, independent of inventory order.
    let inventory = demo_inventory();
    [
        "netflix",
        "youtube.leanback.v4",
        "amazon",
        "com.apple.appletv",
        "spotify-beehive",
    ]
    .into_iter()
    .filter_map(|id| inventory.apps.iter().find(|app| app.id == id).cloned())
    .map(|app| Entry { app })
    .collect()
}
