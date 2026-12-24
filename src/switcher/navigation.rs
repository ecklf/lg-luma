//! The input list at the top of Quick Settings owns its scroll window. The app row keeps
//! its own focus and can finish an interrupted animation behind the picker.
use super::quick::{Focus, Menu};
use super::{Action, App, Input, Instant, Keycode, Preferences, Style, TV, mpsc, platform, thread};

#[cfg(test)]
mod tests;

pub(super) const VISIBLE_INPUTS: usize = 5;

#[derive(Default)]
pub(super) struct Row {
    pub(super) selected: usize,
    pub(super) position: f32,
    pub(super) status: &'static str,
    pub(super) from: f32,
    pub(super) target: f32,
}

impl Row {
    fn new(status: &'static str) -> Self {
        Self {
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

#[derive(Default)]
pub(super) struct Picker {
    pub(super) inputs: Vec<Input>,
    pub(super) selected: usize,
    pub(super) first: usize,
    pub(super) status: &'static str,
}

impl Picker {
    fn select(&mut self, index: usize, scroll: bool) -> bool {
        let next = index.min(self.inputs.len().saturating_sub(1));
        if self.selected == next
            || (!scroll && !(self.first..self.first + VISIBLE_INPUTS).contains(&next))
        {
            return false;
        }
        self.selected = next;
        self.first = self
            .first
            .clamp((next + 1).saturating_sub(VISIBLE_INPUTS), next);
        true
    }
}

pub(super) struct Dock<'a> {
    pub(super) prefs: &'a Preferences,
    pub(super) style: Style,
    pub(super) settings: super::Settings,
    // The first panel in the navigation stack. None once Back dismisses the dock.
    pub(super) root: Option<super::Destination>,
    pub(super) opened: Instant,
    pub(super) reveal: f32,
    pub(super) apps: Vec<App>,
    pub(super) history_ready: Option<Instant>,
    pub(super) recents: Row,
    pub(super) dismissal: Option<f32>,
    pub(super) launch_status: Option<&'static str>,
    pub(super) picker: Option<Picker>,
    pub(super) menu: Menu,
    // At most one inventory read even when rapidly reopening the picker.
    pub(super) loading: Option<mpsc::Receiver<Result<Vec<Input>, String>>>,
    refresh_after_load: bool,
    pub(super) focused_at: Instant,
    pub(super) picker_progress: f32,
    fading_picker: Option<Picker>,
    picker_transition: Option<(Instant, f32)>,
    pub(super) repeat_arrow: Option<Keycode>,
}

impl<'a> Dock<'a> {
    pub(super) fn new(prefs: &'a Preferences) -> Self {
        let opened = Instant::now();
        Self {
            prefs,
            style: prefs.switcher_style,
            settings: prefs.into(),
            root: Some(super::Destination::Switcher),
            opened,
            reveal: 0.,
            apps: Vec::new(),
            history_ready: None,
            recents: Row::default(),
            dismissal: None,
            launch_status: None,
            picker: None,
            menu: Menu::default(),
            loading: None,
            refresh_after_load: false,
            focused_at: opened,
            picker_progress: 0.,
            fading_picker: None,
            picker_transition: None,
            repeat_arrow: None,
        }
    }

    pub(super) fn visible_picker(&self) -> Option<&Picker> {
        self.picker.as_ref().or(self.fading_picker.as_ref())
    }

    pub(super) fn pointer_ready(&self) -> bool {
        self.reveal >= 1. && self.picker_transition.is_none() && self.menu.resize.is_none()
    }

    pub(super) fn set_history(&mut self, result: Result<Vec<App>, String>) {
        self.history_ready = Some(Instant::now());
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
    }

    pub(super) fn set_inputs(&mut self, result: Result<Vec<Input>, String>) {
        let prefs = self.prefs;
        let mut picker = Picker::default();
        match result {
            Ok(mut inputs) => {
                inputs.retain(|input| prefs.input_visible(input));
                let selected = inputs
                    .iter()
                    .position(|v| v.connected == Some(true) && v.signal == Some(true))
                    .or_else(|| inputs.iter().position(|v| v.connected == Some(true)))
                    .unwrap_or(0);
                picker.inputs = inputs;
                picker.select(selected, true);
                if picker.inputs.is_empty() {
                    picker.status = prefs.language.t("noInputs");
                }
            }
            Err(error) => {
                eprintln!("Inputs: {error}");
                picker.status = prefs.language.t("switcherInputsUnavailable");
            }
        }
        // Inventory and TV controls arrive independently. Never pull focus back
        // to a source after the user has already moved into the controls.
        if self.menu.focus == Focus::Inputs && picker.inputs.is_empty() {
            self.menu.focus = self.menu.first_control();
        }
        self.picker = Some(picker);
    }

    pub(super) fn focus_recent(&mut self, i: usize, scroll: bool) -> bool {
        if self.apps.is_empty() {
            return false;
        }
        let next = i.min(self.apps.len() - 1);
        let target = if scroll {
            next as f32
        } else {
            self.recents.position
        };
        if !self.recents.focus(next, target) {
            return false;
        }
        self.focused_at = Instant::now();
        true
    }

    pub(super) fn focus(&mut self, i: usize, scroll: bool) -> bool {
        let changed = match &mut self.picker {
            Some(picker) => {
                let moved = picker.select(i, scroll);
                let returning = self.menu.focus != Focus::Inputs
                    && !picker.inputs.is_empty()
                    && picker.selected == i;
                if moved || returning {
                    self.menu.focus = Focus::Inputs;
                    self.menu.failed = false;
                }
                moved || returning
            }
            None => self.focus_recent(i, scroll),
        };
        if changed {
            self.launch_status = None;
        }
        changed
    }

    pub(super) fn step(&mut self, by: isize) {
        let Some(picker) = &self.picker else {
            self.focus(self.recents.selected.saturating_add_signed(by), true);
            return;
        };
        self.launch_status = None;
        if self.menu.panel.is_some() {
            self.menu.advanced_step(by);
        } else if self.menu.focus == Focus::Inputs {
            let next = picker.selected.saturating_add_signed(by);
            if by > 0 && next >= picker.inputs.len() {
                self.menu.focus = self.menu.first_control();
                self.menu.failed = false;
            } else {
                self.focus(next, true);
            }
        } else if by < 0 && !picker.inputs.is_empty() && self.menu.at_first_control() {
            self.focus(picker.inputs.len() - 1, true);
        } else {
            self.menu.step(by);
        }
    }

    pub(super) fn animate(&mut self, t: f32) {
        let row = &mut self.recents;
        let progress = if self.dismissal.is_none() {
            self.style.progress(t)
        } else {
            super::dock::close_gap(t)
        };
        row.position = row.from + (row.target - row.from) * progress;
        if self.dismissal.is_some() {
            if t < 1. {
                self.dismissal = Some(t);
                return;
            }
            self.dismissal = None;
            self.apps.remove(self.recents.selected);
            if self.apps.is_empty() {
                self.recents = Row::new(self.prefs.language.t("switcherEmpty"));
            } else {
                self.focus(self.recents.selected, true);
            }
        }
    }

    pub(super) fn animate_picker(&mut self) -> bool {
        let reduced = self.settings.reduced_motion;
        let advance = |transition: &mut Option<(Instant, f32)>, progress: &mut f32, open: bool| {
            let target = if open { 1. } else { 0. };
            if let Some((at, from)) = *transition
                && !reduced
                && from != target
            {
                let t = at.elapsed().as_secs_f32() / 0.18;
                if t < 1. {
                    *progress = target + (from - target) * (1. - t).powi(3);
                    return true;
                }
            }
            *progress = target;
            *transition = None;
            false
        };
        let moving = advance(
            &mut self.picker_transition,
            &mut self.picker_progress,
            self.picker.is_some(),
        );
        if !moving {
            self.fading_picker = None;
        }
        let resizing = advance(
            &mut self.menu.resize,
            &mut self.menu.expansion,
            self.menu.panel.is_some(),
        );
        moving || resizing
    }

    fn recent(&self) -> Option<&App> {
        self.apps.get(self.recents.selected)
    }

    /// Index of the next focus before the outgoing card is removed from the list.
    pub(super) fn successor(&self) -> Option<usize> {
        let i = self.recents.selected;
        if i + 1 < self.apps.len() {
            Some(i + 1)
        } else {
            i.checked_sub(1)
        }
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
        self.recents.target = self.recents.selected.min(self.apps.len().saturating_sub(2)) as f32;
    }

    // Down from recents keeps the shelf in the Back path.
    pub(super) fn open_quick(&mut self) {
        if self.picker.is_none() {
            self.open_picker(false);
        }
    }

    // A launch parameter or paired shortcut starts at the requested panel instead.
    pub(super) fn open_settings(&mut self, destination: super::Destination) {
        let advanced = destination == super::Destination::Advanced;
        if self.picker.is_some() {
            // A repeated shortcut must not replace an active edit or its Back path.
            if !advanced || self.menu.panel.is_some() {
                return;
            }
            self.repeat_arrow = None;
            self.launch_status = None;
            self.menu.choice = None;
            self.menu.focus = Focus::Advanced;
            self.menu.show(Some(super::advanced::Section::Picture));
        } else {
            self.open_picker(advanced);
        }
        self.root = Some(destination);
    }

    fn open_picker(&mut self, advanced: bool) {
        self.repeat_arrow = None;
        self.fading_picker = None;
        self.picker_transition = Some((Instant::now(), self.picker_progress));
        self.launch_status = None;
        self.picker = Some(Picker {
            status: self.prefs.language.t("findingInputs"),
            ..Picker::default()
        });
        self.menu.open(advanced);
        if self.loading.is_some() {
            self.refresh_after_load = true;
        } else {
            self.load_inputs();
        }
    }

    fn load_inputs(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        self.refresh_after_load = false;
        thread::spawn(move || {
            let inputs = if TV {
                platform::switcher_inputs()
            } else {
                Ok(crate::model::demo_inventory().inputs)
            };
            let _ = tx.send(inputs);
        });
    }

    pub(super) fn poll_inputs(&mut self) -> bool {
        let Some(rx) = &self.loading else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => Err("Input worker disconnected".into()),
        };
        self.loading = None;
        if self.picker.is_none() {
            return false;
        }
        // A read begun before a close/reopen belongs to the previous list.
        if self.refresh_after_load {
            self.load_inputs();
            return false;
        }
        self.set_inputs(result);
        true
    }

    pub(super) fn close_picker(&mut self) -> bool {
        let Some(picker) = self.picker.take() else {
            return false;
        };
        self.launch_status = None;
        self.repeat_arrow = None;
        self.menu.close();
        self.fading_picker =
            (self.picker_progress > 0. && !self.settings.reduced_motion).then_some(picker);
        self.picker_transition = Some((Instant::now(), self.picker_progress));
        true
    }

    pub(super) fn activate(&self) -> Option<Action> {
        if let Some(p) = &self.picker {
            if self.menu.focus != Focus::Inputs || self.menu.panel.is_some() {
                return None;
            }
            return p.inputs.get(p.selected).cloned().map(Action::Input);
        }
        self.recent().map(|app| Action::Recent(app.id.clone()))
    }

    pub(super) fn key(&mut self, key: Keycode, repeat: bool) -> Option<Action> {
        if !repeat {
            self.repeat_arrow = None;
        }
        if self.picker.is_some() {
            return if self.menu.panel.is_some() {
                self.advanced_key(key, repeat)
            } else {
                self.quick_key(key, repeat)
            };
        }
        match key {
            Keycode::Left | Keycode::Right => {
                // A held arrow that closed the panel must not scroll the app row.
                if repeat && self.repeat_arrow != Some(key) {
                    return None;
                }
                self.repeat_arrow = Some(key);
                self.step(if key == Keycode::Left { -1 } else { 1 });
            }
            _ if repeat => return None,
            Keycode::Down => self.open_quick(),
            Keycode::Up => return self.recent().map(|app| Action::Close(app.id.clone())),
            Keycode::Return | Keycode::KpEnter => return self.activate(),
            _ => {
                self.style = Style::key(key)?;
                self.focus(self.recents.selected, true);
                self.opened = Instant::now();
            }
        }
        None
    }
}
