//! A refresh batch is shared only by workers dispatched together. No global
//! responses, no action coalescing and no reusing pre-action readings.
use super::{Value, decode_image};
use luma_widget_runtime::{Access, Failure, Feed, Request, Scheme};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
};

#[derive(Clone)]
pub(super) enum Response {
    Json(Value),
    Image(Arc<crate::app_artwork::Artwork>),
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    url: String,
    lan: bool,
    image: bool,
}

type Shared = Arc<OnceLock<Option<Response>>>;
#[derive(Default)]
pub(super) struct Batch(Mutex<BTreeMap<Key, Shared>>);

impl Batch {
    fn shared(
        &self,
        feed: &Feed,
        image: bool,
        load: impl FnOnce() -> Option<Response>,
    ) -> Option<Response> {
        // Authenticated responses are never shared, not even between two aliases.
        if feed.auth.is_some() {
            return load();
        }
        let key = Key {
            url: feed.url.clone(),
            lan: feed.lan,
            image,
        };
        let slot = self.0.lock().ok()?.entry(key).or_default().clone();
        slot.get_or_init(load).clone()
    }

    pub(super) fn fetch(&self, path: &Path, feed: &Feed, image: bool) -> Option<Response> {
        self.shared(feed, image, || {
            if image {
                return decode_image(&feed.image_bytes().ok()?).map(Response::Image);
            }
            let json = if let Some(alias) = &feed.auth {
                credential(path, alias)?.fetch(feed)?
            } else {
                feed.fetch().ok()?
            };
            Some(Response::Json(json))
        })
    }
}

/// One request to the server the owner connected on this TV. Never shared between widgets.
pub(super) fn connected(access: &Access, request: &Request) -> Result<Response, Failure> {
    if request.image {
        decode_image(&access.image(request)?)
            .map(Response::Image)
            .ok_or_else(|| "Invalid image".into())
    } else {
        access.json(request).map(Response::Json)
    }
}

// Owner-provisioned only. This type intentionally has no Debug or Serialize.
// Either `bearer`, or `header` with `token`. `lan` lets the grant reach a literal
// private IPv4 address, and only for a feed the owner also marked as LAN.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credential {
    url: String,
    #[serde(default)]
    lan: bool,
    #[serde(default)]
    bearer: Option<String>,
    #[serde(default)]
    header: Option<String>,
    #[serde(default)]
    token: Option<String>,
}

impl Credential {
    fn scheme(&self) -> Option<(Scheme<'_>, &str)> {
        match (&self.bearer, &self.header, &self.token) {
            (Some(token), None, None) => Some((Scheme::Bearer, token.as_str())),
            (None, Some(name), Some(token)) => Some((Scheme::Header(name), token.as_str())),
            _ => None,
        }
    }

    fn fetch(&self, feed: &Feed) -> Option<Value> {
        let (scheme, token) = self.scheme()?;
        let lan = self.lan;
        feed.fetch_authorized(&self.url, lan, scheme, token).ok()
    }
}

#[cfg(unix)]
fn credential(path: &Path, alias: &str) -> Option<Credential> {
    use std::os::unix::fs::MetadataExt;
    let owner = std::fs::metadata(path).ok()?.uid();
    let bytes =
        super::memory::read_private(&path.with_extension("widget-auth.json"), 16384, Some(owner))?;
    serde_json::from_slice::<BTreeMap<String, Credential>>(&bytes)
        .ok()?
        .remove(alias)
}

#[cfg(not(unix))]
fn credential(_: &Path, _: &str) -> Option<Credential> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn credentials_require_a_bounded_private_regular_file_beside_this_installation() {
        use std::{
            fs,
            os::unix::fs::{PermissionsExt, symlink},
        };
        let folder = std::env::temp_dir().join(format!("luma-auth-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let prefs = folder.join("preferences.json");
        let file = folder.join("preferences.widget-auth.json");
        fs::write(&prefs, "{}").unwrap();
        let fixture = br#"{"owner":{"url":"https://example.invalid/data","bearer":"test-only"}}"#;
        fs::write(&file, fixture).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(credential(&prefs, "owner").is_none());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(credential(&prefs, "owner").is_some());
        assert!(credential(&prefs, "other").is_none());
        let real = folder.join("private.json");
        fs::rename(&file, &real).unwrap();
        symlink(&real, &file).unwrap();
        assert!(credential(&prefs, "owner").is_none());
        fs::remove_file(&file).unwrap();
        fs::write(&file, [fixture.as_slice(), &vec![b' '; 16384]].concat()).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(credential(&prefs, "owner").is_none());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_reuse_same_batch_type_permission_and_destination() {
        let batch = Batch::default();
        let mut feed = Feed {
            url: "https://example.invalid/status".into(),
            ..Default::default()
        };
        let mut calls = 0;
        let mut get = |f: &Feed, image| {
            batch.shared(f, image, || {
                calls += 1;
                None
            })
        };
        get(&feed, false);
        feed.refresh = Some(600);
        get(&feed, false);
        get(&feed, true);
        feed.lan = true;
        get(&feed, false);
        feed.lan = false;
        feed.url.push('2');
        get(&feed, false);
        feed.auth = Some("private".into());
        get(&feed, false);
        get(&feed, false);
        assert_eq!(calls, 6);
    }

    #[test]
    fn grants_name_exactly_one_scheme() {
        use serde_json::json;
        let parse = |value| serde_json::from_value::<Credential>(value).ok();
        let bearer = parse(json!({"url": "u", "bearer": "t"})).unwrap();
        assert!(!bearer.lan);
        assert_eq!(bearer.scheme(), Some((Scheme::Bearer, "t")));
        let plex = json!({"url": "u", "lan": true, "header": "X-Plex-Token", "token": "t"});
        let plex = parse(plex).unwrap();
        assert!(plex.lan);
        assert_eq!(plex.scheme(), Some((Scheme::Header("X-Plex-Token"), "t")));
        for value in [
            json!({"url": "u", "bearer": "t", "header": "X-Api-Key", "token": "t"}),
            json!({"url": "u", "header": "X-Api-Key"}),
            json!({"url": "u", "token": "t"}),
            json!({"url": "u"}),
        ] {
            assert!(parse(value).unwrap().scheme().is_none());
        }
        assert!(parse(json!({"url": "u", "query": "t"})).is_none());
    }
}
