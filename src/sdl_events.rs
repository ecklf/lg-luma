//! Preserve SDL-webOS extension keys before rust-sdl2 converts its closed
//! Scancode enum. The TV keymap can leave their keycode at SDLK_UNKNOWN (zero).
use sdl2::{EventPump, event::Event, keyboard::Keycode, mouse::MouseWheelDirection, sys};
use std::mem::MaybeUninit;

pub const WEBOS_EXIT_KEYCODE: i32 = (1 << 30) | 505;
pub const WEBOS_HOME_KEYCODE: i32 = (1 << 30) | 384;
/// Linux KEY_MENU — LG Settings / Menu on many Magic Remotes.
pub const WEBOS_SETTINGS_KEYCODE: i32 = 139;
/// Linux keycode reported for the Input (TV_VIDEO) button.
pub const WEBOS_INPUT_KEYCODE: i32 = 241;

/// SDL's integer fields accumulate whole ticks; Wayland can deliver smaller
/// movements in precise_x/y. Use one representation per axis, never both.
pub fn wheel_delta(
    x: i32,
    y: i32,
    precise_x: f32,
    precise_y: f32,
    direction: MouseWheelDirection,
) -> (f32, f32) {
    let axis = |ticks, precise: f32| {
        if precise.is_finite() && precise != 0. {
            precise
        } else {
            ticks as f32
        }
    };
    let sign = if direction == MouseWheelDirection::Flipped {
        -1.
    } else {
        1.
    };
    (axis(x, precise_x) * sign, axis(y, precise_y) * sign)
}

pub fn decode(mut raw: sys::SDL_Event, webos: bool) -> Event {
    // SAFETY: SDL always initializes the type tag; only keyboard variants have
    // a keysym. Read the scancode as its ABI integer, since native webOS values
    // are not valid discriminants of the host-generated sys::SDL_Scancode enum.
    unsafe {
        if raw.type_ == sys::SDL_EventType::SDL_TEXTINPUT as u32 {
            let event = raw.text;
            let bytes = event.text.map(|byte| byte as u8);
            let bytes = &bytes[..bytes
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(bytes.len())];
            return match std::str::from_utf8(bytes) {
                Ok(text) => Event::TextInput {
                    timestamp: event.timestamp,
                    window_id: event.windowID,
                    text: text.to_owned(),
                },
                Err(_) => Event::Unknown {
                    timestamp: event.timestamp,
                    type_: event.type_,
                },
            };
        }
        if raw.type_ == sys::SDL_EventType::SDL_TEXTEDITING as u32 {
            let event = raw.edit;
            let bytes = event.text.map(|byte| byte as u8);
            let bytes = &bytes[..bytes
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(bytes.len())];
            return match std::str::from_utf8(bytes) {
                Ok(text) => Event::TextEditing {
                    timestamp: event.timestamp,
                    window_id: event.windowID,
                    text: text.to_owned(),
                    start: event.start,
                    length: event.length,
                },
                Err(_) => Event::Unknown {
                    timestamp: event.timestamp,
                    type_: event.type_,
                },
            };
        }
        if raw.type_ == sys::SDL_EventType::SDL_KEYDOWN as u32
            || raw.type_ == sys::SDL_EventType::SDL_KEYUP as u32
        {
            let scancode = std::ptr::addr_of!(raw.key.keysym.scancode)
                .cast::<u32>()
                .read();
            if webos && scancode == 384 {
                raw.key.keysym.scancode = sys::SDL_Scancode::SDL_SCANCODE_AC_HOME;
                raw.key.keysym.sym = WEBOS_HOME_KEYCODE;
            } else if webos && scancode == 482 {
                raw.key.keysym.scancode = sys::SDL_Scancode::SDL_SCANCODE_AC_BACK;
                raw.key.keysym.sym = i32::from(Keycode::AcBack);
            } else if webos && scancode == 505 {
                raw.key.keysym.scancode = sys::SDL_Scancode::SDL_SCANCODE_ESCAPE;
                raw.key.keysym.sym = WEBOS_EXIT_KEYCODE;
            } else if webos && (486..=489).contains(&scancode) {
                // SDL-webOS red, green, yellow, blue. Preserve the extension
                // as a keycode without passing unknown enum values to Rust.
                raw.key.keysym.scancode = sys::SDL_Scancode::SDL_SCANCODE_UNKNOWN;
                raw.key.keysym.sym = (1 << 30) | scancode as i32;
            } else if webos && matches!(scancode, 484 | 485) {
                // Cursor show/hide are notifications, not physical keys.
                raw.key.keysym.scancode = sys::SDL_Scancode::SDL_SCANCODE_UNKNOWN;
                raw.key.keysym.sym = 0;
            } else if webos && scancode == WEBOS_INPUT_KEYCODE as u32 {
                // Input (TV_VIDEO) is outside SDL's standard scancode table.
                // Keep the Linux keycode in sym so the main loop can match it;
                // otherwise the generic "unknown scancode" path drops the event.
                raw.key.keysym.scancode = sys::SDL_Scancode::SDL_SCANCODE_UNKNOWN;
                if raw.key.keysym.sym == 0 {
                    raw.key.keysym.sym = WEBOS_INPUT_KEYCODE;
                }
            } else if !matches!(scancode, 0 | 4..=129 | 133..=164 | 176..=221 | 224..=231 | 257..=290 | 512)
            {
                // Do not probe Scancode::from_i32 here: rust-sdl2 transmutes
                // into the host enum before checking it and can abort on a TV
                // extension. These are SDL2's standard ABI discriminants.
                raw.key.keysym.scancode = sys::SDL_Scancode::SDL_SCANCODE_UNKNOWN;
            }
            if webos && raw.key.keysym.sym == 0 {
                // A TV keymap can omit symbols for physical navigation keys too.
                // Keep the fallback narrow: text/layout-dependent keys stay untouched.
                let key = match scancode {
                    40 => Some(Keycode::Return),
                    79 => Some(Keycode::Right),
                    80 => Some(Keycode::Left),
                    81 => Some(Keycode::Down),
                    82 => Some(Keycode::Up),
                    88 => Some(Keycode::KpEnter),
                    // Settings/Menu when the keymap left sym empty.
                    139 => Some(Keycode::Menu),
                    _ => None,
                };
                if let Some(key) = key {
                    raw.key.keysym.sym = i32::from(key);
                }
            }
        }
    }
    Event::from_ll(raw)
}

pub fn poll(_pump: &mut EventPump, webos: bool) -> Option<Event> {
    let mut raw = MaybeUninit::uninit();
    // SAFETY: EventPump keeps SDL events initialized on this SDL thread. SDL
    // writes a complete event only when the call succeeds, just as poll_iter.
    unsafe { (sys::SDL_PollEvent(raw.as_mut_ptr()) == 1).then(|| decode(raw.assume_init(), webos)) }
}

pub fn wait(_pump: &mut EventPump, timeout: u32, webos: bool) -> Option<Event> {
    let mut raw = MaybeUninit::uninit();
    // SAFETY: same ownership/initialization contract as poll; preserve webOS
    // keys on the timed-wait path as well as already-queued events.
    unsafe {
        (sys::SDL_WaitEventTimeout(raw.as_mut_ptr(), timeout.min(i32::MAX as u32) as i32) == 1)
            .then(|| decode(raw.assume_init(), webos))
    }
}
