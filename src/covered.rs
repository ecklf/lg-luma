//! When Luma gives its graphics memory back: another app covers it and nobody sees its pictures.
//!
//! webOS reports a covering app as `Minimized`. Quick settings, the volume bar, the input list
//! and the App Switcher only take the focus (`FocusLost`), so Luma stays complete behind them.
use std::time::{Duration, Instant};

/// A quick look at another app and back costs nothing.
const DELAY: Duration = Duration::from_secs(3);

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Covered for `DELAY` and nothing drawn since.
    Release,
    /// On screen again after a release: the next frame loads everything it shows.
    Return,
}

#[derive(Default)]
pub struct Covered {
    /// Since when Luma is covered and has drawn nothing.
    quiet: Option<Instant>,
    drawn: u64,
    /// Nothing was drawn since the last release.
    empty: bool,
    released: bool,
}

impl Covered {
    /// Call once per event-loop pass. `drawn` counts the scenes laid out: the App Switcher over
    /// another app and a paired browser's preview draw while Luma is covered, and what they
    /// loaded is released as well.
    pub fn step(&mut self, visible: bool, drawn: u64, now: Instant) -> Option<Step> {
        if visible {
            self.quiet = None;
            return std::mem::take(&mut self.released).then_some(Step::Return);
        }
        if self.quiet.is_none() || self.drawn != drawn {
            self.quiet = Some(now);
            self.drawn = drawn;
            self.empty = false;
        }
        if self.empty || now.duration_since(self.quiet?) < DELAY {
            return None;
        }
        self.empty = true;
        self.released = true;
        Some(Step::Release)
    }

    pub fn released(&self) -> bool {
        self.released
    }
}

/// Returns freed heap pages to the system. glibc otherwise keeps them for later.
pub fn trim_heap() {
    #[cfg(all(feature = "webos", target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::malloc_trim(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs (milliseconds, visible, scenes drawn) and returns the steps with their time.
    fn run(passes: &[(u64, bool, u64)]) -> Vec<(u64, Step)> {
        let start = Instant::now();
        let mut covered = Covered::default();
        passes
            .iter()
            .filter_map(|&(ms, visible, drawn)| {
                let now = start + Duration::from_millis(ms);
                Some((ms, covered.step(visible, drawn, now)?))
            })
            .collect()
    }

    #[test]
    fn a_cover_releases_once_after_the_delay_and_returns_once() {
        let passes = [
            (0, true, 1),
            (100, false, 1),
            (3050, false, 1),
            (3100, false, 1),
            (3350, false, 1),
            (900_000, false, 1),
            (900_010, true, 1),
            (900_020, true, 2),
        ];
        let steps = [(3100, Step::Release), (900_010, Step::Return)];
        assert_eq!(run(&passes), steps);
    }

    #[test]
    fn short_covers_never_add_up_to_a_release() {
        let passes: Vec<_> = (0..20).map(|i| (i * 2000, i % 2 == 0, 1)).collect();
        assert_eq!(run(&passes), []);
    }

    #[test]
    fn pictures_drawn_while_covered_are_released_after_another_delay() {
        let passes = [
            (0, false, 1),
            (3000, false, 1),
            (5000, false, 4),
            (7000, false, 5),
            (9000, false, 5),
            (10_000, false, 5),
            (11_000, true, 5),
        ];
        let steps = [
            (3000, Step::Release),
            (10_000, Step::Release),
            (11_000, Step::Return),
        ];
        assert_eq!(run(&passes), steps);
    }

    #[test]
    fn a_window_that_starts_hidden_releases_too() {
        let passes = [(0, false, 0), (3000, false, 0), (60_000, true, 0)];
        let steps = [(3000, Step::Release), (60_000, Step::Return)];
        assert_eq!(run(&passes), steps);
    }
}
