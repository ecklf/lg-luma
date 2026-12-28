//! Persistent Lua widget slots and off-thread refresh. One outstanding job per slot.
mod memory;
mod providers;
mod requests;
mod scheduler;
use crate::{
    model::{HOME_GRID_CELLS, HomeWidget, WidgetPosition},
    state::{Overlay, State, Subpage},
};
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
pub const SOLAR_SCRIPT: &str = include_str!("../skills/luma-widget/examples/solar-history.lua");

// Like other catalog entries, an unplaced widget stays disabled until the
// viewer picks a free cell. Inspect the packaged script on a worker, not SDL.
pub fn solar_template() -> Option<Installed> {
    let source = Source {
        code: SOLAR_SCRIPT.into(),
        ..Default::default()
    };
    Some(Installed {
        revision: crate::companion::random_token().ok()?,
        manifest: source.inspect().ok()?,
        source,
        position: Default::default(),
        enabled: false,
    })
}

/// The catalog's Solar entry, prepared on a worker and placed once it is ready.
#[derive(Default)]
pub struct Template(Option<mpsc::Receiver<Option<Box<Installed>>>>);

impl Template {
    pub fn prepare(&mut self) {
        if self.0.is_none() {
            let (send, receive) = mpsc::sync_channel(1);
            self.0 = Some(receive);
            let _ = std::thread::Builder::new()
                .name("luma-template".into())
                .spawn(move || {
                    let _ = send.send(solar_template().map(Box::new));
                });
        }
    }
}

impl State {
    pub fn poll_solar_template(&mut self) {
        let Some(receiver) = &self.solar_template.0 else {
            return;
        };
        let template = match receiver.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Ok(template) => template,
            Err(mpsc::TryRecvError::Disconnected) => None,
        };
        self.solar_template.0 = None;
        // The viewer may have closed the catalog or moved on meanwhile.
        if self.focus != crate::state::Target::NewSolar
            || !matches!(
                self.overlay,
                Some(Overlay::WidgetCatalog {
                    shortcuts: false,
                    ..
                })
            )
        {
            return;
        }
        if let Some(widget) = template.and_then(|w| prepare_solar(&mut self.preferences, *w)) {
            self.focus = crate::state::Target::AddWidget(widget);
            self.activate();
        } else {
            self.notify(self.preferences.language.t("luaSettingError"));
        }
        self.dirty = true;
    }
}

fn prepare_solar(prefs: &mut crate::model::Preferences, widget: Installed) -> Option<HomeWidget> {
    if prefs.lua_widgets.values().any(Installed::solar) {
        return None;
    }
    let index = (0..=u32::MAX).find(|i| !prefs.lua_widgets.contains_key(i))?;
    prefs.lua_widgets.insert(index, widget);
    if !serde_json::to_vec(&prefs.lua_widgets).is_ok_and(|bytes| bytes.len() <= LIBRARY_BYTES) {
        prefs.lua_widgets.remove(&index);
        return None;
    }
    Some(HomeWidget::Lua(index))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Installed {
    pub revision: String,
    pub manifest: Manifest,
    pub source: Source,
    pub enabled: bool,
    pub position: WidgetPosition,
}

impl Installed {
    pub fn solar(&self) -> bool {
        self.source.code == SOLAR_SCRIPT
    }

    // Installed widgets contain their own Lua source. Only update the unmodified Solar
    // templates of test builds, whose native provider no longer exists.
    pub fn upgrade_solar(&mut self) {
        use ring::digest::{SHA256, digest};
        const NATIVE: [[u8; 32]; 2] = [
            [
                0x54, 0x7f, 0x32, 0x5b, 0xf2, 0xef, 0x22, 0x1f, 0xd5, 0xdc, 0xa7, 0x43, 0x47, 0x27,
                0x62, 0x19, 0x5f, 0x9d, 0xc1, 0x96, 0xc9, 0xd8, 0x4b, 0xf0, 0xf8, 0x10, 0x6e, 0xda,
                0x26, 0x6c, 0x18, 0xcb,
            ],
            [
                0x98, 0xd3, 0xbf, 0x45, 0xb3, 0x82, 0x6b, 0xd5, 0x0e, 0x3c, 0x16, 0x76, 0x1a, 0xce,
                0x62, 0x44, 0x38, 0x51, 0xd2, 0x4c, 0x1a, 0xa9, 0x6a, 0x26, 0x39, 0x7b, 0x53, 0xbc,
                0x6e, 0x17, 0x45, 0x47,
            ],
        ];
        let current = digest(&SHA256, self.source.code.as_bytes());
        if NATIVE.iter().any(|old| current.as_ref() == old) {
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
                widget.position = old.position;
                widget.enabled = old.enabled;
                i
            } else {
                (0..=u32::MAX)
                    .find(|i| !prefs.lua_widgets.contains_key(i))
                    .ok_or("Reload the page.")?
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
    pub expires: Option<Instant>,
    /// Requests this card's rows may trigger at its connected server.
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
    let Some(name) = card.rows.iter().find_map(|line| match line {
        Line::Item(row) if row.id == item => row.action.as_ref(),
        _ => None,
    }) else {
        return vec![];
    };
    // The owner's own binding wins over one the script brings along.
    let Some(binding) = widget.source.actions.get(name) else {
        if let Some(command) = card.actions.get(name).cloned() {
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
