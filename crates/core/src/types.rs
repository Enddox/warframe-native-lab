//! Core data types shared by the native Warframe build engine and UI.

use serde_json::Value;

pub const DAMAGE_TYPES: [&str; 18] = [
    "Impact",
    "Puncture",
    "Slash",
    "Heat",
    "Cold",
    "Electricity",
    "Toxin",
    "Blast",
    "Radiation",
    "Gas",
    "Magnetic",
    "Viral",
    "Corrosive",
    "Void",
    "Tau",
    "Bind",
    "Marrow",
    "Rend",
];
pub const PHYSICAL_TYPES: [&str; 3] = ["Impact", "Puncture", "Slash"];
pub const PRIMARY_ELEMENTS: [&str; 4] = ["Heat", "Cold", "Electricity", "Toxin"];
pub const RANDOM_STATUS: [&str; 13] = [
    "Impact",
    "Puncture",
    "Slash",
    "Heat",
    "Cold",
    "Electricity",
    "Toxin",
    "Blast",
    "Corrosive",
    "Magnetic",
    "Viral",
    "Gas",
    "Radiation",
];

pub const SLASH_K: f64 = 0.35;
pub const HEAT_K: f64 = 0.5;
pub const TOXIN_K: f64 = 0.5;
pub const ELECTRICITY_K: f64 = 0.5;
pub const GAS_K: f64 = 0.5;
pub const BLAST_K: f64 = 0.3;

pub fn type_index(name: &str) -> Option<usize> {
    DAMAGE_TYPES.iter().position(|t| *t == name)
}

pub fn value_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|x| x.is_finite()),
        _ => None,
    }
}

pub fn field_f64(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(value_f64)
}

pub fn field_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

pub fn field_bool(v: &Value, key: &str, default: bool) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(default)
}

pub fn string_list(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Slot {
    Primary,
    Secondary,
    Melee,
    Robotic,
}

impl Slot {
    pub fn label(self) -> &'static str {
        match self {
            Self::Primary => "Primary",
            Self::Secondary => "Secondary",
            Self::Melee => "Melee",
            Self::Robotic => "Robotic",
        }
    }

    pub fn all() -> [Slot; 4] {
        [Slot::Primary, Slot::Secondary, Slot::Melee, Slot::Robotic]
    }

    pub fn dataset_key(self) -> &'static str {
        match self {
            Self::Primary => "primary_weapons",
            Self::Secondary => "secondary_weapons",
            Self::Melee => "melee_weapons",
            Self::Robotic => "robotic_weapons",
        }
    }

    pub fn mod_family_key(self) -> &'static str {
        match self {
            Self::Primary | Self::Robotic => "rifle",
            Self::Secondary => "pistol",
            Self::Melee => "melee",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DamageArray(pub [f64; 18]);

impl DamageArray {
    pub fn get(&self, name: &str) -> f64 {
        type_index(name).map(|i| self.0[i]).unwrap_or(0.0)
    }

    pub fn set(&mut self, name: &str, v: f64) {
        if let Some(i) = type_index(name) {
            self.0[i] = v;
        }
    }

    pub fn add(&mut self, name: &str, v: f64) {
        if let Some(i) = type_index(name) {
            self.0[i] += v;
        }
    }

    pub fn sum(&self) -> f64 {
        self.0.iter().sum()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&'static str, f64)> + '_ {
        DAMAGE_TYPES.iter().copied().zip(self.0.iter().copied())
    }
}

#[derive(Debug, Clone)]
pub struct WeaponEntry {
    pub name: String,
    pub attack_name: String,
    pub trigger: String,
    pub class: String,
    pub slot: String,
    pub damage: DamageArray,
    pub total_damage: f64,
    pub crit_chance: f64,
    pub crit_multiplier: f64,
    pub status_chance: f64,
    pub multishot: f64,
    pub fire_rate: f64,
    pub effective_fire_rate: f64,
    pub magazine: Option<f64>,
    pub reload: Option<f64>,
    pub ammo_cost: f64,
    pub ammo_max: Option<f64>,
    pub avg_shot_dmg: Option<f64>,
    pub avg_proc_count: Option<f64>,
    pub burst_dps: Option<f64>,
    pub sustained_dps: Option<f64>,
    pub lifetime_damage: Option<f64>,
    pub shot_type: String,
    pub is_bow: bool,
    pub wiki: String,
}

impl WeaponEntry {
    pub fn from_value(v: &Value) -> Option<Self> {
        let name = field_str(v, "Name")?.trim().to_owned();
        if name.is_empty() {
            return None;
        }
        let mut damage = DamageArray::default();
        for (i, key) in DAMAGE_TYPES.iter().enumerate() {
            damage.0[i] = field_f64(v, key).unwrap_or(0.0);
        }
        let class = field_str(v, "Class").unwrap_or("").to_owned();
        let slot = field_str(v, "Slot").unwrap_or("Primary").to_owned();
        Some(Self {
            name,
            attack_name: field_str(v, "AttackName")
                .unwrap_or("Normal Attack")
                .to_owned(),
            trigger: field_str(v, "Trigger").unwrap_or("").to_owned(),
            is_bow: class == "Bow",
            class,
            slot,
            damage,
            total_damage: field_f64(v, "TotalDamage").unwrap_or_else(|| damage.sum()),
            crit_chance: field_f64(v, "CritChance").unwrap_or(0.0),
            crit_multiplier: field_f64(v, "CritMultiplier").unwrap_or(1.0),
            status_chance: field_f64(v, "StatusChance").unwrap_or(0.0),
            multishot: field_f64(v, "Multishot").unwrap_or(1.0),
            fire_rate: field_f64(v, "FireRate").unwrap_or(0.0),
            effective_fire_rate: field_f64(v, "EffectiveFireRate").unwrap_or(0.0),
            magazine: field_f64(v, "Magazine").filter(|x| *x > 0.0),
            reload: field_f64(v, "Reload"),
            ammo_cost: field_f64(v, "AmmoCost").unwrap_or(1.0),
            ammo_max: field_f64(v, "AmmoMax"),
            avg_shot_dmg: field_f64(v, "AvgShotDmg"),
            avg_proc_count: field_f64(v, "AvgProcCount"),
            burst_dps: field_f64(v, "BurstDps"),
            sustained_dps: field_f64(v, "SustainedDps"),
            lifetime_damage: field_f64(v, "LifetimeDmg"),
            shot_type: field_str(v, "ShotType").unwrap_or("").to_owned(),
            wiki: field_str(v, "Wiki").unwrap_or("").to_owned(),
        })
    }

    pub fn rate(&self, slot: Slot) -> f64 {
        if slot == Slot::Melee {
            self.fire_rate
        } else if self.effective_fire_rate > 0.0 {
            self.effective_fire_rate
        } else {
            self.fire_rate
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AttackCalc {
    pub total: f64,
    pub cc: f64,
    pub cm: f64,
    pub sc: f64,
    pub ms: f64,
    pub rate: f64,
    pub reload: Option<f64>,
    pub mag: Option<f64>,
    pub crit_eff: f64,
    pub exp_dmg: f64,
    pub base_shot: f64,
    pub base_dps: f64,
    pub exp_dps: f64,
    pub crit_bonus: f64,
    pub procs: f64,
    pub procs_shot: f64,
    pub crits: f64,
    pub burst: Option<f64>,
    pub sustained: Option<f64>,
    pub mag_dmg: Option<f64>,
    pub lifetime: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Weapon {
    pub key: String,
    pub name: String,
    pub slot: Slot,
    pub entries: Vec<WeaponEntry>,
    pub main_index: usize,
    pub class: String,
    pub incarnon: bool,
    pub calc: AttackCalc,
    pub wiki: String,
}

impl Weapon {
    pub fn main(&self) -> &WeaponEntry {
        &self.entries[self.main_index]
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProcConvert {
    pub from: String,
    pub to: String,
    pub chance: f64,
    pub slow_chance: Option<f64>,
    pub slow_below: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct ForceProc {
    pub proc_type: String,
    pub chance: f64,
    pub on_crit: bool,
}

#[derive(Debug, Clone)]
pub struct Mod {
    pub name: String,
    pub family: String,
    pub category: String,
    pub note: String,
    pub wiki: String,
    pub modeled: bool,
    pub conditional: bool,
    pub exilus: bool,
    pub locks: Vec<String>,
    pub excludes: Vec<String>,
    pub requires_trigger: Option<String>,
    pub requires_weapon: Option<String>,
    pub requires_weapons: Vec<String>,
    pub exclude_weapons: Vec<String>,
    pub only_classes: Vec<String>,
    pub exclude_classes: Vec<String>,
    pub requires_weak_point: bool,
    pub set: Option<String>,
    pub faction: Option<String>,
    pub raw: Value,
}

impl Mod {
    pub fn from_value(family: &str, v: &Value) -> Option<Self> {
        let name = field_str(v, "name")?.to_owned();
        Some(Self {
            name,
            family: family.to_owned(),
            category: field_str(v, "category").unwrap_or("").to_owned(),
            note: field_str(v, "note").unwrap_or("").to_owned(),
            wiki: field_str(v, "wiki").unwrap_or("").to_owned(),
            modeled: field_bool(v, "modeled", true),
            conditional: field_bool(v, "conditional", false),
            exilus: field_bool(v, "exilus", false),
            locks: string_list(v, "locks"),
            excludes: string_list(v, "excludes"),
            requires_trigger: field_str(v, "requiresTrigger").map(str::to_owned),
            requires_weapon: field_str(v, "requiresWeapon").map(str::to_owned),
            requires_weapons: string_list(v, "requiresWeapons"),
            exclude_weapons: string_list(v, "excludeWeapons"),
            only_classes: string_list(v, "onlyClasses"),
            exclude_classes: string_list(v, "excludeClasses"),
            requires_weak_point: field_bool(v, "requiresWeakPoint", false),
            set: field_str(v, "set").map(str::to_owned),
            faction: field_str(v, "faction").map(str::to_owned),
            raw: v.clone(),
        })
    }

    pub fn num(&self, key: &str) -> Option<f64> {
        field_f64(&self.raw, key)
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        field_str(&self.raw, key)
    }

    pub fn element(&self) -> Option<&str> {
        self.text("element")
    }

    pub fn element_value(&self) -> f64 {
        self.num("elem").unwrap_or(0.0)
    }

    pub fn proc_convert(&self) -> Option<ProcConvert> {
        let c = self.raw.get("procConvert")?;
        Some(ProcConvert {
            from: field_str(c, "from")?.to_owned(),
            to: field_str(c, "to")?.to_owned(),
            chance: field_f64(c, "chance").unwrap_or(0.0),
            slow_chance: field_f64(c, "slowChance"),
            slow_below: field_f64(c, "slowBelow"),
        })
    }

    pub fn force_proc(&self) -> Option<ForceProc> {
        let p = self.raw.get("forceProc")?;
        Some(ForceProc {
            proc_type: field_str(p, "type")?.to_owned(),
            chance: field_f64(p, "chance").unwrap_or(0.0),
            on_crit: field_str(p, "on").unwrap_or("crit") == "crit",
        })
    }

    pub fn has_stat(&self, key: &str) -> bool {
        self.num(key).is_some_and(|v| v != 0.0)
    }
}

#[derive(Debug, Clone)]
pub struct Arcane {
    pub name: String,
    pub slot: String,
    pub kind: String,
    pub modeled: bool,
    pub duration_s: f64,
    pub max_stacks: f64,
    pub crit_per_hit: f64,
    pub note: String,
    pub wiki: String,
    pub raw: Value,
    pub rank: Value,
}

impl Arcane {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn rank_num(&self, key: &str) -> Option<f64> {
        field_f64(&self.rank, key)
    }

    pub fn num(&self, key: &str) -> Option<f64> {
        self.rank_num(key).or_else(|| field_f64(&self.raw, key))
    }
}

#[derive(Debug, Clone)]
pub struct IncarnonPerk {
    pub name: String,
    pub note: String,
    pub dmg_per_pellet: Option<f64>,
    pub ms_per_stack: Option<f64>,
    pub max_stacks: Option<f64>,
    pub reload_speed: Option<f64>,
    pub base_status: Option<f64>,
    pub incarnon_status: Option<f64>,
    pub base_crit: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct IncarnonWeapon {
    pub genesis: String,
    pub evo1_name: String,
    pub evo1_note: String,
    pub evo2: Vec<IncarnonPerk>,
    pub evo3: Vec<IncarnonPerk>,
    pub evo4: Vec<IncarnonPerk>,
}

impl IncarnonWeapon {
    pub fn from_value(v: &Value) -> Option<Self> {
        fn perk(v: &Value) -> Option<IncarnonPerk> {
            Some(IncarnonPerk {
                name: field_str(v, "name")?.to_owned(),
                note: field_str(v, "note").unwrap_or("").to_owned(),
                dmg_per_pellet: field_f64(v, "dmgPerPellet"),
                ms_per_stack: field_f64(v, "msPerStack"),
                max_stacks: field_f64(v, "maxStacks"),
                reload_speed: field_f64(v, "reloadSpeed"),
                base_status: field_f64(v, "baseStatus"),
                incarnon_status: field_f64(v, "incarnonStatus"),
                base_crit: field_f64(v, "baseCrit"),
            })
        }
        let list = |key: &str| {
            v.get(key)
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(perk).collect())
                .unwrap_or_default()
        };
        let e1 = v.get("evo1")?;
        Some(Self {
            genesis: field_str(v, "genesis").unwrap_or("").to_owned(),
            evo1_name: field_str(e1, "name").unwrap_or("Incarnon Form").to_owned(),
            evo1_note: field_str(e1, "note").unwrap_or("").to_owned(),
            evo2: list("evo2"),
            evo3: list("evo3"),
            evo4: list("evo4"),
        })
    }
}

#[derive(Debug, Clone)]
pub struct Faction {
    pub name: String,
    pub bonus: String,
    pub scaling: String,
    pub damage_mods: DamageArray,
    pub weak_mult: f64,
    pub shield: bool,
    pub armor: bool,
    pub stat_note: String,
}

#[derive(Debug, Clone)]
pub struct EnemyPreset {
    pub name: String,
    pub faction: String,
    pub health: f64,
    pub shield: f64,
    pub armor: f64,
    pub armor_cap: f64,
    pub base_level: f64,
    pub note: String,
}

#[derive(Debug, Clone)]
pub struct EnemyStats {
    pub name: String,
    pub faction: String,
    pub bonus_group: String,
    pub weak_mult: f64,
    pub level: u32,
    pub input_level: u32,
    pub eximus: bool,
    pub steel_path: bool,
    pub health: f64,
    pub shield: f64,
    pub armor: f64,
    pub armor_cap: f64,
    pub armor_uncapped: f64,
    pub overguard: f64,
    pub mods: DamageArray,
    pub dr: f64,
    pub pool: f64,
}

#[derive(Debug, Clone)]
pub struct ModsData {
    pub families: Vec<(String, String, Vec<Mod>)>,
    pub all: Vec<Mod>,
}

#[derive(Debug, Clone)]
pub struct DataStore {
    pub primary: Vec<Weapon>,
    pub secondary: Vec<Weapon>,
    pub melee: Vec<Weapon>,
    pub robotic: Vec<Weapon>,
    pub mods: ModsData,
    pub arcanes: Vec<Arcane>,
    pub factions: Vec<Faction>,
    pub enemies: Vec<EnemyPreset>,
    pub incarnon: Vec<(String, IncarnonWeapon)>,
    pub wiki_home: String,
    pub wiki_sources: Vec<(String, String)>,
}

impl DataStore {
    pub fn weapons_for(&self, slot: Slot) -> &[Weapon] {
        match slot {
            Slot::Primary => &self.primary,
            Slot::Secondary => &self.secondary,
            Slot::Melee => &self.melee,
            Slot::Robotic => &self.robotic,
        }
    }

    pub fn weapon(&self, slot: Slot, name: &str) -> Option<&Weapon> {
        self.weapons_for(slot).iter().find(|w| w.name == name)
    }

    pub fn mods_for_slot(&self, slot: Slot) -> &[Mod] {
        self.mods_for_key(slot.mod_family_key())
    }

    pub fn mods_for_key(&self, key: &str) -> &[Mod] {
        self.mods
            .families
            .iter()
            .find(|(k, _, _)| k == key)
            .map(|(_, _, m)| m.as_slice())
            .unwrap_or(&[])
    }

    pub fn mod_family_key_for(&self, weapon: &Weapon) -> &'static str {
        match weapon.slot {
            Slot::Primary if weapon.class == "Shotgun" => "shotgun",
            Slot::Primary => "rifle",
            Slot::Secondary => "pistol",
            Slot::Melee => "melee",
            Slot::Robotic => match weapon.class.as_str() {
                "Shotgun" => "shotgun",
                "Pistol" => "pistol",
                "Glaive" | "Hound" => "melee",
                _ => "rifle",
            },
        }
    }

    pub fn mods_for_weapon(&self, weapon: &Weapon) -> &[Mod] {
        self.mods_for_key(self.mod_family_key_for(weapon))
    }

    pub fn arcane_by_name(&self, name: &str) -> Option<&Arcane> {
        self.arcanes.iter().find(|a| a.name == name)
    }

    pub fn incarnon_for(&self, weapon: &str) -> Option<&IncarnonWeapon> {
        self.incarnon
            .iter()
            .find(|(name, _)| name == weapon)
            .map(|(_, v)| v)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DotInfo {
    pub k: f64,
    pub delay: f64,
    pub cap: f64,
    pub armor: bool,
}

pub fn base_duration(name: &str) -> f64 {
    match name {
        "Blast" => 1.5,
        "Radiation" => 12.0,
        "Corrosive" => 8.0,
        "Tau" => 8.0,
        _ => 6.0,
    }
}

pub fn duration_scales(name: &str) -> bool {
    matches!(
        name,
        "Puncture"
            | "Cold"
            | "Magnetic"
            | "Corrosive"
            | "Viral"
            | "Heat"
            | "Slash"
            | "Toxin"
            | "Gas"
            | "Electricity"
            | "Radiation"
            | "Blast"
    )
}

pub fn dot_info(name: &str) -> Option<DotInfo> {
    match name {
        "Slash" => Some(DotInfo {
            k: SLASH_K,
            delay: 1.0,
            cap: f64::INFINITY,
            armor: false,
        }),
        "Heat" => Some(DotInfo {
            k: HEAT_K,
            delay: 1.0,
            cap: f64::INFINITY,
            armor: true,
        }),
        "Toxin" => Some(DotInfo {
            k: TOXIN_K,
            delay: 1.0,
            cap: f64::INFINITY,
            armor: true,
        }),
        "Electricity" => Some(DotInfo {
            k: ELECTRICITY_K,
            delay: 0.0,
            cap: f64::INFINITY,
            armor: true,
        }),
        "Gas" => Some(DotInfo {
            k: GAS_K,
            delay: 0.0,
            cap: 10.0,
            armor: true,
        }),
        _ => None,
    }
}

pub fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// E[f(min(N, cap))] for N ~ Poisson(mu), with f evaluated on integer counts.
pub fn exp_min(mu: f64, cap: usize, f: impl Fn(usize) -> f64) -> f64 {
    if !(mu > 1e-12) {
        return f(0);
    }
    let mut pm = (-mu).exp();
    let mut cum = 0.0;
    let mut sum = 0.0;
    for k in 0..cap {
        sum += pm * f(k);
        cum += pm;
        pm *= mu / (k as f64 + 1.0);
    }
    sum + (1.0 - cum) * f(cap)
}

pub fn viral_mult(stacks: usize) -> f64 {
    if stacks == 0 {
        1.0
    } else {
        1.0 + (1.0 + 0.25 * (stacks.min(10) as f64 - 1.0)).min(3.25)
    }
}

pub fn cold_bonus(stacks: usize) -> f64 {
    match stacks {
        0 => 0.0,
        n if n >= 10 => 1.0,
        n => 0.1 + 0.05 * (n as f64 - 1.0),
    }
}

pub fn puncture_cc(stacks: usize, p_max: usize) -> f64 {
    0.05 * stacks.min(p_max) as f64
}

pub fn corrosive_strip(stacks: usize) -> f64 {
    if stacks == 0 {
        0.0
    } else {
        (0.26 + 0.06 * (stacks.min(10) as f64 - 1.0)).min(0.8)
    }
}

pub fn armor_factor(armor: f64) -> f64 {
    if armor <= 0.0 {
        1.0
    } else {
        1.0 - 0.9 * (armor.min(2700.0) / 2700.0).sqrt()
    }
}
