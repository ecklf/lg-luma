//! One outstanding operation per installation. Only workers fetch, decode,
//! run Lua or read/write widget state. Deadlines use monotonic time.
mod live;
mod replies;
#[cfg(test)]
mod tests;
use super::{
    Card, Images, Installed, Invocation, Line, Live, MAX_REFRESHES, Snapshot, Source, State, View,
    memory,
    requests::{Batch, Response, connected},
};
use crate::connections::{Record, Status};
use luma_widget_runtime::{Access, Command, Failure, Feed, Provider};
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
    Live,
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
    // The server refused the owner's token.
    denied: bool,
    // Why there is nothing at all to show.
    failure: Option<Failure>,
    replies: replies::Replies,
    live: live::Stream,
    // What the rows on screen may trigger at the connected server.
    actions: BTreeMap<String, Command>,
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
                Slot::Live => status["live"] = info,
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
        let primary = (!source.url.is_empty()).then(|| Feed {
            url: source.url.clone(),
            lan: source.lan,
            ..Default::default()
        });
        let slots = primary
            .iter()
            .map(|feed| (Slot::Primary, feed))
            .chain(
                source
                    .feeds
                    .iter()
                    .map(|(name, feed)| (Slot::Named(name.clone()), feed)),
            )
            .chain(
                source
                    .images
                    .iter()
                    .map(|(name, feed)| (Slot::Image(name.clone()), feed)),
            );
        for (slot, feed) in slots {
            let seconds = feed.refresh.unwrap_or(interval);
            let image = matches!(slot, Slot::Image(_));
            self.update(slot, seconds, source.mirror, at, now, || fetch(feed, image));
        }
    }

    fn update(
        &mut self,
        slot: Slot,
        seconds: u32,
        mirror: bool,
        at: Instant,
        now: i64,
        fetch: impl FnOnce() -> Option<Response>,
    ) {
        let reading = self.readings.entry(slot.clone()).or_insert(Reading {
            next: at,
            updated: None,
            stale: false,
        });
        if reading.next > at {
            return;
        }
        reading.next = at + Duration::from_secs(seconds.into());
        match (&slot, fetch()) {
            (Slot::Primary, Some(Response::Json(data)))
                if !mirror || crate::weather::parse_reading(&data).is_ok() =>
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
    connection: Option<Arc<Record>>,
    // Shown instead of the script while it has no connection to use.
    setup: &'static str,
    history: Option<View>,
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
        cache.actions.clear();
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
        let now = self.now.unix_timestamp();
        if let Some(connection) = &manifest.connection {
            let Some(record) = &self.connection else {
                return Some(self.input.notice(manifest, self.setup, None));
            };
            self.exchange(cache, &record.access(connection))?;
            if cache.denied {
                // MQTT has a login instead of a token.
                let key = if connection.mqtt() {
                    "connectionRejected"
                } else {
                    "connectionDenied"
                };
                return Some(self.input.notice(manifest, key, None));
            }
            if let Some(failure) = &cache.failure {
                let (key, reason) = match failure {
                    Failure::Failed(reason) => ("connectionFailed", Some(reason.as_str())),
                    _ => ("connectionUnavailable", None),
                };
                return Some(self.input.notice(manifest, key, reason));
            }
            if cache.live.connecting() && !cache.has_replies() {
                return Some(self.input.notice(manifest, "connectionChecking", None));
            }
        } else {
            cache.refresh(requests, manifest.refresh, self.at, now, |feed, image| {
                self.batch.as_ref()?.fetch(&self.path, feed, image)
            });
        }
        if !requests.url.is_empty() && cache.primary.is_none() {
            return None;
        }
        let frame = self
            .input
            .render_frame(
                source,
                self.now,
                cache.primary.as_ref().or(self.inventory.as_ref()),
                &Live {
                    status: &cache.status(),
                    ..self.live(cache)
                },
            )
            .ok()?;
        if frame.manifest != *manifest {
            return None;
        }
        cache.actions = frame.actions;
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

    fn live<'a>(&self, cache: &'a FeedCache) -> Live<'a> {
        Live {
            feeds: cache.feeds(),
            saved: cache.saved.as_ref().unwrap_or(&Value::Null),
            live: &cache.live.state,
            history: self.history,
            ..Default::default()
        }
    }

    // A reply can name what to fetch next, such as the poster of an item in a list.
    fn exchange(&self, cache: &mut FeedCache, access: &Access) -> Option<()> {
        let mut messages = cache.live.take(self.at);
        let now = self.now.unix_timestamp();
        for _ in 0..3 {
            let live = Live {
                messages: &messages,
                ..self.live(cache)
            };
            let mut plan = self.input.plan(&self.script.source, self.now, &live).ok()?;
            let received = !messages.is_empty();
            messages.clear();
            cache.live.apply(&mut plan, received, self.at, now);
            let online = self.batch.is_some().then_some(access);
            cache.live.follow(plan.live.as_ref(), online, self.at);
            let interval = self.script.manifest.refresh;
            let fresh =
                cache.refresh_connected(&plan.requests, interval, self.at, now, |request| {
                    if self.batch.is_none() {
                        return Err(Failure::Offline);
                    }
                    connected(access, request)
                });
            if !fresh {
                break;
            }
        }
        Some(())
    }
}

enum Outcome {
    Render(Box<FeedCache>, Option<Vec<Line>>),
    Action(bool),
}

struct Job {
    generation: u64,
    input: Option<Snapshot>,
    inventory: Option<Value>,
    revision: String,
    connection: u64,
    // The month last rendered, and the one on screen since `moved`.
    shown: Option<View>,
    view: Option<View>,
    moved: Instant,
    next: Instant,
    cache: FeedCache,
    // The worker owns the cache during a render. Remember what is on screen
    // and whether Home went away before that render finished.
    session_card: bool,
    hidden: bool,
    result: Option<mpsc::Receiver<Outcome>>,
}

impl Job {
    fn new(path: &Path, id: u32, revision: &str, at: Instant) -> Self {
        Self {
            generation: memory::activate(path, id, revision),
            input: None,
            inventory: None,
            revision: revision.into(),
            connection: 0,
            shown: None,
            view: None,
            moved: at,
            next: at,
            cache: FeedCache::default(),
            session_card: false,
            hidden: false,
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
                // A row activated meanwhile is still waiting for its turn.
                card.pending = card.request.is_some();
                card.refreshing = false;
                card.revision.clone_from(&self.revision);
                card.expires = Some(cache.next(self.next));
                // A card that explains a failure is not an old reading.
                let explained = cache.denied || cache.failure.is_some();
                card.failed = rows.is_none()
                    || (cache.stale() && !explained)
                    || (cache.provider_unavailable
                        && rows
                            .as_ref()
                            .is_some_and(|lines| !luma_widget_runtime::buttons(lines).is_empty()));
                card.images.clone_from(&cache.images);
                card.actions.clone_from(&cache.actions);
                if let Some(rows) = rows {
                    card.rows = rows;
                }
                self.session_card = cache.live.reset;
                self.cache = *cache;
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
        state.sync_connections(now.unix_timestamp(), network);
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
            let connected = manifest.connection.as_ref();
            // Connecting, allowing or disconnecting discards cached and in-flight readings.
            let connection = state.connections.generation(id);
            if job.connection != connection {
                // A capture never sees the real connection, so it must not erase real state.
                if network && state.connections.status(id) == Status::Missing {
                    memory::clear(&self.path, id);
                }
                *job = Job::new(&self.path, id, &widget.revision, at);
                job.connection = connection;
                state.lua_cards.remove(&id);
                dirty = true;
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
                    Err(mpsc::TryRecvError::Empty) => {
                        if !visible {
                            job.hidden = true;
                            if job.session_card && !card.rows.is_empty() {
                                *card = Card::default();
                                dirty = true;
                            }
                        }
                        continue;
                    }
                    Err(mpsc::TryRecvError::Disconnected) if card.pending && !card.refreshing => {
                        Outcome::Action(false)
                    }
                    Err(mpsc::TryRecvError::Disconnected) => Outcome::Render(Box::default(), None),
                };
                job.finish(result, card, at);
                dirty = true;
                if job.cache.denied && connected.is_some_and(|c| c.login.is_some()) {
                    // The session is over, however long it was meant to last.
                    state.connections.expire(id);
                    continue;
                }
            }
            if std::mem::take(&mut job.hidden) || !visible {
                job.cache.live.pause();
                if job.session_card {
                    dirty |= state.lua_cards.remove(&id).is_some();
                    job.next = at;
                }
            }
            // Follow the month on screen once paging pauses, not every month passed.
            let view = connected
                .and_then(|_| state.history_page(id))
                .and_then(|page| page.browsed());
            if job.view != view {
                (job.view, job.moved) = (view, at);
            }
            let browsed =
                job.view != job.shown && at.duration_since(job.moved) >= Duration::from_millis(250);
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
                    let record = state.connections.ready(id);
                    let connection = manifest.connection.clone();
                    let sender = job.cache.live.sender();
                    job.spawn(self.workers.clone(), move || {
                        Outcome::Action(match request {
                            Invocation::Owner(action) => action.invoke(),
                            Invocation::Connected(Command::Request(request)) => record
                                .zip(connection)
                                .is_some_and(|(r, c)| r.access(&c).act(&request)),
                            Invocation::Connected(Command::Message(message)) => {
                                sender.is_some_and(|sender| sender.send(&message))
                            }
                        })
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
            let refresh = browsed || at >= job.cache.next(job.next);
            let due = refresh || job.cache.live.due(at);
            let current_inventory = inventory(state, widget);
            let inventory_changed =
                current_inventory.is_some() && job.inventory.as_ref() != current_inventory.as_ref();
            let native = matches!(
                manifest.provider,
                Some(Provider::Weather | Provider::Greeting | Provider::Crypto | Provider::Stocks)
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
                let delay = if source.url.is_empty()
                    && source.feeds.is_empty()
                    && source.images.is_empty()
                    && manifest.connection.is_none()
                {
                    seconds - now.unix_timestamp().rem_euclid(seconds)
                } else {
                    seconds
                };
                job.next = at + Duration::from_secs(delay as u64);
            }
            job.input = Some(input.clone());
            job.inventory = current_inventory.clone();
            job.shown = job.view;
            let work = Work {
                id,
                generation: job.generation,
                input,
                script: widget.clone(),
                inventory: current_inventory,
                connection: state.connections.ready(id),
                setup: if state.connections.status(id) == Status::Expired {
                    "connectionExpired"
                } else {
                    "configureInSettings"
                },
                history: job.view,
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
            if work.connection.is_some() && card.rows.is_empty() {
                card.rows = work.input.notice(manifest, "connectionChecking", None);
                card.revision.clone_from(&widget.revision);
                dirty = true;
            }
            // New messages only redraw the card, which must not swallow a press.
            card.refreshing = refresh || inventory_changed || card.rows.is_empty();
            dirty |= !source.actions.is_empty() || !card.actions.is_empty();
            let mut cache = std::mem::take(&mut job.cache);
            job.spawn(self.workers.clone(), move || {
                let rows = work.render(&mut cache);
                Outcome::Render(Box::new(cache), rows)
            });
        }
        if dirty {
            state.reconcile_lua_focus();
        }
        dirty
    }
}
