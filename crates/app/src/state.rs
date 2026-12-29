use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use warframe_core::Slot;
use warframe_core::enemy::EnemyConfig as FormEnemyConfig;
use warframe_core::riven::RivenStats;
use warframe_core::riven_ranking::{RankingLive, RankingMode, RankingProgress, RivenRankingReport};
use warframe_core::riven_stats::{RIVEN_STATS, RivenClass, validate_riven_stats};
use warframe_core::web_engine::combat::{FightSimResult, fight_sim};
use warframe_core::web_engine::compare::{CompareLive, CompareResult, riven_has_stats};
use warframe_core::web_engine::marginal::{MarginalEstimate, MarginalProgress, MarginalVariant};
use warframe_core::web_engine::model::{
    self, ArcaneState, Budget, BuildAnalysis, BuildResult, BuildState,
    EnemyConfig as WebEnemyConfig, ExhaustiveProgress, RivenState,
};
use warframe_core::web_engine::precision::horizon_for_rate_with;
use warframe_core::web_engine::{WebCatalog, WebWeapon};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Page {
    #[default]
    Home,
    Weapons,
    Build,
    Riven,
    RivenRanking,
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
            Self::RivenRanking => "Ranking Riven",
            Self::Library => "Biblioteca",
            Self::Info => "Info / Modelo",
            Self::Changelog => "Cambios",
        }
    }
}

/// Everything the Build page needs after the exact engine has run.
#[derive(Debug, Clone)]
pub struct BuildOutcome {
    pub result: BuildResult,
    pub analysis: BuildAnalysis,
    /// Effective state used for the result (Auto arcanes / Auto progenitor may change arc/elem).
    pub effective: BuildState,
    /// Shot-by-shot fight simulation shown by the "Simulación de pelea" panel.
    pub fight: FightSimResult,
    pub fight_seed: u32,
    pub fight_ms: f64,
}

/// Live "best build so far" snapshot for the Build page (normal, exhaustive and Auto modes).
#[derive(Debug, Clone, Default)]
pub struct BuildLive {
    pub phase: String,
    pub mods: Vec<String>,
    pub score: f64,
    pub goal: String,
    pub provisional: bool,
    /// Current candidate being tried (Auto arcanes/Progenitor).
    pub current: Option<String>,
    /// Best outer Auto candidate so far (e.g. "Mejor arcano: ...").
    pub best_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BuildForm {
    pub weapon_slot: Slot,
    pub weapon_name: String,
    pub attack_index: usize,
    /// Optimisation objective key: `"dps"` (TTK), `"shot"` (full-stack shot) or `"shot_cold"`.
    pub goal: String,
    pub enemy: FormEnemyConfig,
    pub arcane_name: String,
    pub exilus_name: String,
    pub progenitor: String,
    pub incarnon: [i32; 3],
    pub forced_names: Vec<String>,
    pub use_riven: bool,
    pub riven: RivenStats,
    pub cond: bool,
    pub weak: f64,
    pub reload: bool,
    /// Fight length in seconds (web TIMES: 30 / 60 / 120 / 300).
    pub t: f64,
    pub auto_arc: bool,
    pub auto_elem: bool,
    pub arc_state: ArcaneState,
    /// Mods the user marked as not owned (web `disabled` set; skipped by the engine).
    pub disabled_mods: BTreeSet<String>,
}

impl Default for BuildForm {
    fn default() -> Self {
        Self {
            weapon_slot: Slot::Primary,
            weapon_name: "Strun Wraith".to_owned(),
            attack_index: 0,
            goal: model::GOAL_DPS.to_owned(),
            enemy: default_enemy(),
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
            reload: true,
            t: 60.0,
            auto_arc: false,
            auto_elem: false,
            arc_state: ArcaneState::default(),
            disabled_mods: BTreeSet::new(),
        }
    }
}

fn default_enemy() -> FormEnemyConfig {
    FormEnemyConfig {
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
    }
}

/// Builds an enemy config from an `enemies.json` preset entry, keeping the scenario flags.
pub fn goal_label(goal: &str) -> &'static str {
    match model::goal_kind(goal) {
        model::GoalKind::Ttk => "Fastest kill (TTK)",
        model::GoalKind::TtkDirect => "Fastest kill · solo directo (sin DoT)",
        model::GoalKind::ShotFull => "Daño por disparo · stacks completos",
        model::GoalKind::ShotCold => "Primer disparo en frío",
        model::GoalKind::PelletFull => "Daño por perdigón · stacks completos",
        model::GoalKind::PelletCold => "Daño por perdigón en frío",
    }
}

pub fn normalize_goal(goal: &str) -> String {
    match model::goal_kind(goal) {
        model::GoalKind::Ttk => model::GOAL_DPS.to_owned(),
        model::GoalKind::TtkDirect => model::GOAL_TTK_DIRECT.to_owned(),
        model::GoalKind::ShotFull => model::GOAL_SHOT.to_owned(),
        model::GoalKind::ShotCold => model::GOAL_SHOT_COLD.to_owned(),
        model::GoalKind::PelletFull => model::GOAL_PELLET.to_owned(),
        model::GoalKind::PelletCold => model::GOAL_PELLET_COLD.to_owned(),
    }
}

pub fn is_ttk_goal(goal: &str) -> bool {
    matches!(
        model::goal_kind(goal),
        model::GoalKind::Ttk | model::GoalKind::TtkDirect
    )
}

/// Human-readable live metric for an objective value (`score`): TTK seconds and kills/s for
/// TTK goals, effective direct damage for shot/pellet goals.
pub fn format_live_metric(goal: &str, score: f64) -> String {
    if is_ttk_goal(goal) {
        if score.is_finite() && score > 0.0 {
            let ttk = 1.0 / score;
            if ttk >= 600.0 {
                format!("TTK {:.1} min · {:.3} muertes/s", ttk / 60.0, score)
            } else {
                format!("TTK {:.2} s · {:.3} muertes/s", ttk, score)
            }
        } else {
            "TTK —".to_owned()
        }
    } else {
        let label = match model::goal_kind(goal) {
            model::GoalKind::ShotCold => "Daño del primer disparo",
            model::GoalKind::PelletFull => "Daño por perdigón",
            model::GoalKind::PelletCold => "Daño por perdigón en frío",
            _ => "Daño por disparo",
        };
        if score.is_finite() {
            format!("{label}: {:.1}", score)
        } else {
            format!("{label}: —")
        }
    }
}

pub fn enemy_from_preset(
    preset: &Value,
    idx: usize,
    level: f64,
    eximus: bool,
    steel_path: bool,
    shield_gate: bool,
) -> FormEnemyConfig {
    let num = |k: &str| preset.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let txt = |k: &str| {
        preset
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    FormEnemyConfig {
        preset: Some(idx),
        name: txt("name"),
        faction: txt("faction"),
        health: num("health"),
        shield: num("shield"),
        armor: num("armor"),
        armor_cap: num("armorCap"),
        base_level: {
            let v = num("baseLevel");
            if v != 0.0 { v } else { 1.0 }
        },
        weak_mult: 3.0,
        level,
        eximus,
        steel_path,
        shield_gate,
    }
}

impl BuildForm {
    /// Keeps weapon/attack/Exilus/faction values valid against the exact catalog.
    pub fn ensure_weapon(&mut self, cat: &WebCatalog) {
        let slot = self.weapon_slot.label();
        let weapon = match cat.weapon(slot, &self.weapon_name) {
            Some(w) => w,
            None => {
                let Some(first) = cat.weapon_names(slot).into_iter().next() else {
                    return;
                };
                self.weapon_name = first.clone();
                match cat.weapon(slot, &first) {
                    Some(w) => {
                        self.attack_index = w.main_idx;
                        w
                    }
                    None => return,
                }
            }
        };
        if self.attack_index >= weapon.entries.len() {
            self.attack_index = weapon.main_idx;
        }
        self.riven.retain_class(RivenClass::from_weapon(&weapon));
        if !self.exilus_name.is_empty() {
            let valid = cat
                .family_mods(&model::family_for(&weapon))
                .iter()
                .any(|m| {
                    m.get("exilus") == Some(&Value::Bool(true))
                        && m.get("name").and_then(Value::as_str) == Some(self.exilus_name.as_str())
                });
            if !valid {
                self.exilus_name.clear();
            }
        }
        if !model::faction_supports_shield(cat, &self.enemy.faction) {
            self.enemy.shield = 0.0;
        }
        if !model::faction_supports_armor(cat, &self.enemy.faction) {
            self.enemy.armor = 0.0;
            self.enemy.armor_cap = 0.0;
        }
    }

    pub fn web_enemy_config(&self) -> WebEnemyConfig {
        WebEnemyConfig {
            faction: self.enemy.faction.clone(),
            health: self.enemy.health,
            shield: self.enemy.shield,
            armor: self.enemy.armor,
            cap: self.enemy.armor_cap,
            base: self.enemy.base_level,
        }
    }

    /// Exact scaled enemy for the current form (used by the enemy summary panel).
    pub fn preview_enemy(&self, cat: &WebCatalog) -> Value {
        let mut state = BuildState::default();
        state.custom = self.web_enemy_config();
        state.level = self.enemy.level;
        state.eximus = self.enemy.eximus;
        state.sp = self.enemy.steel_path;
        state.shield_mech = self.enemy.shield_gate;
        model::current_enemy(cat, &state)
    }

    /// Converts the UI form to the exact `web_engine::model::BuildState`.
    pub fn to_web_state(
        &self,
        cat: &WebCatalog,
        exhaustive: bool,
        budget: usize,
    ) -> Result<(WebWeapon, BuildState), String> {
        let weapon = cat
            .weapon(self.weapon_slot.label(), &self.weapon_name)
            .ok_or_else(|| "Selecciona un arma válida.".to_owned())?;
        let idx = self
            .attack_index
            .min(weapon.entries.len().saturating_sub(1));
        let mut rv = riven_state_from_stats(&self.riven);
        let class = RivenClass::from_weapon(&weapon);
        let has_riven = riven_has_stats(&rv);
        if self.use_riven && has_riven {
            let issues: Vec<_> = validate_riven_stats(class, &self.riven)
                .into_iter()
                .filter(|i| i.blocking)
                .collect();
            if !issues.is_empty() {
                return Err(format!(
                    "Riven no válido: {}",
                    issues
                        .iter()
                        .map(|i| i.message.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                ));
            }
        }
        rv.on = self.use_riven && has_riven;
        let mut state = BuildState::default();
        state.w = Some(weapon.clone());
        state.idx = idx;
        state.inc = [
            i64::from(self.incarnon[0]),
            i64::from(self.incarnon[1]),
            i64::from(self.incarnon[2]),
        ];
        state.t = self.t;
        state.goal = normalize_goal(&self.goal);
        state.reload = self.reload;
        state.auto_arc = self.auto_arc;
        state.auto_elem = self.auto_elem;
        state.elem_bonus = self.progenitor.clone();
        state.seed = 1;
        state.exilus = self.exilus_name.clone();
        state.arc = self.arcane_name.clone();
        state.arc_state = self.arc_state.clone();
        state.weak = self.weak;
        state.cond = self.cond;
        state.exh = exhaustive;
        state.budget = budget_from_number(budget);
        state.disabled_mods = self.disabled_mods.clone();
        state.level = self.enemy.level;
        state.eximus = self.enemy.eximus;
        state.sp = self.enemy.steel_path;
        state.shield_mech = self.enemy.shield_gate;
        state.custom = self.web_enemy_config();
        state.rv = rv;
        state.forced_mods = self
            .forced_names
            .iter()
            .filter(|n| !n.is_empty())
            .cloned()
            .collect();
        Ok((weapon, state))
    }
}

/// Maps the numeric form budget to the web `Budget` tiers.
///
/// The numeric field is treated as an upper bound of combinations: up to 300k -> Fast,
/// up to 3M -> Deep, up to 30M -> Maximum, above that -> Complete.
pub fn budget_from_number(n: usize) -> Budget {
    let n = n as f64;
    if n <= Budget::Fast.combos() {
        Budget::Fast
    } else if n <= Budget::Deep.combos() {
        Budget::Deep
    } else if n <= Budget::Max.combos() {
        Budget::Max
    } else {
        Budget::All
    }
}

/// Candidate elements for Auto progenitor bonus (web `runBuild` order).
pub const AUTO_ELEM_CANDIDATES: [&str; 7] = [
    "Impact",
    "Heat",
    "Cold",
    "Electricity",
    "Toxin",
    "Magnetic",
    "Radiation",
];

/// Candidate arcane names for Auto arcanes: empty (no arcane) followed by the modeled arcanes
/// that fit the weapon (web filters `modeled !== false && kind !== 'unmodeled'`).
pub fn auto_arc_candidate_names(cat: &WebCatalog, w: &WebWeapon) -> Vec<String> {
    let mut out = vec![String::new()];
    for a in model::arcane_options(cat, w) {
        if a.get("modeled") == Some(&Value::Bool(false)) {
            continue;
        }
        if a.get("kind").and_then(Value::as_str) == Some("unmodeled") {
            continue;
        }
        if let Some(n) = a.get("name").and_then(Value::as_str) {
            if !n.is_empty() {
                out.push(n.to_owned());
            }
        }
    }
    out
}

/// Next seed for the "Run again" button: `(seed * 7919 + 13) % 1000003`.
pub fn next_fight_seed(seed: u32) -> u32 {
    ((u64::from(seed) * 7919 + 13) % 1_000_003) as u32
}

fn clean_label(s: &str) -> String {
    let t = s.trim();
    if t == "(ninguno)" {
        String::new()
    } else {
        t.to_owned()
    }
}

/// Converts the native `RivenStats` (percent values) into the web `RivenState`.
pub fn riven_state_from_stats(r: &RivenStats) -> RivenState {
    let mut stats = BTreeMap::new();
    for def in RIVEN_STATS.iter() {
        let v = r.stat(def.key);
        if v != 0.0 && v.is_finite() {
            stats.insert(def.key.to_owned(), format!("{v}"));
        }
    }
    RivenState {
        on: false,
        el: clean_label(&r.element),
        fac: clean_label(&r.faction),
        stats,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RivenForm {
    pub weapon_slot: Slot,
    pub weapon_name: String,
    pub attack_index: usize,
    pub enemy: FormEnemyConfig,
    pub arcane_name: String,
    pub progenitor: String,
    pub incarnon: [i32; 3],
    pub cond: bool,
    pub weak: f64,
    pub reload: bool,
    pub t: f64,
    pub arc_state: ArcaneState,
    pub a: RivenStats,
    pub b: RivenStats,
}

impl Default for RivenForm {
    fn default() -> Self {
        Self {
            weapon_slot: Slot::Primary,
            weapon_name: "Strun Wraith".to_owned(),
            attack_index: 0,
            enemy: default_enemy(),
            arcane_name: String::new(),
            progenitor: String::new(),
            incarnon: [-1, -1, -1],
            cond: true,
            weak: 0.0,
            reload: true,
            t: 60.0,
            arc_state: ArcaneState::default(),
            a: RivenStats {
                dmg: 200.0,
                cc: 100.0,
                ..Default::default()
            },
            b: RivenStats {
                ms: 120.0,
                cd: 80.0,
                ..Default::default()
            },
        }
    }
}

impl RivenForm {
    pub fn ensure_weapon(&mut self, cat: &WebCatalog) {
        let slot = self.weapon_slot.label();
        let valid = cat.weapon(slot, &self.weapon_name).is_some();
        if !valid {
            if let Some(first) = cat.weapon_names(slot).into_iter().next() {
                self.weapon_name = first;
                self.attack_index = 0;
            }
        }
        if let Some(w) = cat.weapon(slot, &self.weapon_name) {
            if !valid || self.attack_index >= w.entries.len() {
                self.attack_index = w.main_idx;
            }
            let class = RivenClass::from_weapon(&w);
            self.a.retain_class(class);
            self.b.retain_class(class);
            if !self.arcane_name.is_empty()
                && !model::arcane_options(cat, &w)
                    .iter()
                    .any(|a| a.get("name").and_then(Value::as_str) == Some(&self.arcane_name))
            {
                self.arcane_name.clear();
            }
        }
        if !model::faction_supports_shield(cat, &self.enemy.faction) {
            self.enemy.shield = 0.0;
        }
        if !model::faction_supports_armor(cat, &self.enemy.faction) {
            self.enemy.armor = 0.0;
            self.enemy.armor_cap = 0.0;
        }
    }

    pub fn web_enemy_config(&self) -> WebEnemyConfig {
        WebEnemyConfig {
            faction: self.enemy.faction.clone(),
            health: self.enemy.health,
            shield: self.enemy.shield,
            armor: self.enemy.armor,
            cap: self.enemy.armor_cap,
            base: self.enemy.base_level,
        }
    }

    pub fn preview_enemy(&self, cat: &WebCatalog) -> Value {
        let mut state = BuildState::default();
        state.custom = self.web_enemy_config();
        state.level = self.enemy.level;
        state.eximus = self.enemy.eximus;
        state.sp = self.enemy.steel_path;
        state.shield_mech = self.enemy.shield_gate;
        model::current_enemy(cat, &state)
    }

    fn base_web_state(&self, weapon: &WebWeapon) -> BuildState {
        let idx = self
            .attack_index
            .min(weapon.entries.len().saturating_sub(1));
        let mut state = BuildState::default();
        state.w = Some(weapon.clone());
        state.idx = idx;
        state.inc = [
            i64::from(self.incarnon[0]),
            i64::from(self.incarnon[1]),
            i64::from(self.incarnon[2]),
        ];
        state.t = self.t;
        state.reload = self.reload;
        state.auto_arc = false;
        state.auto_elem = false;
        state.elem_bonus = self.progenitor.clone();
        state.seed = 1;
        state.arc = self.arcane_name.clone();
        state.arc_state = self.arc_state.clone();
        state.weak = self.weak;
        state.cond = self.cond;
        state.exh = false;
        state.budget = Budget::Fast;
        state.level = self.enemy.level;
        state.eximus = self.enemy.eximus;
        state.sp = self.enemy.steel_path;
        state.shield_mech = self.enemy.shield_gate;
        state.custom = self.web_enemy_config();
        state.rv = RivenState::default();
        state
    }

    /// Base state + both Rivens (`on = true`) ready for `compare_rivens`.
    pub fn to_web_compare(
        &self,
        cat: &WebCatalog,
    ) -> Result<(WebWeapon, BuildState, RivenState, RivenState), String> {
        let weapon = cat
            .weapon(self.weapon_slot.label(), &self.weapon_name)
            .ok_or_else(|| "Selecciona un arma válida.".to_owned())?;
        let class = RivenClass::from_weapon(&weapon);
        let issues_a: Vec<_> = validate_riven_stats(class, &self.a)
            .into_iter()
            .filter(|i| i.blocking)
            .collect();
        let issues_b: Vec<_> = validate_riven_stats(class, &self.b)
            .into_iter()
            .filter(|i| i.blocking)
            .collect();
        if !issues_a.is_empty() || !issues_b.is_empty() {
            let mut parts: Vec<String> = Vec::new();
            if !issues_a.is_empty() {
                parts.push(format!(
                    "Riven A: {}",
                    issues_a
                        .iter()
                        .map(|i| i.message.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                ));
            }
            if !issues_b.is_empty() {
                parts.push(format!(
                    "Riven B: {}",
                    issues_b
                        .iter()
                        .map(|i| i.message.as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                ));
            }
            return Err(parts.join(" "));
        }
        let base = self.base_web_state(&weapon);
        let mut a = riven_state_from_stats(&self.a);
        a.on = true;
        let mut b = riven_state_from_stats(&self.b);
        b.on = true;
        Ok((weapon, base, a, b))
    }
}

/// Names that will actually be accepted as forced mods by `model::context` for this weapon.
pub fn forced_mod_options_for(
    cat: &WebCatalog,
    weapon: &WebWeapon,
    idx: usize,
    cond: bool,
    weak: f64,
) -> Vec<String> {
    let entry = weapon
        .entries
        .get(idx.min(weapon.entries.len().saturating_sub(1)))
        .unwrap_or(&weapon.entries[0]);
    let mut out: Vec<String> = cat
        .family_mods(&model::family_for(weapon))
        .iter()
        .filter(|m| m.get("modeled") != Some(&Value::Bool(false)))
        .filter(|m| model::applicable(m, entry))
        .filter(|m| cond || m.get("conditional") != Some(&Value::Bool(true)))
        .filter(|m| weak > 0.0 || m.get("requiresWeakPoint") != Some(&Value::Bool(true)))
        .filter_map(|m| {
            let n = m.get("name").and_then(Value::as_str).unwrap_or("");
            if n.is_empty() {
                None
            } else {
                Some(n.to_owned())
            }
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Exilus mod names for a weapon (informational slot; never changes TTK).
pub fn exilus_names(cat: &WebCatalog, weapon: &WebWeapon) -> Vec<String> {
    let mut out: Vec<String> = cat
        .family_mods(&model::family_for(weapon))
        .iter()
        .filter(|m| m.get("exilus") == Some(&Value::Bool(true)))
        .filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect();
    out.sort();
    out.dedup();
    out
}

pub fn mod_note<'a>(cat: &'a WebCatalog, name: &str) -> Option<&'a str> {
    cat.family_mods("rifle")
        .iter()
        .chain(cat.family_mods("shotgun"))
        .chain(cat.family_mods("pistol"))
        .chain(cat.family_mods("melee"))
        .find(|m| m.get("name").and_then(Value::as_str) == Some(name))
        .and_then(|m| m.get("note").and_then(Value::as_str))
}

pub fn faction_keys(cat: &WebCatalog) -> Vec<String> {
    cat.factions()
        .and_then(Value::as_object)
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

pub fn faction_stat_note<'a>(cat: &'a WebCatalog, faction: &str) -> Option<&'a str> {
    cat.factions()
        .and_then(|f| f.get(faction))
        .and_then(|f| f.get("statNote"))
        .and_then(Value::as_str)
}

pub fn enemy_presets(cat: &WebCatalog) -> Vec<(String, Value)> {
    cat.enemies
        .get("enemies")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|e| {
                    (
                        e.get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        e.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Exact Build worker job: Auto progenitor -> Auto arcanes -> normal/exhaustive flow, then the
/// analysis and the shot-by-shot fight simulation shown in the Fight sim panel.
///
/// Mirrors web `runBuild` in `BuildPage.tsx` (the normal/exhaustive branch only runs when neither
/// Auto mode is active, exactly like the web page).
pub fn run_build_job<F, G>(
    cat: &WebCatalog,
    form: &BuildForm,
    exhaustive: bool,
    budget: usize,
    fast: bool,
    mut on_exhaustive_progress: F,
    mut on_live: G,
) -> Result<BuildOutcome, String>
where
    F: FnMut(ExhaustiveProgress),
    G: FnMut(BuildLive),
{
    let (weapon, state) = form.to_web_state(cat, exhaustive, budget)?;
    let goal_key = if state.goal.is_empty() {
        model::GOAL_DPS.to_string()
    } else {
        state.goal.clone()
    };
    let names_of = |mods: &[Value]| -> Vec<String> {
        mods.iter()
            .filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_string))
            .collect()
    };
    let mut final_label: Option<String> = None;
    let (working, result) =
        if state.auto_elem && state.w.is_some() && model::is_adversary_weapon(&weapon.name) {
            let mut best: Option<(BuildResult, String)> = None;
            let mut best_rate = f64::NEG_INFINITY;
            let total = AUTO_ELEM_CANDIDATES.len();
            for (ci, el) in AUTO_ELEM_CANDIDATES.iter().enumerate() {
                let best_label = best.as_ref().map(|(_, e)| format!("Mejor Progenitor: {e}"));
                on_live(BuildLive {
                    phase: "Auto Progenitor".to_owned(),
                    mods: best
                        .as_ref()
                        .map(|(r, _)| names_of(&r.chosen))
                        .unwrap_or_default(),
                    score: best.as_ref().map(|(r, _)| r.built.score).unwrap_or(0.0),
                    goal: goal_key.clone(),
                    provisional: true,
                    current: Some(format!("Probando Progenitor: {el} ({}/{total})", ci + 1)),
                    best_label,
                });
                let mut trial = state.clone();
                trial.elem_bonus = (*el).to_owned();
                let bctx = model::context(cat, &weapon, trial.idx, &trial);
                let mut env = json!({});
                // Outer Auto flow: do not surface the inner optimize's per-phase snapshots.
                let chosen = model::optimize(&bctx, &bctx.lib, &mut env, false);
                let r = model::finish(cat, &bctx, &chosen, None);
                if best.is_none() || model::score_better(r.built.score, best_rate) {
                    best_rate = r.built.score;
                    best = Some((r, (*el).to_owned()));
                }
            }
            let (r, el) = best.ok_or_else(|| {
                "No hay candidatos para el bono Progenitor automático.".to_owned()
            })?;
            final_label = Some(format!("Mejor Progenitor: {el}"));
            let mut w = state.clone();
            w.elem_bonus = el;
            (w, r)
        } else if state.auto_arc {
            let Some(w) = state.w.clone() else {
                return Err("Selecciona un arma válida.".to_owned());
            };
            let auto_state = model::auto_arc_condition_state(&state.arc_state);
            let mut best: Option<(BuildResult, String)> = None;
            let mut best_rate = f64::NEG_INFINITY;
            let candidates = auto_arc_candidate_names(cat, &w);
            let total = candidates.len();
            for (ci, name) in candidates.iter().enumerate() {
                let label = if name.is_empty() {
                    "Sin arcano".to_owned()
                } else {
                    name.clone()
                };
                let best_label = best.as_ref().map(|(_, n)| {
                    format!(
                        "Mejor arcano: {}",
                        if n.is_empty() {
                            "Sin arcano"
                        } else {
                            n.as_str()
                        }
                    )
                });
                on_live(BuildLive {
                    phase: "Auto arcanos".to_owned(),
                    mods: best
                        .as_ref()
                        .map(|(r, _)| names_of(&r.chosen))
                        .unwrap_or_default(),
                    score: best.as_ref().map(|(r, _)| r.built.score).unwrap_or(0.0),
                    goal: goal_key.clone(),
                    provisional: true,
                    current: Some(format!("Probando arcano: {label} ({}/{total})", ci + 1)),
                    best_label,
                });
                let mut trial = state.clone();
                trial.arc = name.clone();
                trial.arc_state = auto_state.clone();
                let bctx = model::context(cat, &weapon, trial.idx, &trial);
                let mut env = json!({});
                // Outer Auto flow: do not surface the inner optimize's per-phase snapshots.
                let chosen = model::optimize(&bctx, &bctx.lib, &mut env, false);
                let r = model::finish(cat, &bctx, &chosen, None);
                let rate = r.built.score;
                if best.is_none() || model::score_better(rate, best_rate) {
                    best_rate = rate;
                    best = Some((r, name.clone()));
                }
            }
            let (r, name) =
                best.ok_or_else(|| "No hay candidatos para los arcanos automáticos.".to_owned())?;
            final_label = Some(format!(
                "Mejor arcano: {}",
                if name.is_empty() {
                    "Sin arcano"
                } else {
                    name.as_str()
                }
            ));
            let mut w = state.clone();
            w.arc = name;
            w.arc_state = model::auto_arc_condition_state(&state.arc_state);
            (w, r)
        } else {
            let bctx = model::context(cat, &weapon, state.idx, &state);
            let mut inner_live = |lb: model::LiveBuild| {
                on_live(BuildLive {
                    phase: lb.phase.to_owned(),
                    mods: lb.mods,
                    score: lb.score,
                    goal: lb.goal,
                    provisional: lb.provisional,
                    current: None,
                    best_label: None,
                });
            };
            let result = if exhaustive {
                // Web `startExhaustive`: heuristic build first, then one-by-one combinations with
                // progress; the exhaustive info is attached by `finish`.
                let mut env = json!({});
                let heur =
                    model::optimize_with_live(&bctx, &bctx.lib, &mut env, false, &mut inner_live);
                let (mods, info) = model::run_exhaustive_live(
                    &bctx,
                    &heur,
                    state.budget,
                    &mut on_exhaustive_progress,
                    &mut inner_live,
                    &|| false,
                );
                model::finish(cat, &bctx, &mods, Some(info))
            } else {
                let mut env = json!({});
                let chosen =
                    model::optimize_with_live(&bctx, &bctx.lib, &mut env, false, &mut inner_live);
                model::finish(cat, &bctx, &chosen, None)
            };
            (state.clone(), result)
        };
    on_live(BuildLive {
        phase: "Análisis y simulación".to_owned(),
        mods: names_of(&result.chosen),
        score: result.built.score,
        goal: if result.goal.is_empty() {
            goal_key
        } else {
            result.goal.clone()
        },
        provisional: false,
        current: None,
        best_label: final_label,
    });

    // `fast` only trims the final Monte Carlo analysis runs (24); the fight simulation panel keeps
    // the web run counts (120 runs, or 60 when T >= 120 s).
    let runs = if fast { Some(24) } else { None };
    let analysis = model::analyze(&result, None, runs, None);
    let t = if working.t != 0.0 { working.t } else { 60.0 };
    let fight_runs = if t >= 120.0 { 60 } else { 120 };
    let fight_env = json!({"T": t, "shieldMech": result.shield_mech});
    let fight_start = Instant::now();
    let fight = fight_sim(&result.built.cfg, &result.enemy, &fight_env, fight_runs, 1);
    let fight_ms = fight_start.elapsed().as_secs_f64() * 1000.0;
    Ok(BuildOutcome {
        result,
        analysis,
        effective: working,
        fight,
        fight_seed: 1,
        fight_ms,
    })
}

/// Exact paired marginal plan from `BuildResultView.tsx`: the full build versus the same build
/// without each chosen mod (`slot-i`), without the active modeled arcane (`arcane`) and without
/// the Progenitor element bonus (`eb`, adversary weapons only).
pub fn marginal_plan(
    cat: &WebCatalog,
    outcome: &BuildOutcome,
) -> (f64, Value, Vec<MarginalVariant>) {
    let res = &outcome.result;
    let snap = &outcome.effective;
    let horizon = horizon_for_rate_with(res.built.ev.rate, 30.0, 300.0);
    let eval_env = json!({"T": horizon, "shieldMech": res.shield_mech});
    let opts_json = res.opts.to_json();
    let goal = if snap.goal.is_empty() {
        "dps".to_owned()
    } else {
        snap.goal.clone()
    };
    let mut variants: Vec<MarginalVariant> = Vec::new();
    for i in 0..res.chosen.len() {
        let without: Vec<Value> = res
            .chosen
            .iter()
            .enumerate()
            .filter(|(idx, _)| *idx != i)
            .map(|(_, m)| m.clone())
            .collect();
        let wb = model::evaluate_build(
            &res.base, &without, &res.enemy, &eval_env, &goal, &opts_json,
        );
        variants.push(MarginalVariant {
            key: format!("slot-{i}"),
            cfg: wb.cfg,
        });
    }
    if let Some(arc) = model::current_arcane(cat, &res.w, &snap.arc, &snap.arc_state) {
        let arc_name = arc
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(snap.arc.as_str());
        let modeled = arc.get("modeled") != Some(&Value::Bool(false));
        let opts_arc_name = res
            .opts
            .arcane
            .as_ref()
            .and_then(|a| a.get("name"))
            .and_then(Value::as_str);
        if modeled && !snap.arc.is_empty() && opts_arc_name == Some(arc_name) {
            let no_arc_opts = res.opts.without_arcane();
            let wb = model::evaluate_build(
                &res.base,
                &res.chosen,
                &res.enemy,
                &eval_env,
                &goal,
                &no_arc_opts,
            );
            variants.push(MarginalVariant {
                key: "arcane".to_owned(),
                cfg: wb.cfg,
            });
        }
    }
    if (!snap.elem_bonus.is_empty() || snap.auto_elem) && model::is_adversary_weapon(&res.w.name) {
        let mut tmp = snap.clone();
        tmp.elem_bonus.clear();
        tmp.auto_elem = false;
        let no_eb = model::context(cat, &res.w, tmp.idx, &tmp);
        let wb = model::evaluate_build(
            &no_eb.base,
            &res.chosen,
            &res.enemy,
            &eval_env,
            &goal,
            &opts_json,
        );
        variants.push(MarginalVariant {
            key: "eb".to_owned(),
            cfg: wb.cfg,
        });
    }
    (horizon, eval_env, variants)
}

#[derive(Debug)]
pub enum WorkerMsg {
    Build(Result<BuildOutcome, String>),
    Exhaustive(Result<BuildOutcome, String>),
    ExhaustiveProgress(ExhaustiveProgress),
    /// Live best build/phase snapshot for Build (normal, exhaustive and Auto).
    BuildLive(BuildLive),
    Riven(Result<CompareResult, String>),
    /// Live A/B build snapshots for the Riven comparator.
    RivenLive(CompareLive),
    /// Marginal study progress/final estimates for the result identified by `token`.
    Marginal {
        token: u64,
        data: BTreeMap<String, MarginalEstimate>,
        horizon: f64,
        running: bool,
    },
    /// Re-run of the Fight sim panel with a new seed, same result token.
    Fight {
        token: u64,
        seed: u32,
        result: FightSimResult,
        ms: f64,
    },
    /// Progress of the weapon-specific Riven stat ranking.
    RankingProgress(RankingProgress),
    /// Live base/top-5 snapshot of the Riven stat ranking.
    RankingLive(RankingLive),
    /// Final Riven stat ranking result (`Ok(None)` when cancelled).
    Ranking(Result<Option<RivenRankingReport>, String>),
}

pub struct BuildPageState {
    pub form: BuildForm,
    pub result: Option<BuildOutcome>,
    pub loading: bool,
    pub loading_label: String,
    pub started: Option<Instant>,
    pub rx: Option<Receiver<WorkerMsg>>,
    pub error: Option<String>,
    pub fast: bool,
    pub exhaustive: bool,
    pub exhaustive_budget: usize,
    pub exhaustive_progress: Option<ExhaustiveProgress>,
    /// Live best build/phase snapshot while loading (or kept as partial after error).
    pub live: Option<BuildLive>,
    /// True when `live` is the last snapshot kept after a cancellation/error.
    pub partial: bool,
    /// True when the form changed after the last simulated result (web `pending`).
    pub pending: bool,
    /// Incremented for every new build; marginal/fight workers only apply to the same token.
    pub result_token: u64,
    pub marginal: BTreeMap<String, MarginalEstimate>,
    pub marginal_horizon: f64,
    pub marginal_running: bool,
    pub marginal_progress: Option<MarginalProgress>,
    pub marginal_rx: Option<Receiver<WorkerMsg>>,
    pub marginal_cancel: Option<Arc<AtomicBool>>,
    pub fight_running: bool,
    pub fight_rx: Option<Receiver<WorkerMsg>>,
}

impl BuildPageState {
    pub fn new(cat: Option<&WebCatalog>) -> Self {
        let mut form = BuildForm::default();
        if let Some(cat) = cat {
            form.ensure_weapon(cat);
        }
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
            exhaustive_progress: None,
            live: None,
            partial: false,
            pending: false,
            result_token: 0,
            marginal: BTreeMap::new(),
            marginal_horizon: 60.0,
            marginal_running: false,
            marginal_progress: None,
            marginal_rx: None,
            marginal_cancel: None,
            fight_running: false,
            fight_rx: None,
        }
    }
}

pub struct RivenPageState {
    pub form: RivenForm,
    pub result: Option<CompareResult>,
    pub loading: bool,
    pub started: Option<Instant>,
    pub rx: Option<Receiver<WorkerMsg>>,
    pub error: Option<String>,
    /// Live A/B optimization snapshots while comparing (or kept as partial after error).
    pub live: Option<CompareLive>,
    pub partial: bool,
}

impl RivenPageState {
    pub fn new(cat: Option<&WebCatalog>) -> Self {
        let mut form = RivenForm::default();
        if let Some(cat) = cat {
            form.ensure_weapon(cat);
        }
        Self {
            form,
            result: None,
            loading: false,
            started: None,
            rx: None,
            error: None,
            live: None,
            partial: false,
        }
    }
}

/// Config of the weapon-specific Riven stat ranking page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RankingForm {
    pub mode: RankingMode,
    /// Optimisation objective key: `"dps"` (TTK), `"shot"` (full-stack shot) or `"shot_cold"`.
    pub goal: String,
    pub weapon_slot: Slot,
    pub weapon_name: String,
    pub attack_index: usize,
    pub enemy: FormEnemyConfig,
    pub weak: f64,
    pub cond: bool,
    pub reload: bool,
}

fn default_ranking_enemy() -> FormEnemyConfig {
    // `name` stays empty until `ensure_weapon(cat)` resolves the default "Lancer" preset
    // (keeps the catalogue-independent `Default` impl and lets old saved forms upgrade).
    FormEnemyConfig {
        preset: None,
        name: String::new(),
        faction: "Grineer".to_owned(),
        health: 100.0,
        shield: 0.0,
        armor: 100.0,
        armor_cap: 0.0,
        base_level: 1.0,
        weak_mult: 3.0,
        level: 60.0,
        eximus: false,
        steel_path: false,
        shield_gate: false,
    }
}

impl Default for RankingForm {
    fn default() -> Self {
        Self {
            mode: RankingMode::WithBuild,
            goal: model::GOAL_DPS.to_owned(),
            weapon_slot: Slot::Primary,
            weapon_name: "Strun Wraith".to_owned(),
            attack_index: 0,
            enemy: default_ranking_enemy(),
            weak: 0.0,
            cond: true,
            reload: true,
        }
    }
}

impl RankingForm {
    pub fn ensure_weapon(&mut self, cat: &WebCatalog) {
        let slot = self.weapon_slot.label();
        if cat.weapon(slot, &self.weapon_name).is_none() {
            if let Some(first) = cat.weapon_names(slot).into_iter().next() {
                self.weapon_name = first;
                self.attack_index = 0;
            }
        }
        if let Some(w) = cat.weapon(slot, &self.weapon_name) {
            if self.attack_index >= w.entries.len() {
                self.attack_index = w.main_idx;
            }
        }
        let presets = enemy_presets(cat);
        if self.enemy.name.is_empty() {
            let idx = presets.iter().position(|(n, _)| n == "Lancer").unwrap_or(0);
            if let Some((_, data)) = presets.get(idx) {
                self.enemy = enemy_from_preset(
                    data,
                    idx,
                    self.enemy.level,
                    self.enemy.eximus,
                    self.enemy.steel_path,
                    self.enemy.shield_gate,
                );
            } else {
                self.enemy.name = "Custom enemy".to_owned();
            }
        }
        if let Some(i) = self.enemy.preset {
            if i >= presets.len() {
                self.enemy.preset = None;
            }
        }
        if !model::faction_supports_shield(cat, &self.enemy.faction) {
            self.enemy.shield = 0.0;
        }
        if !model::faction_supports_armor(cat, &self.enemy.faction) {
            self.enemy.armor = 0.0;
            self.enemy.armor_cap = 0.0;
        }
    }

    pub fn web_enemy_config(&self) -> WebEnemyConfig {
        WebEnemyConfig {
            faction: self.enemy.faction.clone(),
            health: self.enemy.health,
            shield: self.enemy.shield,
            armor: self.enemy.armor,
            cap: self.enemy.armor_cap,
            base: self.enemy.base_level,
        }
    }

    pub fn to_ranking_state(&self, cat: &WebCatalog) -> Result<(WebWeapon, BuildState), String> {
        let weapon = cat
            .weapon(self.weapon_slot.label(), &self.weapon_name)
            .ok_or_else(|| "Selecciona un arma válida.".to_owned())?;
        let idx = self
            .attack_index
            .min(weapon.entries.len().saturating_sub(1));
        let cfg = model::normalize_enemy_config(cat, &self.web_enemy_config());
        let mut state = BuildState::default();
        state.w = Some(weapon.clone());
        state.idx = idx;
        state.goal = normalize_goal(&self.goal);
        state.t = 60.0;
        state.reload = self.reload;
        state.cond = self.cond;
        state.weak = self.weak;
        state.level = self.enemy.level;
        state.eximus = self.enemy.eximus;
        state.sp = self.enemy.steel_path;
        state.shield_mech = self.enemy.shield_gate;
        state.custom = cfg;
        Ok((weapon, state))
    }

    pub fn preview_enemy(&self, cat: &WebCatalog) -> Value {
        match self.to_ranking_state(cat) {
            Ok((_, st)) => model::current_enemy(cat, &st),
            Err(_) => Value::Null,
        }
    }
}

pub struct RankingPageState {
    pub form: RankingForm,
    pub report: Option<RivenRankingReport>,
    pub loading: bool,
    pub progress: Option<RankingProgress>,
    pub started: Option<Instant>,
    pub rx: Option<Receiver<WorkerMsg>>,
    pub error: Option<String>,
    pub cancel: Option<Arc<AtomicBool>>,
    /// Live base build / provisional top 5 (or kept as partial after cancel/error).
    pub live: Option<RankingLive>,
    pub partial: bool,
}

impl RankingPageState {
    pub fn new(cat: Option<&WebCatalog>) -> Self {
        let mut form = RankingForm::default();
        if let Some(cat) = cat {
            form.ensure_weapon(cat);
        }
        Self {
            form,
            report: None,
            loading: false,
            progress: None,
            started: None,
            rx: None,
            error: None,
            cancel: None,
            live: None,
            partial: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use warframe_core::web_engine::catalog;

    #[test]
    fn budget_tiers_follow_web_thresholds() {
        assert_eq!(budget_from_number(30_000), Budget::Fast);
        assert_eq!(budget_from_number(300_000), Budget::Fast);
        assert_eq!(budget_from_number(300_001), Budget::Deep);
        assert_eq!(budget_from_number(3_000_000), Budget::Deep);
        assert_eq!(budget_from_number(3_000_001), Budget::Max);
        assert_eq!(budget_from_number(30_000_000), Budget::Max);
        assert_eq!(budget_from_number(30_000_001), Budget::All);
    }

    #[test]
    fn build_form_maps_to_exact_build_state() {
        let cat = catalog().expect("catalog");
        let mut f = BuildForm::default();
        f.ensure_weapon(cat);
        let (w, st) = f.to_web_state(cat, true, 3_000_001).unwrap();
        assert_eq!(w.name, "Strun Wraith");
        assert_eq!(st.idx, 0);
        assert_eq!(st.inc, [-1, -1, -1]);
        assert!(!st.rv.on);
        assert!(st.exh);
        assert_eq!(st.budget, Budget::Max);
        assert!(st.cond);
        assert_eq!(st.custom.faction, "Grineer");
        assert_eq!(st.custom.health, 300.0);
        assert_eq!(st.custom.armor, 500.0);
        assert_eq!(st.level, 60.0);
        assert!(!st.sp);
        assert!(!st.shield_mech);
        assert_eq!(st.arc_state.kinship_buffs, 3);
        assert!(st.arc_state.overcharge);

        f.use_riven = true;
        f.progenitor = "Heat".into();
        f.incarnon = [0, 1, 2];
        f.forced_names = vec!["Galvanized Hell".into(), String::new()];
        f.weak = 50.0;
        f.cond = false;
        f.arc_state = ArcaneState {
            overcharge: false,
            kinship_buffs: 0,
            primary_overcharge_active: false,
            ..ArcaneState::default()
        };
        f.reload = false;
        f.t = 120.0;
        f.auto_arc = true;
        f.auto_elem = true;
        f.disabled_mods.insert("Galvanized Hell".into());
        f.enemy.shield_gate = true;
        f.enemy.level = 120.0;
        let (_, st) = f.to_web_state(cat, false, 10_000).unwrap();
        assert!(st.rv.on);
        assert_eq!(st.rv.stat("dmg"), "200");
        assert_eq!(st.rv.stat("cc"), "100");
        assert_eq!(st.elem_bonus, "Heat");
        assert_eq!(st.inc, [0, 1, 2]);
        assert_eq!(st.forced_mods, vec!["Galvanized Hell".to_owned()]);
        assert_eq!(st.weak, 50.0);
        assert!(!st.cond);
        assert!(st.shield_mech);
        assert_eq!(st.level, 120.0);
        assert_eq!(st.budget, Budget::Fast);
        assert!(!st.exh);
        assert_eq!(st.t, 120.0);
        assert!(!st.reload);
        assert!(st.auto_arc);
        assert!(st.auto_elem);
        assert_eq!(st.seed, 1);
        assert!(!st.arc_state.overcharge);
        assert_eq!(st.arc_state.kinship_buffs, 0);
        assert!(!st.arc_state.primary_overcharge_active);
        assert!(st.arc_state.accuracy);
        assert_eq!(st.disabled_mods.len(), 1);
        assert!(st.disabled_mods.contains("Galvanized Hell"));
    }

    #[test]
    fn legacy_forms_without_arc_state_load_with_defaults() {
        let old_build = r#"{
            "weapon_slot": "Secondary",
            "weapon_name": "Lex Prime",
            "arcane_name": "Secondary Enervate",
            "arcane_active": false,
            "cond": true,
            "weak": 0.0
        }"#;
        let form: BuildForm = serde_json::from_str(old_build).unwrap();
        assert_eq!(form.weapon_name, "Lex Prime");
        assert_eq!(form.arcane_name, "Secondary Enervate");
        assert_eq!(form.arc_state, ArcaneState::default());
        assert!(form.reload);
        assert_eq!(form.t, 60.0);
        assert!(!form.auto_arc);
        assert!(!form.auto_elem);
        assert!(form.disabled_mods.is_empty());

        let old_riven = r#"{
            "weapon_slot": "Secondary",
            "weapon_name": "Lex Prime",
            "arcane_name": "Secondary Enervate",
            "arcane_active": false
        }"#;
        let rf: RivenForm = serde_json::from_str(old_riven).unwrap();
        assert_eq!(rf.arc_state, ArcaneState::default());
        assert!(rf.reload);
        assert_eq!(rf.t, 60.0);

        let old_ranking = r#"{"weapon_slot":"Secondary","weapon_name":"Lex Prime","level":100}"#;
        let mut rk: RankingForm = serde_json::from_str(old_ranking).unwrap();
        assert_eq!(rk.weapon_name, "Lex Prime");
        assert_eq!(rk.mode, RankingMode::WithBuild);
        assert!(rk.cond && rk.reload);
        // Old persisted forms did not store the enemy config: the default "Lancer" preset is
        // resolved on the next `ensure_weapon` without failing.
        assert_eq!(rk.enemy.level, 60.0);
        let cat = catalog().expect("catalog");
        rk.ensure_weapon(cat);
        assert_eq!(rk.enemy.name, "Lancer");
        assert_eq!(rk.enemy.faction, "Grineer");
        assert!(rk.enemy.preset.is_some());
    }

    #[test]
    fn forms_map_goal_selection() {
        let cat = catalog().expect("catalog");
        let mut bf = BuildForm::default();
        bf.ensure_weapon(cat);
        assert_eq!(bf.goal, model::GOAL_DPS);
        let (_, st) = bf.to_web_state(cat, false, 300_000).unwrap();
        assert_eq!(st.goal, model::GOAL_DPS);
        bf.goal = model::GOAL_SHOT.into();
        let (_, st) = bf.to_web_state(cat, false, 300_000).unwrap();
        assert_eq!(st.goal, model::GOAL_SHOT);
        bf.goal = model::GOAL_SHOT_COLD.into();
        let (_, st) = bf.to_web_state(cat, false, 300_000).unwrap();
        assert_eq!(st.goal, model::GOAL_SHOT_COLD);
        bf.goal = "basura".into();
        let (_, st) = bf.to_web_state(cat, false, 300_000).unwrap();
        assert_eq!(st.goal, model::GOAL_DPS);

        let mut rf = RankingForm::default();
        rf.ensure_weapon(cat);
        assert_eq!(rf.goal, model::GOAL_DPS);
        rf.goal = model::GOAL_SHOT_COLD.into();
        let (_, st) = rf.to_ranking_state(cat).unwrap();
        assert_eq!(st.goal, model::GOAL_SHOT_COLD);
        rf.goal = model::GOAL_SHOT.into();
        let (_, st) = rf.to_ranking_state(cat).unwrap();
        assert_eq!(st.goal, model::GOAL_SHOT);
        rf.goal = model::GOAL_PELLET.into();
        let (_, st) = rf.to_ranking_state(cat).unwrap();
        assert_eq!(st.goal, model::GOAL_PELLET);
        bf.goal = model::GOAL_PELLET.into();
        let (_, st) = bf.to_web_state(cat, false, 300_000).unwrap();
        assert_eq!(st.goal, model::GOAL_PELLET);
        bf.goal = model::GOAL_PELLET_COLD.into();
        let (_, st) = bf.to_web_state(cat, false, 300_000).unwrap();
        assert_eq!(st.goal, model::GOAL_PELLET_COLD);
        bf.goal = model::GOAL_TTK_DIRECT.into();
        let (_, st) = bf.to_web_state(cat, false, 300_000).unwrap();
        assert_eq!(st.goal, model::GOAL_TTK_DIRECT);
        assert_eq!(
            goal_label(model::GOAL_PELLET_COLD),
            "Daño por perdigón en frío"
        );
        assert_eq!(
            goal_label(model::GOAL_TTK_DIRECT),
            "Fastest kill · solo directo (sin DoT)"
        );
        assert_eq!(
            goal_label(model::GOAL_PELLET),
            "Daño por perdigón · stacks completos"
        );
        assert_eq!(
            goal_label(model::GOAL_SHOT),
            "Daño por disparo · stacks completos"
        );
        assert_eq!(goal_label(model::GOAL_SHOT_COLD), "Primer disparo en frío");
        assert_eq!(goal_label(model::GOAL_DPS), "Fastest kill (TTK)");
    }

    #[test]
    fn ranking_form_maps_weapon_enemy_and_scenario() {
        let cat = catalog().expect("catalog");
        let mut f = RankingForm::default();
        assert_eq!(f.mode, RankingMode::WithBuild);
        f.mode = RankingMode::RivenOnly;
        assert_eq!(f.mode.label(), "Solo Riven (sin otros mods)");
        f.ensure_weapon(cat);
        assert_eq!(f.enemy.name, "Lancer");
        assert!(f.enemy.preset.is_some());
        let (w, st) = f.to_ranking_state(cat).unwrap();
        assert_eq!(w.name, "Strun Wraith");
        assert_eq!(w.slot, "Primary");
        assert_eq!(st.idx, w.main_idx);
        assert_eq!(st.t, 60.0);
        assert_eq!(st.custom.faction, "Grineer");
        assert_eq!(st.custom.health, 100.0);
        assert_eq!(st.custom.armor, 100.0);
        assert_eq!(st.level, 60.0);
        assert!(st.reload && st.cond);
        assert!(!st.rv.on);
        assert!(st.arc.is_empty());

        // Custom enemy: any base stat can be edited like on the Build page.
        f.enemy.preset = None;
        f.enemy.name = "Custom enemy".into();
        f.enemy.faction = "Corpus".into();
        f.enemy.health = 300.0;
        f.enemy.shield = 150.0;
        f.enemy.armor = 500.0;
        f.enemy.armor_cap = 2000.0;
        f.enemy.base_level = 10.0;
        f.enemy.level = 120.0;
        f.enemy.eximus = true;
        f.enemy.steel_path = true;
        f.enemy.shield_gate = true;
        f.weak = 50.0;
        f.cond = false;
        f.reload = false;
        let (_, st) = f.to_ranking_state(cat).unwrap();
        assert_eq!(st.custom.faction, "Corpus");
        assert_eq!(st.custom.health, 300.0);
        assert_eq!(st.custom.shield, 150.0);
        assert_eq!(st.custom.armor, 500.0);
        assert_eq!(st.custom.cap, 2000.0);
        assert_eq!(st.custom.base, 10.0);
        assert_eq!(st.level, 120.0);
        assert!(st.eximus && st.sp && st.shield_mech);
        assert_eq!(st.weak, 50.0);
        assert!(!st.cond && !st.reload);

        // Invalid weapon/attack are repaired by ensure_weapon; factions without armor drop it.
        f.weapon_slot = Slot::Melee;
        f.weapon_name = "No existe".into();
        f.attack_index = 99;
        f.enemy.faction = "Sentient".into();
        f.ensure_weapon(cat);
        let (w, st) = f.to_ranking_state(cat).unwrap();
        assert_eq!(w.slot, "Melee");
        assert_eq!(f.enemy.name, "Custom enemy");
        assert_eq!(st.idx, 0);
        assert!(st.idx < w.entries.len());
        if !model::faction_supports_armor(cat, "Sentient") {
            assert_eq!(st.custom.armor, 0.0);
        }
        assert!(!f.preview_enemy(cat).is_null());
    }

    #[test]
    fn auto_candidate_helpers_filter_unmodeled_and_bad_seeds() {
        let cat = catalog().expect("catalog");
        let lex = cat.weapon("Secondary", "Lex Prime").unwrap();
        let cands = auto_arc_candidate_names(cat, &lex);
        assert_eq!(cands.first().map(String::as_str), Some(""));
        assert!(cands.iter().any(|n| n == "Secondary Enervate"));
        assert!(!cands.iter().any(|n| n == "Secondary Outburst"));
        assert!(!cands.iter().any(|n| n == "Secondary Surge"));

        let strun = cat.weapon("Primary", "Strun Wraith").unwrap();
        let cands = auto_arc_candidate_names(cat, &strun);
        assert!(cands.iter().any(|n| n == "Shotgun Vendetta"));
        assert!(cands.iter().any(|n| n == "Primary Frostbite"));
        assert!(!cands.iter().any(|n| n == "Primary Darkshot"));
        assert_eq!(AUTO_ELEM_CANDIDATES.len(), 7);
        assert_eq!(AUTO_ELEM_CANDIDATES[0], "Impact");
        assert_eq!(AUTO_ELEM_CANDIDATES[6], "Radiation");

        assert_eq!(next_fight_seed(1), 7932);
        assert_eq!(
            next_fight_seed(7932),
            (7932u64 * 7919 + 13) as u32 % 1_000_003
        );
    }

    #[test]
    fn riven_form_maps_base_and_both_rivens() {
        let cat = catalog().expect("catalog");
        let mut rf = RivenForm::default();
        rf.ensure_weapon(cat);
        rf.a.element = "(ninguno)".into();
        rf.a.faction = "Grineer".into();
        rf.a.faction_pct = 40.0;
        rf.a.status_duration = 90.0;
        rf.a.status_damage = 80.0;
        rf.a.weak_point_damage = 200.0;
        rf.a.weak_point_crit = 250.0;
        rf.a.ammo_max = 100.0;
        rf.b.element = "Heat".into();
        rf.b.elem_pct = 90.0;
        rf.b.ammo_efficiency = 50.0;
        rf.b.reload_holstered = 90.0;
        rf.arcane_name = "Secondary Enervate".into();
        rf.arc_state = ArcaneState {
            accuracy: false,
            ..ArcaneState::default()
        };
        rf.reload = false;
        rf.t = 120.0;
        rf.cond = false;
        let (w, base, a, b) = rf.to_web_compare(cat).unwrap();
        assert_eq!(w.name, "Strun Wraith");
        assert!(!base.rv.on);
        assert!(base.forced_mods.is_empty());
        assert!(!base.auto_arc && !base.auto_elem);
        assert_eq!(base.exh, false);
        assert_eq!(base.budget, Budget::Fast);
        assert_eq!(base.t, 120.0);
        assert!(!base.reload);
        assert!(!base.cond);
        assert_eq!(base.arc, "Secondary Enervate");
        assert!(!base.arc_state.accuracy);
        assert!(riven_has_stats(&a));
        assert!(riven_has_stats(&b));
        assert_eq!(a.el, "");
        assert_eq!(a.fac, "Grineer");
        assert_eq!(a.stat("facv"), "40");
        assert_eq!(a.stat("dur"), "90");
        assert_eq!(a.stat("dmg"), "200");
        assert_eq!(a.stat("status_damage"), "80");
        assert_eq!(a.stat("weak_point_damage"), "200");
        assert_eq!(a.stat("weak_point_crit"), "250");
        assert_eq!(a.stat("ammo_max"), "100");
        assert_eq!(b.el, "Heat");
        assert_eq!(b.stat("elv"), "90");
        assert_eq!(b.stat("ammo_efficiency"), "50");
        assert_eq!(b.stat("reload_holstered"), "90");
        assert!(b.on && a.on);

        rf.a = RivenStats::default();
        rf.a.element = "Heat".into();
        let (_, _, a, _) = rf.to_web_compare(cat).unwrap();
        assert!(!riven_has_stats(&a));
    }

    #[test]
    fn riven_stats_extended_mapping_and_validation() {
        let cat = catalog().expect("catalog");
        for def in RIVEN_STATS.iter() {
            let mut r = RivenStats::default();
            r.set_stat(def.key, 123.5);
            assert_eq!(r.stat(def.key), 123.5, "round-trip {}", def.key);
            let rv = riven_state_from_stats(&r);
            assert_eq!(rv.stat(def.key), "123.5", "state map {}", def.key);
        }
        let mut rf = RivenForm::default();
        rf.ensure_weapon(cat);
        // Valid default Shotgun Rivens parse.
        let (_, _, a, b) = rf.to_web_compare(cat).unwrap();
        assert_eq!(a.stat("dmg"), "200");
        assert_eq!(b.stat("ms"), "120");

        // Out-of-range values are warnings, not blocking errors: the value is applied as typed.
        rf.b.dmg = 999.0;
        let (_, _, _, b_state) = rf.to_web_compare(cat).unwrap();
        assert_eq!(b_state.stat("dmg"), "999");
        let issues = validate_riven_stats(RivenClass::Shotgun, &rf.b);
        assert!(
            issues
                .iter()
                .any(|i| i.field == "dmg" && !i.blocking && i.message.contains("fuera de rango"))
        );
        rf.b.dmg = 210.0;

        // Blocking errors remain: element percentage needs a selected element.
        rf.a.elem_pct = 90.0;
        let err = rf.to_web_compare(cat).unwrap_err();
        assert!(err.contains("Elemento: elige"));
        rf.a.element = "Viral".into();
        assert!(rf.to_web_compare(cat).is_ok());
        rf.a.elem_pct = 300.0;
        assert!(rf.to_web_compare(cat).is_ok()); // out of range: warning only
        assert!(
            validate_riven_stats(RivenClass::Shotgun, &rf.a)
                .iter()
                .any(|i| i.field == "elv" && !i.blocking)
        );
        rf.a.elem_pct = 90.0;

        // Faction percent uses +36..+74 / -45..-24 (the wiki's x1.36..x1.74 / x0.55..x0.76).
        rf.a.faction = "Orokin".into();
        rf.a.faction_pct = 30.0;
        assert!(rf.to_web_compare(cat).is_ok()); // out of range: warning only
        rf.a.faction_pct = -30.0;
        assert!(rf.to_web_compare(cat).is_ok());
        rf.a.faction_pct = 50.0;
        assert!(rf.to_web_compare(cat).is_ok());

        // Recoil: beneficial trait is negative, negative trait is positive.
        rf.a.recoil = -100.0;
        assert!(rf.to_web_compare(cat).is_ok());
        rf.a.recoil = 60.0;
        assert!(rf.to_web_compare(cat).is_ok());
        rf.a.recoil = -60.0;
        assert!(rf.to_web_compare(cat).is_ok()); // out of range: warning only
        rf.a.recoil = 0.0;

        // Build form applies out-of-range values (warning) instead of rejecting them.
        let mut f = BuildForm::default();
        f.ensure_weapon(cat);
        f.use_riven = true;
        f.riven.dmg = 999.0;
        let (_, st) = f.to_web_state(cat, false, 30_000).unwrap();
        assert_eq!(st.rv.stat("dmg"), "999");
        f.riven.dmg = 200.0;
        f.riven.fr = -31.3; // Strun Wraith is a Shotgun; value outside the wiki range
        let (_, st) = f.to_web_state(cat, false, 30_000).unwrap();
        assert_eq!(st.rv.stat("fr"), "-31.3");
        f.riven.fr = 0.0;
        f.riven.status_damage = 100.0;
        let (_, st) = f.to_web_state(cat, false, 30_000).unwrap();
        assert!(st.rv.on);
        assert_eq!(st.rv.stat("status_damage"), "100");

        // Switching Riven class clears stats that cannot exist on the new class.
        f.weapon_slot = Slot::Melee;
        f.weapon_name = "Skana Prime".into();
        f.ensure_weapon(cat);
        assert_eq!(f.riven.ms, 0.0);
        assert_eq!(f.riven.dmg, 200.0);
        assert_eq!(f.riven.status_damage, 100.0);
        let class = RivenClass::Melee;
        let issues = validate_riven_stats(
            class,
            &RivenStats {
                ms: 50.0,
                ..Default::default()
            },
        );
        assert!(
            issues
                .iter()
                .any(|i| i.message.contains("Multishot") && i.message.contains("no disponible"))
        );
    }

    #[test]
    fn exact_build_pipeline_runs_from_form() {
        let cat = catalog().expect("catalog");
        let mut f = BuildForm::default();
        f.weapon_slot = Slot::Melee;
        f.weapon_name = "Skana".into();
        f.attack_index = 0;
        f.ensure_weapon(cat);
        f.forced_names = vec!["Pressure Point".into()];
        let (w, st) = f.to_web_state(cat, false, 30_000).unwrap();
        let bctx = model::context(cat, &w, st.idx, &st);
        let chosen = model::optimize_default(&bctx, &bctx.lib);
        let result = model::finish(cat, &bctx, &chosen, None);
        let analysis = model::analyze(&result, None, Some(4), Some(1));
        assert_eq!(result.chosen.len(), 8);
        assert!(
            result
                .chosen
                .iter()
                .any(|m| m.get("name").and_then(Value::as_str) == Some("Pressure Point"))
        );
        assert!(result.built.ev.rate > 0.0);
        assert!(analysis.analytic.dps > 0.0);
        assert_eq!(analysis.monte_carlo.runs, 4);
    }

    #[test]
    fn build_job_streams_live_best_and_final_snapshot() {
        let cat = catalog().expect("catalog");
        let mut f = BuildForm::default();
        f.ensure_weapon(cat);
        let mut progress = 0usize;
        let mut live: Vec<BuildLive> = Vec::new();
        let outcome = run_build_job(
            cat,
            &f,
            false,
            30_000,
            true,
            |_p| progress += 1,
            |l| live.push(l),
        )
        .expect("build job");
        assert_eq!(progress, 0);
        assert!(!live.is_empty(), "normal Build must stream live snapshots");
        assert!(live.iter().any(|l| l.provisional));
        let last = live.last().unwrap();
        assert_eq!(last.phase, "Análisis y simulación");
        assert!(!last.provisional);
        let chosen: Vec<String> = outcome
            .result
            .chosen
            .iter()
            .filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_string))
            .collect();
        assert_eq!(last.mods, chosen);
        assert_eq!(last.score, outcome.result.built.score);
        assert_eq!(
            format_live_metric("dps", 0.5),
            "TTK 2.00 s · 0.500 muertes/s"
        );
        assert_eq!(
            format_live_metric("shot", 123.46),
            "Daño por disparo: 123.5"
        );
        assert_eq!(
            format_live_metric("pellet", 90.0),
            "Daño por perdigón: 90.0"
        );
    }
}
