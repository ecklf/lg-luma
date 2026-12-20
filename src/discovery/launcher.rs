//! Mock launcher: records requests instead of touching webOS. The future real
//! launcher can consume the same LaunchRequest values off the SDL thread.
use super::model::{ContentItem, RecordedLaunch};
use super::resolver::CompatibleApp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MockLauncher {
    pub requests: Vec<RecordedLaunch>,
}

impl MockLauncher {
    pub fn launch(&mut self, item: &ContentItem, app: &CompatibleApp) -> RecordedLaunch {
        let recorded = RecordedLaunch {
            sequence: self.requests.len() as u64 + 1,
            item_id: item.id.clone(),
            item_title: item.title.clone(),
            app_id: app.app_id.clone(),
            app_name: app.app_name.clone(),
            request: app.request.clone(),
        };
        self.requests.push(recorded.clone());
        recorded
    }

    pub fn last(&self) -> Option<&RecordedLaunch> {
        self.requests.last()
    }
}
