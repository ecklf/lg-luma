//! Resolves installed playback applications against a content item and the
//! user's remembered preferred app. No provider or UI code lives here.
use super::adapters::adapter_for;
use super::model::{ContentItem, LaunchRequest, preference_key};
use super::playback::{Handoff, LaunchContext, PLAYBACK_APPS, effective_handoff};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CompatibleApp {
    pub app_id: String,
    pub app_name: String,
    pub icon: String,
    pub handoff: Handoff,
    pub request: LaunchRequest,
    pub preferred: bool,
}

#[cfg(test)]
pub fn resolve(
    item: &ContentItem,
    installed_app_ids: &[String],
    preferred: &BTreeMap<String, String>,
) -> Vec<CompatibleApp> {
    resolve_with_context(
        item,
        installed_app_ids,
        preferred,
        &LaunchContext::default(),
    )
}

pub fn resolve_with_context(
    item: &ContentItem,
    installed_app_ids: &[String],
    preferred: &BTreeMap<String, String>,
    context: &LaunchContext,
) -> Vec<CompatibleApp> {
    let preferred_id = preferred.get(&preference_key(item)).map(String::as_str);
    let mut apps: Vec<_> = PLAYBACK_APPS
        .iter()
        .filter(|app| installed_app_ids.iter().any(|id| id == app.app_id))
        .filter(|app| app.supports(item))
        .filter_map(|app| {
            let request = adapter_for(app.app_id)?.request(item, context)?;
            Some(CompatibleApp {
                app_id: app.app_id.into(),
                app_name: app.app_name.into(),
                icon: app.icon.into(),
                handoff: effective_handoff(app, item, context),
                request,
                preferred: preferred_id == Some(app.app_id),
            })
        })
        .collect();
    apps.sort_by(|a, b| {
        (
            a.handoff != Handoff::Item,
            a.app_name.as_str(),
            a.app_id.as_str(),
        )
            .cmp(&(
                b.handoff != Handoff::Item,
                b.app_name.as_str(),
                b.app_id.as_str(),
            ))
    });
    apps
}
