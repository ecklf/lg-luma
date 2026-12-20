//! Launch-request adapters: the only code that formats app-specific params.
use super::{
    model::{ContentItem, ContentRef, LaunchRequest},
    playback::LaunchContext,
};

pub trait LaunchAdapter {
    fn app_id(&self) -> &'static str;
    fn request(&self, item: &ContentItem, context: &LaunchContext) -> Option<LaunchRequest>;
}

pub struct LitefinAdapter;
impl LaunchAdapter for LitefinAdapter {
    fn app_id(&self) -> &'static str {
        "org.litefin.app"
    }
    fn request(&self, item: &ContentItem, _context: &LaunchContext) -> Option<LaunchRequest> {
        let ContentRef::Jellyfin(item_id) = &item.reference else {
            return None;
        };
        Some(LaunchRequest {
            app_id: self.app_id().into(),
            params: serde_json::json!({ "itemId": item_id, "play": true }),
        })
    }
}

pub struct BreezyfinAdapter;
impl LaunchAdapter for BreezyfinAdapter {
    fn app_id(&self) -> &'static str {
        super::playback::BREEZYFIN_APP_ID
    }
    fn request(&self, item: &ContentItem, context: &LaunchContext) -> Option<LaunchRequest> {
        Some(
            super::playback::breezyfin_item_request(item, context).unwrap_or_else(|| {
                LaunchRequest {
                    app_id: self.app_id().into(),
                    params: serde_json::json!({}),
                }
            }),
        )
    }
}

pub struct JellyfinWebOsAdapter;
impl LaunchAdapter for JellyfinWebOsAdapter {
    fn app_id(&self) -> &'static str {
        "org.jellyfin.webos"
    }
    fn request(&self, _item: &ContentItem, _context: &LaunchContext) -> Option<LaunchRequest> {
        Some(LaunchRequest {
            app_id: self.app_id().into(),
            params: serde_json::json!({}),
        })
    }
}

pub struct JellyfinMultiuserAdapter;
impl LaunchAdapter for JellyfinMultiuserAdapter {
    fn app_id(&self) -> &'static str {
        "nl.timsas.jellyfin.multiuser"
    }
    fn request(&self, _item: &ContentItem, _context: &LaunchContext) -> Option<LaunchRequest> {
        Some(LaunchRequest {
            app_id: self.app_id().into(),
            params: serde_json::json!({}),
        })
    }
}

pub struct MoonfinAdapter;
impl LaunchAdapter for MoonfinAdapter {
    fn app_id(&self) -> &'static str {
        "org.moonfin.webos"
    }
    fn request(&self, _item: &ContentItem, _context: &LaunchContext) -> Option<LaunchRequest> {
        Some(LaunchRequest {
            app_id: self.app_id().into(),
            params: serde_json::json!({}),
        })
    }
}

pub struct NativeJellyAdapter;
impl LaunchAdapter for NativeJellyAdapter {
    fn app_id(&self) -> &'static str {
        "com.sostk.nativejelly"
    }
    fn request(&self, _item: &ContentItem, _context: &LaunchContext) -> Option<LaunchRequest> {
        // Native Jelly 0.13.0 is app-only; 0.14 deep-link work is not released yet.
        Some(LaunchRequest {
            app_id: self.app_id().into(),
            params: serde_json::json!({}),
        })
    }
}

pub struct PelagicaAdapter;
impl LaunchAdapter for PelagicaAdapter {
    fn app_id(&self) -> &'static str {
        "app.pelagica.pelagica"
    }
    fn request(&self, _item: &ContentItem, _context: &LaunchContext) -> Option<LaunchRequest> {
        Some(LaunchRequest {
            app_id: self.app_id().into(),
            params: serde_json::json!({}),
        })
    }
}

pub struct OcenFinAdapter;
impl LaunchAdapter for OcenFinAdapter {
    fn app_id(&self) -> &'static str {
        "com.ocenfin.app"
    }
    fn request(&self, _item: &ContentItem, _context: &LaunchContext) -> Option<LaunchRequest> {
        // OcenFin has no incoming Jellyfin item/deep-link contract; launch its root only.
        Some(LaunchRequest {
            app_id: self.app_id().into(),
            params: serde_json::json!({}),
        })
    }
}

pub struct ImmichTvAdapter;
impl LaunchAdapter for ImmichTvAdapter {
    fn app_id(&self) -> &'static str {
        "com.seeky91.immichtv"
    }
    fn request(&self, _item: &ContentItem, _context: &LaunchContext) -> Option<LaunchRequest> {
        Some(LaunchRequest {
            app_id: self.app_id().into(),
            params: serde_json::json!({}),
        })
    }
}

pub struct YouTubeAdFreeAdapter;
impl LaunchAdapter for YouTubeAdFreeAdapter {
    fn app_id(&self) -> &'static str {
        "youtube.leanback.v4"
    }
    fn request(&self, item: &ContentItem, _context: &LaunchContext) -> Option<LaunchRequest> {
        let ContentRef::YouTube(video_id) = &item.reference else {
            return None;
        };
        Some(LaunchRequest {
            app_id: self.app_id().into(),
            params: serde_json::json!({ "contentTarget": format!("v={video_id}") }),
        })
    }
}

const ADAPTERS: [&dyn LaunchAdapter; 10] = [
    &LitefinAdapter,
    &BreezyfinAdapter,
    &JellyfinWebOsAdapter,
    &JellyfinMultiuserAdapter,
    &MoonfinAdapter,
    &NativeJellyAdapter,
    &OcenFinAdapter,
    &PelagicaAdapter,
    &ImmichTvAdapter,
    &YouTubeAdFreeAdapter,
];

pub fn adapter_for(app_id: &str) -> Option<&'static dyn LaunchAdapter> {
    ADAPTERS
        .iter()
        .copied()
        .find(|adapter| adapter.app_id() == app_id)
}
