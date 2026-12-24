//! The dock temporarily owns SDL. Consume authorized handset input here, not
//! after returning to the launcher, and never post web commands to SDL.
use super::{DockInput, Keycode};
use crate::{
    app_sheet, preview_frame,
    renderer::{Draw, Renderer},
    state::State,
    tv_remote,
    view::Assets,
    web_access::{self, Event, Preview},
};
use std::ops::ControlFlow::{self, Break, Continue};

pub struct Remote<'a> {
    pub web: &'a mut web_access::Service,
    pub tv: &'a mut tv_remote::Service,
    pub state: &'a State,
}

fn navigation(key: &str) -> Option<Keycode> {
    Some(match key {
        "up" => Keycode::Up,
        "down" => Keycode::Down,
        "left" => Keycode::Left,
        "right" => Keycode::Right,
        "ok" => Keycode::Return,
        "back" | "exit" => Keycode::AcBack,
        "home" => Keycode::Home,
        _ => return None,
    })
}

impl Remote<'_> {
    pub fn allowed(state: &State, owner: &web_access::Grant) -> bool {
        state.whole_tv_ready() && !state.web_private() && owner.full_control()
    }

    /// At most one delivery per turn so a waiting preview or volume poll
    /// never extends the dock timeout or prevents animation frames.
    pub(super) fn poll(
        &mut self,
        renderer: &mut Renderer,
        assets: &Assets,
        draw: &[Draw],
        foreground: bool,
    ) -> ControlFlow<(), Option<DockInput>> {
        self.tv.tick(self.web);
        let Some((event, grant)) = self.web.next_event() else {
            return Continue(None);
        };
        let allowed = grant
            .as_ref()
            .is_some_and(|owner| Self::allowed(self.state, owner));
        match event {
            Event::Preview { known, reply } => {
                let frame = if !allowed {
                    Err("Private TV screen".into())
                } else if foreground {
                    preview_frame(draw, renderer, known, true).map(Preview::Switcher)
                } else {
                    // The transparent surface doesn't contain the app below it.
                    // The existing guarded HTTP worker captures the display.
                    Ok(Preview::Display)
                };
                let _ = reply.send(frame);
            }
            Event::Key("quick") if allowed => {
                return Continue(Some(DockInput::Settings(super::Destination::Quick)));
            }
            Event::Key("advanced") if allowed => {
                return Continue(Some(DockInput::Settings(super::Destination::Advanced)));
            }
            Event::Key("switcher" | "quick" | "advanced") | Event::Text(..) => {} // No nested dock or text field.
            Event::Key(key) => {
                if let Some(owner) = grant.filter(|_| allowed) {
                    if let Some(key) = navigation(key) {
                        return Continue(Some(DockInput::Key(key, false)));
                    }
                    self.tv.press(key, owner);
                }
            }
            Event::Tap(x, y) => {
                if allowed && foreground {
                    return Continue(Some(DockInput::Pointer { x, y, click: true }));
                }
            }
            Event::Tv(change, reply) => {
                let _ = reply.send(self.tv.change(change, grant.filter(|_| allowed)));
            }
            Event::AppSheet { page, known, reply } => {
                let _ = reply.send(app_sheet(self.state, assets, renderer, page, known));
            }
            // Return ownership to the main loop before applying changes to its
            // state. Keep the delivery in front of any subsequent web commands.
            other => {
                self.web.defer(other, grant);
                return Break(());
            }
        }
        Continue(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model,
        switcher::{Action, Dock, advanced::Section},
    };

    #[test]
    fn handset_browses_the_same_dock_and_quick_settings_as_the_tv() {
        let prefs = model::Preferences::default();
        let mut dock = Dock::new(&prefs);
        dock.set_history(super::super::history());
        let press = |dock: &mut Dock<'_>, name| dock.key(navigation(name).unwrap(), false);
        assert!(press(&mut dock, "right").is_none());
        assert!(press(&mut dock, "right").is_none());
        assert_eq!(dock.recents.selected, 2);
        assert!(press(&mut dock, "down").is_none());
        dock.set_inputs(Ok(model::demo_inventory().inputs));
        for _ in 0..7 {
            assert!(press(&mut dock, "down").is_none());
        }
        assert_eq!(dock.menu.section(), Some(Section::Picture));
        // Repeated shortcuts must not replace a panel in progress or change its Back path.
        dock.open_settings(crate::switcher::Destination::Advanced);
        dock.open_settings(crate::switcher::Destination::Quick);
        assert_eq!(dock.menu.section(), Some(Section::Picture));
        assert!(crate::is_back(navigation("back").unwrap(), true));
        assert!(dock.back());
        assert!(dock.back());
        assert_eq!(dock.recents.selected, 2);
        assert!(press(&mut dock, "left").is_none());
        assert!(
            matches!(press(&mut dock, "ok"), Some(Action::Recent(id)) if id == "youtube.leanback.v4")
        );
        assert!(!dock.back());
        assert_eq!(navigation("home"), Some(Keycode::Home));
        assert_eq!(navigation("switcher"), None);
        assert_eq!(navigation("volume_up"), None);
    }
}
