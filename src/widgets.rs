//! Persistent Lua widget slots and off-thread refresh. One outstanding job per slot.
pub mod discovery;
mod library;
mod memory;
mod providers;
mod requests;
mod scheduler;
use crate::{
    model::{HOME_GRID_CELLS, HomeWidget, WidgetPosition},
    state::{Overlay, State, Subpage},
};
pub use library::Library;
use luma_widget_runtime::{Line, Manifest, Source};
pub(crate) use memory::read_private;
pub use providers::{Builtins, Live, Snapshot, View, export_source, extended, subscribed};
pub use scheduler::Scheduler;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path, sync::mpsc, time::Instant};
use time::OffsetDateTime;

const LIBRARY_BYTES: usize = 1024 * 1024;
const MAX_REFRESHES: usize = 4;
/// An example for the paired editor. It is also what unmodified copies of test builds become.
pub const SOLAR_SCRIPT: &str = include_str!("../skills/luma-widget/examples/solarman.lua");

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Installed {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<discovery::Origin>,
    pub revision: String,
    pub manifest: Manifest,
    pub source: Source,
    pub enabled: bool,
    pub position: WidgetPosition,
}

impl Installed {
    // Installed widgets contain their own Lua source. Only update unmodified Solar copies
    // of test builds, which had a native provider, another SDK number or another name.
    pub fn upgrade_solar(&mut self) {
        const TEST_BUILDS: [&str; 4] = [
            "547f325bf2ef221fd5dca743472762195f9dc196c9d84bf0f8106eda266c18cb",
            "98d3bf45b3826bd50e3c16761ace62443851d24c1aa96a26397b53bc6e174547",
            "6b72d8c6ffce99e7b3ce56db525797e661855820ed0f64ac64b7f0de0f65edbd",
            "2a68ae3408b1554e408ca73c441b6f0eca050246da67f1775df81583af6f6077",
        ];
        if TEST_BUILDS.contains(&crate::connections::digest(&self.source.code).as_str()) {
            self.become_solar();
        }
    }

    fn become_solar(&mut self) -> bool {
        let source = Source {
            code: SOLAR_SCRIPT.into(),
            ..self.source.clone()
        };
        let Ok(manifest) = source.inspect() else {
            return false;
        };
        self.source = source;
        self.manifest = manifest;
        true
    }

    pub fn configurable(&self) -> bool {
        self.manifest.connection.is_some()
            || self.manifest.sizes.len() > 1
            || !self.manifest.settings.is_empty()
    }

    pub fn values(&self) -> Value {
        serde_json::from_str(&self.source.settings).unwrap_or_else(|_| json!({}))
    }

    pub fn value_text(&self, index: usize) -> String {
        let Some(field) = self.manifest.settings.get(index) else {
            return String::new();
        };
        let settings = self.values();
        let value = field.value(&settings);
        value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned)
    }

    fn update(&mut self, field: usize, input: Option<&str>) -> Option<()> {
        use luma_widget_runtime::Kind;
        let field = self.manifest.settings.get(field)?;
        let mut settings = self.values();
        let old = field.value(&settings);
        let value = match field.kind {
            Kind::Boolean => json!(!old.as_bool()?),
            Kind::Select => {
                let i = field.options.iter().position(|v| old == v)?;
                json!(field.options[(i + 1) % field.options.len()])
            }
            Kind::Number => serde_json::from_str(&input?.trim().replace(',', ".")).ok()?,
            Kind::Color => {
                // The fallback TV keyboard has hex digits but no # key.
                let hex = input?.trim();
                json!(format!("#{}", hex.strip_prefix('#').unwrap_or(hex)))
            }
            _ => json!(input?),
        };
        if !field.accepts(&value) || !settings.is_object() {
            return None;
        }
        settings[&field.key] = value;
        self.source.settings = settings.to_string();
        self.source.bounded().then_some(())
    }

    pub fn valid(&self) -> bool {
        let m = &self.manifest;
        self.source.bounded()
            && (m.connection.is_none()
                || (m.provider.is_none() && self.source.connection_compatible()))
            && (!self.source.mirror || m.provider == Some(luma_widget_runtime::Provider::Weather))
            && (!self.source.inventory
                || (self.source.url.is_empty()
                    && matches!(
                        m.provider,
                        Some(
                            luma_widget_runtime::Provider::Apps
                                | luma_widget_runtime::Provider::Inputs
                        )
                    )))
            && self.revision.len() == 8
            && (1..=4).contains(&m.width)
            && (1..=2).contains(&m.height)
            && m.sizes.len() <= 8
            && m.sizes
                .iter()
                .all(|[w, h]| (1..=4).contains(w) && (1..=2).contains(h))
            && m.settings.len() <= 12
            && m.settings.iter().all(|field| field.accepts(&field.default))
            && (60..=86400).contains(&m.refresh)
            && (1..=28).contains(&m.name.chars().count())
            && !m.name.contains(char::is_control)
    }
}

pub fn configurable(prefs: &crate::model::Preferences, widget: HomeWidget) -> bool {
    match widget {
        HomeWidget::Lua(id) => prefs
            .lua_widgets
            .get(&id)
            .is_some_and(Installed::configurable),
        _ => true,
    }
}

fn place(
    prefs: &mut crate::model::Preferences,
    kind: HomeWidget,
    position: WidgetPosition,
) -> bool {
    if prefs.can_place_widget(kind, position) {
        return true;
    }
    (0..HOME_GRID_CELLS)
        .filter_map(WidgetPosition::from_cell)
        .find(|p| prefs.can_place_widget(kind, *p))
        .is_some_and(|free| prefs.place_widget(kind, free))
}

// TV edits use the validated manifest. Never evaluate user Lua on SDL.
pub fn configure(
    prefs: &mut crate::model::Preferences,
    id: u32,
    field: Option<usize>,
    input: Option<&str>,
) -> bool {
    let mut next = prefs.clone();
    let Some(widget) = next.lua_widgets.get_mut(&id) else {
        return false;
    };
    let Ok(revision) = crate::companion::random_token() else {
        return false;
    };
    widget.revision = revision;
    if let Some(index) = field {
        if widget.update(index, input).is_none() {
            return false;
        }
    } else {
        let m = &widget.manifest;
        let Some(current) = m.sizes.iter().position(|s| *s == [m.width, m.height]) else {
            return false;
        };
        let sizes = m.sizes.clone();
        let position = widget.position;
        let fits = (1..sizes.len()).any(|step| {
            let size = sizes[(current + step) % sizes.len()];
            let w = next.lua_widgets.get_mut(&id).unwrap();
            [w.manifest.width, w.manifest.height] = size;
            w.source.size = Some(size);
            place(&mut next, HomeWidget::Lua(id), position)
        });
        if !fits {
            return false;
        }
    }
    if !serde_json::to_vec(&next.lua_widgets).is_ok_and(|bytes| bytes.len() <= LIBRARY_BYTES) {
        return false;
    }
    *prefs = next;
    true
}

// Regular settings snapshots never carry source, endpoint query strings or sample data.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Summary {
    name: String,
    revision: String,
}

impl From<&Installed> for Summary {
    fn from(s: &Installed) -> Self {
        Self {
            name: s.manifest.name.clone(),
            revision: s.revision.clone(),
        }
    }
}

pub enum Edit {
    Export(String),
    Read(String),
    Save {
        previous: Option<String>,
        widget: Box<Installed>,
    },
    Delete(String),
    Reset(String),
}

pub fn edit(state: &mut State, edit: Edit, path: &Path) -> Result<Value, &'static str> {
    let prefs = &mut state.preferences;
    let find = |revision: &str| {
        prefs
            .lua_widgets
            .iter()
            .find_map(|(&i, w)| (w.revision == revision).then_some(i))
            .ok_or("Reload the page.")
    };
    if let Edit::Read(revision) = edit {
        let index = find(&revision)?;
        let w = &prefs.lua_widgets[&index];
        return Ok(json!({"source":w.source,"manifest":w.manifest}));
    }
    if let Edit::Export(revision) = edit {
        let index = find(&revision)?;
        return Ok(json!({"code": prefs.lua_widgets[&index].source.code}));
    }
    if matches!(
        state.subpage,
        Some(Subpage::WidgetPosition(_) | Subpage::Lua(_) | Subpage::Connection(_))
    ) || matches!(
        state.overlay,
        Some(Overlay::WidgetOptions { .. } | Overlay::WidgetCatalog { .. })
    ) {
        return Err("Busy");
    }
    let (index, replacement) = match edit {
        Edit::Read(_) | Edit::Export(_) => unreachable!(),
        Edit::Delete(id) => (find(&id)?, None),
        Edit::Reset(revision) => {
            let index = find(&revision)?;
            let mut widget = prefs.lua_widgets[&index].clone();
            widget.revision =
                crate::companion::random_token().map_err(|_| "Could not reset widget.")?;
            (index, Some(widget))
        }
        Edit::Save {
            previous,
            mut widget,
        } => {
            if !providers::valid_binding(prefs, &widget.manifest) {
                return Err("Reload the page.");
            }
            let i = if let Some(id) = previous {
                let i = find(&id)?;
                let old = &prefs.lua_widgets[&i];
                widget.origin = old
                    .origin
                    .clone()
                    .filter(|_| widget.source.code == old.source.code);
                widget.position = old.position;
                widget.enabled = old.enabled;
                i
            } else {
                if let Some(origin) = &widget.origin
                    && (!origin.matches(&widget.source.code)
                        || prefs
                            .lua_widgets
                            .values()
                            .any(|w| w.origin.as_ref() == Some(origin)))
                {
                    return Err("Reload the page.");
                }
                prefs.lua_widgets.free_slot().ok_or("Reload the page.")?
            };
            (i, Some(*widget))
        }
    };
    let mut next = prefs.clone();
    if let Some(widget) = replacement {
        let kind = HomeWidget::Lua(index);
        let position = widget.position;
        next.lua_widgets.insert(index, widget);
        if next.has_widget(kind) && !place(&mut next, kind, position) {
            if prefs.has_widget(kind) {
                return Err("Not enough room for this size.");
            }
            next.set_widget_present(kind, false);
        }
        let library =
            serde_json::to_vec(&next.lua_widgets).map_err(|_| "Could not save settings.")?;
        if library.len() > LIBRARY_BYTES {
            return Err(
                "Lua widget storage is full (1 MiB). Remove a widget or shorten its source.",
            );
        }
    } else {
        next.lua_widgets.remove(&index);
    }
    // A previous installation may have left a private connection file behind.
    if !prefs.lua_widgets.contains_key(&index)
        && next.lua_widgets[&index].origin.is_some()
        && !state.connections.erase(index)
    {
        return Err("Could not clear previous connection.");
    }
    crate::storage::save(path, &next).map_err(|_| "Could not save settings.")?;
    *prefs = next;
    memory::clear(path, index);
    // Erase a deleted widget's token now, before another script can take its place.
    state.connections.sync(&state.preferences.lua_widgets);
    state.lua_cards.remove(&index);
    state.reconcile_lua_focus();
    state.dirty = true;
    Ok(json!({"widgets": crate::web_settings::WebWidget::all(&state.preferences)}))
}

pub fn clock(now: OffsetDateTime) -> Value {
    json!({"unix":now.unix_timestamp(),"year":now.year(),"month":u8::from(now.month()),"day":now.day(),
        "weekday":now.weekday().number_from_monday(),"hour":now.hour(),"minute":now.minute()})
}

#[derive(Default)]
pub struct Card {
    pub rows: Vec<Line>,
    pub history: crate::state::HistoryCursor,
    pub failed: bool,
    pub images: Images,
    pub revision: String,
    pub pending: bool,
    pub refreshing: bool,
    pub action_failed: bool,
    /// The label of the button pressed last, for its outcome.
    pub pressed: String,
    pub expires: Option<Instant>,
    /// What this card's buttons may send to its connected server.
    pub actions: BTreeMap<String, luma_widget_runtime::Command>,
    pub request: Option<Invocation>,
}

#[derive(Debug)]
pub enum Invocation {
    /// A fixed endpoint the owner bound in the paired editor.
    Owner(luma_widget_runtime::Action),
    Connected(luma_widget_runtime::Command),
}

impl Card {
    pub fn action_ready(&self) -> bool {
        !self.failed
            && !self.pending
            && !self.refreshing
            && self.expires.is_none_or(|until| until > Instant::now())
    }
}

pub type Images = BTreeMap<String, std::sync::Arc<crate::app_artwork::Artwork>>;
pub type Cards = BTreeMap<u32, Card>;

/// Resolve only a binding from this installation and this exact rendered row.
/// Lua never receives the destination or a way to invoke the action itself.
pub fn action(state: &mut State, id: u32, item: &str) -> Vec<crate::state::Effect> {
    use luma_widget_runtime::Action;
    if state.page != crate::state::Page::Home || state.overlay.is_some() || state.launching {
        return vec![];
    }
    let Some(widget) = state.preferences.lua_widgets.get(&id).filter(|w| w.enabled) else {
        return vec![];
    };
    let Some(card) = state.lua_cards.get_mut(&id) else {
        return vec![];
    };
    if card.revision != widget.revision || !card.action_ready() {
        return vec![];
    }
    let pressed = luma_widget_runtime::buttons(&card.rows)
        .into_iter()
        .find(|button| button.id == item)
        .and_then(|button| Some((button.action.clone()?, button.label.clone())));
    let Some((name, label)) = pressed else {
        return vec![];
    };
    card.pressed = label;
    let Some(binding) = widget.source.actions.get(&name) else {
        if let Some(command) = card.actions.get(&name).cloned() {
            card.action_failed = false;
            card.pending = true;
            card.request = Some(Invocation::Connected(command));
        }
        return vec![];
    };
    card.action_failed = false;
    match binding {
        Action::App { app } => {
            if !state.preferences.hidden.contains(app)
                && !crate::scroll_preview::is_placeholder(app)
                && state.inventory.apps.iter().any(|entry| entry.id == *app)
            {
                return vec![crate::state::Effect::Launch(app.clone())];
            }
            card.action_failed = true;
        }
        Action::Endpoint { .. } => {
            card.pending = true;
            card.request = Some(Invocation::Owner(binding.clone()));
        }
    }
    vec![]
}

fn decode_image(bytes: &[u8]) -> Option<std::sync::Arc<crate::app_artwork::Artwork>> {
    use std::hash::{Hash, Hasher};
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(8 * 1024 * 1024);
    reader.limits(limits);
    let pixels = reader.decode().ok()?.thumbnail(320, 280).into_rgba8();
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hash);
    Some(std::sync::Arc::new(crate::app_artwork::Artwork {
        key: format!("widget-image:{:016x}", hash.finish()),
        pixels,
        backdrop: [[0; 3]; 2],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Preferences;

    #[test]
    fn image_decode_limits_dimensions_and_keeps_stale_images_offline() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(480, 240)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let image = decode_image(bytes.get_ref()).unwrap();
        assert_eq!(image.pixels.dimensions(), (320, 160));
        let mut cache = scheduler::FeedCache::default();
        cache.images.insert("photo".into(), image.clone());
        let mut source = Source::default();
        source.images.insert(
            "photo".into(),
            luma_widget_runtime::Feed {
                url: "https://example.invalid/photo".into(),
                lan: false,
                ..Default::default()
            },
        );
        cache.offline(&source);
        assert!(cache.stale());
        assert!(std::sync::Arc::ptr_eq(&cache.images["photo"], &image));
        let mut large = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(1025, 1)
            .write_to(&mut large, image::ImageFormat::Png)
            .unwrap();
        assert!(decode_image(large.get_ref()).is_none());
    }

    #[test]
    fn unreadable_widget_does_not_mask_broken_preferences() {
        for saved in [
            r#"{"lua_widgets":{"0":{"source":}}}"#,
            r#"{"lua_widgets":{"invalid-slot":{}}}"#,
            r#"{"lua_widgets":{"0":{}},"greeting_name":false}"#,
        ] {
            assert!(serde_json::from_str::<Preferences>(saved).is_err());
        }
    }

    #[test]
    fn unreadable_binding_survives_settings_changes_and_new_installs() {
        let path = std::env::temp_dir().join(format!(
            "luma-downgrade-{}.json",
            crate::companion::random_token().unwrap()
        ));
        let source = Source {
            code: include_str!("../assets/widgets/greeting.lua").into(),
            ..Default::default()
        };
        let widget = Installed {
            origin: None,
            revision: "12345678".into(),
            manifest: source.inspect().unwrap(),
            source,
            enabled: true,
            position: Default::default(),
        };
        let mut future = json!(widget);
        future["revision"] = json!("abcdefgh");
        future["source"]["actions"] = json!({
            "open": {"app":"example.player","future_field":{"ratingKey":"{item}"}}
        });
        let saved = json!({"greeting_name":"Ada","lua_widgets":{"0":future}});
        std::fs::write(&path, saved.to_string()).unwrap();
        let mut prefs = crate::storage::load(&path).unwrap();
        assert_eq!(prefs.greeting_name, "Ada");
        assert!(!prefs.lua_widgets.contains_key(&0));
        prefs.greeting_name = "Mira".into();
        crate::storage::save(&path, &prefs).unwrap();

        let mut state = State::new(crate::storage::load(&path).unwrap());
        edit(
            &mut state,
            Edit::Save {
                previous: None,
                widget: Box::new(widget),
            },
            &path,
        )
        .unwrap();
        let stored = crate::storage::load(&path).unwrap();
        let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(stored.greeting_name, "Mira");
        assert_eq!(stored.lua_widgets.len(), 1);
        assert_eq!(stored.lua_widgets[&1].revision, "12345678");
        assert_eq!(saved["lua_widgets"]["0"], future);
    }

    #[test]
    fn a_removed_provider_keeps_every_other_setting_and_widget() {
        // What a test build saved for Solar, with the owner's settings and an edited copy.
        let code = "return {name='Solar',provider='solarman',size={3,2},render=function() end}";
        let old = |code: &str, id: &str| {
            json!({"revision":id,"enabled":true,"position":{"column":0,"row":1},
                "manifest":{"name":"Solar","width":3,"height":2,"refresh":300,
                    "provider":"solarman","sizes":[[3,2]],"settings":[]},
                "source":{"code":code,"url":"","lan":false,
                    "settings":r#"{"pricePerKwh":0.42,"chartStyle":"Curve"}"#}})
        };
        let folder = std::env::temp_dir().join(format!(
            "luma-provider-{}",
            crate::companion::random_token().unwrap()
        ));
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join("preferences.json");
        let saved = json!({"greeting_name":"Ada","lua_widgets":{"0":old(code, "solarold")}});
        std::fs::write(&path, saved.to_string()).unwrap();
        let mut prefs = crate::storage::load(&path).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(prefs.greeting_name, "Ada");
        let widget = prefs.lua_widgets.get_mut(&0).unwrap();
        assert_eq!(widget.source.code, code);
        assert_eq!(widget.manifest.provider, None);
        assert!(
            widget
                .source
                .inspect()
                .unwrap_err()
                .contains("Unknown provider")
        );

        assert!(widget.become_solar());
        assert_eq!(widget.source.code, SOLAR_SCRIPT);
        assert_eq!(widget.revision, "solarold");
        assert_eq!(
            widget.values(),
            json!({"pricePerKwh":0.42,"chartStyle":"Curve"})
        );
        assert_eq!(widget.manifest, widget.source.inspect().unwrap());
        assert!(widget.valid() && widget.enabled);
    }

    #[test]
    fn no_room_for_larger_size_leaves_the_original_untouched() {
        let mut prefs = Preferences {
            show_greeting: false,
            show_weather: false,
            ..Default::default()
        };
        let source = Source {
            code: include_str!("../skills/luma-widget/examples/adaptive-weather.lua").into(),
            ..Default::default()
        };
        for i in 0..HOME_GRID_CELLS {
            prefs.lua_widgets.insert(
                i as u32,
                Installed {
                    origin: None,
                    manifest: source.inspect().unwrap(),
                    source: source.clone(),
                    enabled: true,
                    position: WidgetPosition::from_cell(i).unwrap(),
                    revision: format!("{i:08}"),
                },
            );
        }
        assert!(!configure(&mut prefs, 0, None, None));
        let widget = &prefs.lua_widgets[&0];
        assert_eq!(widget.revision, "00000000");
        assert!(widget.enabled);
        assert_eq!(widget.source.size, None);
    }

    #[test]
    fn saving_a_copy_keeps_the_original_in_place() {
        let path = std::env::temp_dir().join(format!("luma-fork-{}.json", std::process::id()));
        let mut state = State::new(Preferences {
            greeting_name: "Mira".into(),
            ..Default::default()
        });
        let original = HomeWidget::Greeting;
        let position = state.preferences.widget_position(original);
        let source = Source {
            code: include_str!("../assets/widgets/greeting.lua").into(),
            ..Default::default()
        };
        let save = Edit::Save {
            previous: None,
            widget: Box::new(Installed {
                origin: None,
                revision: "12345678".into(),
                manifest: source.inspect().unwrap(),
                source,
                enabled: true,
                position: Default::default(),
            }),
        };
        edit(&mut state, save, &path).unwrap();
        let stored = crate::storage::load(&path).unwrap();
        assert_eq!(stored.widget_at(position), Some(original));
        assert!(stored.lua_widgets.contains_key(&0));
        assert_eq!(stored.greeting_name, "Mira");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn library_survives_reload_and_rejects_oversized_edits_atomically() {
        let path = std::env::temp_dir().join(format!("luma-library-{}.json", std::process::id()));
        let mut state = State::new(Preferences::default());
        let source = Source {
            code: include_str!("../skills/luma-widget/examples/clock.lua").into(),
            ..Source::default()
        };
        let mut widget = Installed {
            origin: None,
            revision: String::new(),
            manifest: source.inspect().unwrap(),
            source,
            enabled: true,
            position: Default::default(),
        };
        for i in 0..6 {
            widget.revision = format!("{i:08}");
            edit(
                &mut state,
                Edit::Save {
                    previous: None,
                    widget: Box::new(widget.clone()),
                },
                &path,
            )
            .unwrap();
        }
        let prefs = crate::storage::load(&path).unwrap();
        assert_eq!(prefs.lua_widgets.len(), 6);
        assert_eq!(prefs.lua_widgets[&5].revision, "00000005");

        widget.source.code.push_str(&" ".repeat(32_000));
        for i in 6..38 {
            widget.revision = format!("{i:08}");
            state.preferences.lua_widgets.insert(i, widget.clone());
        }
        let before = state.preferences.lua_widgets.len();
        widget.revision = "00000038".into();
        let result = edit(
            &mut state,
            Edit::Save {
                previous: None,
                widget: Box::new(widget),
            },
            &path,
        );
        assert!(result.unwrap_err().contains("storage is full"));
        assert_eq!(state.preferences.lua_widgets.len(), before);
        assert_eq!(crate::storage::load(&path).unwrap().lua_widgets.len(), 6);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn install_reload_hide_and_uninstall() {
        let path = std::env::temp_dir().join(format!("luma-lua-{}.json", std::process::id()));
        let mut state = State::new(Preferences::default());
        let source = Source {
            code: include_str!("../skills/luma-widget/examples/forecast.lua").into(),
            url: "https://mirror.invalid/forecast".into(),
            ..Source::default()
        };
        let widget = Box::new(Installed {
            origin: None,
            revision: "12345678".into(),
            manifest: source.inspect().unwrap(),
            source,
            enabled: true,
            position: Default::default(),
        });
        let reply = edit(
            &mut state,
            Edit::Save {
                previous: None,
                widget,
            },
            &path,
        )
        .unwrap();
        assert!(!reply.to_string().contains("mirror.invalid"));
        let export = edit(&mut state, Edit::Export("12345678".into()), &path).unwrap();
        assert_eq!(
            export,
            json!({"code":include_str!("../skills/luma-widget/examples/forecast.lua")})
        );
        let mut prefs = crate::storage::load(&path).unwrap();
        let kind = HomeWidget::Lua(0);
        assert!(prefs.has_widget(kind));
        let mut right = prefs.widget_position(kind);
        right.column += 1;
        assert_eq!(prefs.widget_at(right), Some(kind));
        prefs.reset_widgets();
        assert!(!prefs.has_widget(kind));
        assert!(prefs.addable_widgets().any(|w| w == kind));
        assert!(edit(&mut state, Edit::Delete("obsolete".into()), &path).is_err());
        edit(&mut state, Edit::Delete("12345678".into()), &path).unwrap();
        assert!(crate::storage::load(&path).unwrap().lua_widgets.is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
