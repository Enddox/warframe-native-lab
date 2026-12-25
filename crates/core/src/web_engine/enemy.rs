//! Enemy level-scaling helpers ported from `warframe-autobuild/src/engines/enemy.ts`.

use crate::web_engine::sim::{get_num, get_str, js_round, vnum};
use serde_json::{json, Map, Value};

const K: f64 = 0.4472135954999579; // sqrt(5) / 5
const G: f64 = 10.7332;
const ARMOR: [f64; 4] = [0.005, 1.75, 0.4, 0.75];

struct Curve {
    health: [f64; 4],
    shield: [f64; 4],
}

fn curve(scaling: &str) -> Curve {
    match scaling {
        "corpus" => Curve {
            health: [0.015, 2.12, 30.0 * K, 0.55],
            shield: [0.02, 1.76, 2.0, 0.76],
        },
        "infested" => Curve {
            health: [0.0225, 2.12, 36.0 * K, 0.72],
            shield: [0.02, 1.76, 2.0, 0.76],
        },
        "corrupted" => Curve {
            health: [0.015, 2.1, G, 0.685],
            shield: [0.02, 1.75, 2.0, 0.75],
        },
        "murmur" => Curve {
            health: [0.015, 2.0, G, 0.5],
            shield: [0.02, 1.76, 2.0, 0.76],
        },
        "techrot" => Curve {
            health: [0.02, 2.12, 15.1, 0.7],
            shield: [0.02, 1.76, 3.5, 0.76],
        },
        _ => Curve {
            health: [0.015, 2.12, G, 0.72],
            shield: [0.02, 1.75, 1.6, 0.75],
        },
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

pub fn multiplier(c: [f64; 4], d: f64) -> f64 {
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

/// Port of `build(def, faction, inputLevel, eximus?, steelPath?)`.
pub fn build(
    def: &Value,
    faction: &Value,
    input_level: f64,
    eximus: bool,
    steel_path: bool,
) -> Value {
    let scaling = get_str(faction, "scaling").unwrap_or("grineer");
    let c = curve(scaling);
    let level = js_round(input_level.max(1.0)) + if steel_path { 100.0 } else { 0.0 };
    let base_level = {
        let v = get_num(def, "baseLevel");
        if v != 0.0 { v } else { 1.0 }
    };
    let d = level - base_level;
    let mut bh = get_num(def, "health");
    let mut bs = get_num(def, "shield");
    let ba = get_num(def, "armor");
    if eximus {
        let g = eximus_factor(level);
        let k = if bs > 0.0 || ba > 0.0 { 0.25 } else { 0.375 };
        bh = (bh * 1.1).max(k * (bh + 900.0) * g);
        if bs > 0.0 {
            bs = (bs * 1.1).max(bs * g);
        }
    }
    let sp = if steel_path { 2.5 } else { 1.0 };
    let health = bh * multiplier(c.health, d) * sp;
    let shield = if bs > 0.0 {
        bs * multiplier(c.shield, d) * sp
    } else {
        0.0
    };
    let mut armor = 0.0;
    let mut armor_uncapped = 0.0;
    let unit_cap = get_num(def, "armorCap");
    if ba > 0.0 {
        armor_uncapped = (ba * multiplier(ARMOR, d)).clamp(200.0, 2700.0);
        armor = if unit_cap != 0.0 {
            armor_uncapped.min(unit_cap)
        } else {
            armor_uncapped
        };
    }
    let overguard = if eximus {
        12.0 * overguard_multiplier(level)
    } else {
        0.0
    };
    let mut mods = Map::new();
    if let Some(obj) = faction.get("mods").and_then(Value::as_object) {
        for (t, value) in obj {
            mods.insert(t.clone(), Value::from(1.0 + vnum(value)));
        }
    }
    let weak_mult = {
        let dv = get_num(def, "weakMult");
        if dv != 0.0 {
            dv
        } else {
            let fv = get_num(faction, "weakMult");
            if fv != 0.0 { fv } else { 3.0 }
        }
    };
    let bonus_group = match faction.get("bonus") {
        Some(Value::String(s)) if !s.is_empty() => Value::String(s.clone()),
        _ => Value::Null,
    };
    json!({
        "name": get_str(def, "name").unwrap_or("Custom enemy"),
        "faction": get_str(def, "factionName").unwrap_or(""),
        "bonusGroup": bonus_group,
        "weakMult": weak_mult,
        "level": level,
        "eximus": eximus,
        "health": health,
        "shield": shield,
        "armor": armor,
        "overguard": overguard,
        "mods": Value::Object(mods),
        "dr": if armor > 0.0 { 0.9 * (armor.min(2700.0) / 2700.0).sqrt() } else { 0.0 },
        "pool": health + shield + overguard,
        "steelPath": steel_path,
        "inputLevel": js_round(input_level.max(1.0)),
        "armorCap": unit_cap,
        "armorUncapped": armor_uncapped,
        "armorCapped": unit_cap != 0.0 && armor_uncapped > unit_cap,
    })
}
