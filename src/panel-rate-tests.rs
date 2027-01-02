use super::Watch;
use std::time::{Duration, Instant};

/// Feeds `frames` presentations `period_ms` apart and returns how often the watch asked for 60 Hz.
fn burst(watch: &mut Watch, start: &mut Instant, frames: usize, period_ms: f64) -> usize {
    (0..frames)
        .filter(|_| {
            *start += Duration::from_secs_f64(period_ms / 1000.);
            watch.presented(*start)
        })
        .count()
}

#[test]
fn a_50_hz_panel_is_switched_and_checked_again() {
    let mut watch = Watch::default();
    let mut now = Instant::now();
    assert_eq!(burst(&mut watch, &mut now, 12, 20.), 1);
    // The switch took: nothing more to do.
    assert!(watch.probing());
    assert_eq!(burst(&mut watch, &mut now, 60, 16.67), 0);
    assert!(!watch.probing());
    // A panel that stays at 50 Hz is tried twice per showing, not forever.
    watch.hidden();
    assert_eq!(burst(&mut watch, &mut now, 300, 20.), 2);
    assert!(!watch.probing());
}

#[test]
fn a_60_hz_panel_and_occasional_dropped_frames_are_left_alone() {
    let mut watch = Watch::default();
    let mut now = Instant::now();
    let mut asked = 0;
    for _ in 0..20 {
        asked += burst(&mut watch, &mut now, 5, 16.67);
        asked += burst(&mut watch, &mut now, 1, 33.3);
    }
    assert_eq!(asked, 0);
}

#[test]
fn pauses_between_redraws_are_not_refresh_periods() {
    let mut watch = Watch::default();
    let mut now = Instant::now();
    // Idle frames a second apart, then 60 Hz animation: never slow.
    assert_eq!(burst(&mut watch, &mut now, 30, 1000.), 0);
    assert_eq!(burst(&mut watch, &mut now, 60, 16.67), 0);
    // Bursts of 50 Hz frames separated by pauses still add up to one report.
    let mut watch = Watch::default();
    let mut asked = 0;
    for _ in 0..10 {
        asked += burst(&mut watch, &mut now, 5, 20.);
        asked += burst(&mut watch, &mut now, 1, 500.);
    }
    assert_eq!(asked, 2);
}

#[test]
fn a_shown_home_probes_a_bounded_number_of_frames() {
    let mut watch = Watch::default();
    let mut now = Instant::now();
    assert!(watch.probing());
    // 60 Hz: the check completes and probing stops.
    burst(&mut watch, &mut now, 30, 16.67);
    assert!(!watch.probing());
    watch.hidden();
    assert!(watch.probing());
    // Frames too far apart to measure: probing still ends.
    burst(&mut watch, &mut now, 200, 40.);
    assert!(!watch.probing());
}

#[test]
fn a_busy_start_is_measured_again() {
    let mut watch = Watch::default();
    let mut now = Instant::now();
    // Startup work stretches the first frames past any panel rate.
    assert_eq!(burst(&mut watch, &mut now, 21, 24.), 0);
    assert!(watch.probing());
    assert_eq!(burst(&mut watch, &mut now, 12, 20.), 1);
}

#[test]
fn a_60_hz_panel_with_uneven_frames_is_left_alone() {
    let mut watch = Watch::default();
    let mut now = Instant::now();
    let asked: usize = (0..30)
        .map(|i| burst(&mut watch, &mut now, 1, if i % 2 == 0 { 16.7 } else { 20. }))
        .sum();
    assert_eq!(asked, 0);
}

#[test]
fn repeated_failures_end_the_measurements() {
    let mut watch = Watch::default();
    let mut now = Instant::now();
    watch
        .failures
        .store(super::FAILURES, std::sync::atomic::Ordering::Relaxed);
    assert!(!watch.probing());
    assert_eq!(burst(&mut watch, &mut now, 60, 20.), 0);
    watch.hidden();
    assert!(!watch.probing());
}
