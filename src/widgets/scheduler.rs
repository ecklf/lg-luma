//! One outstanding operation per installation. Only workers fetch, decode,
//! run Lua or read/write widget state. Deadlines use monotonic time.
#[cfg(test)]
mod tests;
use super::{
    Card, Images, Installed, Line, MAX_REFRESHES, Snapshot, Source, State, memory,
    requests::{Batch, Response},
};
use luma_widget_runtime::{Feed, Provider};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use time::OffsetDateTime;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Slot {
    Primary,
    Named(String),
    Image(String),
}

struct Reading {
    next: Instant,
    updated: Option<i64>,
    stale: bool,
}

#[derive(Default)]
pub(super) struct FeedCache {
    primary: Option<Value>,
    named: Value,
    pub(super) images: Images,
    readings: BTreeMap<Slot, Reading>,
    saved: Option<Value>,
    provider_unavailable: bool,
}

impl FeedCache {
    pub(super) fn stale(&self) -> bool {
        self.readings.values().any(|r| r.stale)
    }

    fn next(&self, widget: Instant) -> Instant {
        self.readings.values().fold(widget, |at, r| at.min(r.next))
    }

    fn status(&self) -> Value {
        let mut status = json!({"feeds":{},"images":{}});
        for (slot, reading) in &self.readings {
            let mut info = json!({"stale":reading.stale});
            if let Some(updated) = reading.updated {
                info["updated"] = json!(updated);
            }
            match slot {
                Slot::Primary => status["data"] = info,
                Slot::Named(name) => status["feeds"][name] = info,
                Slot::Image(name) => status["images"][name] = info,
            }
        }
        status
    }

    fn refresh(
        &mut self,
        source: &Source,
        interval: u32,
        at: Instant,
        now: i64,
        mut fetch: impl FnMut(&Feed, bool) -> Option<Response>,
    ) {
        let mut update = |slot: Slot, feed: &Feed| {
            let reading = self.readings.entry(slot.clone()).or_insert(Reading {
                next: at,
                updated: None,
                stale: false,
            });
            if reading.next > at {
                return;
            }
            reading.next = at + Duration::from_secs(feed.refresh.unwrap_or(interval).into());
            match (&slot, fetch(feed, matches!(slot, Slot::Image(_)))) {
                (Slot::Primary, Some(Response::Json(data)))
                    if !source.mirror || crate::weather::parse_reading(&data).is_ok() =>
                {
                    self.primary = Some(data)
                }
                (Slot::Named(name), Some(Response::Json(data))) => self.named[name] = data,
                (Slot::Image(name), Some(Response::Image(image))) => {
                    self.images.insert(name.clone(), image);
                }
                _ => {
                    reading.stale = true;
                    return;
                }
            }
            reading.stale = false;
            reading.updated = Some(now);
        };
        if !source.url.is_empty() {
            update(
                Slot::Primary,
                &Feed {
                    url: source.url.clone(),
                    lan: source.lan,
                    ..Default::default()
                },
            );
        }
        for (name, feed) in &source.feeds {
            update(Slot::Named(name.clone()), feed);
        }
        for (name, feed) in &source.images {
            update(Slot::Image(name.clone()), feed);
        }
    }

    #[cfg(test)]
    pub(super) fn offline(&mut self, source: &Source) {
        self.refresh(source, 300, Instant::now(), 0, |_, _| None);
    }
}

// Only the owner's explicit opt-in makes these local listings available. No
// paths, artwork, hidden apps, USB storage identities or launch parameters.
fn inventory(state: &State, script: &Installed) -> Option<Value> {
    if !script.source.inventory {
        return None;
    }
    let p = &state.preferences;
    let title = |s: &str| {
        s.chars()
            .filter(|c| !c.is_control())
            .take(96)
            .collect::<String>()
    };
    match script.manifest.provider? {
        Provider::Apps => {
            let apps: Vec<_> = state
                .inventory
                .apps
                .iter()
                .filter(|a| {
                    !p.hidden.contains(&a.id)
                        && !crate::scroll_preview::is_placeholder(&a.id)
                        && crate::model::valid_app_id(&a.id)
                })
                .take(64)
                .map(|a| json!({"id":a.id,"title":title(&a.title)}))
                .collect();
            Some(json!({"apps":apps}))
        }
        Provider::Inputs => {
            let inputs: Vec<_> = state.inventory.inputs.iter()
                .filter(|i| !i.is_usb_storage() && p.input_visible(i) && crate::model::valid_app_id(&i.id))
                .take(32).map(|i| json!({"id":i.id,"title":title(p.input_title(i)),"port":title(&i.port),"connected":i.connected})).collect();
            Some(json!({"inputs":inputs}))
        }
        _ => None,
    }
}

struct Work {
    id: u32,
    generation: u64,
    script: Installed,
    input: Snapshot,
    inventory: Option<Value>,
    path: PathBuf,
    at: Instant,
    now: OffsetDateTime,
    batch: Option<Arc<Batch>>,
}

impl Work {
    fn render(&self, cache: &mut FeedCache) -> Option<Vec<Line>> {
        let source = &self.script.source;
        let manifest = &self.script.manifest;
        let revision = &self.script.revision;
        if self.batch.is_some() && cache.saved.is_none() {
            cache.saved = Some(memory::load(&self.path, self.id, revision));
        }
        // A mirror's primary URL is always expanded by the host, never Lua.
        let mut expanded;
        let requests = if source.mirror {
            expanded = source.clone();
            expanded.url = self.input.mirror_url(source, manifest).unwrap_or_default();
            &expanded
        } else {
            source
        };
        cache.refresh(
            requests,
            manifest.refresh,
            self.at,
            self.now.unix_timestamp(),
            |feed, image| self.batch.as_ref()?.fetch(&self.path, feed, image),
        );
        if !requests.url.is_empty() && cache.primary.is_none() {
            return None;
        }
        let frame = self
            .input
            .render_frame(
                source,
                self.now,
                cache.primary.as_ref().or(self.inventory.as_ref()),
                &cache.named,
                &cache.status(),
                cache.saved.as_ref().unwrap_or(&Value::Null),
            )
            .ok()?;
        if frame.manifest != *manifest {
            return None;
        }
        cache.provider_unavailable = self.input.unavailable(source);
        if !cache.stale()
            && !cache.provider_unavailable
            && self.batch.is_some()
            && let Some(value) = frame.state
            && cache.saved.as_ref() != Some(&value)
        {
            memory::save(&self.path, self.id, revision, &value, self.generation);
            cache.saved = Some(value);
        }
        Some(frame.rows)
    }
}

enum Outcome {
    Render(FeedCache, Option<Vec<Line>>),
    Action(bool),
}

struct Job {
    generation: u64,
    input: Option<Snapshot>,
    inventory: Option<Value>,
    revision: String,
    next: Instant,
    cache: FeedCache,
    result: Option<mpsc::Receiver<Outcome>>,
}

impl Job {
    fn new(path: &Path, id: u32, revision: &str, at: Instant) -> Self {
        Self {
            generation: memory::activate(path, id, revision),
            input: None,
            inventory: None,
            revision: revision.into(),
            next: at,
            cache: FeedCache::default(),
            result: None,
        }
    }

    fn finish(&mut self, result: Outcome, card: &mut Card, at: Instant) {
        self.result = None;
        match result {
            Outcome::Action(ok) => {
                card.action_failed = !ok;
                card.pending = ok;
                if ok {
                    // Keep actions locked until a new observation arrives.
                    self.next = at;
                    for reading in self.cache.readings.values_mut() {
                        reading.next = at;
                    }
                }
            }
            Outcome::Render(cache, rows) => {
                card.pending = false;
                card.refreshing = false;
                card.revision.clone_from(&self.revision);
                card.expires = Some(cache.next(self.next));
                card.failed = rows.is_none()
                    || cache.stale()
                    || (cache.provider_unavailable
                        && rows.as_ref().is_some_and(|lines| {
                            lines.iter().any(|line| matches!(line, Line::Item(_)))
                        }));
                card.images.clone_from(&cache.images);
                if let Some(rows) = rows {
                    card.rows = rows;
                }
                self.cache = cache;
            }
        }
    }

    fn spawn(&mut self, workers: Arc<()>, operation: impl FnOnce() -> Outcome + Send + 'static) {
        let (send, receive) = mpsc::sync_channel(1);
        self.result = Some(receive);
        let _ = std::thread::Builder::new()
            .name("luma-widget".into())
            .spawn(move || {
                let _worker = workers;
                let _ = send.send(operation());
            });
    }
}

pub struct Scheduler {
    path: PathBuf,
    jobs: BTreeMap<u32, Job>,
    // Includes workers still winding down after edits or removals.
    workers: Arc<()>,
}

impl Scheduler {
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.into(),
            jobs: BTreeMap::new(),
            workers: Arc::new(()),
        }
    }

    pub fn tick(
        &mut self,
        state: &mut State,
        now: OffsetDateTime,
        visible: bool,
        network: bool,
    ) -> bool {
        let at = Instant::now();
        let prefs = &state.preferences;
        let visible = visible && state.page == crate::state::Page::Home;
        let mut batch = None;
        let mut dirty = false;
        self.jobs.retain(|i, job| {
            let current = prefs
                .lua_widgets
                .get(i)
                .is_some_and(|w| w.enabled && w.revision == job.revision);
            if !current {
                memory::deactivate(&self.path, *i);
                dirty |= state.lua_cards.remove(i).is_some();
            }
            current
        });
        for (&id, widget) in prefs.lua_widgets.iter().filter(|(_, w)| w.enabled) {
            let job = self
                .jobs
                .entry(id)
                .or_insert_with(|| Job::new(&self.path, id, &widget.revision, at));
            let source = &widget.source;
            let manifest = &widget.manifest;
            let mut snapshot = None;
            // Never accept an in-flight demo/old plant render after signing in or out.
            // A regular plant refresh keeps the cursor and remote focus intact.
            if widget.solar()
                && let Some(previous) = &job.input
            {
                snapshot = Snapshot::for_script(state, manifest);
                if snapshot.as_ref() != Some(previous)
                    && !(previous.solar_plant()
                        && snapshot.as_ref().is_some_and(Snapshot::solar_plant))
                {
                    *job = Job::new(&self.path, id, &widget.revision, at);
                    state.lua_cards.remove(&id);
                    dirty = true;
                }
            }
            // A location change invalidates both cached and in-flight readings,
            // even while Home is hidden. Never relabel data from the old city.
            if source.mirror
                && let Some(previous) = &job.input
            {
                snapshot = Snapshot::for_script(state, manifest);
                if snapshot.as_ref() != Some(previous)
                    && snapshot
                        .as_ref()
                        .and_then(|s| s.mirror_url(source, manifest))
                        != previous.mirror_url(source, manifest)
                {
                    *job = Job::new(&self.path, id, &widget.revision, at);
                    state.lua_cards.remove(&id);
                    dirty = true;
                }
            }
            if let Some(receiver) = &job.result {
                let card = state.lua_cards.entry(id).or_default();
                let result = match receiver.try_recv() {
                    Ok(result) => result,
                    Err(mpsc::TryRecvError::Empty) => continue,
                    Err(mpsc::TryRecvError::Disconnected) if card.pending && !card.refreshing => {
                        Outcome::Action(false)
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Outcome::Render(FeedCache::default(), None)
                    }
                };
                job.finish(result, card, at);
                dirty = true;
            }
            let available = Arc::strong_count(&self.workers) <= MAX_REFRESHES;
            if let Some(card) = state.lua_cards.get_mut(&id)
                && let Some(request) = card.request.take()
            {
                // Do not replay a click later, e.g. after leaving Home or in a capture.
                if network
                    && visible
                    && available
                    && card.revision == widget.revision
                    && card.expires.is_none_or(|until| until > at)
                {
                    job.spawn(self.workers.clone(), move || {
                        Outcome::Action(request.invoke())
                    });
                } else {
                    job.finish(Outcome::Action(false), card, at);
                }
                dirty = true;
                continue;
            }
            if !visible || !available {
                continue;
            }
            let due = at >= job.cache.next(job.next);
            let current_inventory = inventory(state, widget);
            let inventory_changed =
                current_inventory.is_some() && job.inventory.as_ref() != current_inventory.as_ref();
            let native = matches!(
                manifest.provider,
                Some(
                    Provider::Weather
                        | Provider::Greeting
                        | Provider::Crypto
                        | Provider::Stocks
                        | Provider::Solarman
                )
            ) && (source.url.is_empty() || source.mirror);
            if !due && !native && !inventory_changed {
                continue;
            }
            let Some(input) = snapshot.or_else(|| Snapshot::for_script(state, manifest)) else {
                continue;
            };
            if !due && !inventory_changed && job.input.as_ref() == Some(&input) {
                continue;
            }
            if at >= job.next {
                let seconds = i64::from(manifest.refresh);
                let delay =
                    if source.url.is_empty() && source.feeds.is_empty() && source.images.is_empty()
                    {
                        seconds - now.unix_timestamp().rem_euclid(seconds)
                    } else {
                        seconds
                    };
                job.next = at + Duration::from_secs(delay as u64);
            }
            job.input = Some(input.clone());
            job.inventory = current_inventory.clone();
            let work = Work {
                id,
                generation: job.generation,
                input,
                script: widget.clone(),
                inventory: current_inventory,
                path: self.path.clone(),
                at,
                now,
                batch: network.then(|| {
                    batch
                        .get_or_insert_with(|| Arc::new(Batch::default()))
                        .clone()
                }),
            };
            let card = state.lua_cards.entry(id).or_default();
            card.refreshing = true;
            dirty |= !source.actions.is_empty();
            let mut cache = std::mem::take(&mut job.cache);
            job.spawn(self.workers.clone(), move || {
                let rows = work.render(&mut cache);
                Outcome::Render(cache, rows)
            });
        }
        if dirty {
            state.reconcile_lua_focus();
        }
        dirty
    }
}
