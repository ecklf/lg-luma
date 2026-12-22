//! Own only the exact tagged app action, never an app rule or a sequence.
//!
//! Two shortcuts share this code: the App Switcher, and the Inputs picker,
//! which opens the same overlay straight on the TV's inputs.
use serde_json::{Value, json};

pub const DEFAULT: &str = "back_long";
pub const GESTURES: &[(&str, &str)] = &[
    ("long", "mapperLong"),
    ("double", "mapperDouble"),
    ("short", "mapperSingle"),
];
/// The remote's Input button (Linux key 241), under the name the mapper stores.
pub const INPUT_BUTTON: &str = "code_241";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Switcher,
    Inputs,
}

impl Kind {
    fn action(self) -> Value {
        match self {
            Self::Switcher => {
                json!({"function":"launch_app","inputs":{"app_id":crate::APP,"app_title":"Luma (app switcher)","params":{"lumaSwitcher":true}}})
            }
            Self::Inputs => {
                json!({"function":"launch_app","inputs":{"app_id":crate::APP,"app_title":"Luma (inputs)","params":{"lumaSwitcher":true,"lumaInputs":true}}})
            }
        }
    }

    pub fn valid(self, value: &str) -> bool {
        value == "off"
            || value.rsplit_once('_').is_some_and(|(button, gesture)| {
                (super::button(button)
                    || (button == "back" && gesture != "short")
                    || (self == Self::Inputs && button == INPUT_BUTTON))
                    && GESTURES.iter().any(|&(g, _)| g == gesture)
            })
    }

    pub fn current(self, config: &Value) -> String {
        let tag = self.action();
        let mut found = None;
        for (key, binding) in config.as_object().into_iter().flatten() {
            for &(gesture, _) in GESTURES {
                if binding[gesture] == tag || (gesture == "short" && *binding == tag) {
                    let value = format!("{key}_{gesture}");
                    if found.is_some() || !self.valid(&value) {
                        return "conflict".into();
                    }
                    found = Some(value);
                }
            }
        }
        found.unwrap_or_else(|| "off".into())
    }

    // Work on a copy. The helper submits one validated update under its writer
    // lock, so a failed reassignment never removes the previous shortcut.
    pub fn change(self, config: &Value, value: &str) -> Option<Value> {
        if !self.valid(value) {
            return None;
        }
        let mut next = config.clone();
        let map = next.as_object_mut()?;
        let old = self.current(config);
        if old == "conflict" {
            return None;
        }
        if let Some((key, gesture)) = old.rsplit_once('_') {
            let binding = map.get_mut(key)?;
            if *binding == self.action() {
                map.remove(key);
            } else {
                let gestures = binding.as_object_mut()?;
                gestures.remove(gesture);
                if gestures.is_empty() {
                    map.remove(key);
                }
            }
        }
        if let Some((key, gesture)) = value.rsplit_once('_') {
            let mut binding = map.remove(key).unwrap_or(Value::Null);
            if binding.is_null() {
                binding = json!({});
            } else if !GESTURES.iter().any(|&(g, _)| binding.get(g).is_some()) {
                if binding == "disabled" {
                    binding = json!({"function":"disabled","inputs":{}});
                }
                binding = json!({"short":binding});
            }
            if binding.get(gesture).is_some() {
                return None;
            }
            binding[gesture] = self.action();
            map.insert(key.into(), binding);
        }
        Some(next)
    }
}

pub fn valid(value: &str) -> bool {
    Kind::Switcher.valid(value)
}

pub fn current(config: &Value) -> String {
    Kind::Switcher.current(config)
}

pub fn change(config: &Value, value: &str) -> Option<Value> {
    Kind::Switcher.change(config, value)
}

#[test]
fn switcher_preserves_siblings_and_refuses_occupied_gestures() {
    let launch = json!({"function":"launch_app","inputs":{"app_id":crate::APP,"app_title":"Luma (remote shortcut)"}});
    let config = json!({"blue":launch,"back":{"double":[launch.clone()]}});
    let first = change(&config, DEFAULT).unwrap();
    assert_eq!(current(&first), DEFAULT);
    assert_eq!(
        first["back"]["long"]["inputs"]["params"],
        json!({"lumaSwitcher":true})
    );
    assert!(change(&first, "back_double").is_none());
    assert!(change(&first, "blue_short").is_none());
    let second = change(&first, "blue_long").unwrap();
    assert_eq!(second["back"], config["back"]);
    assert_eq!(second["blue"]["short"], launch);
    let cleared = change(&second, "off").unwrap();
    assert_eq!(current(&cleared), "off");
    assert_eq!(cleared["blue"]["short"], launch);
    assert!(!valid("back_short"));
    assert!(!valid("back_long extra"));
    assert!(valid("lg_channels_double"));
}

#[test]
fn inputs_picker_takes_the_input_button_beside_the_switcher() {
    let switcher = change(&json!({}), DEFAULT).unwrap();
    let both = Kind::Inputs.change(&switcher, "code_241_short").unwrap();
    assert_eq!(Kind::Inputs.current(&both), "code_241_short");
    // Each shortcut only sees its own tagged action.
    assert_eq!(current(&both), DEFAULT);
    assert_eq!(
        both["code_241"]["short"]["inputs"]["params"],
        json!({"lumaSwitcher":true,"lumaInputs":true})
    );
    // The Input button stays reserved for the Inputs picker.
    assert!(!valid("code_241_short"));
    assert!(Kind::Inputs.valid("code_241_long"));
    assert!(!Kind::Inputs.valid("code_24_short"));
    // A gesture held by the other shortcut is refused, not overwritten.
    assert!(Kind::Inputs.change(&both, DEFAULT).is_none());
    assert!(change(&both, "code_241_short").is_none());
    let off = Kind::Inputs.change(&both, "off").unwrap();
    assert_eq!(off, switcher);
    // An Inputs binding on a button only the Inputs picker accepts is not the
    // switcher's conflict, and the switcher still moves freely.
    let moved = change(&both, "red_long").unwrap();
    assert_eq!(current(&moved), "red_long");
    assert_eq!(Kind::Inputs.current(&moved), "code_241_short");
}
