//! Own only the exact tagged app action, never an app rule or a sequence.
use serde_json::{Value, json};

pub const DEFAULT: &str = "back_long";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    Switcher,
    Quick,
    Advanced,
}

impl Destination {
    pub fn field(self) -> &'static str {
        match self {
            Self::Switcher => "switcher",
            Self::Quick => "quick",
            Self::Advanced => "advanced",
        }
    }

    pub fn edit(request: &Value) -> Option<Self> {
        let mut edits = Self::ALL
            .into_iter()
            .filter(|d| request.get(d.field()).is_some());
        let destination = edits.next()?;
        edits.next().is_none().then_some(destination)
    }

    pub const ALL: [Self; 3] = [Self::Switcher, Self::Quick, Self::Advanced];
}
pub const GESTURES: &[(&str, &str)] = &[
    ("long", "mapperLong"),
    ("double", "mapperDouble"),
    ("short", "mapperSingle"),
];

pub fn valid(value: &str) -> bool {
    value == "off"
        || value.rsplit_once('_').is_some_and(|(button, gesture)| {
            (super::button(button)
                || matches!(button, "settings" | "code_241")
                || (button == "back" && gesture != "short"))
                && GESTURES.iter().any(|&(g, _)| g == gesture)
        })
}

impl Destination {
    fn action(self) -> Value {
        let (title, param) = match self {
            Self::Switcher => ("Luma (app switcher)", "lumaSwitcher"),
            Self::Quick => ("Luma (quick settings)", "lumaQuickSettings"),
            Self::Advanced => ("Luma (advanced settings)", "lumaAdvancedSettings"),
        };
        json!({"function":"launch_app","inputs":{"app_id":crate::APP,"app_title":title,"params":{(param):true}}})
    }

    pub fn current(self, config: &Value) -> String {
        let tag = self.action();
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
    pub fn change(self, config: &Value, value: &str) -> Option<Value> {
        if !valid(value) {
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

#[test]
fn quick_settings_and_switcher_can_share_a_button_but_never_a_gesture() {
    use Destination::*;
    let config = Switcher.change(&json!({}), "settings_long").unwrap();
    let both = Quick.change(&config, "settings_short").unwrap();
    assert_eq!(Quick.current(&both), "settings_short");
    assert_eq!(Switcher.current(&both), "settings_long");
    assert_eq!(
        both["settings"]["short"]["inputs"]["params"],
        json!({"lumaQuickSettings":true})
    );
    assert!(Quick.change(&both, "settings_long").is_none());
    assert!(Switcher.change(&both, "settings_short").is_none());
    assert!(Advanced.change(&both, "settings_short").is_none());
    let all = Advanced.change(&both, "settings_double").unwrap();
    assert_eq!(
        all["settings"]["double"]["inputs"]["params"],
        json!({"lumaAdvancedSettings":true})
    );
    assert_eq!(Advanced.current(&all), "settings_double");
    assert_eq!(Advanced.change(&all, "off").unwrap(), both);
    assert_eq!(
        Destination::edit(&json!({"quick":"off","advanced":"off"})),
        None
    );
    let moved = Quick.change(&both, "code_241_short").unwrap();
    assert_eq!(Quick.current(&moved), "code_241_short");
    assert_eq!(Quick.change(&moved, "off").unwrap(), config);
}

#[test]
fn switcher_preserves_siblings_and_refuses_occupied_gestures() {
    let launch = json!({"function":"launch_app","inputs":{"app_id":crate::APP,"app_title":"Luma (remote shortcut)"}});
    let config = json!({"blue":launch,"back":{"double":[launch.clone()]}});
    let first = Destination::Switcher.change(&config, DEFAULT).unwrap();
    assert_eq!(Destination::Switcher.current(&first), DEFAULT);
    assert_eq!(
        first["back"]["long"]["inputs"]["params"],
        json!({"lumaSwitcher":true})
    );
    assert!(
        Destination::Switcher
            .change(&first, "back_double")
            .is_none()
    );
    assert!(Destination::Switcher.change(&first, "blue_short").is_none());
    let second = Destination::Switcher.change(&first, "blue_long").unwrap();
    assert_eq!(second["back"], config["back"]);
    assert_eq!(second["blue"]["short"], launch);
    let cleared = Destination::Switcher.change(&second, "off").unwrap();
    assert_eq!(Destination::Switcher.current(&cleared), "off");
    assert_eq!(cleared["blue"]["short"], launch);
    assert!(!valid("back_short"));
    assert!(!valid("back_long extra"));
    assert!(valid("lg_channels_double"));
}
