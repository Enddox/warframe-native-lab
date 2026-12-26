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
    /// Ranged utility / extra normal traits.
    pub ammo_max: f64,
    pub proj_speed: f64,
    pub punch_through: f64,
    pub zoom: f64,
    pub recoil: f64,
    /// Spliced traits (always positive, at most one per Riven).
    pub ammo_efficiency: f64,
    pub reload_holstered: f64,
    pub status_damage: f64,
    pub weak_point_damage: f64,
    pub weak_point_crit: f64,
    /// Melee-only normal traits.
    pub slide_crit: f64,
    pub finisher: f64,
    pub heavy_efficiency: f64,
    pub initial_combo: f64,
    pub combo_duration: f64,
    pub range: f64,
    pub combo_count_chance: f64,
    pub combo_gain_chance: f64,
    /// Melee-only spliced traits.
    pub heavy_windup: f64,
    pub heavy_attack_damage: f64,
    pub parry_angle: f64,
    pub slam_damage: f64,
}

impl RivenStats {
    /// Current value for a canonical Riven stat key (the keys used by `RivenState.stats`).
    pub fn stat(&self, key: &str) -> f64 {
        match key {
            "dmg" => self.dmg,
            "cc" => self.cc,
            "cd" => self.cd,
            "sc" => self.sc,
            "ms" => self.ms,
            "fr" => self.fr,
            "rl" => self.rl,
            "mag" => self.mag,
            "dur" => self.status_duration,
            "impact" => self.impact,
            "puncture" => self.puncture,
            "slash" => self.slash,
            "elv" => self.elem_pct,
            "facv" => self.faction_pct,
            "ammo_max" => self.ammo_max,
            "proj_speed" => self.proj_speed,
            "punch_through" => self.punch_through,
            "zoom" => self.zoom,
            "recoil" => self.recoil,
            "ammo_efficiency" => self.ammo_efficiency,
            "reload_holstered" => self.reload_holstered,
            "status_damage" => self.status_damage,
            "weak_point_damage" => self.weak_point_damage,
            "weak_point_crit" => self.weak_point_crit,
            "slide_crit" => self.slide_crit,
            "finisher" => self.finisher,
            "heavy_efficiency" => self.heavy_efficiency,
            "initial_combo" => self.initial_combo,
            "combo_duration" => self.combo_duration,
            "range" => self.range,
            "combo_count_chance" => self.combo_count_chance,
            "combo_gain_chance" => self.combo_gain_chance,
            "heavy_windup" => self.heavy_windup,
            "heavy_attack_damage" => self.heavy_attack_damage,
            "parry_angle" => self.parry_angle,
            "slam_damage" => self.slam_damage,
            _ => 0.0,
        }
    }

    /// Set a canonical Riven stat key; unknown keys are ignored.
    pub fn set_stat(&mut self, key: &str, value: f64) {
        match key {
            "dmg" => self.dmg = value,
            "cc" => self.cc = value,
            "cd" => self.cd = value,
            "sc" => self.sc = value,
            "ms" => self.ms = value,
            "fr" => self.fr = value,
            "rl" => self.rl = value,
            "mag" => self.mag = value,
            "dur" => self.status_duration = value,
            "impact" => self.impact = value,
            "puncture" => self.puncture = value,
            "slash" => self.slash = value,
            "elv" => self.elem_pct = value,
            "facv" => self.faction_pct = value,
            "ammo_max" => self.ammo_max = value,
            "proj_speed" => self.proj_speed = value,
            "punch_through" => self.punch_through = value,
            "zoom" => self.zoom = value,
            "recoil" => self.recoil = value,
            "ammo_efficiency" => self.ammo_efficiency = value,
            "reload_holstered" => self.reload_holstered = value,
            "status_damage" => self.status_damage = value,
            "weak_point_damage" => self.weak_point_damage = value,
            "weak_point_crit" => self.weak_point_crit = value,
            "slide_crit" => self.slide_crit = value,
            "finisher" => self.finisher = value,
            "heavy_efficiency" => self.heavy_efficiency = value,
            "initial_combo" => self.initial_combo = value,
            "combo_duration" => self.combo_duration = value,
            "range" => self.range = value,
            "combo_count_chance" => self.combo_count_chance = value,
            "combo_gain_chance" => self.combo_gain_chance = value,
            "heavy_windup" => self.heavy_windup = value,
            "heavy_attack_damage" => self.heavy_attack_damage = value,
            "parry_angle" => self.parry_angle = value,
            "slam_damage" => self.slam_damage = value,
            _ => {}
        }
    }

    pub fn has_stats(&self) -> bool {
        let none = |s: &str| {
            let t = s.trim();
            t.is_empty() || t == "(ninguno)"
        };
        let mut any = false;
        for def in crate::riven_stats::RIVEN_STATS {
            let v = self.stat(def.key);
            if v == 0.0 || !v.is_finite() {
                continue;
            }
            if def.key == "elv" && none(&self.element) {
                continue;
            }
            if def.key == "facv" && none(&self.faction) {
                continue;
            }
            any = true;
            break;
        }
        any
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
