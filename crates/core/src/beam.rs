//! Continuous/beam weapon profiles (WARFRAME Wiki `Continuous Weapon`).

use crate::types::WeaponEntry;

#[derive(Debug, Clone, Copy)]
pub struct BeamProfile {
    pub ramp_start: f64,
    pub ramp_time: f64,
    pub decay_delay: f64,
    pub decay_time: f64,
    pub ammo_per_tick: f64,
    pub microwave: bool,
}

impl BeamProfile {
    pub fn ramp_at(&self, elapsed: f64) -> f64 {
        (self.ramp_start + (1.0 - self.ramp_start) * elapsed.max(0.0) / self.ramp_time).min(1.0)
    }
}

const RAMP_START: [(&str, f64); 26] = [
    ("Ignis", 0.35),
    ("Ignis Wraith", 0.35),
    ("Amprex", 0.30),
    ("Phantasma", 0.15),
    ("Phantasma Prime", 0.15),
    ("Flux Rifle", 0.25),
    ("Quanta", 0.30),
    ("Quanta Vandal", 0.30),
    ("Tenet Quanta", 0.30),
    ("Phage", 0.70),
    ("Coda Synapse", 0.20),
    ("Synapse", 0.20),
    ("Tenet Glaxion", 0.20),
    ("Glaxion", 0.20),
    ("Glaxion Vandal", 0.30),
    ("Atomos", 0.35),
    ("Catabolyst", 0.20),
    ("Coda Catabolyst", 0.20),
    ("Ocucor", 0.20),
    ("Nukor", 0.30),
    ("Kuva Nukor", 0.30),
    ("Cycron", 0.30),
    ("Tenet Cycron", 0.30),
    ("Gammacor", 0.25),
    ("Synoid Gammacor", 0.30),
    ("Embolist", 0.45),
];

pub fn beam_profile(e: &WeaponEntry) -> Option<BeamProfile> {
    if e.trigger != "Held" || e.shot_type != "Hit-Scan" {
        return None;
    }
    let name = e.name.as_str();
    let atk = e.attack_name.as_str();
    let table_cost = e.ammo_cost;
    let ammo_per_tick = match name {
        "Kuva Nukor" => 0.5,
        "Basmu" => 1.0,
        _ if table_cost > 0.0 => table_cost,
        _ => 0.5,
    };
    let ramp_override = match (name, atk) {
        ("Convectrix", "Normal Attack") => Some(0.60),
        ("Convectrix", "Alt-Fire") => Some(0.80),
        _ => None,
    };
    let ramp_start = ramp_override
        .or_else(|| RAMP_START.iter().find(|(n, _)| *n == name).map(|(_, v)| *v))
        .unwrap_or(0.20);
    Some(BeamProfile {
        ramp_start,
        ramp_time: if name == "Basmu" { 0.5 } else { 0.6 },
        decay_delay: 0.8,
        decay_time: 2.0,
        ammo_per_tick,
        microwave: name == "Nukor" || name == "Kuva Nukor",
    })
}
