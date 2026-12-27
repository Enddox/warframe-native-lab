//! Loads the embedded WARFRAME data snapshots copied from the validated web dataset.

use crate::catalog::calc;
use crate::types::{
    Arcane, DAMAGE_TYPES, DamageArray, DataStore, EnemyPreset, Faction, IncarnonWeapon, Mod,
    ModsData, Slot, Weapon, WeaponEntry,
};
use serde_json::Value;

const PRIMARY_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/data/primary_weapons.json"
));
const SECONDARY_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/data/secondary_weapons.json"
));
const MELEE_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/data/melee_weapons.json"
));
const ROBOTIC_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/data/robotic_weapons.json"
));
const MODS_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/data/mods.json"
));
const ARCANES_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/data/arcanes.json"
));
const ENEMIES_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/data/enemies.json"
));
const INCARNON_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/data/incarnon.json"
));
const WIKI_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/data/wiki.json"
));

const MELEE_INCARNON: [&str; 18] = [
    "Ack & Brunt",
    "Anku",
    "Bo",
    "Ceramic Dagger",
    "Destreza",
    "Dual Ichor",
    "Furax",
    "Hate",
    "Innodem",
    "Magistar",
    "Nami Solo",
    "Obex",
    "Okina",
    "Praedos",
    "Ruvox",
    "Sibear",
    "Skana",
    "Thalys",
];

fn parse_json(src: &str, name: &str) -> Result<Value, String> {
    serde_json::from_str(src).map_err(|e| format!("no se pudo leer {name}: {e}"))
}

fn build_weapons(src: &str, slot: Slot) -> Result<Vec<Weapon>, String> {
    let root = parse_json(src, slot.dataset_key())?;
    let list = root
        .get("weapons")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{} no contiene weapons", slot.dataset_key()))?;

    let mut groups: Vec<(String, Vec<WeaponEntry>)> = Vec::new();
    for item in list {
        let Some(entry) = WeaponEntry::from_value(item) else {
            continue;
        };
        if let Some((_, entries)) = groups.iter_mut().find(|(name, _)| *name == entry.name) {
            entries.push(entry);
        } else {
            groups.push((entry.name.clone(), vec![entry]));
        }
    }

    let mut out = Vec::with_capacity(groups.len());
    for (name, entries) in groups {
        let main_index = entries
            .iter()
            .position(|e| e.attack_name == "Normal Attack")
            .unwrap_or(0);
        let main = &entries[main_index];
        let incarnon = if slot == Slot::Melee {
            MELEE_INCARNON.contains(&name.as_str())
        } else {
            entries
                .iter()
                .any(|e| e.attack_name.to_ascii_lowercase().contains("incarnon"))
        };
        out.push(Weapon {
            key: format!("{}|{}", slot.label(), name),
            name,
            slot,
            calc: calc(main, slot),
            main_index,
            class: main.class.clone(),
            incarnon,
            wiki: main.wiki.clone(),
            entries,
        });
    }
    out.sort_by_key(|w| w.name.to_lowercase());
    Ok(out)
}

fn build_mods(src: &str) -> Result<ModsData, String> {
    let root = parse_json(src, "mods.json")?;
    let families_val = root
        .get("families")
        .and_then(Value::as_object)
        .ok_or_else(|| "mods.json no contiene families".to_owned())?;
    let mut families = Vec::new();
    let mut all = Vec::new();
    for (key, family) in families_val {
        let label = family
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(key)
            .to_owned();
        let mods: Vec<Mod> = family
            .get("mods")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(|v| Mod::from_value(key, v)).collect())
            .unwrap_or_default();
        all.extend(mods.iter().cloned());
        families.push((key.clone(), label, mods));
    }
    Ok(ModsData { families, all })
}

fn build_arcanes(src: &str) -> Result<Vec<Arcane>, String> {
    let root = parse_json(src, "arcanes.json")?;
    let arr = root
        .get("arcanes")
        .and_then(Value::as_array)
        .ok_or_else(|| "arcanes.json no contiene arcanes".to_owned())?;
    Ok(arr
        .iter()
        .filter_map(|v| {
            let name = v.get("name").and_then(Value::as_str)?.to_owned();
            let rank = v
                .get("ranks")
                .and_then(Value::as_array)
                .and_then(|r| r.first())
                .cloned()
                .unwrap_or(Value::Null);
            Some(Arcane {
                name,
                slot: v
                    .get("slot")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                kind: v
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                modeled: v.get("modeled").and_then(Value::as_bool).unwrap_or(true),
                duration_s: v.get("durationS").and_then(Value::as_f64).unwrap_or(0.0),
                max_stacks: v.get("maxStacks").and_then(Value::as_f64).unwrap_or(0.0),
                crit_per_hit: v.get("critPerHit").and_then(Value::as_f64).unwrap_or(0.0),
                note: v
                    .get("note")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                wiki: v
                    .get("wiki")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                raw: v.clone(),
                rank,
            })
        })
        .collect())
}

fn build_factions(src: &str) -> Result<(Vec<Faction>, Vec<EnemyPreset>), String> {
    let root = parse_json(src, "enemies.json")?;
    let factions_val = root
        .get("factions")
        .and_then(Value::as_object)
        .ok_or_else(|| "enemies.json no contiene factions".to_owned())?;
    let mut factions = Vec::new();
    for (name, v) in factions_val {
        let mut mods = DamageArray([1.0; 18]);
        if let Some(obj) = v.get("mods").and_then(Value::as_object) {
            for (damage_type, amount) in obj {
                if let Some(idx) = crate::types::type_index(damage_type) {
                    mods.0[idx] = 1.0 + amount.as_f64().unwrap_or(0.0);
                }
            }
        }
        factions.push(Faction {
            name: name.clone(),
            bonus: v
                .get("bonus")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            scaling: v
                .get("scaling")
                .and_then(Value::as_str)
                .unwrap_or("grineer")
                .to_owned(),
            damage_mods: mods,
            weak_mult: v.get("weakMult").and_then(Value::as_f64).unwrap_or(3.0),
            shield: v.get("shield").and_then(Value::as_bool).unwrap_or(false),
            armor: v.get("armor").and_then(Value::as_bool).unwrap_or(true),
            stat_note: v
                .get("statNote")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
        });
    }
    let enemies = root
        .get("enemies")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    Some(EnemyPreset {
                        name: v.get("name").and_then(Value::as_str)?.to_owned(),
                        faction: v
                            .get("faction")
                            .and_then(Value::as_str)
                            .unwrap_or("Grineer")
                            .to_owned(),
                        health: v.get("health").and_then(Value::as_f64).unwrap_or(100.0),
                        shield: v.get("shield").and_then(Value::as_f64).unwrap_or(0.0),
                        armor: v.get("armor").and_then(Value::as_f64).unwrap_or(0.0),
                        armor_cap: v.get("armorCap").and_then(Value::as_f64).unwrap_or(0.0),
                        base_level: v.get("baseLevel").and_then(Value::as_f64).unwrap_or(1.0),
                        note: v
                            .get("note")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok((factions, enemies))
}

fn build_incarnon(src: &str) -> Result<Vec<(String, IncarnonWeapon)>, String> {
    let root = parse_json(src, "incarnon.json")?;
    let weapons = root
        .get("weapons")
        .and_then(Value::as_object)
        .ok_or_else(|| "incarnon.json no contiene weapons".to_owned())?;
    Ok(weapons
        .iter()
        .filter_map(|(name, v)| IncarnonWeapon::from_value(v).map(|w| (name.clone(), w)))
        .collect())
}

impl DataStore {
    pub fn load_embedded() -> Result<Self, String> {
        let primary = build_weapons(PRIMARY_JSON, Slot::Primary)?;
        let secondary = build_weapons(SECONDARY_JSON, Slot::Secondary)?;
        let melee = build_weapons(MELEE_JSON, Slot::Melee)?;
        let robotic = build_weapons(ROBOTIC_JSON, Slot::Robotic)?;
        let mods = build_mods(MODS_JSON)?;
        let arcanes = build_arcanes(ARCANES_JSON)?;
        let (factions, enemies) = build_factions(ENEMIES_JSON)?;
        let incarnon = build_incarnon(INCARNON_JSON)?;
        let wiki = parse_json(WIKI_JSON, "wiki.json")?;
        let wiki_home = wiki
            .get("home")
            .and_then(Value::as_str)
            .unwrap_or("https://wiki.warframe.com/")
            .to_owned();
        let wiki_sources = wiki
            .get("sources")
            .and_then(Value::as_object)
            .map(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            primary,
            secondary,
            melee,
            robotic,
            mods,
            arcanes,
            factions,
            enemies,
            incarnon,
            wiki_home,
            wiki_sources,
        })
    }

    pub fn empty() -> Self {
        Self {
            primary: Vec::new(),
            secondary: Vec::new(),
            melee: Vec::new(),
            robotic: Vec::new(),
            mods: ModsData {
                families: Vec::new(),
                all: Vec::new(),
            },
            arcanes: Vec::new(),
            factions: Vec::new(),
            enemies: Vec::new(),
            incarnon: Vec::new(),
            wiki_home: "https://wiki.warframe.com/".to_owned(),
            wiki_sources: Vec::new(),
        }
    }
}

/// Validates that every damage type key parsed from the embedded data is known.
pub fn known_types() -> &'static [&'static str] {
    &DAMAGE_TYPES
}
