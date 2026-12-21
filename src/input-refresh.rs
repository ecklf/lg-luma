//! Refresh TV inputs and USB storage, without reloading apps or queueing repeated reads.
use crate::model::Input;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Refresh {
    next: Option<Instant>,
    /// Newest requested input refresh generation.
    generation: u64,
    /// Generation currently in flight, if any.
    in_flight: Option<u64>,
    /// Latest completed snapshot and the generation that produced it.
    pending: Option<(u64, Vec<Input>)>,
}

impl Refresh {
    const INTERVAL: Duration = Duration::from_secs(2);
    const RETRY: Duration = Duration::from_secs(10);

    #[cfg(test)]
    pub fn due(&mut self, now: Instant, active: bool) -> bool {
        let next = self.generation + 1;
        self.due_with(now, active, || next)
    }

    pub fn due_with(&mut self, now: Instant, active: bool, start: impl FnOnce() -> u64) -> bool {
        if !active {
            return false;
        }
        if self.in_flight.is_some() || now < *self.next.get_or_insert(now + Self::INTERVAL) {
            return false;
        }
        let generation = start();
        self.started(generation);
        true
    }

    /// Record an in-flight input refresh generation (e.g. triggered by an apps-first refresh).
    pub fn started(&mut self, generation: u64) {
        if generation > self.generation {
            self.generation = generation;
            self.in_flight = Some(generation);
        }
    }

    /// An EIM event invalidates the timer without queueing another in-flight read.
    pub fn invalidate(&mut self, now: Instant) {
        self.next = Some(now);
    }

    /// Record a completed input refresh for `generation`. Superseded completions
    /// (`generation < self.generation`) are discarded without publishing stale
    /// snapshots, clearing the active in-flight marker, or resetting backoff.
    pub fn completed(
        &mut self,
        now: Instant,
        generation: u64,
        result: Result<Vec<Input>, String>,
    ) -> Result<bool, String> {
        if generation < self.generation {
            return Ok(false);
        }
        self.generation = generation;
        self.in_flight = None;
        self.next = Some(
            now + if result.is_ok() {
                Self::INTERVAL
            } else {
                Self::RETRY
            },
        );
        self.pending = Some((generation, result?));
        Ok(true)
    }

    /// Keep the latest snapshot until the current interaction has finished.
    /// If a newer generation is already in flight, defer an older pending
    /// snapshot until that read resolves (replaced on success, or published as
    /// the last valid snapshot if the newer read fails).
    pub fn take_pending(&mut self, ready: bool) -> Option<Vec<Input>> {
        if !ready {
            return None;
        }
        let &(pending_generation, _) = self.pending.as_ref()?;
        if self
            .in_flight
            .is_some_and(|active| pending_generation < active)
        {
            return None;
        }
        self.pending.take().map(|(_, inputs)| inputs)
    }

    /// A later complete inventory already contains newer input data.
    pub fn superseded(&mut self, now: Instant) {
        self.pending = None;
        self.in_flight = None;
        self.next = Some(now + Self::INTERVAL);
    }
}
