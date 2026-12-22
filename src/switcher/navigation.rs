//! Focus and scrolling belong to a row, not to the overlay. Opening Inputs never
//! mutates the selection in the (possibly still loading) recent history.
use super::{Action, App, Input, Instant, Keycode, Preferences, Style, TV, mpsc, platform, thread};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shortcut {
    Luma,
    Network,
    Settings,
}

impl Shortcut {
    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::Luma => "luma-mono",
            Self::Network => "wifi",
            Self::Settings => "ribbon-gear",
        }
    }
}

#[derive(Default)]
pub(super) struct Row {
    pub(super) selected: usize,
    pub(super) position: f32,
    pub(super) status: &'static str,
    from: f32,
    pub(super) target: f32,
}

impl Row {
    fn new(index: usize, status: &'static str) -> Self {
        Self {
            selected: index,
            status,
            ..Self::default()
        }
    }

    fn focus(&mut self, index: usize, target: f32) -> bool {
        if self.selected == index && self.target == target {
            return false;
        }
        self.selected = index;
        self.from = self.position;
        self.target = target;
        true
    }
}

pub(super) struct Picker {
    pub(super) row: Row,
    pub(super) inputs: Vec<Input>,
}

pub(super) struct Dock<'a> {
    pub(super) prefs: &'a Preferences,
    pub(super) style: Style,
    pub(super) opened: Instant,
    pub(super) reveal: f32,
    pub(super) apps: Vec<App>,
    pub(super) recents: Row,
    shortcuts: Vec<Shortcut>,
    pub(super) dismissal: Option<f32>,
    pub(super) launch_status: Option<&'static str>,
    pub(super) picker: Option<Picker>,
    // At most one inventory read even if the row is opened repeatedly.
    pub(super) loading: Option<mpsc::Receiver<Result<Vec<Input>, String>>>,
    pub(super) focused_at: Instant,
    pub(super) row_progress: f32,
    row_changed: Option<Instant>,
}

impl<'a> Dock<'a> {
    pub(super) fn new(prefs: &'a Preferences) -> Self {
        let shortcuts: Vec<_> = [
            (prefs.switcher_luma, Shortcut::Luma),
            (prefs.switcher_network, Shortcut::Network),
            (prefs.switcher_settings, Shortcut::Settings),
        ]
        .into_iter()
        .filter_map(|(enabled, shortcut)| enabled.then_some(shortcut))
        .collect();
        let opened = Instant::now();
        Self {
            prefs,
            style: prefs.switcher_style,
            opened,
            reveal: 0.,
            apps: Vec::new(),
            recents: Row::new(shortcuts.len(), prefs.language.t("switcherLoading")),
            shortcuts,
            dismissal: None,
            launch_status: None,
            picker: None,
            loading: None,
            focused_at: opened,
            row_progress: 0.,
            row_changed: None,
        }
    }

    pub(super) fn row(&self) -> &Row {
        self.picker.as_ref().map_or(&self.recents, |p| &p.row)
    }

    pub(super) fn shortcuts(&self) -> &[Shortcut] {
        if self.picker.is_some() {
            &[]
        } else {
            &self.shortcuts
        }
    }

    pub(super) fn inputs(&self) -> Option<&[Input]> {
        self.picker.as_ref().map(|p| p.inputs.as_slice())
    }

    pub(super) fn set_history(&mut self, result: Result<Vec<App>, String>) {
        let lang = self.prefs.language;
        self.recents.status = match result {
            Ok(apps) => {
                self.apps = apps;
                if self.apps.is_empty() {
                    lang.t("switcherEmpty")
                } else {
                    ""
                }
            }
            Err(error) => {
                eprintln!("Recent apps: {error}");
                lang.t("switcherUnavailable")
            }
        };
        // Do not jump to a shortcut while waiting for the first usable card.
        if self.apps.is_empty() {
            self.recents.selected = self
                .recents
                .selected
                .min(self.shortcuts.len().saturating_sub(1));
        }
    }

    pub(super) fn set_inputs(&mut self, result: Result<Vec<Input>, String>) {
        let prefs = self.prefs;
        let mut inputs = Vec::new();
        let status = match result {
            Ok(mut inventory) => {
                inventory.retain(|input| prefs.input_visible(input));
                inputs = inventory;
                if inputs.is_empty() {
                    prefs.language.t("noInputs")
                } else {
                    ""
                }
            }
            Err(error) => {
                eprintln!("Inputs: {error}");
                prefs.language.t("switcherInputsUnavailable")
            }
        };
        let selected = inputs
            .iter()
            .position(|v| v.connected == Some(true) && v.signal == Some(true))
            .or_else(|| inputs.iter().position(|v| v.connected == Some(true)))
            .unwrap_or(0);
        let position = selected as f32;
        self.picker = Some(Picker {
            inputs,
            row: Row {
                selected,
                position,
                from: position,
                target: position,
                status,
            },
        });
    }

    pub(super) fn focus(&mut self, i: usize, scroll: bool) {
        let (row, count, start) = match &mut self.picker {
            Some(p) => (&mut p.row, p.inputs.len(), 0),
            None => (
                &mut self.recents,
                self.shortcuts.len() + self.apps.len(),
                self.shortcuts.len(),
            ),
        };
        if count == 0 {
            return;
        }
        let next = i.min(count - 1);
        let target = if scroll {
            next.saturating_sub(start) as f32
        } else {
            row.position
        };
        if row.focus(next, target) {
            self.focused_at = Instant::now();
            self.launch_status = None;
        }
    }

    pub(super) fn step(&mut self, by: isize) {
        self.focus(self.row().selected.saturating_add_signed(by), true);
    }

    pub(super) fn active_style(&self) -> Style {
        if self.picker.is_some() {
            Style::TvOs
        } else {
            self.style
        }
    }

    pub(super) fn animate(&mut self, t: f32) {
        let style = self.active_style();
        let row = self
            .picker
            .as_mut()
            .map_or(&mut self.recents, |p| &mut p.row);
        let progress = if self.dismissal.is_none() {
            style.progress(t)
        } else {
            1. - (1. - t).powi(3)
        };
        row.position = row.from + (row.target - row.from) * progress;
        if self.dismissal.is_some() {
            if t < 1. {
                self.dismissal = Some(t);
                return;
            }
            self.dismissal = None;
            self.apps
                .remove(self.recents.selected - self.shortcuts.len());
            if self.apps.is_empty() {
                self.recents = Row::new(
                    self.shortcuts.len().saturating_sub(1),
                    self.prefs.language.t("switcherEmpty"),
                );
            } else {
                self.focus(self.recents.selected, true);
            }
        }
    }

    pub(super) fn animate_row(&mut self) -> bool {
        let t = match self.row_changed {
            Some(at) if !self.prefs.reduced_motion => (at.elapsed().as_secs_f32() / 0.18).min(1.),
            _ => 1.,
        };
        let progress = 1. - (1. - t).powi(3);
        self.row_progress = if self.picker.is_some() {
            progress
        } else {
            1. - progress
        };
        if t >= 1. {
            self.row_changed = None;
        }
        t < 1.
    }

    fn recent(&self) -> Option<&App> {
        self.apps
            .get(self.recents.selected.checked_sub(self.shortcuts.len())?)
    }

    pub(super) fn up(&mut self) -> Option<Action> {
        if self.close_picker() {
            return None;
        }
        self.recent().map(|app| Action::Close(app.id.clone()))
    }

    // Called only after webOS confirms the removal. Ignore navigation until the animation ends.
    pub(super) fn dismiss(&mut self) {
        if self.picker.is_some() || self.recent().is_none() {
            return;
        }
        self.launch_status = None;
        self.dismissal = Some(0.);
        self.focused_at = Instant::now();
        self.recents.from = self.recents.position;
        self.recents.target = (self.recents.selected - self.shortcuts.len())
            .min(self.apps.len().saturating_sub(2)) as f32;
    }

    pub(super) fn open_inputs(&mut self) {
        if self.picker.is_some() {
            return;
        }
        self.row_changed = Some(Instant::now());
        self.launch_status = None;
        self.picker = Some(Picker {
            inputs: Vec::new(),
            row: Row::new(0, self.prefs.language.t("findingInputs")),
        });
        if self.loading.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        thread::spawn(move || {
            let inputs = if TV {
                platform::switcher_inputs()
            } else {
                Ok(crate::model::demo_inventory().inputs)
            };
            let _ = tx.send(inputs);
        });
    }

    pub(super) fn close_picker(&mut self) -> bool {
        if self.picker.take().is_none() {
            return false;
        }
        self.launch_status = None;
        self.row_changed = Some(Instant::now());
        // Inputs used their own scroll position. Settle any interrupted movement on the app row.
        self.recents.position = self.recents.target;
        self.recents.from = self.recents.target;
        true
    }

    pub(super) fn activate(&self) -> Option<Action> {
        if let Some(p) = &self.picker {
            return p.inputs.get(p.row.selected).cloned().map(Action::Input);
        }
        match self.shortcuts.get(self.recents.selected) {
            Some(Shortcut::Luma) => Some(Action::Luma),
            Some(Shortcut::Network) => Some(Action::Network),
            Some(Shortcut::Settings) => Some(Action::Settings),
            None => self.recent().map(|app| Action::Recent(app.id.clone())),
        }
    }

    pub(super) fn key(&mut self, key: Keycode, repeat: bool) -> Option<Action> {
        match key {
            Keycode::Left => self.step(-1),
            Keycode::Right => self.step(1),
            // A held Up returning from Inputs must never remove the restored recent.
            _ if repeat => return None,
            Keycode::Down => self.open_inputs(),
            Keycode::Up => return self.up(),
            Keycode::Return | Keycode::KpEnter => return self.activate(),
            _ if self.picker.is_none() => {
                self.style = Style::key(key)?;
                self.focus(self.recents.selected, true);
                self.opened = Instant::now();
            }
            _ => {}
        }
        None
    }
}
