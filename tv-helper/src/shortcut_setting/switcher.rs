//! Own only the exact tagged app action, never an app rule or a sequence.
use serde_json::{Value, json};

pub const DEFAULT: &str = "back_long";
pub const GESTURES: &[(&str, &str)] = &[
    ("long", "mapperLong"),
    ("double", "mapperDouble"),
    ("short", "mapperSingle"),
];

pub fn valid(value: &str) -> bool {
    value == "off"
        // Some Magic Remotes report held Back as a distinct Exit key. Make
        // this opt-in so choosing Back never takes over a separate Exit key.
        || value == "exit_short"
        || value.rsplit_once('_').is_some_and(|(button, gesture)| {
            (super::button(button) || (button == "back" && gesture != "short"))
                && GESTURES.iter().any(|&(g, _)| g == gesture)
        })
}

fn action() -> Value {
    json!({"function":"launch_app","inputs":{"app_id":crate::APP,"app_title":"Luma (app switcher)","params":{"lumaSwitcher":true}}})
}

pub fn current(config: &Value) -> String {
    let tag = action();
    let mut found = None;
    for (key, binding) in config.as_object().into_iter().flatten() {
        for &(gesture, _) in GESTURES {
            if binding[gesture] == tag || (gesture == "short" && *binding == tag) {
                let value = format!("{key}_{gesture}");
                if found.is_some() || !valid(&value) {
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
pub fn change(config: &Value, value: &str) -> Option<Value> {
    if !valid(value) {
        return None;
    }
    let mut next = config.clone();
    let map = next.as_object_mut()?;
    let old = current(config);
    if old == "conflict" {
        return None;
    }
    if let Some((key, gesture)) = old.rsplit_once('_') {
        let binding = map.get_mut(key)?;
        if *binding == action() {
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
        binding[gesture] = action();
        map.insert(key.into(), binding);
    }
    Some(next)
}

#[test]
fn exit_is_an_explicit_alternative_to_back_and_respects_existing_bindings() {
    let back = change(&json!({}), DEFAULT).unwrap();
    assert!(back.get("exit").is_none());
    let exit = change(&back, "exit_short").unwrap();
    assert_eq!(current(&exit), "exit_short");
    assert_eq!(exit, json!({"exit":{"short":action()}}));
    assert_eq!(change(&exit, "off"), Some(json!({})));
    assert!(change(&json!({"exit":"disabled"}), "exit_short").is_none());
    assert!(!valid("exit_long"));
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
