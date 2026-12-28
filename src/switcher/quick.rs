//! Per-opening TV controls below the scrollable list of inputs.
use super::{
    Action, Dock, Instant, Keycode, TV,
    advanced::{Panel, Section},
};
use crate::platform::{
    quick::{Command, Control, Snapshot},
    status::Status,
};
use std::{sync::mpsc, thread};

type Reply = (Snapshot, Option<Status>);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Focus {
    #[default]
    Inputs,
    Value(Control),
    ScreenOff,
    Advanced,
}

pub(super) const ROWS: [Focus; 6] = [
    Focus::Value(Control::Brightness),
    Focus::Value(Control::Picture),
    Focus::Value(Control::Sound),
    Focus::Value(Control::Sleep),
    Focus::ScreenOff,
    Focus::Advanced,
];
pub(super) const OPTIONS: usize = 7;

#[derive(Default)]
pub(super) struct Menu {
    pub focus: Focus,
    pub values: Snapshot,
    pub panel: Option<Panel>,
    pub expansion: f32,
    pub resize: Option<(Instant, f32)>,
    pub choice: Option<usize>,
    pub first: usize,
    pub failed: bool,
    // Keep the last confirmed snapshot until a write succeeds. A held slider
    // can request a newer position, but never builds up a queue of TV calls.
    pending: Option<mpsc::Receiver<Result<Reply, String>>>,
    brightness: Option<usize>,
    reload: bool,
    // The countdown last painted, so an open menu repaints as minutes pass.
    sleep_left: Option<u64>,
}

impl Menu {
    fn start(&mut self, job: impl FnOnce() -> Result<Reply, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        thread::spawn(move || {
            let _ = tx.send(job());
        });
    }

    pub fn open(&mut self, advanced: bool) {
        self.focus = if advanced {
            Focus::Advanced
        } else {
            Focus::Inputs
        };
        self.choice = None;
        self.failed = false;
        self.brightness = None;
        self.panel = advanced.then(|| Panel {
            section: Section::Picture,
            ..Panel::default()
        });
        self.expansion = if advanced { 1. } else { 0. };
        self.resize = None;
        if !TV {
            let controls: Vec<_> = Section::ALL
                .into_iter()
                .flat_map(Section::controls)
                .collect();
            self.values = Snapshot::demo_controls(&controls);
        }
        self.refresh();
    }

    /// Keep at most one operation in flight. If focus crosses several sections
    /// while waiting, only load the one that is still visible on completion.
    pub(super) fn refresh(&mut self) {
        self.brightness = None;
        if !TV {
            if let Some(p) = &mut self.panel {
                p.status = Status::demo();
            }
            return;
        }
        self.values = Snapshot::default();
        self.reload = self.pending.is_some();
        if !self.reload {
            let section = self.section();
            self.start(move || {
                Ok(match section {
                    None => (Snapshot::read(), None),
                    Some(page) => page.read(),
                })
            });
        }
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn loading(&self) -> bool {
        self.pending.is_some() && self.values.empty()
    }

    pub fn close(&mut self) {
        self.reload = false;
        self.brightness = None;
    }

    pub fn poll(&mut self) -> bool {
        let left = self.values.sleep_left();
        let ticked = std::mem::replace(&mut self.sleep_left, left) != left;
        let Some(rx) = &self.pending else {
            return ticked;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return ticked,
            Err(mpsc::TryRecvError::Disconnected) => Err("TV controls disconnected".into()),
            Ok(result) => result,
        };
        self.pending = None;
        if self.reload {
            self.refresh();
        } else {
            match result {
                Ok((values, status)) => {
                    self.values = values;
                    if let Some(panel) = &mut self.panel {
                        if let Some(status) = status {
                            panel.status = status;
                        }
                        if panel
                            .item()
                            .is_some_and(|item| !item.editable(&self.values))
                        {
                            panel.row = None;
                        }
                    } else if !self.enabled(self.focus) {
                        // If the TV cannot adjust brightness, start at the next
                        // supported setting, never on Screen off.
                        self.focus = self.first_control();
                    }
                    if let Some(index) = self.brightness.take() {
                        self.apply(Control::Brightness, index);
                    }
                }
                Err(error) => {
                    eprintln!("Quick Settings: {error}");
                    self.brightness = None;
                    self.failed = true;
                }
            }
        }
        true
    }

    pub fn first_control(&self) -> Focus {
        if self.loading() {
            return ROWS[0];
        }
        ROWS.into_iter()
            .find(|&row| matches!(row, Focus::Value(_)) && self.enabled(row))
            .unwrap_or(Focus::Advanced)
    }

    pub fn at_first_control(&self) -> bool {
        self.choice.is_none()
            && match self.focus {
                Focus::Value(_) => self.focus == self.first_control(),
                Focus::ScreenOff => self.first_control() == Focus::Advanced,
                _ => false,
            }
    }

    pub fn enabled(&self, row: Focus) -> bool {
        match row {
            Focus::Value(c) => self.values.choices(c).len() > 1,
            _ => true,
        }
    }

    pub fn index(&self, c: Control) -> Option<usize> {
        if c == Control::Brightness && self.brightness.is_some() {
            return self.brightness;
        }
        let current = self.values.value(c)?;
        self.values.choices(c).iter().position(|v| v == current)
    }

    pub fn select(&mut self, index: usize) {
        let Focus::Value(c) = self.focus else { return };
        let last = self.values.choices(c).len().saturating_sub(1);
        let index = index.min(last);
        self.choice = Some(index);
        self.first = self.first.clamp((index + 1).saturating_sub(OPTIONS), index);
    }

    pub fn step(&mut self, by: isize) {
        if let Some(index) = self.choice {
            self.select(index.saturating_add_signed(by));
        } else if by > 0 && matches!(self.focus, Focus::ScreenOff | Focus::Advanced) {
            // The footer is a continuation, not an extra remote stop. Preserve
            // the originating row for Back and never activate Screen off here.
            self.show(Some(Section::Picture));
        } else if let Some(mut i) = ROWS.iter().position(|row| *row == self.focus) {
            if by == 0 {
                return;
            }
            while let Some(next) = i.checked_add_signed(by).filter(|i| *i < ROWS.len()) {
                i = next;
                // A Down press during discovery must not skip straight to Screen off.
                if self.loading() && matches!(ROWS[i], Focus::Value(_)) {
                    break;
                }
                if self.enabled(ROWS[i]) {
                    self.focus = ROWS[i];
                    self.failed = false;
                    break;
                }
            }
        }
    }

    pub fn apply(&mut self, c: Control, index: usize) {
        let Some(value) = self.values.choices(c).get(index) else {
            return;
        };
        if self.pending.is_some() {
            if self.brightness.is_some() && c == Control::Brightness {
                self.brightness = Some(index);
            }
            return;
        }
        // Choosing the same preset again restarts a sleep timer that is running.
        let restart = c == Control::Sleep && self.values.sleep_left().is_some();
        if !restart && Some(value.as_str()) == self.values.value(c) {
            return;
        }
        let mut changed = self.values.clone();
        let Some(command) = changed.set(c, value) else {
            return;
        };
        self.failed = false;
        if !TV {
            self.values = changed;
            return;
        }
        let section = self.section();
        if c == Control::Brightness && section.is_none() {
            self.brightness = Some(index);
        }
        self.start(move || {
            command.execute()?;
            // Modes and toggles can change the other available settings. Read a
            // sleep timer back so the row only counts down if the TV started it.
            Ok(match section {
                Some(page) if !c.is_slider() => page.read(),
                None if matches!(c, Control::Picture | Control::Sleep) => (Snapshot::read(), None),
                _ => (changed, None),
            })
        });
    }
}

impl Dock<'_> {
    pub(super) fn back(&mut self) -> bool {
        if self.picker.is_some() {
            if let Some(panel) = &mut self.menu.panel {
                self.launch_status = None;
                if panel.draft.take().is_some() || panel.row.take().is_some() {
                    return true;
                }
                if self.root != Some(super::Destination::Advanced) {
                    self.menu.show(None);
                    return true;
                }
            } else if self.menu.choice.take().is_some() {
                return true;
            } else if self.root == Some(super::Destination::Switcher) {
                return self.close_picker();
            }
        }
        self.root = None;
        false
    }

    pub(super) fn quick_activate(&mut self) -> Option<Action> {
        match self.menu.focus {
            Focus::Inputs => self.activate(),
            Focus::Advanced => {
                self.launch_status = None;
                self.menu.show(Some(Section::Picture));
                None
            }
            Focus::ScreenOff => Some(Action::Tv(Command::ScreenOff)),
            Focus::Value(Control::Brightness) => None,
            Focus::Value(c) => {
                if let Some(index) = self.menu.choice.take() {
                    self.menu.apply(c, index);
                } else if self.menu.pending.is_none() && self.menu.values.choices(c).len() > 1 {
                    self.menu.first = 0;
                    self.menu.select(self.menu.index(c)?);
                }
                None
            }
        }
    }

    pub(super) fn quick_key(&mut self, key: Keycode, repeat: bool) -> Option<Action> {
        use Keycode as K;
        match key {
            // The first input (or first available control without inputs) keeps
            // the shortcut to the Advanced footer. Never wrap a choice list.
            K::Up
                if !repeat
                    && self.picker.as_ref().is_some_and(|p| {
                        if self.menu.focus == Focus::Inputs {
                            p.selected == 0
                        } else {
                            p.inputs.is_empty() && self.menu.at_first_control()
                        }
                    }) =>
            {
                self.launch_status = None;
                self.menu.failed = false;
                self.menu.focus = Focus::Advanced;
            }
            K::Up => self.step(-1),
            K::Down => {
                // Holding the opening Down must not race past the active input.
                if !repeat || self.repeat_arrow == Some(key) {
                    self.step(1);
                    self.repeat_arrow = self.menu.panel.is_none().then_some(key);
                }
            }
            K::Return | K::KpEnter if !repeat => return self.quick_activate(),
            K::Left | K::Right => {
                // Only repeat a horizontal adjustment started on this slider.
                if repeat && self.repeat_arrow != Some(key) {
                    return None;
                }
                let forward = (key == K::Right) != self.prefs.language.is_rtl();
                let delta = if forward { 1 } else { -1 };
                if self.menu.choice.is_some() {
                    if !forward && !repeat {
                        self.back();
                    }
                } else {
                    match self.menu.focus {
                        Focus::Inputs => {
                            self.back();
                        }
                        Focus::Value(Control::Brightness) => {
                            let c = Control::Brightness;
                            let index = self.menu.index(c)?;
                            let last = self.menu.values.choices(c).len() - 1;
                            self.menu.apply(
                                c,
                                index
                                    .saturating_add_signed(delta * if repeat { 5 } else { 1 })
                                    .min(last),
                            );
                            self.repeat_arrow = Some(key);
                        }
                        Focus::Advanced | Focus::Value(_) if forward && !repeat => {
                            return self.quick_activate();
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advanced_category_reads_are_silent_but_saves_and_errors_still_show() {
        use crate::{model::Preferences, renderer::Draw, switcher::test_assets};
        let prefs = Preferences {
            reduced_motion: true,
            ..Default::default()
        };
        let assets = test_assets();
        let mut dock = Dock::new(&prefs);
        dock.reveal = 1.;
        dock.open_quick();
        dock.menu.show(Some(Section::Picture));
        dock.animate_picker();
        let (tx, rx) = mpsc::channel();
        dock.menu.pending = Some(rx);
        let values = std::mem::take(&mut dock.menu.values);
        let scene = dock.scene(&assets, "", "");
        assert!(dock.menu.loading());
        assert!(
            !scene
                .iter()
                .any(|draw| matches!(draw, Draw::Text(text, r, ..) if text == "…" || r.y > 932.))
        );
        let has_notice = |dock: &Dock<'_>, key| {
            dock.scene(&assets, "", "").iter().any(|draw| matches!(draw, Draw::Text(text, r, ..) if r.y > 932. && text == prefs.language.t(key)))
        };
        dock.menu.values = values;
        assert!(has_notice(&dock, "webSaving"));
        tx.send(Err("denied".into())).unwrap();
        assert!(dock.menu.poll());
        assert!(has_notice(&dock, "quickFailed"));
    }

    #[test]
    fn a_running_sleep_timer_repaints_and_can_restart_from_the_same_preset() {
        let c = Control::Sleep;
        let mut menu = Menu::default();
        menu.open(false);
        let preset = |menu: &Menu, value| {
            let found = menu.values.choices(c).iter().position(|v| v == value);
            found.unwrap()
        };
        let (off, thirty) = (preset(&menu, "off"), preset(&menu, "30"));
        assert!(!menu.poll());
        menu.apply(c, thirty);
        assert_eq!(menu.values.sleep_left(), Some(30));
        assert!(menu.poll(), "a new countdown repaints");
        assert!(!menu.poll(), "the same minute does not");

        // 22 minutes are left, which the 30-minute preset still covers.
        menu.values.run_sleep_timer(22 * 60);
        assert!(menu.poll());
        assert_eq!(menu.index(c), Some(thirty));
        menu.apply(c, thirty);
        assert_eq!(menu.values.sleep_left(), Some(30));

        menu.apply(c, off);
        assert_eq!(menu.values.sleep_left(), None);
        assert!(menu.poll());
    }

    #[test]
    fn both_panels_show_the_minutes_left_instead_of_the_preset() {
        use crate::{model::Preferences, renderer::Draw, switcher::test_assets};
        let prefs = Preferences {
            reduced_motion: true,
            ..Default::default()
        };
        let assets = test_assets();
        let mut dock = Dock::new(&prefs);
        dock.reveal = 1.;
        dock.open_quick();
        for section in [None, Some(Section::Tv)] {
            dock.menu.show(section);
            dock.animate_picker();
            dock.menu.values.run_sleep_timer(22 * 60);
            let scene = dock.scene(&assets, "", "");
            let shown = |label: &str| {
                scene
                    .iter()
                    .any(|draw| matches!(draw, Draw::Text(text, ..) if text == label))
            };
            assert!(shown("22 min") && !shown("30 min"), "{section:?}");
        }
    }

    #[test]
    fn unavailable_brightness_skips_to_a_supported_control_or_advanced_not_screen_off() {
        let mut menu = Menu::default();
        for (controls, expected) in [
            (vec![Control::Picture], Focus::Value(Control::Picture)),
            (vec![], Focus::Advanced),
        ] {
            menu.open(false);
            menu.values = Snapshot::default();
            let (tx, rx) = mpsc::channel();
            menu.pending = Some(rx);
            menu.focus = menu.first_control();
            menu.step(1);
            assert_eq!(menu.focus, Focus::Value(Control::Brightness));
            tx.send(Ok((Snapshot::demo_controls(&controls), None)))
                .unwrap();
            assert!(menu.poll());
            assert_eq!(menu.focus, expected);
            assert_eq!(menu.values.value(Control::Brightness), None);
        }
    }

    #[test]
    fn brightness_coalesces_to_the_latest_value_and_rolls_back_on_denial() {
        let c = Control::Brightness;
        let mut menu = Menu::default();
        menu.open(false);
        for success in [true, false] {
            let (tx, rx) = mpsc::channel();
            menu.pending = Some(rx);
            menu.brightness = Some(81);
            menu.apply(c, 85);
            menu.apply(c, 90);
            assert_eq!(menu.index(c), Some(90));
            assert_eq!(menu.values.value(c), Some("80"));
            assert!(!menu.poll());
            let mut reply = menu.values.clone();
            reply.set(c, "81").unwrap();
            tx.send(if success {
                Ok((reply, None))
            } else {
                Err("denied".into())
            })
            .unwrap();
            assert!(menu.poll());
            assert_eq!(menu.failed, !success);
            assert_eq!(menu.index(c), Some(if success { 90 } else { 80 }));
            assert!(menu.pending.is_none());
            menu.open(false);
        }
    }
}
