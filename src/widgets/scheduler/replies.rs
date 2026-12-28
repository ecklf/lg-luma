//! Replies of one connected widget, kept by what was requested rather than by name. A
//! month the viewer opened earlier is still there when they come back to it.
use super::{FeedCache, Reading, Response, Slot};
use luma_widget_runtime::{Failure, Request};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

const ENTRIES: usize = 48;
const BYTES: usize = 1024 * 1024;
/// A slow server may not hold one of the shared workers for every request in turn.
const PASS: Duration = Duration::from_secs(15);

struct Reply {
    data: Option<Response>,
    size: usize,
    next: Instant,
    updated: Option<i64>,
    // Why the last attempt failed. Data from an earlier one may still be there.
    failure: Option<Failure>,
    used: Instant,
}

#[derive(Default)]
pub(super) struct Replies {
    entries: BTreeMap<String, Reply>,
    // Requests of the card on screen, by the script's name.
    current: BTreeMap<String, String>,
}

impl Replies {
    fn trim(&mut self) {
        let mut idle: Vec<_> = self
            .entries
            .iter()
            .filter(|(id, _)| !self.current.values().any(|current| current == *id))
            .map(|(id, reply)| (reply.used, id.clone()))
            .collect();
        idle.sort();
        let mut bytes: usize = self.entries.values().map(|r| r.size).sum();
        for (_, id) in idle {
            if self.entries.len() <= ENTRIES && bytes <= BYTES {
                break;
            }
            bytes -= self.entries.remove(&id).map_or(0, |r| r.size);
        }
    }
}

impl FeedCache {
    /// Fetch what is due and expose it under the script's names. Returns whether a new
    /// JSON reply arrived, which the script may use to ask for something else.
    pub(super) fn refresh_connected(
        &mut self,
        requests: &BTreeMap<String, Request>,
        interval: u32,
        at: Instant,
        now: i64,
        mut fetch: impl FnMut(&Request) -> Result<Response, Failure>,
    ) -> bool {
        // An activated row makes the visible readings due again.
        for (slot, reading) in &self.readings {
            if let Slot::Named(name) | Slot::Image(name) = slot
                && let Some(id) = self.replies.current.get(name)
                && let Some(reply) = self.replies.entries.get_mut(id)
            {
                reply.next = reply.next.min(reading.next);
            }
        }
        let begun = Instant::now();
        let (mut fresh, mut granted, mut refused, mut revoked) = (false, false, false, false);
        let mut offline = false;
        self.replies.current.clear();
        for (name, request) in requests {
            let id = request.identity();
            self.replies.current.insert(name.clone(), id.clone());
            let reply = self.replies.entries.entry(id).or_insert(Reply {
                data: None,
                size: 0,
                next: at,
                updated: None,
                failure: None,
                used: at,
            });
            reply.used = at;
            if reply.next > at || begun.elapsed() > PASS {
                continue;
            }
            reply.next = at + Duration::from_secs(request.refresh.unwrap_or(interval).into());
            match if offline {
                Err(Failure::Offline)
            } else {
                fetch(request)
            } {
                Ok(data) => {
                    if let Response::Json(value) = &data {
                        reply.size = value.to_string().len();
                        fresh = true;
                    }
                    reply.data = Some(data);
                    reply.failure = None;
                    reply.updated = Some(now);
                    granted = true;
                }
                Err(failure) => {
                    // Try a missing reply again soon, however long it could be kept.
                    let retry = Duration::from_secs(interval.into());
                    reply.next = reply.next.min(at + retry);
                    offline |= failure == Failure::Offline;
                    refused |= failure == Failure::Denied;
                    revoked |= failure == Failure::Denied && reply.data.is_some();
                    reply.failure = Some(failure);
                }
            }
        }
        self.replies.trim();
        self.readings.clear();
        self.images.clear();
        let mut named = json!({});
        for (name, id) in &self.replies.current {
            let reply = &self.replies.entries[id];
            let slot = if requests[name].image {
                Slot::Image(name.clone())
            } else {
                Slot::Named(name.clone())
            };
            self.readings.insert(
                slot,
                Reading {
                    next: reply.next,
                    updated: reply.updated,
                    stale: reply.failure.is_some(),
                },
            );
            match &reply.data {
                Some(Response::Json(value)) => named[name] = value.clone(),
                Some(Response::Image(image)) => {
                    self.images.insert(name.clone(), image.clone());
                }
                None => {}
            }
        }
        if let Some(reading) = self.live.reading(at) {
            granted |= self.live.ready();
            refused |= self.live.failure == Some(Failure::Denied);
            self.readings.insert(Slot::Live, reading);
        }
        // Without a single reading, the card says why instead of looking empty.
        self.failure = self
            .replies
            .current
            .iter()
            .filter(|(name, _)| !requests[*name].image)
            .find_map(|(_, id)| self.replies.entries[id].failure.clone())
            .or_else(|| self.live.failure.clone());
        self.named = named;
        if self.has_replies() || self.live.received() {
            self.failure = None;
        }
        // A request that worked before and is now refused means the token is gone. One the
        // token never covered must not hide what the others can still fetch.
        let nothing = self.readings.values().all(|r| r.stale);
        self.denied = !granted && (revoked || (nothing && (refused || self.denied)));
        fresh
    }

    pub(super) fn has_replies(&self) -> bool {
        self.named
            .as_object()
            .is_some_and(|feeds| !feeds.is_empty())
    }

    pub(super) fn feeds(&self) -> &Value {
        &self.named
    }
}
