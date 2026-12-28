//! The open connection of one card and what its messages add up to. It is open only while
//! the card is on screen, and the last state stays there until it is back.
use super::Reading;
use luma_widget_runtime::{Access, Failure, Link, Live, Plan, Sender};
use serde_json::Value;
use std::time::{Duration, Instant};

/// Messages can arrive in bursts. Redraw for them at most this often.
const PAUSE: Duration = Duration::from_millis(400);
const RETRY: Duration = Duration::from_secs(5);
/// A server that refuses the login may also count attempts.
const LONGEST: Duration = Duration::from_secs(300);
/// A connection that lasted this long was fine, so the next one may follow quickly.
const STEADY: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Stream {
    link: Option<Link>,
    /// `ctx.live`
    pub(super) state: Value,
    updated: Option<i64>,
    pub(super) failure: Option<Failure>,
    tries: u32,
    retry: Option<Instant>,
    quiet: Option<Instant>,
    // Closed with the page, and opened again with it.
    paused: bool,
}

impl Stream {
    pub(super) fn due(&self, at: Instant) -> bool {
        self.paused
            || self.retry.is_some_and(|retry| retry <= at)
            || (self.link.as_ref().is_some_and(Link::fresh)
                && self.quiet.is_none_or(|quiet| quiet <= at))
    }

    pub(super) fn pause(&mut self) {
        if self.link.take().is_some() || self.retry.take().is_some() {
            self.paused = true;
            self.tries = 0;
        }
    }

    /// New messages for the script. Notices when the connection came up or ended.
    pub(super) fn take(&mut self, at: Instant) -> Vec<Value> {
        self.paused = false;
        self.quiet = Some(at + PAUSE);
        let Some(link) = &self.link else {
            return vec![];
        };
        let ready = link.ready();
        let age = at.saturating_duration_since(link.begun);
        let (messages, ended) = link.take();
        self.settle(ready, ended, age, at);
        messages
    }

    fn settle(&mut self, ready: bool, ended: Option<Failure>, age: Duration, at: Instant) {
        if let Some(failure) = ended {
            if age >= STEADY {
                self.tries = 0;
            }
            self.fail(failure, at);
        } else if ready {
            self.failure = None;
        }
    }

    fn fail(&mut self, failure: Failure, at: Instant) {
        let wait = if failure == Failure::Denied {
            LONGEST
        } else {
            LONGEST.min(RETRY * 2u32.pow(self.tries.min(6)))
        };
        self.link = None;
        self.tries += 1;
        self.retry = Some(at + wait);
        self.failure = Some(failure);
    }

    /// Keep what the script made of the messages, or accept that it gave up on them.
    pub(super) fn apply(&mut self, plan: &mut Plan, received: bool, at: Instant, now: i64) {
        if let Some(reason) = plan.refused.take() {
            self.fail(Failure::Failed(reason), at);
            return;
        }
        self.state = std::mem::take(&mut plan.state);
        if received {
            self.updated = Some(now);
        }
    }

    /// Open, keep or replace the connection the script asks for.
    pub(super) fn follow(&mut self, live: Option<&Live>, access: Option<&Access>, at: Instant) {
        let Some(live) = live else {
            *self = Self {
                quiet: self.quiet,
                ..Self::default()
            };
            return;
        };
        // Captures and demo runs never connect.
        let Some(access) = access else {
            self.failure = Some(Failure::Offline);
            return;
        };
        if let Some(link) = &self.link {
            if link.follows(live) {
                return;
            }
            // What came from somewhere else says nothing about the new source.
            *self = Self {
                quiet: self.quiet,
                ..Self::default()
            };
        }
        if self.retry.is_none_or(|retry| retry <= at) {
            self.retry = None;
            self.link = Some(Link::open(access, live));
        }
    }

    pub(super) fn received(&self) -> bool {
        self.updated.is_some()
    }

    pub(super) fn ready(&self) -> bool {
        self.link.as_ref().is_some_and(Link::ready)
    }

    /// The first attempt is still under way, so there is nothing to show or explain yet.
    pub(super) fn connecting(&self) -> bool {
        self.link.is_some() && self.failure.is_none() && !self.received() && !self.ready()
    }

    pub(super) fn sender(&self) -> Option<Sender> {
        self.link.as_ref().map(Link::sender)
    }

    /// How fresh `ctx.live` is. It has its own schedule, so it never makes the card due.
    pub(super) fn reading(&self, at: Instant) -> Option<Reading> {
        (self.link.is_some() || self.failure.is_some()).then(|| Reading {
            next: at + Duration::from_secs(86400),
            updated: self.updated,
            stale: self.failure.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_wait_longer_each_time_until_a_connection_lasts() {
        let start = Instant::now();
        let mut stream = Stream::default();
        let mut wait = |ended: Failure, age: u64| {
            stream.settle(false, Some(ended), Duration::from_secs(age), start);
            assert!(stream.failure.is_some());
            stream.retry.unwrap().duration_since(start).as_secs()
        };
        for expected in [5, 10, 20, 40, 80, 160, 300, 300] {
            assert_eq!(wait(Failure::Offline, 1), expected);
        }
        assert_eq!(wait(Failure::Offline, 60), 5);
        assert_eq!(wait(Failure::Denied, 1), 300);
        assert!(!stream.due(start) && stream.due(start + LONGEST));
        stream.settle(true, None, Duration::ZERO, start);
        assert_eq!(stream.failure, None);
    }

    #[test]
    fn leaving_home_closes_the_connection_and_returning_opens_it_at_once() {
        let start = Instant::now();
        let mut stream = Stream::default();
        // A card that follows nothing has nothing to resume.
        stream.pause();
        assert!(!stream.due(start));
        stream.fail(Failure::Offline, start);
        stream.state = serde_json::json!({"lamp":"on"});
        stream.pause();
        assert!(stream.due(start) && stream.retry.is_none());
        assert!(stream.take(start).is_empty());
        assert!(!stream.due(start));
        // The last state stays on screen meanwhile.
        assert_eq!(stream.state["lamp"], "on");
    }

    #[test]
    fn a_script_that_gives_up_keeps_the_last_state() {
        let start = Instant::now();
        let mut stream = Stream::default();
        let state = serde_json::json!({"lamp":"on"});
        let mut plan = Plan {
            state: state.clone(),
            ..Default::default()
        };
        stream.apply(&mut plan, true, start, 10);
        assert!(stream.received() && stream.failure.is_none());
        plan.refused = Some("No such device".into());
        stream.apply(&mut plan, true, start, 20);
        assert_eq!(stream.failure, Some("No such device".into()));
        assert_eq!((&stream.state, stream.updated), (&state, Some(10)));
        let reading = stream.reading(start).unwrap();
        assert!(reading.stale && reading.updated == Some(10));
        // Without the network, e.g. in a capture, nothing is ever opened.
        stream.follow(None, None, start);
        assert!(stream.reading(start).is_none());
    }
}
