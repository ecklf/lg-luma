//! Physical text events and the on-screen keyboard have separate lifetimes.
use crate::state::{Overlay, State};
use sdl2::{
    VideoSubsystem,
    event::Event,
    keyboard::{Keycode, Mod},
    sys,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    Off,
    Physical,
    Panel,
}

impl Mode {
    pub fn for_state(state: &State, focused: bool, visible: bool) -> Self {
        if !visible {
            Self::Off
        } else if matches!(
            state.overlay,
            Some(Overlay::SystemKeyboard | Overlay::Keyboard)
        ) {
            Self::Panel
        } else if focused && (state.hardware_editing() || state.focused_text_field().is_some()) {
            Self::Physical
        } else {
            Self::Off
        }
    }
}

#[derive(Default)]
pub struct Input {
    pub mode: Mode,
}

impl Input {
    pub fn sync(&mut self, video: &VideoSubsystem, mode: Mode, webos: bool) {
        if self.mode == Mode::Panel && mode == Mode::Panel {
            // A disabled panel stream is its dismissal signal; let the main
            // loop observe it before enabling physical text events again.
            return;
        }
        if self.mode != mode {
            if self.mode == Mode::Panel || (!webos && self.mode == Mode::Physical) {
                video.text_input().stop();
            }
            if mode == Mode::Panel || (!webos && mode == Mode::Physical) {
                video.text_input().start();
            }
            self.mode = mode;
        }
        // On webOS SDL_StartTextInput also activates LG's panel. Listening for
        // hardware commits only needs these event flags. Panel leave callbacks
        // can disable them asynchronously, so reconcile them on every SDL loop.
        let enabled = if mode == Mode::Off {
            sys::SDL_DISABLE
        } else {
            sys::SDL_ENABLE
        } as i32;
        unsafe {
            sys::SDL_EventState(sys::SDL_EventType::SDL_TEXTINPUT as u32, enabled);
            sys::SDL_EventState(sys::SDL_EventType::SDL_TEXTEDITING as u32, enabled);
        }
    }
}

/// Text for the explicitly selected keycode-only compatibility mode. Never interpret a TV
/// navigation key as Unicode, even when its legacy numeric value is a printable code point.
pub fn handoff_text(key: Keycode, modifiers: Mod) -> Option<String> {
    if crate::is_back(key, true)
        || crate::is_home(key, true)
        || i32::from(key) == crate::sdl_events::WEBOS_EXIT_KEYCODE
        || modifiers.intersects(
            (Mod::LCTRLMOD | Mod::RCTRLMOD)
                | (Mod::LGUIMOD | Mod::RGUIMOD)
                | (Mod::LALTMOD | Mod::RALTMOD),
        )
    {
        return None;
    }
    let ch = char::from_u32(i32::from(key) as u32).filter(|ch| !ch.is_control())?;
    let shift = modifiers.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD);
    if ch.is_alphabetic() {
        return Some(if shift ^ modifiers.contains(Mod::CAPSMOD) {
            ch.to_uppercase().collect()
        } else {
            ch.to_string()
        });
    }
    let shifted = if shift {
        "`1234567890-=[]\\;',./"
            .chars()
            .position(|c| c == ch)
            .and_then(|i| "~!@#$%^&*()_+{}|:\"<>?".chars().nth(i))
            .unwrap_or(ch)
    } else {
        ch
    };
    Some(shifted.to_string())
}

/// Native text may arrive in a later batch or after IME composition. It is the only text source
/// by default. In explicit keycode mode, native commits still belong to an open on-screen panel,
/// but must not duplicate inline physical-key text.
pub fn text_commit(state: &mut State, text: &str, webos: bool) {
    if webos
        && state.preferences.keyboard_keycode_text
        && (state.hardware_editing() || state.focused_text_field().is_some())
    {
        return;
    }
    state.text(text);
}

#[allow(dead_code)]
pub fn physical_key(state: &mut State, event: &Event) -> bool {
    physical_key_with_panel(state, event, false)
}

/// While the native panel is open, physical key events must not switch the
/// overlay to HardwareKeyboard (which syncs to Physical and stops the panel).
pub fn physical_key_with_panel(state: &mut State, event: &Event, panel_active: bool) -> bool {
    if panel_active
        && matches!(
            event,
            Event::KeyDown {
                keycode: Some(Keycode::Backspace | Keycode::Delete),
                ..
            }
        )
    {
        // Keep the native panel active; the main loop deletes through
        // `text_input_active()` without switching to HardwareKeyboard.
        return false;
    }
    if !state.hardware_editing()
        && state.focused_text_field().is_none()
        && !matches!(state.overlay, Some(Overlay::SystemKeyboard))
    {
        return false;
    }
    let Event::KeyDown {
        keycode: Some(key),
        keymod,
        ..
    } = event
    else {
        return false;
    };
    let text = handoff_text(*key, *keymod);
    let physical = text.is_some()
        || matches!(
            *key,
            Keycode::Backspace
                | Keycode::Delete
                | Keycode::Home
                | Keycode::End
                | Keycode::LShift
                | Keycode::RShift
                | Keycode::LCtrl
                | Keycode::RCtrl
                | Keycode::LAlt
                | Keycode::RAlt
                | Keycode::CapsLock
        );
    if !physical {
        return false;
    }
    state.use_hardware_keyboard();
    if state.preferences.keyboard_keycode_text
        && let Some(text) = text
    {
        state.text(&text);
    }
    true
}

#[derive(Default)]
pub struct Editor {
    cursor: usize,
    anchor: Option<usize>,
}

impl Editor {
    pub fn at_end(text: &str) -> Self {
        Self {
            cursor: text.len(),
            anchor: None,
        }
    }

    fn selection(&self) -> std::ops::Range<usize> {
        let anchor = self.anchor.unwrap_or(self.cursor);
        anchor.min(self.cursor)..anchor.max(self.cursor)
    }

    pub fn insert(&mut self, text: &mut String, input: &str, limit: usize) {
        let range = self.selection();
        let available =
            limit.saturating_sub(text.chars().count() - text[range.clone()].chars().count());
        let input: String = input
            .chars()
            .filter(|ch| !ch.is_control())
            .take(available)
            .collect();
        text.replace_range(range.clone(), &input);
        self.cursor = range.start + input.len();
        self.anchor = None;
    }

    pub fn key(&mut self, text: &mut String, key: Keycode, modifiers: Mod) -> bool {
        let selecting = modifiers.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD);
        let range = self.selection();
        let next = match key {
            Keycode::A
                if modifiers.intersects(
                    (Mod::LCTRLMOD | Mod::RCTRLMOD) | (Mod::LGUIMOD | Mod::RGUIMOD),
                ) =>
            {
                self.anchor = Some(0);
                self.cursor = text.len();
                return true;
            }
            Keycode::Left => {
                if !selecting && !range.is_empty() {
                    range.start
                } else {
                    text[..self.cursor]
                        .char_indices()
                        .next_back()
                        .map_or(0, |(i, _)| i)
                }
            }
            Keycode::Right => {
                if !selecting && !range.is_empty() {
                    range.end
                } else {
                    self.cursor + text[self.cursor..].chars().next().map_or(0, char::len_utf8)
                }
            }
            Keycode::Home => 0,
            Keycode::End => text.len(),
            Keycode::Backspace | Keycode::Delete => {
                let remove = if !range.is_empty() {
                    range
                } else if key == Keycode::Backspace {
                    text[..self.cursor]
                        .char_indices()
                        .next_back()
                        .map_or(0, |(i, _)| i)..self.cursor
                } else {
                    self.cursor
                        ..self.cursor + text[self.cursor..].chars().next().map_or(0, char::len_utf8)
                };
                text.replace_range(remove.clone(), "");
                self.cursor = remove.start;
                self.anchor = None;
                return true;
            }
            _ => return false,
        };
        self.anchor = if selecting {
            Some(self.anchor.unwrap_or(self.cursor))
        } else {
            None
        };
        self.cursor = next;
        true
    }

    pub fn display(&self, text: &str) -> String {
        format!("{}|{}", &text[..self.cursor], &text[self.cursor..])
    }
}
