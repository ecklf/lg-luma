//! Unified content discovery prototype: normalised providers, playback app
//! declarations, launch adapters, resolver and a mock launcher.
pub mod adapters;
pub mod home;
pub mod launcher;
pub mod model;
pub mod playback;
pub mod providers;
pub mod resolver;

pub use model::{DiscoveryState, Scenario};

pub const VISIBLE_CARDS: usize = 5;

/// Mock installed app fixture for the desktop prototype only. Real inventory
/// will supply installed IDs after the mock phase.
pub const MOCK_INSTALLED_APPS: [&str; 4] = [
    "org.litefin.app",
    "org.jellyfin.webos",
    "com.seeky91.immichtv",
    "youtube.leanback.v4",
];

pub fn installed_app_ids(scenario: Scenario) -> Vec<String> {
    match scenario {
        Scenario::NoCompatibleApp => vec!["netflix".into()],
        _ => MOCK_INSTALLED_APPS.iter().map(|id| (*id).into()).collect(),
    }
}

#[cfg(test)]
mod tests;
