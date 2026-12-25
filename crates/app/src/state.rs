use std::sync::mpsc::Receiver;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use warframe_core::enemy::EnemyConfig;
use warframe_core::optimize::{OptimizeConfig, OptimizeResult};
use warframe_core::riven::RivenStats;
use warframe_core::{Arcane, BuildOptions, DataStore, EnemyStats, Mod, Slot, Weapon};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Page {
    #[default]
    Home,
    Weapons,
    Build,
    Riven,
    Library,
    Info,
    Changelog,
}

impl Page {
    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Inicio",
            Self::Weapons => "Armas",
            Self::Build => "Build",
            Self::Riven => "Comparar Rivens",
            Self::Library => "Biblioteca",
            Self::Info => "Info / Modelo",
            Self::Changelog => "Cambios",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BuildForm {
    pub weapon_slot: Slot,
    pub weapon_name: String,
    pub attack_index: usize,
    pub enemy: EnemyConfig,
    pub arcane_name: String,
    pub exilus_name: String,
    pub progenitor: String,
    pub incarnon: [i32; 3],
    pub forced_names: Vec<String>,
    pub use_riven: bool,
    pub riven: RivenStats,
    pub cond: bool,
    pub weak: f64,
    pub arcane_active: bool,
}

impl Default for BuildForm {
    fn default() -> Self {
        Self {
            weapon_slot: Slot::Primary,
            weapon_name: "Strun Wraith".to_owned(),
            attack_index: 0,
            enemy: EnemyConfig {
                preset: None,
                name: "Custom enemy".to_owned(),
                faction: "Grineer".to_owned(),
                health: 300.0,
                shield: 0.0,
                armor: 500.0,
                armor_cap: 0.0,
                base_level: 1.0,
                weak_mult: 3.0,
                level: 60.0,
                eximus: false,
                steel_path: false,
                shield_gate: false,
            },
            arcane_name: String::new(),
            exilus_name: String::new(),
            progenitor: String::new(),
            incarnon: [-1, -1, -1],
            forced_names: Vec::new(),
            use_riven: false,
            riven: RivenStats {
                dmg: 200.0,
                cc: 100.0,
                ..Default::default()
            },
            cond: true,
            weak: 0.0,
            arcane_active: true,
        }
    }
}

impl BuildForm {
    pub fn ensure_weapon(&mut self, data: &DataStore) {
        let exists = data.weapon(self.weapon_slot, &self.weapon_name).is_some();
        if !exists {
            if let Some(w) = data.weapons_for(self.weapon_slot).first() {
                self.weapon_name = w.name.clone();
                self.attack_index = w.main_index;
            }
        } else if let Some(w) = data.weapon(self.weapon_slot, &self.weapon_name) {
            if self.attack_index >= w.entries.len() {
                self.attack_index = w.main_index;
            }
        }
        if let Some(f) = data.factions.iter().find(|f| f.name == self.enemy.faction) {
            self.enemy.weak_mult = f.weak_mult;
            if !f.shield {
                self.enemy.shield = 0.0;
            }
            if !f.armor {
                self.enemy.armor = 0.0;
                self.enemy.armor_cap = 0.0;
            }
        }
        if !self.exilus_name.is_empty() {
            let valid = self.selected_weapon_name_for_exilus(data).is_some_and(|w| {
                data.mods_for_weapon(w)
                    .iter()
                    .any(|m| m.exilus && m.name == self.exilus_name)
            });
            if !valid {
                self.exilus_name.clear();
            }
        }
    }

    fn selected_weapon_name_for_exilus<'a>(
        &self,
        data: &'a DataStore,
    ) -> Option<&'a warframe_core::Weapon> {
        data.weapon(self.weapon_slot, &self.weapon_name)
    }

    pub fn enemy_stats(&self, data: &DataStore) -> EnemyStats {
        EnemyStats::from_config(data, &self.enemy)
    }

    pub fn build_options(&self, _data: &DataStore, enemy: &EnemyStats) -> BuildOptions {
        BuildOptions {
            faction: if enemy.bonus_group.is_empty() {
                None
            } else {
                Some(enemy.bonus_group.clone())
            },
            weak_rate: (self.weak / 100.0).clamp(0.0, 1.0),
            weak_mult: enemy.weak_mult,
            shield_gate: self.enemy.shield_gate,
            cond: self.cond,
            arcane_active: self.arcane_active,
            progenitor: if self.progenitor.is_empty() {
                None
            } else {
                Some(self.progenitor.clone())
            },
            incarnon: self.incarnon,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RivenForm {
    pub weapon_slot: Slot,
    pub weapon_name: String,
    pub attack_index: usize,
    pub enemy: EnemyConfig,
    pub arcane_name: String,
    pub progenitor: String,
    pub incarnon: [i32; 3],
    pub cond: bool,
    pub weak: f64,
    pub arcane_active: bool,
    pub a: RivenStats,
    pub b: RivenStats,
}

impl Default for RivenForm {
    fn default() -> Self {
        Self {
            weapon_slot: Slot::Primary,
            weapon_name: "Strun Wraith".to_owned(),
            attack_index: 0,
            enemy: EnemyConfig {
                preset: None,
                name: "Custom enemy".to_owned(),
                faction: "Grineer".to_owned(),
                health: 300.0,
                shield: 0.0,
                armor: 500.0,
                armor_cap: 0.0,
                base_level: 1.0,
                weak_mult: 3.0,
                level: 60.0,
                eximus: false,
                steel_path: false,
                shield_gate: false,
            },
            arcane_name: String::new(),
            progenitor: String::new(),
            incarnon: [-1, -1, -1],
            cond: true,
            weak: 0.0,
            arcane_active: true,
            a: RivenStats {
                dmg: 200.0,
                cc: 100.0,
                ..Default::default()
            },
            b: RivenStats {
                ms: 80.0,
                cd: 80.0,
                ..Default::default()
            },
        }
    }
}

impl RivenForm {
    pub fn ensure_weapon(&mut self, data: &DataStore) {
        let mut as_build = BuildForm {
            weapon_slot: self.weapon_slot,
            weapon_name: self.weapon_name.clone(),
            attack_index: self.attack_index,
            enemy: self.enemy.clone(),
            arcane_name: self.arcane_name.clone(),
            exilus_name: String::new(),
            progenitor: self.progenitor.clone(),
            incarnon: self.incarnon,
            forced_names: Vec::new(),
            use_riven: false,
            riven: self.a.clone(),
            cond: self.cond,
            weak: self.weak,
            arcane_active: self.arcane_active,
        };
        as_build.ensure_weapon(data);
        self.weapon_slot = as_build.weapon_slot;
        self.weapon_name = as_build.weapon_name;
        self.attack_index = as_build.attack_index;
        self.enemy = as_build.enemy;
        self.incarnon = as_build.incarnon;
    }

    pub fn enemy_stats(&self, data: &DataStore) -> EnemyStats {
        EnemyStats::from_config(data, &self.enemy)
    }

    pub fn build_options(&self, _data: &DataStore, enemy: &EnemyStats) -> BuildOptions {
        BuildOptions {
            faction: if enemy.bonus_group.is_empty() {
                None
            } else {
                Some(enemy.bonus_group.clone())
            },
            weak_rate: (self.weak / 100.0).clamp(0.0, 1.0),
            weak_mult: enemy.weak_mult,
            shield_gate: self.enemy.shield_gate,
            cond: self.cond,
            arcane_active: self.arcane_active,
            progenitor: if self.progenitor.is_empty() {
                None
            } else {
                Some(self.progenitor.clone())
            },
            incarnon: self.incarnon,
            ..Default::default()
        }
    }
}

pub fn weapon_arcane_names(data: &DataStore, weapon: &Weapon) -> Vec<String> {
    let mut out: Vec<String> = data
        .arcanes
        .iter()
        .filter(|a| a.modeled && arcane_fits(a, weapon) && !a.name.starts_with("Melee"))
        .map(|a| a.name.clone())
        .collect();
    // Melee arcanes are intentionally included for melee weapons.
    if weapon.slot == Slot::Melee {
        out = data
            .arcanes
            .iter()
            .filter(|a| a.modeled && arcane_fits(a, weapon))
            .map(|a| a.name.clone())
            .collect();
    }
    out.sort();
    out
}

fn arcane_fits(a: &Arcane, weapon: &Weapon) -> bool {
    match a.slot.as_str() {
        "Primary" => weapon.slot == Slot::Primary && weapon.class != "Shotgun",
        "Shotgun" => weapon.slot == Slot::Primary && weapon.class == "Shotgun",
        "Longbow" => weapon.slot == Slot::Primary && weapon.class == "Bow",
        "Secondary" => weapon.slot == Slot::Secondary,
        "Melee" => weapon.slot == Slot::Melee,
        _ => false,
    }
}

pub fn arcane_by_name<'a>(data: &'a DataStore, name: &str) -> Option<&'a Arcane> {
    if name.is_empty() {
        None
    } else {
        data.arcane_by_name(name)
    }
}

pub fn fixed_mods(
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    form: &BuildForm,
) -> Vec<Mod> {
    let eligible = warframe_core::optimize::eligible_mods(
        data,
        weapon,
        attack_index,
        &BuildOptions {
            cond: form.cond,
            weak_rate: (form.weak / 100.0).clamp(0.0, 1.0),
            ..Default::default()
        },
    );
    let mut out = Vec::new();
    if form.use_riven && form.riven.has_stats() {
        out.push(form.riven.to_mod(weapon.slot));
    }
    for name in form.forced_names.iter().filter(|n| !n.is_empty()) {
        if out.len() >= 8 {
            break;
        }
        if let Some(m) = eligible.iter().find(|m| &m.name == name) {
            if !out.iter().any(|x| x.name == m.name) {
                out.push(m.clone());
            }
        }
    }
    out.truncate(8);
    out
}

pub fn make_optimize_config(fast: bool) -> OptimizeConfig {
    if fast {
        OptimizeConfig {
            beam_width: 14,
            final_width: 18,
            polish_top: 3,
            polish_rounds: 1,
            mc_initial_runs: 12,
            mc_batch_runs: 12,
            mc_max_runs: 48,
            mc_candidates: 3,
            ..Default::default()
        }
    } else {
        OptimizeConfig::default()
    }
}

#[derive(Debug)]
pub enum WorkerMsg {
    Build(Result<OptimizeResult, String>),
    Exhaustive(Result<OptimizeResult, String>),
    Riven(Result<(OptimizeResult, OptimizeResult), String>),
}

pub struct BuildPageState {
    pub form: BuildForm,
    pub result: Option<OptimizeResult>,
    pub loading: bool,
    pub loading_label: String,
    pub started: Option<Instant>,
    pub rx: Option<Receiver<WorkerMsg>>,
    pub error: Option<String>,
    pub fast: bool,
    pub exhaustive: bool,
    pub exhaustive_budget: usize,
}

impl BuildPageState {
    pub fn new(data: &DataStore) -> Self {
        let mut form = BuildForm::default();
        form.ensure_weapon(data);
        Self {
            form,
            result: None,
            loading: false,
            loading_label: String::new(),
            started: None,
            rx: None,
            error: None,
            fast: false,
            exhaustive: false,
            exhaustive_budget: 30_000,
        }
    }
}

pub struct RivenPageState {
    pub form: RivenForm,
    pub result: Option<(OptimizeResult, OptimizeResult)>,
    pub loading: bool,
    pub started: Option<Instant>,
    pub rx: Option<Receiver<WorkerMsg>>,
    pub error: Option<String>,
}

impl RivenPageState {
    pub fn new(data: &DataStore) -> Self {
        let mut form = RivenForm::default();
        form.ensure_weapon(data);
        Self {
            form,
            result: None,
            loading: false,
            started: None,
            rx: None,
            error: None,
        }
    }
}
