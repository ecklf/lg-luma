use super::Installed;
use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::SerializeMap};
use serde_json::value::RawValue;
use std::{
    collections::BTreeMap,
    ops::{Deref, DerefMut},
    sync::Arc,
};

/// Only decoded widgets participate in layout, editing and execution. Keep
/// unreadable slots on disk and reserved: their state and tokens use the slot ID.
#[derive(Clone, Debug, Default)]
pub struct Library {
    installed: BTreeMap<u32, Installed>,
    skipped: BTreeMap<u32, Arc<RawValue>>,
}

impl Library {
    pub fn is_empty(&self) -> bool {
        self.installed.is_empty() && self.skipped.is_empty()
    }

    pub fn free_slot(&self) -> Option<u32> {
        (0..=u32::MAX).find(|id| !self.installed.contains_key(id) && !self.skipped.contains_key(id))
    }
}

impl Deref for Library {
    type Target = BTreeMap<u32, Installed>;

    fn deref(&self) -> &Self::Target {
        &self.installed
    }
}

impl DerefMut for Library {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.installed
    }
}

impl<'de> Deserialize<'de> for Library {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let slots = BTreeMap::<u32, Box<RawValue>>::deserialize(deserializer)?;
        let mut library = Self::default();
        for (id, raw) in slots {
            match serde_json::from_str(raw.get()) {
                Ok(widget) => {
                    library.installed.insert(id, widget);
                }
                Err(_) => {
                    // Serde errors can contain private field values.
                    eprintln!("Luma: skipping unreadable Lua widget in slot {id}");
                    library.skipped.insert(id, raw.into());
                }
            }
        }
        Ok(library)
    }
}

impl Serialize for Library {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.installed.len() + self.skipped.len()))?;
        for (id, widget) in &self.installed {
            map.serialize_entry(id, widget)?;
        }
        for (id, raw) in &self.skipped {
            map.serialize_entry(id, raw.as_ref())?;
        }
        map.end()
    }
}
