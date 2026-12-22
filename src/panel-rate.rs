//! After 50 Hz broadcast TV, LG's scaler leaves the panel and with it every Home frame at 50 Hz.
//! `Watch` notices the slow panel from the intervals of back-to-back presented frames and has the
//! root helper (tv-helper/src/panel.rs) bring it back to 60 Hz.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Instant,
};

/// Intervals above this are pauses between redraws, not one refresh period.
const MAX_PERIOD_MS: f64 = 30.;
/// A 50 Hz period is 20 ms; 60 Hz is 16.7 ms. Median and mean in this band are a slow panel;
/// dropped 60 Hz frames move only the mean, busy frames move both past it.
const SLOW_BAND_MS: (f64, f64) = (19., 21.5);
/// Below this median and mean a panel counts as 60 Hz; between the bands the frames were uneven.
const FAST_MS: (f64, f64) = (18., 19.);
/// Few enough to notice 50 Hz within 0.2 s; an uneven burst is measured again.
const SAMPLES: usize = 10;
/// Frames Home may force after being shown to measure the period: Home is often still when it
/// appears, and the switch should happen before the first key press, not during it.
/// Leaves room to repeat a measurement that startup work made unusable.
const PROBE_FRAMES: usize = SAMPLES * 8;
/// A second attempt covers a switch that did not take.
const ATTEMPTS: usize = 2;
/// Failed switches in a row after which Home stops trying: no root, or a TV without support.
const FAILURES: usize = 3;

pub struct Watch {
    last_present: Option<Instant>,
    intervals: Vec<f64>,
    /// Settled until Home is shown again: video, which changes the rate, never plays above Home.
    checked: bool,
    attempts: usize,
    probe_left: usize,
    running: Arc<AtomicBool>,
    failures: Arc<AtomicUsize>,
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            last_present: None,
            intervals: Vec::new(),
            checked: false,
            attempts: 0,
            probe_left: PROBE_FRAMES,
            running: Arc::default(),
            failures: Arc::default(),
        }
    }
}

impl Watch {
    /// True while Home should present frames back to back to measure the panel period.
    pub fn probing(&self) -> bool {
        !self.checked && self.probe_left > 0 && !self.paused()
    }

    fn paused(&self) -> bool {
        self.running.load(Ordering::Relaxed) || self.failures.load(Ordering::Relaxed) >= FAILURES
    }

    /// Called after each presented frame while Home is visible. True once, when the first
    /// burst of back-to-back frames since Home was shown shows a panel at about 50 Hz.
    pub fn presented(&mut self, now: Instant) -> bool {
        let previous = self.last_present.replace(now);
        if self.checked || self.paused() {
            return false;
        }
        self.probe_left = self.probe_left.saturating_sub(1);
        let Some(previous) = previous else {
            return false;
        };
        let interval = now.duration_since(previous).as_secs_f64() * 1000.;
        if interval > MAX_PERIOD_MS {
            return false;
        }
        self.intervals.push(interval);
        if self.intervals.len() < SAMPLES {
            return false;
        }
        let mut sorted = std::mem::take(&mut self.intervals);
        sorted.sort_by(f64::total_cmp);
        let median = sorted[sorted.len() / 2];
        let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
        let band = SLOW_BAND_MS.0..=SLOW_BAND_MS.1;
        let slow = band.contains(&median) && band.contains(&mean);
        if slow {
            // Measured once more after the switch, to see whether it took.
            self.attempts += 1;
            self.probe_left = PROBE_FRAMES;
            self.checked = self.attempts > ATTEMPTS;
        } else {
            // Neither 60 nor 50 Hz: Home was still busy, so measure again.
            self.checked = median < FAST_MS.0 && mean < FAST_MS.1;
        }
        eprintln!(
            "Luma panel: frame period {median:.1} ms (mean {mean:.1}, {:.1}-{:.1} ms){}",
            sorted[0],
            sorted[sorted.len() - 1],
            if slow { ", slow" } else { "" }
        );
        slow && !self.checked
    }

    /// Home was hidden or lost focus: the next showing may follow a video that changed the
    /// panel rate.
    pub fn hidden(&mut self) {
        self.last_present = None;
        self.intervals.clear();
        self.checked = false;
        self.probe_left = PROBE_FRAMES;
        self.attempts = 0;
    }

    /// Brings the panel back to 60 Hz on a worker thread unless one is still running.
    pub fn restore(&mut self) {
        if self.running.swap(true, Ordering::Relaxed) {
            return;
        }
        let running = self.running.clone();
        let failures = self.failures.clone();
        thread::spawn(move || {
            let started = Instant::now();
            match crate::platform::restore_panel_60hz() {
                Ok(()) => {
                    failures.store(0, Ordering::Relaxed);
                    eprintln!(
                        "Luma panel: 50 Hz after video, requested 60 Hz in {} ms",
                        started.elapsed().as_millis()
                    );
                }
                Err(error) => {
                    if !error.contains(luma_tv_helper::panel::LEFT_FRONT) {
                        failures.fetch_add(1, Ordering::Relaxed);
                    }
                    eprintln!("Luma panel: could not request 60 Hz: {error}");
                }
            }
            running.store(false, Ordering::Relaxed);
        });
    }
}

#[cfg(test)]
#[path = "panel-rate-tests.rs"]
mod tests;
