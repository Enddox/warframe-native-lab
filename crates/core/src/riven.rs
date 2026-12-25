//! Custom Riven mod construction and comparison helpers (implemented in the optimizer pass).

use crate::types::{Mod, Slot};
use serde_json::json;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RivenStats {
    pub dmg: f64,
    pub cc: f64,
    pub cd: f64,
    pub sc: f64,
    pub ms: f64,
    pub fr: f64,
    pub rl: f64,
    pub mag: f64,
    pub status_duration: f64,
    pub impact: f64,
    pub puncture: f64,
    pub slash: f64,
    pub element: String,
    pub elem_pct: f64,
    pub faction: String,
    pub faction_pct: f64,
}

impl RivenStats {
    pub fn has_stats(&self) -> bool {
        self.dmg != 0.0
            || self.cc != 0.0
            || self.cd != 0.0
            || self.sc != 0.0
            || self.ms != 0.0
            || self.fr != 0.0
            || self.rl != 0.0
            || self.mag != 0.0
            || self.status_duration != 0.0
            || self.impact != 0.0
            || self.puncture != 0.0
            || self.slash != 0.0
            || (self.elem_pct != 0.0 && !self.element.trim().is_empty())
            || (self.faction_pct != 0.0 && !self.faction.trim().is_empty())
    }

    pub fn to_mod(&self, slot: Slot) -> Mod {
        let mut object = serde_json::Map::new();
        object.insert("name".to_owned(), json!("Custom Riven"));
        object.insert("isRiven".to_owned(), json!(true));
        let mut insert = |key: &str, value: f64| {
            if value != 0.0 {
                object.insert(key.to_owned(), json!(value / 100.0));
            }
        };
        insert("dmg", self.dmg);
        insert("cc", self.cc);
        insert("cd", self.cd);
        insert("sc", self.sc);
        insert("ms", self.ms);
        insert("fr", self.fr);
        insert("rl", self.rl);
        insert("mag", self.mag);
        insert("dur", self.status_duration);
        insert("impact", self.impact);
        insert("puncture", self.puncture);
        insert("slash", self.slash);
        if self.elem_pct != 0.0 && !self.element.trim().is_empty() {
            object.insert("elem".to_owned(), json!(self.elem_pct / 100.0));
            object.insert("element".to_owned(), json!(self.element));
        }
        if self.faction_pct != 0.0 && !self.faction.trim().is_empty() {
            object.insert("fdmg".to_owned(), json!(self.faction_pct / 100.0));
            object.insert("faction".to_owned(), json!(self.faction));
        }
        let value = serde_json::Value::Object(object);
        Mod::from_value(slot.mod_family_key(), &value).unwrap_or_else(|| {
            // A Riven with no stats still produces a valid empty placeholder mod.
            Mod {
                name: "Custom Riven".to_owned(),
                family: slot.mod_family_key().to_owned(),
                category: "Riven".to_owned(),
                note: String::new(),
                wiki: String::new(),
                modeled: true,
                conditional: false,
                exilus: false,
                locks: Vec::new(),
                excludes: Vec::new(),
                requires_trigger: None,
                requires_weapon: None,
                requires_weapons: Vec::new(),
                exclude_weapons: Vec::new(),
                only_classes: Vec::new(),
                exclude_classes: Vec::new(),
                requires_weak_point: false,
                set: None,
                faction: None,
                raw: value,
            }
        })
    }
}
