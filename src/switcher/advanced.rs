//! Second level of the native overlay. The rail and the controls have separate
//! focus. Switches apply on activation. Sliders and lists use a draft until OK.
use super::{Action, Dock, Keycode, Preferences, Style, quick::Menu};
use crate::platform::{
    quick::{Command, Control, Snapshot},
    status::Status,
};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub(super) style: Style,
    pub(super) clock: bool,
    pub(super) reduced_motion: bool,
}

impl From<&Preferences> for Settings {
    fn from(prefs: &Preferences) -> Self {
        Self {
            style: prefs.switcher_style,
            clock: prefs.switcher_clock,
            reduced_motion: prefs.reduced_motion,
        }
    }
}

impl Settings {
    // Only merge these three existing companion-editable fields. Color-button
    // animation previews change Dock::style but never change the saved style.
    pub fn apply(self, prefs: &mut Preferences) -> bool {
        if self == Self::from(&*prefs) {
            return false;
        }
        prefs.switcher_style = self.style;
        prefs.switcher_clock = self.clock;
        prefs.reduced_motion = self.reduced_motion;
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Item {
    Tv(Control, &'static str),
    Animation,
    Clock,
    Motion,
    Connection,
    NetworkName,
    Internet,
    Address,
    Dns,
    Model,
    Software,
    Signal,
    Source,
    OpenLg,
    OpenNetwork,
}

impl Item {
    pub fn key(self) -> &'static str {
        match self {
            Self::Tv(_, key) => key,
            Self::Animation => "switcherAnimation",
            Self::Clock => "switcherClock",
            Self::Motion => "reducedMotion",
            Self::Connection => "advConnection",
            Self::NetworkName => "guestWifiSsid",
            Self::Internet => "advInternet",
            Self::Address => "IP",
            Self::Dns => "DNS",
            Self::Model => "advModel",
            Self::Software => "advSoftware",
            Self::Signal => "advSignal",
            Self::Source => "advSource",
            Self::OpenLg => "advOpenLg",
            Self::OpenNetwork => "advOpenNetwork",
        }
    }

    pub fn slider(self) -> bool {
        matches!(self,Self::Tv(c,_) if c.is_slider())
    }

    pub fn editable(self, values: &Snapshot) -> bool {
        match self {
            Self::Tv(c, _) => values.choices(c).len() > 1,
            Self::Animation | Self::Clock | Self::Motion | Self::OpenLg | Self::OpenNetwork => true,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    Picture,
    Sound,
    Network,
    Gaming,
    Color,
    Motion,
    Calibration,
    Tv,
    Menu,
    Info,
}

impl Section {
    pub const ALL: [Self; 10] = [
        Self::Picture,
        Self::Sound,
        Self::Network,
        Self::Gaming,
        Self::Color,
        Self::Motion,
        Self::Calibration,
        Self::Tv,
        Self::Menu,
        Self::Info,
    ];

    pub fn title(self) -> (&'static str, &'static str) {
        match self {
            Self::Picture => ("advPicture", "picture"),
            Self::Sound => ("advSound", "volume"),
            Self::Network => ("advNetwork", "wifi"),
            Self::Gaming => ("advGaming", "gaming"),
            Self::Color => ("advColor", "tone"),
            Self::Motion => ("advMotion", "frame-motion"),
            Self::Calibration => ("advCalibration", "calibration"),
            Self::Tv => ("iconTv", "tv"),
            Self::Menu => ("advMenu", "settings"),
            Self::Info => ("advInfo", "info"),
        }
    }

    pub fn items(self) -> &'static [Item] {
        use Control::*;
        use Item::Tv;
        match self {
            Self::Picture => &[
                Tv(Picture, "quickPicture"),
                Tv(Brightness, "quickBrightness"),
                Tv(Contrast, "advContrast"),
                Tv(BlackLevel, "advBlackLevel"),
                Tv(ColorDepth, "advColorDepth"),
                Tv(Sharpness, "advSharpness"),
                Tv(Temperature, "advTemperature"),
                Tv(ToneMapping, "advToneMapping"),
                Tv(EnergySaving, "advEnergySaving"),
                Tv(EyeComfort, "advEyeComfort"),
            ],
            Self::Sound => &[
                Tv(Sound, "quickSound"),
                Tv(Output, "advOutput"),
                Tv(Balance, "advBalance"),
                Tv(AutoVolume, "advAutoVolume"),
                Tv(Atmos, "advAtmos"),
                Tv(Earc, "advEarc"),
                Tv(DigitalAudio, "advDigitalAudio"),
                Tv(AvSync, "advAvSync"),
            ],
            Self::Network => &[
                Item::OpenNetwork,
                Item::Connection,
                Item::NetworkName,
                Item::Internet,
                Item::Address,
                Item::Dns,
                Tv(WakeOnLan, "advWakeOnLan"),
            ],
            Self::Gaming => &[
                Tv(Vrr, "advVrr"),
                Tv(InputDelay, "advInputDelay"),
                Tv(Allm, "advAllm"),
                Tv(GameGenre, "advGameGenre"),
                Tv(BlackStabilizer, "advBlackStabilizer"),
                Tv(WhiteStabilizer, "advWhiteStabilizer"),
                Tv(FpsCounter, "advFpsCounter"),
                Tv(Qms, "advQms"),
                Tv(FreeSync, "advFreeSync"),
            ],
            Self::Color => &[
                Tv(PeakBrightness, "advPeakBrightness"),
                Tv(DynamicContrast, "advDynamicContrast"),
                Tv(Gamma, "advGamma"),
                Tv(Gamut, "advGamut"),
                Tv(Tint, "advTint"),
                Tv(DynamicColor, "advDynamicColor"),
            ],
            Self::Motion => &[
                Tv(TruMotion, "advTruMotion"),
                Tv(Judder, "advJudder"),
                Tv(Blur, "advBlur"),
                Tv(RealCinema, "advRealCinema"),
                Tv(NoiseReduction, "advNoiseReduction"),
                Tv(Gradation, "advGradation"),
            ],
            Self::Calibration => &[
                Tv(WhitePoint, "advWhitePoint"),
                Tv(RedGain, "advRedGain"),
                Tv(GreenGain, "advGreenGain"),
                Tv(BlueGain, "advBlueGain"),
                Tv(RedOffset, "advRedOffset"),
                Tv(GreenOffset, "advGreenOffset"),
                Tv(BlueOffset, "advBlueOffset"),
            ],
            Self::Tv => &[
                Tv(Sleep, "webSleepTimer"),
                Tv(ScreenShift, "advScreenShift"),
                Tv(LogoBrightness, "advLogoBrightness"),
                Tv(Simplink, "advSimplink"),
                Tv(QuickStart, "advQuickStart"),
                Tv(StandbyLight, "advStandbyLight"),
                Tv(AutoOff, "advAutoOff"),
            ],
            Self::Menu => &[Item::Animation, Item::Clock, Item::Motion],
            Self::Info => &[
                Item::Signal,
                Item::Source,
                Item::Model,
                Item::Software,
                Item::OpenLg,
            ],
        }
    }

    pub fn controls(self) -> impl Iterator<Item = Control> {
        self.items().iter().filter_map(|item| match *item {
            Item::Tv(c, _) => Some(c),
            _ => None,
        })
    }

    pub fn read(self) -> (Snapshot, Option<Status>) {
        let status = match self {
            Self::Info => Some(Status::info()),
            Self::Network => Some(Status::network()),
            _ => None,
        };
        let controls: Vec<_> = self.controls().collect();
        let values = if controls.is_empty() {
            Snapshot::default()
        } else {
            Snapshot::read_controls(&controls)
        };
        (values, status)
    }
}

#[derive(Default)]
pub(super) struct Panel {
    pub section: Section,
    pub row: Option<usize>,
    pub draft: Option<usize>,
    pub first: usize,
    pub status: Status,
}

impl Panel {
    pub fn item(&self) -> Option<Item> {
        self.section.items().get(self.row?).copied()
    }
}

impl Menu {
    pub fn section(&self) -> Option<Section> {
        self.panel.as_ref().map(|p| p.section)
    }

    pub fn show(&mut self, section: Option<Section>) {
        if self.panel.is_some() != section.is_some() {
            self.resize = Some((super::Instant::now(), self.expansion));
        }
        self.panel = section.map(|section| Panel {
            section,
            ..Panel::default()
        });
        self.failed = false;
        self.refresh();
    }

    pub fn switch_page(&mut self, section: Section) {
        if self.section() != Some(section) {
            self.show(Some(section));
        } else if let Some(p) = &mut self.panel {
            p.row = None;
        }
    }

    pub fn detail(&mut self, index: usize) {
        if let Some(p) = &mut self.panel
            && p.section
                .items()
                .get(index)
                .is_some_and(|item| item.editable(&self.values))
        {
            p.row = Some(index);
            self.failed = false;
        }
    }

    pub fn advanced_step(&mut self, delta: isize) {
        let Some(p) = &self.panel else { return };
        if delta == 0 {
            return;
        }
        if let Some(index) = p.draft {
            self.draft(index.saturating_add_signed(delta));
        } else if let Some(row) = p.row {
            let items = p.section.items();
            let mut i = row;
            while let Some(next) = i.checked_add_signed(delta).filter(|i| *i < items.len()) {
                i = next;
                if items[i].editable(&self.values) {
                    self.detail(i);
                    break;
                }
            }
        } else {
            let i = Section::ALL.iter().position(|s| *s == p.section).unwrap();
            if let Some(next) = Section::ALL.get(i.saturating_add_signed(delta))
                && *next != p.section
            {
                self.switch_page(*next);
            }
        }
    }

    pub fn count(&self, item: Item) -> usize {
        match item {
            Item::Tv(c, _) => self.values.choices(c).len(),
            Item::Animation => Style::ALL.len(),
            Item::Clock | Item::Motion => 2,
            _ => 0,
        }
    }

    pub fn draft(&mut self, index: usize) {
        let Some(item) = self.panel.as_ref().and_then(Panel::item) else {
            return;
        };
        let index = index.min(self.count(item).saturating_sub(1));
        let p = self.panel.as_mut().unwrap();
        p.draft = Some(index);
        p.first = p
            .first
            .clamp((index + 1).saturating_sub(super::quick::OPTIONS), index);
    }
}

impl Dock<'_> {
    pub(super) fn selected_value(&self, item: Item) -> Option<usize> {
        match item {
            Item::Tv(c, _) => self.menu.index(c),
            Item::Animation => Style::ALL.iter().position(|s| *s == self.settings.style),
            Item::Clock => Some(usize::from(self.settings.clock)),
            Item::Motion => Some(usize::from(self.settings.reduced_motion)),
            _ => None,
        }
    }

    // Rendering and activation must agree. Two choices alone don't imply a
    // switch (for example, Game Optimizer can offer Auto and On).
    pub(super) fn switch_state(&self, item: Item) -> Option<bool> {
        match item {
            Item::Clock => Some(self.settings.clock),
            Item::Motion => Some(self.settings.reduced_motion),
            Item::Tv(c, _) => {
                let [first, second] = self.menu.values.choices(c) else {
                    return None;
                };
                let on = match (first.as_str(), second.as_str()) {
                    ("on", "off") | ("true", "false") => 0,
                    ("off", "on") | ("false", "true") => 1,
                    _ => return None,
                };
                Some(self.menu.index(c)? == on)
            }
            _ => None,
        }
    }

    pub(super) fn advanced_activate(&mut self) -> Option<Action> {
        let p = self.menu.panel.as_mut()?;
        let Some(item) = p.item() else {
            p.row = p
                .section
                .items()
                .iter()
                .position(|item| item.editable(&self.menu.values));
            return None;
        };
        match item {
            Item::OpenLg => return Some(Action::Tv(Command::Settings)),
            Item::OpenNetwork => return Some(Action::Tv(Command::NetworkSettings)),
            _ => {}
        }
        let index = if let Some(index) = p.draft.take() {
            index
        } else {
            if matches!(item, Item::Tv(..)) && self.menu.busy() {
                return None;
            }
            let selected = self.selected_value(item)?;
            if self.switch_state(item).is_none() {
                self.menu.panel.as_mut()?.first = 0;
                self.menu.draft(selected);
                return None;
            }
            // Use the other reported choice, regardless of the TV's wire order.
            1 - selected
        };
        match item {
            Item::Tv(c, _) => self.menu.apply(c, index),
            Item::Animation => {
                self.settings.style = Style::ALL[index];
                self.style = self.settings.style;
                self.focus_recent(self.recents.selected, true);
            }
            Item::Clock => self.settings.clock = index == 1,
            Item::Motion => self.settings.reduced_motion = index == 1,
            _ => {}
        }
        None
    }

    pub(super) fn advanced_key(&mut self, key: Keycode, repeat: bool) -> Option<Action> {
        use Keycode as K;
        let panel = self.menu.panel.as_ref()?;
        match key {
            K::Up => self.step(-1),
            K::Down => {
                // A hold from Quick Settings stops at Picture. A new Down in
                // this panel may repeat normally through categories or rows.
                if !repeat || self.repeat_arrow == Some(key) {
                    self.repeat_arrow = Some(key);
                    self.step(1);
                }
            }
            K::Return | K::KpEnter if !repeat => return self.advanced_activate(),
            K::Left | K::Right => {
                let forward = (key == K::Right) != self.prefs.language.is_rtl();
                if panel.draft.is_some() && panel.item().is_some_and(Item::slider) {
                    let step = if repeat { 5 } else { 1 };
                    self.step(if forward { step } else { -step });
                } else if !repeat {
                    if !forward {
                        self.back();
                    } else if panel.draft.is_none()
                        && panel.item().is_none_or(|item| {
                            !matches!(item, Item::OpenLg | Item::OpenNetwork)
                                && self.switch_state(item).is_none()
                        })
                    {
                        return self.advanced_activate();
                    }
                }
            }
            _ => {}
        }
        None
    }
}
