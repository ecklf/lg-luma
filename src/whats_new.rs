//! One guide per feature release, not one interruption per app update.
use crate::{
    i18n::Language,
    state::{Direction, Effect, Overlay, Page, State, Target},
};
use serde::{Deserialize, Serialize};

// Increment only when replacing the guide. The running version is assigned by
// the release workflow, so never predict it here or compare version strings.
const EDITION: u32 = 1;

pub const INDICATOR_DURATION: std::time::Duration = std::time::Duration::from_millis(200);

/// Every step keeps its own center. A value of 0 draws a dot, 1 a full pill.
#[derive(Clone, Copy, Debug)]
pub struct Indicators {
    pub page: usize,
    pub activity: [f32; SLIDES.len()],
}

impl Indicators {
    pub fn at(page: usize) -> Self {
        let mut activity = [0.; SLIDES.len()];
        activity[page] = 1.;
        Self { page, activity }
    }

    pub fn toward(self, page: usize, elapsed: std::time::Duration) -> Self {
        let mut next = Self::at(page);
        if elapsed < INDICATOR_DURATION {
            let t = elapsed.as_secs_f32() / INDICATOR_DURATION.as_secs_f32();
            let eased = t * t * (3. - 2. * t);
            for (end, start) in next.activity.iter_mut().zip(self.activity) {
                *end = start + (*end - start) * eased;
            }
        }
        next
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Receipt {
    edition: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    confirmed_version: Option<String>,
}

impl Receipt {
    pub fn fresh() -> Self {
        Self {
            edition: EDITION,
            confirmed_version: None,
        }
    }

    pub fn pending(&self) -> bool {
        self.edition < EDITION
    }
}

pub enum Visual {
    Screenshot(&'static str),
    Message,
    SignOff,
}

pub struct Slide {
    pub title: &'static str,
    pub body: Option<&'static str>,
    pub note: Option<&'static str>,
    pub credit: Option<&'static str>,
    pub visual: Visual,
}

pub const SLIDES: &[Slide] = &[
    Slide {
        title: "whatsNewRecent",
        body: Some("whatsNewRecentBody"),
        note: Some("whatsNewSetupHint"),
        credit: None,
        visual: Visual::Screenshot("whats-new/app-switcher.jpg"),
    },
    Slide {
        title: "whatsNewRemove",
        body: Some("whatsNewRemoveBody"),
        note: Some("whatsNewRestart"),
        credit: Some("whatsNewMapperCredit"),
        visual: Visual::Message,
    },
    Slide {
        title: "whatsNewSetup",
        body: Some("whatsNewSetupBody"),
        note: None,
        credit: None,
        visual: Visual::Message,
    },
    Slide {
        title: "whatsNewThanks",
        body: None,
        note: Some("whatsNewReplay"),
        credit: None,
        visual: Visual::SignOff,
    },
];

pub fn replay_hint(lang: Language) -> String {
    let path = format!(
        "{} › {} › {}",
        lang.t("settings"),
        lang.t("system"),
        lang.t("whatsNew")
    );
    lang.format("whatsNewReplay", &[("path", &path)])
}

/// Use the same localized menu names in the TV guide and paired-device replay.
#[derive(Serialize)]
pub struct LocalizedSlide {
    pub title: &'static str,
    pub body: Option<String>,
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit: Option<&'static str>,
}

impl Slide {
    pub fn localized(&self, lang: Language) -> LocalizedSlide {
        let remote = format!("{} › {}", lang.t("settings"), lang.t("webRemote"));
        let shortcut = crate::web_settings::switcher_label(lang, "back", "mapperLong");
        let labels = [
            ("remote", remote.as_str()),
            ("check", lang.t("checkAgain")),
            ("disable", lang.t("mapperDisableStartup")),
            ("setup", lang.t("mapperSetup")),
            ("switcher", lang.t("remoteSwitcher")),
            ("shortcut", shortcut.as_str()),
        ];
        LocalizedSlide {
            title: lang.t(self.title),
            body: self.body.map(|key| lang.format(key, &labels)),
            note: self.note.map(|key| match key {
                "whatsNewReplay" => replay_hint(lang),
                _ => lang.format(key, &labels),
            }),
            credit: self.credit.map(|key| lang.t(key)),
        }
    }
}

pub fn web_guide(lang: Language) -> serde_json::Value {
    let slides: Vec<_> = SLIDES
        .iter()
        .enumerate()
        .map(|(i, slide)| {
            let mut page = serde_json::json!(slide.localized(lang));
            let image = matches!(slide.visual, Visual::Screenshot(_) | Visual::SignOff)
                .then(|| format!("api/whats-new/{i}"));
            page["image"] = serde_json::json!(image);
            page
        })
        .collect();
    serde_json::json!({
        "version": crate::update::CURRENT,
        "slides": slides,
        "finishTitle": lang.t("whatsNewFinishTitle"),
        "replayHint": replay_hint(lang),
    })
}

pub fn primary_action(page: usize) -> Target {
    if page + 1 == SLIDES.len() {
        Target::WhatsNewFinish
    } else {
        Target::WhatsNewNext(page + 1)
    }
}

impl State {
    pub fn whats_new_due(&self) -> bool {
        self.preferences.show_whats_new && self.preferences.whats_new.pending()
    }

    fn leave_whats_new(&mut self) -> Vec<Effect> {
        if self.page != Page::Settings {
            return self.return_home();
        }
        self.overlay = None;
        self.focus = Target::WhatsNew;
        self.hover = None;
        self.pressed = None;
        self.pointer = false;
        self.panel_started = None;
        self.dirty = true;
        vec![]
    }

    pub fn showing_whats_new(&self) -> bool {
        matches!(self.overlay, Some(Overlay::WhatsNew { .. }))
    }

    pub fn show_whats_new(&mut self, page: usize) {
        if page >= SLIDES.len() {
            return;
        }
        // When navigation interrupts an animation, keep each dot's current size.
        let from = match self.overlay {
            Some(Overlay::WhatsNew {
                page: old,
                indicator_from,
                ..
            }) if old != page && !self.preferences.reduced_motion => {
                let elapsed = self
                    .panel_started
                    .map_or(INDICATOR_DURATION, |start| start.elapsed());
                indicator_from.toward(old, elapsed)
            }
            _ => Indicators::at(page),
        };
        self.overlay = Some(Overlay::WhatsNew {
            page,
            indicator_from: from,
            confirming: false,
        });
        self.focus = primary_action(page);
        self.hover = None;
        self.pressed = None;
        self.panel_started = (from.page != page).then(std::time::Instant::now);
        self.dirty = true;
    }

    pub fn navigate_whats_new(&mut self, page: usize, direction: Direction) {
        match direction {
            Direction::Left if page == 0 => self.focus = Target::WhatsNewExit,
            Direction::Left => self.show_whats_new(page - 1),
            Direction::Right if self.focus == Target::WhatsNewExit => {
                self.focus = primary_action(page)
            }
            Direction::Right if page + 1 < SLIDES.len() => self.show_whats_new(page + 1),
            _ => self.focus = primary_action(page),
        }
    }

    pub fn activate_whats_new(&mut self, page: usize, confirming: bool) -> Vec<Effect> {
        match self.focus {
            Target::WhatsNewExit if !confirming && page == 0 => return self.back(),
            Target::CloseDialog if confirming => self.show_whats_new(page),
            Target::WhatsNewNext(index) | Target::WhatsNewPage(index) if !confirming => {
                self.show_whats_new(index)
            }
            Target::WhatsNewPrevious if !confirming && page > 0 => self.show_whats_new(page - 1),
            Target::WhatsNewFinish if confirming || page + 1 == SLIDES.len() => {
                let mut effects = self.leave_whats_new();
                // A replay must not overwrite the version originally acknowledged.
                if self.preferences.whats_new.pending() {
                    self.preferences.whats_new = Receipt {
                        edition: EDITION,
                        confirmed_version: Some(crate::update::CURRENT.into()),
                    };
                    effects.push(Effect::Save);
                }
                return effects;
            }
            _ => {}
        }
        vec![]
    }
}
