//! Persistent Lua widget slots and off-thread refresh. One outstanding job per slot.
mod providers;
use crate::{
    model::{HOME_GRID_CELLS, HomeWidget, WidgetPosition},
    state::{Overlay, State, Subpage},
};
use luma_widget_runtime::{Line, Manifest, Source};
pub use providers::{Builtins, Snapshot, export_source, subscribed};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};
use time::OffsetDateTime;

const LIBRARY_BYTES: usize = 1024 * 1024;
const MAX_REFRESHES: usize = 4;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Installed {
    pub revision: String,
    pub manifest: Manifest,
    pub source: Source,
    pub enabled: bool,
    pub position: WidgetPosition,
}

impl Installed {
    pub fn valid(&self) -> bool {
        let m = &self.manifest;
        self.source.bounded()
            && self.revision.len() == 8
            && (1..=4).contains(&m.width)
            && (1..=2).contains(&m.height)
            && (60..=86400).contains(&m.refresh)
            && (1..=28).contains(&m.name.chars().count())
            && !m.name.contains(char::is_control)
    }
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
        replace: Option<HomeWidget>,
        widget: Box<Installed>,
    },
    Delete(String),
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
        return Ok(json!({"source": prefs.lua_widgets[&index].source}));
    }
    if let Edit::Export(revision) = edit {
        let index = find(&revision)?;
        return Ok(json!({"code": prefs.lua_widgets[&index].source.code}));
    }
    if matches!(state.subpage, Some(Subpage::WidgetPosition(_)))
        || matches!(
            state.overlay,
            Some(Overlay::WidgetOptions { .. } | Overlay::WidgetCatalog { .. })
        )
    {
        return Err("Busy");
    }
    let mut next = prefs.clone();
    let (index, replacement) = match edit {
        Edit::Read(_) | Edit::Export(_) => unreachable!(),
        Edit::Delete(id) => (find(&id)?, None),
        Edit::Save {
            previous,
            replace,
            mut widget,
        } => {
            if !providers::valid_binding(prefs, &widget.manifest) {
                return Err("Reload the page.");
            }
            if let Some(original) = replace {
                if previous.is_some()
                    || providers::binding(&widget.manifest) != Some(original)
                    || !prefs.has_widget(original)
                    || prefs.widget_span(original)
                        != (widget.manifest.width, widget.manifest.height)
                {
                    return Err("Check the original widget, provider and size.");
                }
                widget.position = prefs.widget_position(original);
                next.set_widget_present(original, false);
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
    if let Some(widget) = replacement {
        let kind = HomeWidget::Lua(index);
        let position = widget.position;
        next.lua_widgets.insert(index, widget);
        if !next.can_place_widget(kind, position) {
            if let Some(free) = (0..HOME_GRID_CELLS)
                .filter_map(WidgetPosition::from_cell)
                .find(|p| next.can_place_widget(kind, *p))
            {
                next.place_widget(kind, free);
            } else {
                next.set_widget_present(kind, false);
            }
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
    state.lua_cards.remove(&index);
    state.dirty = true;
    Ok(json!({"widgets": crate::web_settings::WebWidget::all(prefs)}))
}

pub fn clock(now: OffsetDateTime) -> Value {
    json!({"unix":now.unix_timestamp(),"year":now.year(),"month":u8::from(now.month()),"day":now.day(),
        "weekday":now.weekday().number_from_monday(),"hour":now.hour(),"minute":now.minute()})
}

#[derive(Default)]
pub struct Card {
    pub rows: Vec<Line>,
    pub failed: bool,
}
pub type Cards = BTreeMap<u32, Card>;

struct Job {
    input: Option<Snapshot>,
    revision: String,
    next: Instant,
    feeds: FeedCache,
    result: Option<mpsc::Receiver<(FeedCache, Option<Vec<Line>>)>>,
}

#[derive(Default)]
struct FeedCache {
    data: Value,
    stale: bool,
}

impl FeedCache {
    fn refresh(&mut self, source: &Source, network: bool) {
        self.stale = false;
        for (name, feed) in &source.feeds {
            if let Some(data) = network.then(|| feed.fetch().ok()).flatten() {
                self.data[name] = data;
            } else {
                self.stale = true;
            }
        }
    }
}

#[derive(Default)]
pub struct Scheduler {
    jobs: BTreeMap<u32, Job>,
}

impl Scheduler {
    pub fn tick(
        &mut self,
        state: &mut State,
        now: OffsetDateTime,
        visible: bool,
        network: bool,
    ) -> bool {
        let mut dirty = false;
        let at = Instant::now();
        let prefs = &state.preferences;
        let visible = visible && state.page == crate::state::Page::Home;
        self.jobs.retain(|i, job| {
            let current = prefs
                .lua_widgets
                .get(i)
                .is_some_and(|s| s.revision == job.revision && (s.enabled || job.result.is_some()));
            if !current {
                state.lua_cards.remove(i);
            }
            current
        });
        let mut running = self
            .jobs
            .values()
            .filter(|job| job.result.is_some())
            .count();
        for (&i, installed) in &prefs.lua_widgets {
            if !installed.enabled && !self.jobs.contains_key(&i) {
                continue;
            }
            let job = self.jobs.entry(i).or_insert_with(|| Job {
                input: None,
                revision: installed.revision.clone(),
                next: at,
                feeds: FeedCache::default(),
                result: None,
            });
            if let Some(receiver) = &job.result {
                let (feeds, rows) = match receiver.try_recv() {
                    Ok(result) => result,
                    Err(mpsc::TryRecvError::Disconnected) => (FeedCache::default(), None),
                    Err(mpsc::TryRecvError::Empty) => continue,
                };
                job.result = None;
                running -= 1;
                let card = state.lua_cards.entry(i).or_default();
                card.failed = rows.is_none() || feeds.stale;
                job.feeds = feeds;
                if let Some(rows) = rows {
                    card.rows = rows;
                }
                dirty = true;
            }
            if !visible || !installed.enabled || running >= MAX_REFRESHES {
                continue;
            }
            if at < job.next && installed.manifest.provider.is_none() {
                continue;
            }
            let Some(input) = Snapshot::for_script(state, &installed.manifest) else {
                continue;
            };
            if at < job.next
                && (job.input.as_ref() == Some(&input) || !installed.source.url.is_empty())
            {
                continue;
            }
            job.input = Some(input.clone());
            let script = installed.clone();
            let (send, receive) = mpsc::sync_channel(1);
            job.result = Some(receive);
            running += 1;
            let refresh = i64::from(script.manifest.refresh);
            // Offline clocks align to the next minute. Network feeds must wait a
            // full interval even when installed just before a minute boundary.
            let due = at >= job.next;
            if due {
                let delay = if script.source.url.is_empty() && script.source.feeds.is_empty() {
                    refresh - now.unix_timestamp().rem_euclid(refresh)
                } else {
                    refresh
                };
                job.next = at + Duration::from_secs(delay as u64);
            }
            let mut feeds = std::mem::take(&mut job.feeds);
            let _ = std::thread::Builder::new()
                .name("luma-widget".into())
                .spawn(move || {
                    let source = &script.source;
                    if due {
                        feeds.refresh(source, network);
                    }
                    let rows = (network || source.url.is_empty())
                        .then(|| luma_widget_runtime::fetch(source).ok())
                        .flatten()
                        .and_then(|data| {
                            input
                                .render_with_feeds(
                                    source,
                                    now,
                                    (!source.url.is_empty()).then_some(&data),
                                    &feeds.data,
                                )
                                .ok()
                        })
                        .filter(|(manifest, _)| *manifest == script.manifest)
                        .map(|(_, rows)| rows);
                    let _ = send.send((feeds, rows));
                });
        }
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Preferences;

    #[test]
    fn fork_replaces_only_the_matching_original_and_preserves_its_data() {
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
        let save = |target| Edit::Save {
            previous: None,
            replace: Some(target),
            widget: Box::new(Installed {
                revision: "12345678".into(),
                manifest: source.inspect().unwrap(),
                source: source.clone(),
                enabled: true,
                position: Default::default(),
            }),
        };
        assert!(edit(&mut state, save(HomeWidget::Weather), &path).is_err());
        assert!(state.preferences.has_widget(original));
        edit(&mut state, save(original), &path).unwrap();
        assert!(edit(&mut state, save(original), &path).is_err());
        let stored = crate::storage::load(&path).unwrap();
        assert_eq!(stored.widget_at(position), Some(HomeWidget::Lua(0)));
        assert!(stored.addable_widgets().any(|w| w == original));
        assert_eq!(stored.greeting_name, "Mira");
        assert!(subscribed(&stored, original));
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
                    replace: None,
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
                replace: None,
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
                replace: None,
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
