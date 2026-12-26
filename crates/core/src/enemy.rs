//! Enemy level scaling ported from the verified WARFRAME wiki formulas.

use crate::types::{DamageArray, DataStore, EnemyPreset, EnemyStats, Faction};

const K: f64 = 0.4472135954999579; // sqrt(5) / 5
const G: f64 = 10.7332;

fn curve(scaling: &str) -> ([f64; 4], [f64; 4]) {
    match scaling {
        "corpus" => ([0.015, 2.12, 30.0 * K, 0.55], [0.02, 1.76, 2.0, 0.76]),
        "infested" => ([0.0225, 2.12, 36.0 * K, 0.72], [0.02, 1.76, 2.0, 0.76]),
        "corrupted" => ([0.015, 2.1, G, 0.685], [0.02, 1.75, 2.0, 0.75]),
        "murmur" => ([0.015, 2.0, G, 0.5], [0.02, 1.76, 2.0, 0.76]),
        "techrot" => ([0.02, 2.12, 15.1, 0.7], [0.02, 1.76, 3.5, 0.76]),
        _ => ([0.015, 2.12, G, 0.72], [0.02, 1.75, 1.6, 0.75]),
    }
}

fn smooth(d: f64, lo: f64, hi: f64) -> f64 {
    if d <= lo {
        0.0
    } else if d >= hi {
        1.0
    } else {
        let t = (d - lo) / (hi - lo);
        3.0 * t * t - 2.0 * t * t * t
    }
}

fn multiplier(c: [f64; 4], d: f64) -> f64 {
    let d = d.max(0.0);
    let s = smooth(d, 70.0, 80.0);
    let f1 = 1.0 + c[0] * d.powf(c[1]);
    let f2 = 1.0 + c[2] * d.powf(c[3]);
    f1 * (1.0 - s) + f2 * s
}

pub fn overguard_multiplier(level: f64) -> f64 {
    let d = (level - 1.0).max(0.0);
    let s = smooth(d, 45.0, 50.0);
    (1.0 + 0.0015 * d.powi(4)) * (1.0 - s) + (1.0 + 260.0 * d.powf(0.9)) * s
}

pub fn eximus_factor(x: f64) -> f64 {
    if x <= 15.0 {
        1.0
    } else if x <= 25.0 {
        1.0 + 0.025 * (x - 15.0)
    } else if x <= 35.0 {
        1.25 + 0.125 * (x - 25.0)
    } else if x <= 50.0 {
        2.5 + (2.0 / 15.0) * (x - 35.0)
    } else if x <= 100.0 {
        4.5 + 0.03 * (x - 50.0)
    } else {
        6.0
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EnemyConfig {
    pub preset: Option<usize>,
    pub name: String,
    pub faction: String,
    pub health: f64,
    pub shield: f64,
    pub armor: f64,
    pub armor_cap: f64,
    pub base_level: f64,
    pub weak_mult: f64,
    pub level: f64,
    pub eximus: bool,
    pub steel_path: bool,
    pub shield_gate: bool,
}

impl EnemyConfig {
    pub fn from_preset(data: &DataStore, preset_index: usize) -> Self {
        let preset = data
            .enemies
            .get(preset_index)
            .cloned()
            .unwrap_or(EnemyPreset {
                name: "Custom".to_owned(),
                faction: "Grineer".to_owned(),
                health: 100.0,
                shield: 0.0,
                armor: 100.0,
                armor_cap: 0.0,
                base_level: 1.0,
                note: String::new(),
            });
        let faction = data
            .factions
            .iter()
            .find(|f| f.name == preset.faction)
            .map(|f| f.weak_mult)
            .unwrap_or(3.0);
        Self {
            preset: Some(preset_index),
            name: preset.name,
            faction: preset.faction,
            health: preset.health,
            shield: preset.shield,
            armor: preset.armor,
            armor_cap: preset.armor_cap,
            base_level: preset.base_level,
            weak_mult: faction,
            level: 60.0,
            eximus: false,
            steel_path: false,
            shield_gate: false,
        }
    }

    pub fn default_enemy(data: &DataStore) -> Self {
        let idx = data
            .enemies
            .iter()
            .position(|e| e.name == "Lancer")
            .unwrap_or(0);
        let mut cfg = Self::from_preset(data, idx);
        cfg.level = 30.0;
        cfg
    }
}

impl EnemyStats {
    pub fn from_config(data: &DataStore, def: &EnemyConfig) -> Self {
        let faction = data.factions.iter().find(|f| f.name == def.faction);
        Self::build(def, faction)
    }

    pub fn build(def: &EnemyConfig, faction: Option<&Faction>) -> Self {
        let fallback = Faction {
            name: def.faction.clone(),
            bonus: def.faction.clone(),
            scaling: "grineer".to_owned(),
            damage_mods: DamageArray([1.0; 18]),
            weak_mult: 3.0,
            shield: true,
            armor: true,
            stat_note: String::new(),
        };
        let faction = faction.unwrap_or(&fallback);
        let (health_c, shield_c) = curve(&faction.scaling);
        let level = def.level.max(1.0).round() + if def.steel_path { 100.0 } else { 0.0 };
        let d = level - def.base_level.max(1.0);
        let mut bh = def.health.max(0.0);
        let mut bs = def.shield.max(0.0);
        let ba = def.armor.max(0.0);
        if def.eximus {
            let g = eximus_factor(level);
            let k = if bs > 0.0 || ba > 0.0 { 0.25 } else { 0.375 };
            bh = (bh * 1.1).max(k * (bh + 900.0) * g);
            if bs > 0.0 {
                bs = (bs * 1.1).max(bs * g);
            }
        }
        let sp = if def.steel_path { 2.5 } else { 1.0 };
        let health = bh * multiplier(health_c, d) * sp;
        let shield = if bs > 0.0 && faction.shield {
            bs * multiplier(shield_c, d) * sp
        } else {
            0.0
        };
        let mut armor = 0.0;
        let mut armor_uncapped = 0.0;
        let unit_cap = def.armor_cap.max(0.0);
        if ba > 0.0 && faction.armor {
            armor_uncapped = (ba * multiplier([0.005, 1.75, 0.4, 0.75], d)).clamp(200.0, 2700.0);
            armor = if unit_cap > 0.0 {
                armor_uncapped.min(unit_cap)
            } else {
                armor_uncapped
            };
        }
        let overguard = if def.eximus {
            12.0 * overguard_multiplier(level)
        } else {
            0.0
        };
        let dr = if armor > 0.0 {
            0.9 * (armor.min(2700.0) / 2700.0).sqrt()
        } else {
            0.0
        };
        let weak_mult = if def.weak_mult > 0.0 {
            def.weak_mult
        } else {
            faction.weak_mult
        };
        Self {
            name: def.name.clone(),
            faction: def.faction.clone(),
            bonus_group: faction.bonus.clone(),
            weak_mult,
            level: level.round() as u32,
            input_level: def.level.max(1.0).round() as u32,
            eximus: def.eximus,
            steel_path: def.steel_path,
            health,
            shield,
            armor,
            armor_cap: unit_cap,
            armor_uncapped,
            overguard,
            mods: faction.damage_mods,
            dr,
            pool: health + shield + overguard,
        }
    }
}
