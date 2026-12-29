//! Exact port of `warframe-autobuild/src/lib/build/model.ts` (optimizer, build context,
//! Incarnon/Riven/arcane helpers, exhaustive search and build result assembly).
//!
//! The module is designed for the native UI to call directly with a [`WebCatalog`]:
//!
//! ```
//! use warframe_core::web_engine::model::{self, BuildState};
//! use warframe_core::web_engine::WebCatalog;
//!
//! let cat = WebCatalog::load_embedded().unwrap();
//! let w = cat.weapon("Melee", "Skana").unwrap();
//! let mut state = BuildState::default();
//! state.forced_mods = vec!["Pressure Point".into()];
//! let ctx = model::context(&cat, &w, 0, &state);
//! let mut env = serde_json::json!({});
//! let chosen = model::optimize(&ctx, &ctx.lib, &mut env, false);
//! let result = model::finish(&cat, &ctx, &chosen, None);
//! let analysis = model::analyze(&result, None, None, None);
//! ```
//!
//! Data is stored as `serde_json::Value` mod/entry rows (matching the raw web JSON) so configure,
//! orderings and the event engine consume the same representation as the webapp.
//!
//! # Native UI usage
//!
//! - Pick a weapon with [`WebCatalog::weapon`] (or [`WebCatalog::find_weapon`]) and an attack index.
//! - Fill a [`BuildState`] with `WebCatalog::for_weapon` or directly: `weak` (0/25/50/100),
//!   `cond`, `arc` + `arc_state` ([`ArcaneState`](crate::web_engine::model::ArcaneState)),
//!   `elem_bonus` (Progenitor element), `inc` (`[evo2, evo3, evo4]`, `-1` = not selected),
//!   `reload`, `shield_mech`, `forced_mods`, optional `rv` ([`RivenState`]), enemy `custom` +
//!   `level`/`eximus`/`sp`, `t`, and `goal`.
//! - Call [`context`] to obtain the eligible library, fixed mods, prepared base and options, then
//!   [`optimize`] (beam + polish + deterministic screen + Monte Carlo race, same parameters and
//!   seeds as the web) or [`run_exhaustive`] / [`run_exhaustive_with`] for exhaustive search.
//! - [`finish`] builds [`BuildResult`] (`built`, `stock`, `ev_none`, `ev_no_arc`, `contrib`,
//!   `steady`, chosen mods). [`analyze`] adds analytic/deterministic/Monte Carlo results and
//!   [`dynamic_buff_report`](crate::web_engine::buff_report::dynamic_buff_report) renders the
//!   observed `buff_stats` from the Monte Carlo run.
//! - For two-Riven comparison use [`compare_rivens`](crate::web_engine::compare::compare_rivens)
//!   and [`verdict_of`](crate::web_engine::compare::verdict_of).

use crate::web_engine::WebCatalog;
use crate::web_engine::combat::{DiscreteResult, FightSimResult, engage_discrete, fight_sim};
use crate::web_engine::enemy;
use crate::web_engine::fight::{
    EngageResult, ShotDamage, engage, engage_direct, shot_damage_cold, shot_damage_full,
    shot_damage_pellet, shot_damage_pellet_cold,
};
use crate::web_engine::precision::{
    McCandidate, McRaceOptions, horizon_for_rate, race_monte_carlo,
};
use crate::web_engine::sim::{
    self, Config, EvalResult, ModValue, PreparedBase, TYPES, better, configure, configure_refs,
    configure_score, evaluate, get_num, get_str, js_round, ordering_indices, prepare,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

pub const SLOT_COUNT: usize = 8;
pub const MAX_ELEMENTS: usize = 4;
pub const GOAL_DPS: &str = "dps";
/// Objective: direct damage of one trigger pull with full stacks (conditional mods, enemy
/// debuffs and arcane stacks at maximum; no DoTs, fire rate, reload or ammo).
pub const GOAL_SHOT: &str = "shot";
/// Objective: direct damage of the first trigger pull from a cold start (no stacks anywhere).
pub const GOAL_SHOT_COLD: &str = "shot_cold";
/// Objective: direct damage of a single pellet/projectile with full stacks (multishot and base
/// pellet count are not multiplied in; no DoTs, fire rate, reload or ammo).
pub const GOAL_PELLET: &str = "pellet";
/// Objective: direct damage of the first pellet/projectile from a cold start (no stacks).
pub const GOAL_PELLET_COLD: &str = "pellet_cold";
/// Objective: fastest kill counting only direct-hit damage (DoT ticks do not count).
pub const GOAL_TTK_DIRECT: &str = "ttk_direct";
pub const TIMES: [f64; 4] = [30.0, 60.0, 120.0, 300.0];

pub const ARC_KINSHIP_MAX_BUFFS: i64 = 99;
pub const ARC_KINSHIP_DEFAULT_BUFFS: i64 = 3;
pub const ARC_WARFRAME_ARMOR_MAX: f64 = 1500.0;
pub const ARC_OVERCHARGE_ENERGY_MAX: f64 = 1000.0;
pub const ARC_EXPOSURE_MAX_STACKS: f64 = 4.0;
pub const ARC_RETALIATION_SHIELDS_MAX: f64 = 2800.0;
pub const ARC_RETALIATION_OVERSHIELDS_MAX: f64 = 1600.0;

pub const RV_FIELDS: [(&str, &str); 14] = [
    ("dmg", "rvdmg"),
    ("cc", "rvcc"),
    ("cd", "rvcd"),
    ("sc", "rvsc"),
    ("ms", "rvms"),
    ("fr", "rvfr"),
    ("rl", "rvrl"),
    ("mag", "rvmag"),
    ("dur", "rvdur"),
    ("impact", "rvimp"),
    ("puncture", "rvpun"),
    ("slash", "rvsla"),
    ("elv", "rvelv"),
    ("facv", "rvfacv"),
];

const DUAL_SECONDARY: [&str; 38] = [
    "Afuris",
    "Afuris Prime",
    "Akarius",
    "Akarius Prime",
    "Akbolto",
    "Akbolto Prime",
    "Akjagara",
    "Akjagara Prime",
    "Aklato",
    "Aklex",
    "Aklex Prime",
    "Akmagnus",
    "Akmagnus Prime",
    "Aksomati",
    "Aksomati Prime",
    "Aksondol",
    "Akstiletto",
    "Akstiletto Prime",
    "Akvasto",
    "Akvasto Prime",
    "Akzani",
    "Dex Furis",
    "Dual Cestra",
    "Dual Coda Torxica",
    "Dual Toxocyst",
    "Kuva Twin Stubbas",
    "Prisma Twin Gremlins",
    "Secura Dual Cestra",
    "Telos Akbolto",
    "Tenet Diplos",
    "Twin Grakatas",
    "Twin Gremlins",
    "Twin Vipers",
    "Twin Vipers Wraith",
    "Akbronco",
    "Akbronco Prime",
    "Twin Kohmak",
    "Twin Rogga",
];

const SHIVER_MULTIPLICATIVE: [&str; 8] = [
    "Cyanex",
    "Catchmoon",
    "Epitaph",
    "Epitaph Prime",
    "Seer",
    "Kuva Seer",
    "Sepulcrum",
    "Tenet Spirex",
];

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

/// Optimisation objective for the build optimizer and the Riven ranking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalKind {
    /// Fastest kill: maximize `rate = 1 / TTK`.
    Ttk,
    /// Fastest kill counting only direct-hit damage (no DoT ticks).
    TtkDirect,
    /// Direct damage per trigger pull with full stacks.
    ShotFull,
    /// Direct damage of the first trigger pull from a cold start.
    ShotCold,
    /// Direct damage of one pellet/projectile with full stacks (ignores pellet count/multishot).
    PelletFull,
    /// Direct damage of the first pellet/projectile from a cold start.
    PelletCold,
}

/// Maps a goal key (`"dps"`, `"ttk_direct"`, `"shot"`, `"shot_cold"`, `"pellet"`,
/// `"pellet_cold"`) to its objective kind.
pub fn goal_kind(goal: &str) -> GoalKind {
    match goal {
        GOAL_TTK_DIRECT => GoalKind::TtkDirect,
        GOAL_SHOT => GoalKind::ShotFull,
        GOAL_SHOT_COLD => GoalKind::ShotCold,
        GOAL_PELLET => GoalKind::PelletFull,
        GOAL_PELLET_COLD => GoalKind::PelletCold,
        _ => GoalKind::Ttk,
    }
}

/// Web `GOALS`: fastest kill (TTK) plus the two single-shot damage objectives.
pub fn goals() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            GOAL_DPS,
            "Fastest kill (TTK)",
            "Menor tiempo de muerte del enemigo elegido contando todos los efectos de estado.",
        ),
        (
            GOAL_TTK_DIRECT,
            "Fastest kill · solo directo (sin DoT)",
            "Menor tiempo de muerte contando solo el daño directo de los impactos; los DoTs \
             (Slash, Heat, Toxin, Electricity, Gas, Blast) no cuentan para matar al objetivo.",
        ),
        (
            GOAL_SHOT,
            "Daño por disparo · stacks completos",
            "Daño directo esperado de un disparo con mods condicionales, arcanos de stacks y \
             estados del objetivo al máximo; sin DoTs, cadencia, recarga ni munición.",
        ),
        (
            GOAL_SHOT_COLD,
            "Primer disparo en frío",
            "Daño directo esperado del primer disparo desde cero: sin estados en el objetivo ni \
             bonos condicionales por muerte, puntería o acumulación; sin DoTs, cadencia, \
             recarga ni munición.",
        ),
        (
            GOAL_PELLET,
            "Daño por perdigón · stacks completos",
            "Daño directo esperado de un solo perdigón/proyectil (sin multiplicar por el número \
             de perdigones ni por multishot) con mods condicionales, arcanos de stacks y estados \
             del objetivo al máximo; sin DoTs, cadencia, recarga ni munición.",
        ),
        (
            GOAL_PELLET_COLD,
            "Daño por perdigón en frío",
            "Daño directo esperado del primer perdigón/proyectil desde cero: sin estados en el \
             objetivo ni bonos condicionales por muerte, puntería o acumulación; sin multiplicar \
             por perdigones ni multishot, y sin DoTs, cadencia, recarga ni munición.",
        ),
    ]
}

#[derive(Debug, Clone)]
pub struct LiveBuild {
    /// User-facing phase label of the optimization/search.
    pub phase: &'static str,
    /// Full build mod names (fixed + chosen) in evaluation order.
    pub mods: Vec<String>,
    /// Objective value: `rate` (kills/s) for TTK goals, effective direct damage for shot goals.
    pub score: f64,
    /// Objective key (`dps`, `ttk_direct`, `shot`, `shot_cold`, `pellet`, `pellet_cold`).
    pub goal: String,
    /// True while the build can still be replaced (coarse/partial leader).
    pub provisional: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Budget {
    Fast,
    Deep,
    Max,
    All,
}

impl Budget {
    pub fn key(self) -> &'static str {
        match self {
            Budget::Fast => "fast",
            Budget::Deep => "deep",
            Budget::Max => "max",
            Budget::All => "all",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "fast" => Some(Budget::Fast),
            "deep" => Some(Budget::Deep),
            "max" => Some(Budget::Max),
            "all" => Some(Budget::All),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Budget::Fast => "Fast",
            Budget::Deep => "Deep",
            Budget::Max => "Maximum",
            Budget::All => "Complete",
        }
    }
    pub fn combos(self) -> f64 {
        match self {
            Budget::Fast => 3e5,
            Budget::Deep => 3e6,
            Budget::Max => 3e7,
            Budget::All => f64::INFINITY,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RivenState {
    pub on: bool,
    pub el: String,
    pub fac: String,
    pub stats: BTreeMap<String, String>,
}

impl RivenState {
    pub fn empty_compare() -> Self {
        Self {
            on: true,
            el: String::new(),
            fac: String::new(),
            stats: BTreeMap::new(),
        }
    }
    pub fn stat(&self, key: &str) -> &str {
        self.stats.get(key).map(String::as_str).unwrap_or("")
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArcaneState {
    pub overcharge: bool,
    pub accuracy: bool,
    pub akimbo: bool,
    pub dauntless: bool,
    pub scourge: bool,
    pub kinship_buffs: i64,
    pub primary_overcharge_active: bool,
    pub primary_overcharge_energy: f64,
    pub warframe_armor: f64,
    pub vendetta_close: bool,
    pub fractal_reset_active: bool,
    pub melee_exposure_stacks: f64,
    pub retaliation_shields: f64,
    pub retaliation_overshields: f64,
}

impl Default for ArcaneState {
    fn default() -> Self {
        Self {
            overcharge: true,
            accuracy: true,
            akimbo: true,
            dauntless: true,
            scourge: true,
            kinship_buffs: ARC_KINSHIP_DEFAULT_BUFFS,
            primary_overcharge_active: true,
            primary_overcharge_energy: ARC_OVERCHARGE_ENERGY_MAX,
            warframe_armor: ARC_WARFRAME_ARMOR_MAX,
            vendetta_close: true,
            fractal_reset_active: true,
            melee_exposure_stacks: ARC_EXPOSURE_MAX_STACKS,
            retaliation_shields: ARC_RETALIATION_SHIELDS_MAX,
            retaliation_overshields: ARC_RETALIATION_OVERSHIELDS_MAX,
        }
    }
}

/// Mirrors `DEFAULT_ARC_STATE`.
pub fn default_arc_state() -> ArcaneState {
    ArcaneState::default()
}

/// Auto arcanes searches Secondary Kinship with the wiki's 3-buff example.
pub fn auto_arc_condition_state(arc_state: &ArcaneState) -> ArcaneState {
    let mut s = arc_state.clone();
    s.kinship_buffs = ARC_KINSHIP_DEFAULT_BUFFS;
    s
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnemyConfig {
    pub faction: String,
    pub health: f64,
    pub shield: f64,
    pub armor: f64,
    pub cap: f64,
    pub base: f64,
}

impl Default for EnemyConfig {
    fn default() -> Self {
        // Defaults from `parseBuildState` with no query params.
        Self {
            faction: "Grineer".to_string(),
            health: 300.0,
            shield: 0.0,
            armor: 500.0,
            cap: 0.0,
            base: 8.0,
        }
    }
}

/// Grouped weapon as in `catalog.ts`.
#[derive(Debug, Clone)]
pub struct WebWeapon {
    pub key: String,
    pub name: String,
    pub slot: String,
    pub entries: Vec<Value>,
    pub main_idx: usize,
    pub cls: String,
    pub incarnon: bool,
    pub wiki: String,
}

impl WebWeapon {
    pub fn main_entry(&self) -> &Value {
        &self.entries[self.main_idx]
    }
    pub fn entry(&self, idx: usize) -> &Value {
        self.entries.get(idx).unwrap_or(&self.entries[0])
    }
}

fn clean_class(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => {
            if s.is_empty() || s == "nil" {
                String::new()
            } else if s == "inf" {
                "∞".to_string()
            } else {
                s.clone()
            }
        }
        _ => String::new(),
    }
}

impl WebCatalog {
    /// Web `byKey.get(slot|name)` grouping: rows with the same Name, main = Normal Attack.
    pub fn weapon(&self, slot: &str, name: &str) -> Option<WebWeapon> {
        let entries = self.weapon_entries(slot, name)?;
        let main_idx = entries
            .iter()
            .position(|e| get_str(e, "AttackName") == Some("Normal Attack"))
            .unwrap_or(0);
        let main = &entries[main_idx];
        let cls = clean_class(main.get("Class"));
        let incarnon = if slot == "Melee" {
            MELEE_INCARNON.contains(&name)
        } else {
            entries.iter().any(|e| {
                get_str(e, "AttackName")
                    .map(|a| a.to_lowercase().contains("incarnon"))
                    .unwrap_or(false)
            })
        };
        let wiki = get_str(main, "Wiki")
            .map(str::to_string)
            .or_else(|| {
                entries
                    .iter()
                    .find_map(|e| get_str(e, "Wiki").map(str::to_string))
            })
            .unwrap_or_default();
        Some(WebWeapon {
            key: format!("{slot}|{name}"),
            name: name.to_string(),
            slot: slot.to_string(),
            entries,
            main_idx,
            cls,
            incarnon,
            wiki,
        })
    }

    /// Web `findFromParams`: use slot if it exists, otherwise search all slots.
    pub fn find_weapon(&self, name: &str, slot: Option<&str>) -> Option<WebWeapon> {
        if let Some(sl) = slot {
            if let Some(w) = self.weapon(sl, name) {
                return Some(w);
            }
        }
        for s in ["Primary", "Secondary", "Melee", "Robotic"] {
            if let Some(w) = self.weapon(s, name) {
                return Some(w);
            }
        }
        None
    }
}

/// Full web `BuildState` (without the optional selected weapon being part of `context`).
#[derive(Debug, Clone)]
pub struct BuildState {
    pub w: Option<WebWeapon>,
    pub idx: usize,
    pub goal: String,
    pub inc: [i64; 3],
    pub t: f64,
    pub reload: bool,
    pub auto_arc: bool,
    pub auto_elem: bool,
    pub elem_bonus: String,
    pub seed: u32,
    pub exilus: String,
    pub arc: String,
    pub arc_state: ArcaneState,
    pub weak: f64,
    pub cond: bool,
    pub exh: bool,
    pub budget: Budget,
    pub level: f64,
    pub eximus: bool,
    pub sp: bool,
    pub shield_mech: bool,
    pub custom: EnemyConfig,
    pub rv: RivenState,
    pub forced_mods: Vec<String>,
    /// Desktop-only: mods marked as not owned (web `disabled` set from localStorage).
    pub disabled_mods: BTreeSet<String>,
}

impl Default for BuildState {
    fn default() -> Self {
        Self {
            w: None,
            idx: 0,
            goal: GOAL_DPS.to_string(),
            inc: [-1, -1, -1],
            t: 60.0,
            reload: true,
            auto_arc: false,
            auto_elem: false,
            elem_bonus: String::new(),
            seed: 1,
            exilus: String::new(),
            arc: String::new(),
            arc_state: ArcaneState::default(),
            weak: 0.0,
            cond: true,
            exh: false,
            budget: Budget::Fast,
            level: 60.0,
            eximus: false,
            sp: false,
            shield_mech: false,
            custom: EnemyConfig::default(),
            rv: RivenState::default(),
            forced_mods: Vec::new(),
            disabled_mods: BTreeSet::new(),
        }
    }
}

impl BuildState {
    /// Convenience constructor with the weapon selected from a catalog.
    pub fn for_weapon(cat: &WebCatalog, slot: &str, name: &str, idx: usize) -> Option<Self> {
        let w = cat.weapon(slot, name)?;
        let mut s = Self::default();
        s.idx = idx.min(w.entries.len().saturating_sub(1));
        s.w = Some(w);
        Some(s)
    }

    /// Select a weapon and reset `idx` to its main attack.
    pub fn set_weapon(&mut self, w: WebWeapon) {
        let changed = self.w.as_ref().map(|x| x.name != w.name).unwrap_or(true);
        if changed {
            self.inc = [-1, -1, -1];
        }
        self.idx = w.main_idx;
        self.w = Some(w);
    }
}

#[derive(Debug, Clone)]
pub struct BuildOpts {
    pub reload: bool,
    pub weak_rate: f64,
    pub evo_rl: f64,
    pub arcane: Option<Value>,
    pub passive: Option<Value>,
    pub cond: bool,
}

impl BuildOpts {
    /// Serialises to the exact JSON `opts` object consumed by `sim::configure` / `fight::engage`.
    pub fn to_json(&self) -> Value {
        json!({
            "reload": self.reload,
            "weakRate": self.weak_rate,
            "evoRl": self.evo_rl,
            "arcane": self.arcane.clone().unwrap_or(Value::Null),
            "passive": self.passive.clone().unwrap_or(Value::Null),
            "cond": self.cond,
        })
    }
    pub fn without_arcane(&self) -> Value {
        let mut v = self.to_json();
        if let Some(o) = v.as_object_mut() {
            o.insert("arcane".to_string(), Value::Null);
        }
        v
    }
}

#[derive(Debug, Clone)]
pub struct BuildContext {
    pub w: WebWeapon,
    pub e: Value,
    pub m: Value,
    pub base: PreparedBase,
    pub fam: String,
    pub modelled: Vec<Value>,
    pub lib: Vec<Value>,
    pub fixed: Vec<Value>,
    pub opts: BuildOpts,
    pub enemy: Value,
    pub goal: String,
    pub t: f64,
    pub shield_mech: bool,
}

#[derive(Debug, Clone)]
pub struct BestBuild {
    pub cfg: Config,
    /// Analytic engage result (`fight::engage`) used by the optimizer's fine score.
    pub ev: EngageResult,
    pub score: f64,
    pub mods: Vec<Value>,
}

#[derive(Debug, Clone)]
pub struct BuildResult {
    pub w: WebWeapon,
    pub e: Value,
    pub m: Value,
    pub base: PreparedBase,
    pub modelled: Vec<Value>,
    pub lib: Vec<Value>,
    pub chosen: Vec<Value>,
    pub built: BestBuild,
    pub stock: BestBuild,
    pub ev_none: EngageResult,
    pub ev_no_arc: Option<EngageResult>,
    pub contrib: BTreeMap<String, f64>,
    pub steady: EvalResult,
    pub enemy: Value,
    pub fam: String,
    pub exh: Option<ExhaustiveInfo>,
    pub opts: BuildOpts,
    /// Whether the enemy shield gate/recharge switch was enabled for this build.
    pub shield_mech: bool,
    /// Requested simulation duration from the state (`ctx.t`).
    pub t: f64,
    /// Optimisation objective key (`"dps"`, `"shot"`, `"shot_cold"`).
    pub goal: String,
    /// Direct damage of one trigger pull with full stacks (chosen build).
    pub shot_full: ShotDamage,
    /// Direct damage of the first trigger pull from a cold start (chosen build).
    pub shot_cold: ShotDamage,
    /// Direct damage of one pellet/projectile with full stacks (chosen build).
    pub shot_pellet: ShotDamage,
    /// Direct damage of the first pellet/projectile from a cold start (chosen build).
    pub shot_pellet_cold: ShotDamage,
}

/// Results requested by the native UI after a build is chosen.
#[derive(Debug, Clone)]
pub struct BuildAnalysis {
    /// Analytic `sim.evaluate` (T=60, 48 steps, detail=true, enemy armor).
    pub analytic: EvalResult,
    /// Deterministic event engine (`engageDiscrete`, endless respawns).
    pub deterministic: DiscreteResult,
    /// Stochastic shot-by-shot simulation (`fightSim`).
    pub monte_carlo: FightSimResult,
    /// Wall-clock elapsed to produce this analysis.
    pub elapsed_ms: f64,
}

/* ---------- small JS helpers ---------- */

fn parse_float_prefix(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let bytes = t.as_bytes();
    let mut i = 0;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let mut digits = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        let save = i;
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            i = save;
        }
    }
    t[..i].parse::<f64>().ok().filter(|x| x.is_finite())
}

/// JS `parseFloat(String(v || ''))` (NaN when there is no number).
fn js_parse_float(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => parse_float_prefix(s).unwrap_or(f64::NAN),
        Some(Value::Bool(_)) => f64::NAN,
        _ => f64::NAN,
    }
}

/// JS `parseFloat(v) || 0`.
fn jnum(v: Option<&Value>) -> f64 {
    let x = js_parse_float(v);
    if x.is_finite() && x != 0.0 { x } else { 0.0 }
}

fn jfield_num(v: &Value, key: &str) -> f64 {
    jnum(v.get(key))
}

fn js_truthy_num(v: Option<&Value>) -> Option<f64> {
    let x = js_parse_float(v);
    if x.is_finite() && x != 0.0 {
        Some(x)
    } else {
        None
    }
}

fn truthy_or(v: Option<&Value>, default: f64) -> f64 {
    js_truthy_num(v).unwrap_or(default)
}

fn js_num_str(x: f64) -> String {
    if x.is_nan() {
        "NaN".to_string()
    } else if x.is_infinite() {
        if x > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else if x == 0.0 {
        "0".to_string()
    } else {
        format!("{x}")
    }
}

fn mod_name(m: &Value) -> &str {
    get_str(m, "name").unwrap_or("")
}

fn str_array_contains(v: Option<&Value>, needle: &str) -> bool {
    match v {
        Some(Value::Array(arr)) => arr.iter().any(|x| x.as_str() == Some(needle)),
        _ => false,
    }
}

/* ---------- Riven ---------- */

/// Web `rvNum(rv, k)`.
pub fn rv_num(rv: &RivenState, k: &str) -> f64 {
    let v = js_parse_float(rv.stats.get(k).map(|s| Value::String(s.clone())).as_ref());
    if v.is_finite() { v / 100.0 } else { 0.0 }
}

/// Web `rivenMod(rv)`.
pub fn riven_mod(rv: &RivenState) -> Option<Value> {
    if !rv.on {
        return None;
    }
    let mut m = Map::new();
    m.insert("name".into(), Value::String("Your Riven".into()));
    m.insert("category".into(), Value::String("Riven".into()));
    m.insert("verified".into(), Value::Bool(true));
    m.insert("isRiven".into(), Value::Bool(true));
    for key in [
        "dmg", "cc", "cd", "sc", "ms", "fr", "rl", "mag", "dur", "impact", "puncture", "slash",
    ] {
        let v = rv_num(rv, key);
        if v != 0.0 && !v.is_nan() {
            m.insert(key.into(), Value::from(v));
        }
    }
    // Extended Riven stats mapped onto engine mod fields (Status Damage, Weak Point Damage and
    // Weak Point Critical Chance are modeled by `sim::configure`).
    for (key, target) in [
        ("status_damage", "sdmg"),
        ("weak_point_damage", "wpd"),
        ("weak_point_crit", "wpcc"),
    ] {
        let v = rv_num(rv, key);
        if v != 0.0 && !v.is_nan() {
            m.insert(target.into(), Value::from(v));
        }
    }
    if !rv.el.is_empty() && rv_num(rv, "elv") != 0.0 {
        let v = rv_num(rv, "elv");
        m.insert("elem".into(), Value::from(v));
        m.insert("element".into(), Value::String(rv.el.clone()));
        m.insert("type".into(), Value::String("elem".into()));
    }
    if !rv.fac.is_empty() && rv_num(rv, "facv") != 0.0 {
        let v = rv_num(rv, "facv");
        m.insert("faction".into(), Value::String(rv.fac.clone()));
        m.insert("fdmg".into(), Value::from(v));
    }
    Some(Value::Object(m))
}

/* ---------- families / mods / arcane helpers ---------- */

pub fn family_for(w: &WebWeapon) -> String {
    let fam = if w.slot == "Melee" {
        "melee"
    } else if w.slot == "Secondary" {
        "pistol"
    } else if w.slot == "Robotic" {
        // Companion weapons use the mod family of their weapon class: sentinel guns use
        // Rifle/Shotgun/Pistol mods and Deconstructor uses melee (thrown melee) mods.
        match w.cls.as_str() {
            "Shotgun" => "shotgun",
            "Pistol" => "pistol",
            "Glaive" | "Hound" => "melee",
            _ => "rifle",
        }
    } else if w.cls == "Shotgun" {
        "shotgun"
    } else {
        "rifle"
    };
    fam.to_string()
}

fn mod_on_weapon(x: &Value, w: &WebWeapon) -> bool {
    if let Some(rw) = get_str(x, "requiresWeapon") {
        if rw != w.name {
            return false;
        }
    }
    if let Some(arr) = x.get("requiresWeapons") {
        if !str_array_contains(Some(arr), &w.name) {
            return false;
        }
    }
    if str_array_contains(x.get("excludeWeapons"), &w.name) {
        return false;
    }
    if let Some(arr) = x.get("onlyClasses") {
        if !str_array_contains(Some(arr), &w.cls) {
            return false;
        }
    }
    if str_array_contains(x.get("excludeClasses"), &w.cls) {
        return false;
    }
    true
}

/// Web `forcedModOptions(w)` with an explicit disabled set.
pub fn forced_mod_options(
    cat: &WebCatalog,
    w: &WebWeapon,
    disabled: &BTreeSet<String>,
) -> Vec<String> {
    let fam = family_for(w);
    cat.family_mods(&fam)
        .iter()
        .filter(|x| x.get("modeled") != Some(&Value::Bool(false)))
        .filter(|x| !disabled.contains(mod_name(x)))
        .filter(|x| mod_on_weapon(x, w))
        .filter_map(|x| {
            let n = get_str(x, "name").unwrap_or("");
            if n.is_empty() {
                None
            } else {
                Some(n.to_string())
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct ForcedChoice {
    pub name: String,
    pub disabled: bool,
    pub reason: Option<String>,
}

/// Web `forcedModChoices(w)`.
pub fn forced_mod_choices(
    cat: &WebCatalog,
    w: &WebWeapon,
    disabled: &BTreeSet<String>,
) -> Vec<ForcedChoice> {
    let fam = family_for(w);
    cat.family_mods(&fam)
        .iter()
        .filter(|x| mod_on_weapon(x, w))
        .filter_map(|x| {
            let name = get_str(x, "name").unwrap_or("");
            if name.is_empty() {
                return None;
            }
            let not_modeled = x.get("modeled") == Some(&Value::Bool(false));
            let is_disabled = not_modeled || disabled.contains(name);
            let reason = if not_modeled {
                let note = get_str(x, "note").unwrap_or("");
                Some(if note.is_empty() {
                    "Not modeled".to_string()
                } else {
                    format!("Not modeled: {note}")
                })
            } else if disabled.contains(name) {
                Some("Disabled: marked as not owned in Mods you don\u{2019}t own.".to_string())
            } else {
                None
            };
            Some(ForcedChoice {
                name: name.to_string(),
                disabled: is_disabled,
                reason,
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetSummary {
    pub name: String,
    pub n: usize,
    pub of: f64,
    pub text: String,
    pub affects: bool,
    pub why: String,
    pub wiki: String,
}

/// Web `setSummary(mods)`.
pub fn set_summary(cat: &WebCatalog, mods: &[Value]) -> Vec<SetSummary> {
    let sets = cat.sets().cloned().unwrap_or(Value::Null);
    let mut order: Vec<String> = Vec::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for m in mods {
        if let Some(set) = get_str(m, "set") {
            if !set.is_empty() {
                if !counts.contains_key(set) {
                    order.push(set.to_string());
                }
                *counts.entry(set.to_string()).or_insert(0) += 1;
            }
        }
    }
    let mut out = Vec::new();
    for name in order {
        let s = match sets.get(&name) {
            Some(v) if !v.is_null() => v,
            _ => continue,
        };
        let count = counts[&name];
        let tiers = s.get("tiers").and_then(Value::as_array);
        let tier = tiers
            .and_then(|t| {
                if t.is_empty() {
                    None
                } else {
                    let idx = count.min(t.len()).saturating_sub(1);
                    t.get(idx).and_then(Value::as_str)
                }
            })
            .unwrap_or("");
        let tier_text = get_str(s, "tierText").unwrap_or("");
        let text = tier_text.replace("{t}", tier);
        out.push(SetSummary {
            name: name.clone(),
            n: count,
            of: get_num(s, "pieces"),
            text,
            affects: matches!(s.get("affectsWeaponDamage"), Some(Value::Bool(true))),
            why: get_str(s, "why").unwrap_or("").to_string(),
            wiki: get_str(s, "wiki").unwrap_or("").to_string(),
        });
    }
    out
}

/// Web `applicable(mod, entry)`.
pub fn applicable(m: &Value, entry: &Value) -> bool {
    if let Some(rt) = get_str(m, "requiresTrigger") {
        let trigger = get_str(entry, "Trigger").unwrap_or("");
        if norm_trigger(trigger) != norm_trigger(rt) {
            return false;
        }
    }
    if let Some(rw) = get_str(m, "requiresWeapon") {
        if get_str(entry, "Name").unwrap_or("") != rw {
            return false;
        }
    }
    let entry_name = get_str(entry, "Name").unwrap_or("");
    if let Some(arr) = m.get("requiresWeapons") {
        if !str_array_contains(Some(arr), entry_name) {
            return false;
        }
    }
    if str_array_contains(m.get("excludeWeapons"), entry_name) {
        return false;
    }
    let cls = get_str(entry, "Class").unwrap_or("");
    if let Some(arr) = m.get("onlyClasses") {
        if !str_array_contains(Some(arr), cls) {
            return false;
        }
    }
    if str_array_contains(m.get("excludeClasses"), cls) {
        return false;
    }
    true
}

/// Web `normTrigger(t)`.
pub fn norm_trigger(t: &str) -> String {
    let mut s: String = t
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if s.ends_with("-auto") {
        s.truncate(s.len() - 5);
    }
    s
}

/// Weapon passives that add to the normal additive stat pools.
pub fn weapon_passive(name: &str) -> Option<Value> {
    if name == "Vesper 77" {
        Some(json!({
            "name": "Laser sight: aiming adds +40% Critical Damage (additive with crit damage mods)",
            "cd": 0.4,
        }))
    } else {
        None
    }
}

/// Web `WEAPON_PASSIVES` map (name -> JSON object).
pub fn weapon_passives() -> Value {
    let mut m = Map::new();
    m.insert(
        "Vesper 77".to_string(),
        weapon_passive("Vesper 77").unwrap(),
    );
    Value::Object(m)
}

/* ---------- optimization helpers ---------- */

/// Web `conflicts(mod, chosen)`.
pub fn conflicts(m: &Value, chosen: &[Value]) -> bool {
    conflicts_ignore(m, chosen, None)
}

fn conflicts_ignore(m: &Value, chosen: &[Value], ignore: Option<&str>) -> bool {
    let mname = mod_name(m);
    for c in chosen {
        let cname = mod_name(c);
        if ignore.is_some() && ignore == Some(cname) {
            continue;
        }
        if str_array_contains(m.get("excludes"), cname)
            || str_array_contains(c.get("excludes"), mname)
        {
            return true;
        }
    }
    false
}

/// Web `elemCount(list)`.
pub fn elem_count(list: &[Value]) -> usize {
    list.iter()
        .filter(|m| sim::get_truthy_num(m, "elem").is_some())
        .count()
}

fn is_elem_mod(m: &Value) -> bool {
    sim::get_truthy_num(m, "elem").is_some()
}

/// Web `without(cfg, type)`.
pub fn without(cfg: &Config, ty: &str) -> Config {
    let mut c = cfg.clone();
    let idx = sim::ti(ty);
    c.lam_t[idx] = 0.0;
    c.lam_nat[idx] = 0.0;
    c.lam_extra[idx] = 0.0;
    c.base_extra[idx] = 0.0;
    if let Some(entry) = c.forced_crit.iter_mut().find(|(k, _)| k == ty) {
        entry.1.clear();
    } else {
        c.forced_crit.push((ty.to_string(), Vec::new()));
    }
    if let Some(entry) = c.conv_per_hit.iter_mut().find(|(k, _)| k == ty) {
        entry.1 = 0.0;
    } else {
        c.conv_per_hit.push((ty.to_string(), 0.0));
    }
    if let Some(conv) = &cfg.conv {
        if conv.from == ty || conv.to == ty {
            let target = conv.to.clone();
            if let Some(entry) = c.conv_per_hit.iter_mut().find(|(k, _)| *k == target) {
                entry.1 = 0.0;
            } else {
                c.conv_per_hit.push((target, 0.0));
            }
            if let Some(cv) = c.conv.as_mut() {
                cv.chance = 0.0;
            }
        }
    }
    if ty == "Tau" {
        c.tau_active = false;
    }
    c
}

/* ---------- Incarnon ---------- */

fn set_field_str(e: &mut Value, key: &str, val: String) {
    if let Some(obj) = e.as_object_mut() {
        obj.insert(key.to_string(), Value::String(val));
    }
}

fn valid_damage_field(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::String(s)) => !s.is_empty(),
        _ => true,
    }
}

/// Web `applyIncarnon(w, entry, sel)`. Returns `(entry, evoRl)`.
pub fn apply_incarnon(
    cat: &WebCatalog,
    w: &WebWeapon,
    entry: &Value,
    sel: [i64; 3],
) -> (Value, f64) {
    let data = cat.incarnon_weapons().and_then(|m| m.get(&w.name));
    let Some(data) = data else {
        return (entry.clone(), 0.0);
    };
    if !(sel[0] >= 0 || sel[1] >= 0 || sel[2] >= 0) {
        return (entry.clone(), 0.0);
    }
    let mut e = entry.clone();
    let attack_name = get_str(&e, "AttackName").unwrap_or("");
    let is_inc = attack_name.to_lowercase().contains("incarnon");
    let is_aoe = attack_name.to_lowercase().contains("aoe");
    let mut evo_rl = 0.0;
    let mut changed = false;

    let get_perk = |field: &str, idx: i64| -> Option<Value> {
        if idx < 0 {
            return None;
        }
        data.get(field)
            .and_then(Value::as_array)
            .and_then(|a| a.get(idx as usize))
            .cloned()
    };

    // EVO2
    if let Some(ev2) = get_perk("evo2", sel[0]) {
        if !is_aoe {
            let mut base_dmg = js_parse_float(e.get("BaseDamage"));
            if !base_dmg.is_finite() {
                let total = truthy_or(e.get("TotalDamage"), 0.0);
                let ms_raw = truthy_or(e.get("Multishot"), 1.0);
                base_dmg = total / 1.0_f64.max(ms_raw);
            }
            let old_base = base_dmg;
            let mut ms = truthy_or(e.get("Multishot"), 1.0);
            if let Some(d) = sim::get_truthy_num(&ev2, "dmgPerPellet") {
                base_dmg += d;
            }
            if let (Some(per), Some(max)) = (
                sim::get_truthy_num(&ev2, "msPerStack"),
                sim::get_truthy_num(&ev2, "maxStacks"),
            ) {
                ms += per * max;
            }
            let scale = if old_base > 0.0 {
                base_dmg / old_base
            } else {
                1.0
            };
            if scale != 1.0 {
                for k in TYPES {
                    if !valid_damage_field(e.get(k)) {
                        continue;
                    }
                    let v = js_parse_float(e.get(k));
                    if v.is_finite() {
                        set_field_str(&mut e, k, js_num_str(v * scale));
                    }
                }
            }
            set_field_str(&mut e, "BaseDamage", js_num_str(base_dmg));
            set_field_str(&mut e, "Multishot", js_num_str(ms));
            set_field_str(&mut e, "TotalDamage", js_num_str(base_dmg * ms));
            changed = true;
        }
    }
    // EVO3
    if let Some(ev3) = get_perk("evo3", sel[1]) {
        if let Some(rl) = sim::get_truthy_num(&ev3, "reloadSpeed") {
            if !is_inc {
                evo_rl = rl;
            }
        }
        // Galvanic Reload: Normal form only; the flag is read by `sim::prepare`.
        if let Some(ch) = sim::get_truthy_num(&ev3, "galvanicReload") {
            if !is_inc {
                set_field_str(&mut e, "galvanicReload", js_num_str(ch));
            }
        }
    }
    // EVO4
    if let Some(ev4) = get_perk("evo4", sel[2]) {
        let sc = truthy_or(e.get("StatusChance"), 0.0);
        let cc = truthy_or(e.get("CritChance"), 0.0);
        if let Some(bc) = sim::get_truthy_num(&ev4, "baseCrit") {
            set_field_str(&mut e, "CritChance", js_num_str(cc + bc));
            changed = true;
        }
        if is_inc {
            if let Some(is) = sim::get_truthy_num(&ev4, "incarnonStatus") {
                set_field_str(&mut e, "StatusChance", js_num_str(sc + is));
                changed = true;
            }
        } else if let Some(bs) = sim::get_truthy_num(&ev4, "baseStatus") {
            set_field_str(&mut e, "StatusChance", js_num_str(sc + bs));
            changed = true;
        }
    }
    if changed {
        let total = truthy_or(e.get("TotalDamage"), 0.0);
        let cc2 = truthy_or(e.get("CritChance"), 0.0);
        let cm2 = truthy_or(e.get("CritMultiplier"), 1.0);
        let crit_eff = 1.0 + cc2 * (cm2 - 1.0);
        set_field_str(&mut e, "AvgShotDmg", js_num_str(total * crit_eff));
        set_field_str(&mut e, "BaseDps", String::new());
        set_field_str(&mut e, "BurstDps", String::new());
        set_field_str(&mut e, "SustainedDps", String::new());
        set_field_str(&mut e, "LifetimeDmg", String::new());
    }
    (e, evo_rl)
}

/* ---------- enemy ---------- */

pub fn faction_supports_shield(cat: &WebCatalog, name: &str) -> bool {
    let factions = cat.factions();
    let f = factions
        .and_then(|f| f.get(name))
        .or_else(|| factions.and_then(|f| f.get("Grineer")));
    match f.and_then(|x| x.get("shield")) {
        Some(Value::Bool(false)) => false,
        _ => true,
    }
}

pub fn faction_supports_armor(cat: &WebCatalog, name: &str) -> bool {
    let factions = cat.factions();
    let f = factions
        .and_then(|f| f.get(name))
        .or_else(|| factions.and_then(|f| f.get("Grineer")));
    match f.and_then(|x| x.get("armor")) {
        Some(Value::Bool(false)) => false,
        _ => true,
    }
}

/// Web `normalizeEnemyConfig`.
pub fn normalize_enemy_config(cat: &WebCatalog, c: &EnemyConfig) -> EnemyConfig {
    let shield_ok = faction_supports_shield(cat, &c.faction);
    let armor_ok = faction_supports_armor(cat, &c.faction);
    if (shield_ok || c.shield == 0.0) && (armor_ok || (c.armor == 0.0 && c.cap == 0.0)) {
        return c.clone();
    }
    let mut next = c.clone();
    if !shield_ok {
        next.shield = 0.0;
    }
    if !armor_ok {
        next.armor = 0.0;
        next.cap = 0.0;
    }
    next
}

/// Web `currentEnemy(state)`.
pub fn current_enemy(cat: &WebCatalog, state: &BuildState) -> Value {
    let c = normalize_enemy_config(cat, &state.custom);
    let faction = cat
        .factions()
        .and_then(|f| f.get(&c.faction))
        .cloned()
        .unwrap_or(Value::Null);
    let def = json!({
        "name": format!("{} enemy", c.faction),
        "factionName": c.faction,
        "health": c.health,
        "shield": c.shield,
        "armor": c.armor,
        "armorCap": c.cap,
        "baseLevel": c.base,
    });
    enemy::build(&def, &faction, state.level, state.eximus, state.sp)
}

/* ---------- arcanes ---------- */

fn arcane_fits(a: &Value, w: &WebWeapon) -> bool {
    if matches!(a.get("requiresDual"), Some(Value::Bool(true))) {
        if !DUAL_SECONDARY.contains(&w.name.as_str()) {
            return false;
        }
    }
    let slot = get_str(a, "slot").unwrap_or("");
    if slot == "Longbow" {
        return w.slot == "Primary" && w.cls == "Bow";
    }
    if slot == w.slot {
        return true;
    }
    slot == "Shotgun" && w.slot == "Primary" && w.cls == "Shotgun"
}

/// Web `arcaneOptions(w)`.
pub fn arcane_options(cat: &WebCatalog, w: &WebWeapon) -> Vec<Value> {
    cat.arcane_list()
        .iter()
        .filter(|a| arcane_fits(a, w))
        .cloned()
        .collect()
}

/// Web `currentArcane(w, arcName, arcState = DEFAULT_ARC_STATE)`.
pub fn current_arcane(
    cat: &WebCatalog,
    w: &WebWeapon,
    arc_name: &str,
    arc_state: &ArcaneState,
) -> Option<Value> {
    let a = cat
        .arcane_list()
        .iter()
        .find(|x| arcane_fits(x, w) && get_str(x, "name") == Some(arc_name))?;
    let st = arc_state;
    let kind = get_str(a, "kind").unwrap_or("");
    let name = get_str(a, "name").unwrap_or(arc_name).to_string();
    let note = get_str(a, "note").unwrap_or("").to_string();
    let r = a
        .get("ranks")
        .and_then(Value::as_array)
        .and_then(|v| v.first())
        .cloned()
        .unwrap_or(Value::Null);
    if kind == "unmodeled" || a.get("modeled") == Some(&Value::Bool(false)) {
        return Some(json!({
            "name": name, "kind": "unmodeled", "modeled": false, "note": note,
        }));
    }
    let max_stacks_a = get_num(a, "maxStacks");
    let dur_a = get_num(a, "durationS");
    let val = |v: Value| -> Value { if v.is_null() { Value::from(0.0) } else { v } };
    let _ = val;
    let out = match kind {
        "utility" => json!({"name": name, "kind": "utility", "note": note}),
        "critStacks" => json!({
            "name": name, "kind": "critStacks",
            "bonus": get_num(a, "critPerHit"),
            "reset": get_num(&r, "resetBigCrits"),
        }),
        "flatOnProc" => json!({
            "name": name, "kind": "flatOnProc", "flat": truthy_or(r.get("flatDamage"), 0.0),
        }),
        "flareStacks" => {
            let max_stacks = js_round(
                truthy_or(r.get("maxDamage"), 0.0)
                    / truthy_or(r.get("damagePerStack"), 0.01).max(0.01),
            );
            json!({
                "name": name, "kind": "flareStacks",
                "per": truthy_or(r.get("damagePerStack"), 0.0),
                "max": max_stacks,
                "dur": truthy_or(a.get("durationS"), 10.0),
            })
        }
        "conditionalCrit" => {
            let base = truthy_or(r.get("bonus"), 0.0);
            json!({
                "name": name, "kind": "conditionalCrit",
                "bonus": if st.overcharge { base } else { 0.0 },
                "baseBonus": base, "active": st.overcharge,
            })
        }
        "weakCrit" => {
            let base = truthy_or(r.get("critChance"), 0.0);
            json!({
                "name": name, "kind": "weakCrit",
                "bonus": if st.accuracy { base } else { 0.0 },
                "baseBonus": base, "dur": truthy_or(a.get("durationS"), 4.0),
                "active": st.accuracy,
            })
        }
        "buffCrit" => {
            let per_buff = truthy_or(r.get("critChancePerBuff"), 0.2004);
            let buffs = st.kinship_buffs.max(0) as f64;
            json!({
                "name": name, "kind": "buffCrit", "perBuff": per_buff,
                "buffs": buffs, "bonus": per_buff * buffs,
            })
        }
        "outburst" => {
            let per = truthy_or(r.get("critChancePerCombo"), 0.2);
            let per_cd = truthy_or(r.get("critDamagePerCombo"), per);
            let combo = truthy_or(r.get("combo"), 12.0);
            json!({
                "name": name, "kind": "outburst",
                "bonus": per * combo, "bonusCd": per_cd * combo, "combo": combo,
                "dur": truthy_or(a.get("durationS"), 30.0),
            })
        }
        "ammoEfficiency" => {
            let base = truthy_or(r.get("ammoEfficiency"), 0.0);
            json!({
                "name": name, "kind": "ammoEfficiency",
                "ammoEff": if st.akimbo { base } else { 0.0 },
                "baseAmmoEff": base, "active": st.akimbo,
                "modeled": matches!(a.get("modeled"), Some(Value::Bool(true))),
            })
        }
        "chipflip" => json!({
            "name": name, "kind": "chipflip",
            "pellets": truthy_or(r.get("pellets"), 3.0),
            "critChance": truthy_or(r.get("critChance"), 1.5),
            "critDamage": truthy_or(r.get("critDamage"), 1.5),
            "dur": truthy_or(r.get("durationS"), 5.0),
        }),
        "randomStatus" => {
            let base = truthy_or(r.get("chance"), 0.15);
            json!({
                "name": name, "kind": "randomStatus",
                "chance": if st.scourge { base } else { 0.0 },
                "baseChance": base,
                "statuses": truthy_or(r.get("statuses"), 7.0),
                "active": st.scourge,
            })
        }
        "encumber" => json!({
            "name": name, "kind": "encumber", "chance": truthy_or(r.get("chance"), 0.24),
        }),
        "punctureCold" => json!({
            "name": name, "kind": "punctureCold",
            "stacks": truthy_or(r.get("coldStacks"), 3.0),
            "radius": truthy_or(r.get("radius"), 15.0),
        }),
        "shiver" => json!({
            "name": name, "kind": "shiver",
            "per": truthy_or(r.get("damagePerStack"), 0.45),
            "maxStacks": 10.0,
            "mult": SHIVER_MULTIPLICATIVE.contains(&w.name.as_str()),
        }),
        "surge" => json!({
            "name": name, "kind": "surge",
            "mult": truthy_or(r.get("maxMultiplier"), 8.0),
            "perEnergy": truthy_or(r.get("damagePerEnergy"), 0.005),
        }),
        "overguardDamage" => json!({
            "name": name, "kind": "overguardDamage",
            "mult": truthy_or(r.get("multiplier"), 8.0),
        }),
        "baseDamage" => {
            let base_flat = truthy_or(r.get("baseDamage"), 0.0);
            json!({
                "name": name, "kind": "baseDamage",
                "flatBase": if st.dauntless { base_flat } else { 0.0 },
                "baseFlat": base_flat,
                "overguard": truthy_or(r.get("overguard"), 0.0),
                "active": st.dauntless,
            })
        }
        "conjVoltage" => json!({
            "name": name, "kind": "conjVoltage",
            "rlPer": truthy_or(r.get("reloadSpeedPerStack"), 0.0),
            "msPer": truthy_or(r.get("multishotPerStack"), 0.0),
            "max": truthy_or(a.get("maxStacks"), 40.0),
            "dur": truthy_or(a.get("durationS"), 12.0),
        }),
        "procStacks" => json!({
            "name": name, "kind": "procStacks",
            "trigger": get_str(a, "trigger").unwrap_or("Cold"),
            "perCd": truthy_or(r.get("criticalDamagePerStack"), 0.0),
            "perMs": truthy_or(r.get("multishotPerStack"), 0.0),
            "dur": truthy_or(a.get("durationS"), 12.0),
            "cap": truthy_or(a.get("maxStacks"), 40.0),
        }),
        "platedRound" => json!({
            "name": name, "kind": "platedRound", "dur": truthy_or(a.get("durationS"), 10.0),
        }),
        "crux" => json!({
            "name": name, "kind": "crux",
            "perSc": truthy_or(r.get("statusChancePerStack"), 0.0),
            "perAmmo": truthy_or(r.get("ammoEfficiencyPerStack"), 0.0),
            "dur": truthy_or(a.get("durationS"), 10.0),
            "cap": truthy_or(a.get("maxStacks"), 10.0),
        }),
        "warframeArmorDamage" => json!({
            "name": name, "kind": "warframeArmorDamage",
            "perArmor": truthy_or(r.get("damagePerArmorOver1000"), 0.0),
            "cap": truthy_or(r.get("damageCap"), 0.0),
            "armor": st.warframe_armor,
        }),
        "conditionalMultishotEnergy" => json!({
            "name": name, "kind": "conditionalMultishotEnergy",
            "cap": truthy_or(r.get("multishotCap"), 0.0),
            "maxEnergy": truthy_or(r.get("maxEnergyCap"), 1000.0),
            "active": st.primary_overcharge_active,
            "energy": st.primary_overcharge_energy,
        }),
        "conditionalMultishotReload" => json!({
            "name": name, "kind": "conditionalMultishotReload",
            "multishot": truthy_or(r.get("multishot"), 0.0),
            "reloadSpeed": truthy_or(r.get("reloadSpeed"), 0.0),
            "dur": truthy_or(a.get("durationS"), 15.0),
            "active": st.vendetta_close,
        }),
        "conditionalReload" => json!({
            "name": name, "kind": "conditionalReload",
            "reloadSpeed": truthy_or(r.get("reloadSpeed"), 0.0),
            "dur": truthy_or(a.get("durationS"), 5.0),
            "active": st.fractal_reset_active,
        }),
        "shieldDamage" => json!({
            "name": name, "kind": "shieldDamage",
            "perShields": truthy_or(r.get("percentPer200Shields"), 0.0),
            "perOvershields": truthy_or(r.get("percentPer200Overshields"), 0.0),
            "shields": st.retaliation_shields,
            "overshields": st.retaliation_overshields,
        }),
        "conditionalElement" => json!({
            "name": name, "kind": "conditionalElement",
            "element": get_str(a, "element").unwrap_or("Corrosive"),
            "perStack": truthy_or(r.get("corrosiveDamagePerStack"), 0.0),
            "stacks": st.melee_exposure_stacks.max(0.0).min(ARC_EXPOSURE_MAX_STACKS).floor(),
            "maxStacks": ARC_EXPOSURE_MAX_STACKS,
            "dur": truthy_or(a.get("durationS"), 25.0),
        }),
        "doughty" => json!({
            "name": name, "kind": "doughty",
            "bonus": truthy_or(r.get("critMultiplierBonus"), 1.0),
        }),
        "frozenDamageMult" => json!({
            "name": name, "kind": "frozenDamageMult",
            "mult": truthy_or(r.get("damageMult"), 2.5),
        }),
        "duplicateCrit" => json!({
            "name": name, "kind": "duplicateCrit",
            "chance": truthy_or(r.get("chance"), 1.0),
        }),
        "nextShotWeak" => json!({
            "name": name, "kind": "nextShotWeak",
            "bonus": truthy_or(r.get("damageBonus"), 3.0),
        }),
        "killStacks" => {
            let max = truthy_or(a.get("maxStacks"), 1.0);
            let dur = truthy_or(a.get("durationS"), 4.0);
            let weak_only = matches!(a.get("weakPointOnly"), Some(Value::Bool(true)));
            let headshot = truthy_or(a.get("headshotBonus"), 0.0);
            let melee_only = get_str(a, "trigger") == Some("meleeKill");
            let combo_dur = truthy_or(r.get("comboDuration"), 0.0);
            let per = truthy_or(r.get("damagePerStack"), 0.0);
            let rl = truthy_or(r.get("reloadSpeed"), 0.0);
            json!({
                "name": name, "kind": "killStacks", "per": per, "max": max, "dur": dur,
                "rl": rl, "weakOnly": weak_only, "headshotBonus": headshot,
                "meleeOnly": melee_only, "comboDuration": combo_dur,
            })
        }
        _ => json!({"name": name, "kind": "utility", "note": note}),
    };
    let _ = (max_stacks_a, dur_a);
    Some(out)
}

fn js_fixed(x: f64, digits: usize) -> String {
    if x.is_nan() {
        "NaN".to_string()
    } else if x.is_infinite() {
        if x > 0.0 { "Infinity" } else { "-Infinity" }.to_string()
    } else {
        format!("{x:.digits$}")
    }
}

/// Web `arcaneInfo(w, arcName, arcState = DEFAULT_ARC_STATE)`.
pub fn arcane_info(
    cat: &WebCatalog,
    w: &WebWeapon,
    arc_name: &str,
    arc_state: &ArcaneState,
) -> String {
    let Some(c) = current_arcane(cat, w, arc_name, arc_state) else {
        return String::new();
    };
    let kind = get_str(&c, "kind").unwrap_or("");
    let note = get_str(&c, "note").unwrap_or("").to_string();
    if kind == "unmodeled" {
        return format!("Not modeled: {note}");
    }
    if kind == "utility" {
        return if note.is_empty() {
            "No single-target damage effect.".to_string()
        } else {
            note
        };
    }
    let n = |k: &str| get_num(&c, k);
    let b = |k: &str| matches!(c.get(k), Some(Value::Bool(true)));
    let jsn = |v: f64| js_num_str(v);
    let r100 = |v: f64| js_num_str(js_round(v * 100.0));
    let onoff = |v: bool| if v { "on" } else { "off" };
    match kind {
        "chipflip" => format!(
            "Weak Point hits with 3 pellets: +{}% Critical Chance for {} s; non-Weak Point hits with 3 pellets: +{}% Critical Hit Damage for {} s. Additive with crit mods; both buffs affect all outgoing damage, are tracked with real {} s timers in the shot-by-shot simulation and use their exact stationary shot uptime in the analytic model.",
            r100(n("critChance")),
            jsn(n("dur")),
            r100(n("critDamage")),
            jsn(n("dur")),
            jsn(n("dur"))
        ),
        "randomStatus" => format!(
            "{}% chance on each melee hit to apply {} random Status Effects while Combo Count is below 6x (6x or more stops it); random statuses exclude Tau, Bind, Marrow and Rend (13 standard types). Counted only when Combo below 6x is on in the arcane slot (currently {}).",
            r100(n("baseChance")),
            jsn(n("statuses")),
            onoff(b("active"))
        ),
        "encumber" => format!(
            "{}% chance per status effect from this secondary to apply one extra random status effect (13 standard types, excluding Tau/Bind/Marrow/Rend), at most one per shot/instant. Exact chance per shot with floor(status chance) guaranteed procs plus the fractional proc per pellet, and fractional multishot handled as its own pellet roll. In the simulation, forced procs also count toward the trigger chance.",
            r100(n("chance"))
        ),
        "critStacks" => {
            let reset = n("reset");
            format!(
                "+{}% absolute crit chance per hit; the stacks reset after {} big critical hit{} (orange or red crits). Simulated multishot hits from the same shot count as one hit; at most 30 activations per second.",
                r100(n("bonus")),
                jsn(reset),
                if reset > 1.0 { "s" } else { "" }
            )
        }
        "flatOnProc" => format!(
            "Deals {} flat damage on every status proc (matches the proc type). Not affected by damage mods or crit; scales with proc rate and faction damage once.",
            jsn(n("flat"))
        ),
        "flareStacks" => format!(
            "Each Heat proc adds 1 stack of secondary damage for {} s, up to {} stacks ({}% per stack, max {}% base damage), at most one stack per shot. All stacks share one timer; if {} s pass without a Heat proc they are lost at once. Expected stacks use the capped Poisson shared-timer formula with the per-shot Heat trigger chance.",
            jsn(n("dur")),
            jsn(n("max")),
            r100(n("per")),
            r100(n("per") * n("max")),
            jsn(n("dur"))
        ),
        "conditionalCrit" => format!(
            "+{}% critical chance while Overshields are active (rank 5). Additive with critical chance mods: base crit x (1 + crit mods + {}). Counted only when Overshields active is on in the arcane slot (currently {}).",
            r100(n("baseBonus")),
            js_fixed(n("baseBonus"), 1),
            onoff(b("active"))
        ),
        "weakCrit" => format!(
            "+{}% critical chance on Weak Point hits for {} s after rolling (rank 5). Additive with mods like Pistol Gambit and Pistol Acuity; only Weak Point hits are affected. Counted only when Roll buff active is on in the arcane slot (currently {}).",
            r100(n("baseBonus")),
            jsn(n("dur")),
            onoff(b("active"))
        ),
        "buffCrit" => {
            let buffs = n("buffs");
            format!(
                "+{}% critical chance per active Warframe buff applied to allies (rank 5), additive with critical chance mods. Counted with {} active buff{} (+{}%); set the number of Active Warframe buffs in the arcane slot. Starts at 3 buffs (the wiki example); Auto arcanes evaluates Secondary Kinship with 3 buffs, while selecting it manually lets you use any count up to 99.",
                js_fixed(n("perBuff") * 100.0, 2),
                jsn(buffs),
                if buffs == 1.0 { "" } else { "s" },
                js_fixed(n("bonus") * 100.0, 2)
            )
        }
        "outburst" => {
            let combo = n("combo");
            let per = if combo != 0.0 {
                js_round((n("bonusCd") / combo) * 100.0)
            } else {
                f64::NAN
            };
            format!(
                "+{}% Critical Chance and +{}% Critical Damage per combo consumed when swapping to this secondary, for {} s at rank 5. Assumes {}x combo consumed (+{}% each); additive with mods like Pistol Gambit and Target Cracker.",
                jsn(per),
                jsn(per),
                jsn(n("dur")),
                jsn(combo),
                r100(n("bonus"))
            )
        }
        "ammoEfficiency" => format!(
            "+{}% Ammo Efficiency while sliding or aim gliding with Dual Pistols, Dual Shotguns or (Prisma) Dual Decurions. Reduces ammo cost per shot: Base x (1 - {}). Hard capped at +75%. Not available on Exalted Weapons. Counted only when Sliding / aim gliding is on in the arcane slot (currently {}).",
            r100(n("baseAmmoEff")),
            jsn(n("baseAmmoEff")),
            onoff(b("active"))
        ),
        "punctureCold" => format!(
            "Each Puncture status applies {} Cold stacks to the target and nearby enemies within {} m (rank 5). Cold stacks use the normal 10-stack cap and 6 s duration (scaled by status duration mods) and do not combine with modded elements. Only the main target is simulated. The analytic model uses a compound-Poisson batch arrival (1 Cold per Cold proc, 3 Cold per Puncture proc) with the 10-stack cap and individual expiry; the simulation applies the 3 stacks directly.",
            jsn(n("stacks")),
            jsn(n("radius"))
        ),
        "shiver" => format!(
            "+{}% damage per active Cold stack on the target at rank 5 (max +{}% at {} stacks). {} Reduced-effectiveness cases (Ballistica series charge attacks and Incarnon-modified secondaries) and radial damage are not modelled.",
            r100(n("per")),
            r100(n("per") * n("maxStacks")),
            jsn(n("maxStacks")),
            if b("mult") {
                "On this weapon the wiki lists it acting multiplicatively with damage mods like Hornet Strike, so it is applied as a separate multiplier."
            } else {
                "Additive with damage mods like Hornet Strike on most weapons; expected/real Cold stacks come from the weapon or Secondary Cryogenic."
            }
        ),
        "surge" => format!(
            "On ability cast: next shot gets +{}% damage per current energy, up to x{} (rank 5); accumulates across casts and is consumed on firing. Assumes the maximum x{} multiplier is ready for every shot.",
            js_fixed(n("perEnergy") * 100.0, 1),
            jsn(n("mult")),
            jsn(n("mult"))
        ),
        "overguardDamage" => format!(
            "Deals x{} damage to enemy Overguard at rank 5; steals 1 Overguard per 100 damage (cap 15,000). The defensive Overguard steal is not simulated.",
            jsn(n("mult"))
        ),
        "baseDamage" => format!(
            "Consumes {} Overguard per hit to add +{} base damage before mods at rank 5. Counted only when Overguard available is on in the arcane slot (currently {}).",
            jsn(n("overguard")),
            jsn(n("baseFlat")),
            onoff(b("active"))
        ),
        "conjVoltage" => format!(
            "Each Electricity proc adds 1 stack for {} s: +{}% reload speed and +{}% multishot per stack (rank 5), up to {} stacks. All stacks share one timer and are lost together. Expected stacks use the exact capped Poisson shared-timer formula and solve the multishot/reload feedback loop.",
            jsn(n("dur")),
            js_fixed(n("rlPer") * 100.0, 1),
            js_fixed(n("msPer") * 100.0, 1),
            jsn(n("max"))
        ),
        "procStacks" => {
            let per_cd = {
                let s = js_fixed(n("perCd") * 100.0, 1);
                if s.ends_with(".0") {
                    s[..s.len() - 2].to_string()
                } else {
                    s
                }
            };
            let per_ms = {
                let mut s = js_fixed(n("perMs") * 100.0, 2);
                while s.ends_with('0') {
                    s.pop();
                }
                if s.ends_with('.') {
                    s.pop();
                }
                s
            };
            format!(
                "On applying a {} status effect: +{}% Critical Damage and +{}% Multishot per stack at rank 5, up to {} stacks, for {} s. All stacks share one timer and are lost together. Uses expected stacks from this primary's {} procs (multishot feedback loop solved); external sources are not counted and the simulation uses those expected values.",
                get_str(&c, "trigger").unwrap_or(""),
                per_cd,
                per_ms,
                jsn(n("cap")),
                jsn(n("dur")),
                get_str(&c, "trigger").unwrap_or("")
            )
        }
        "platedRound" => format!(
            "On reloading a primary magazine: damage bonus = 15 x sqrt(5 x magazine size) x reloaded fraction for {} s at rank 5, additive with Serration. Bows, battery magazines (AmmoType None) and melee cannot trigger it; partial reloads are not simulated. Modeled as the sustained average over the magazine firing time.",
            jsn(n("dur"))
        ),
        "crux" => format!(
            "On Weak Point Hit: +{}% Status Chance and +{}% Ammo Efficiency per stack for {} s at rank 5, up to {} stacks. All stacks are lost when the timer expires; each weak-point pellet can add a stack. Uses Weak point hits setting; expected stacks solve the ammo-efficiency/sustained-rate loop and the simulation uses those expected values.",
            r100(n("perSc")),
            r100(n("perAmmo")),
            jsn(n("dur")),
            jsn(n("cap"))
        ),
        "warframeArmorDamage" => {
            let armor = n("armor");
            let bonus = n("cap").min(0.0_f64.max(armor - 1000.0) * n("perArmor"));
            format!(
                "Damage bonus = min({}%, max(Warframe Armor - 1000, 0) x {}%) at rank 5, additive with Serration. Current Warframe armor: {} → +{}% damage (0-1000 armor gives nothing; caps at 1500 armor).",
                r100(n("cap")),
                js_fixed(n("perArmor") * 100.0, 1),
                jsn(armor),
                r100(bonus)
            )
        }
        "conditionalMultishotEnergy" => {
            let max_energy = n("maxEnergy");
            let ratio = if max_energy == 0.0 {
                if n("energy") == 0.0 {
                    f64::NAN
                } else {
                    n("energy") / max_energy
                }
            } else {
                n("energy") / max_energy
            };
            let frac = if ratio.is_nan() {
                f64::NAN
            } else if ratio > 1.0 {
                1.0
            } else {
                ratio
            };
            let bonus = if b("active") { n("cap") * frac } else { 0.0 };
            format!(
                "While Energy is above 90%: +{}% Multishot at {} maximum Energy, scaling linearly with max Energy (rank 5), additive with multishot mods. Current Energy above 90%: {}; Warframe max energy: {} → +{}% Multishot.",
                r100(n("cap")),
                jsn(max_energy),
                onoff(b("active")),
                jsn(n("energy")),
                r100(bonus)
            )
        }
        "conditionalMultishotReload" => format!(
            "On killing an enemy within 5 m with a shotgun: +{}% Multishot and +{}% Reload Speed for {} s at rank 5, additive with multishot and reload mods. Counted only when Kill within 5 m (sustained) is on (currently {}); assumes the buff is kept refreshed.",
            r100(n("multishot")),
            r100(n("reloadSpeed")),
            jsn(n("dur")),
            onoff(b("active"))
        ),
        "conditionalReload" => format!(
            "On ability cast: +{}% Reload Speed for {} s at rank 5, additive with reload mods like Fast Hands. Counted only when Ability cast in last {} s is on (currently {}); ability cast uptime is not otherwise simulated.",
            r100(n("reloadSpeed")),
            jsn(n("dur")),
            jsn(n("dur")),
            onoff(b("active"))
        ),
        "shieldDamage" => {
            let shields = n("shields");
            let overshields = n("overshields");
            let bonus = n("perShields") * (shields / 200.0).floor()
                + n("perOvershields") * (overshields / 200.0).floor();
            format!(
                "Melee damage bonus = {}% x floor(Current Shields / 200) + {}% x floor(Current Overshields / 200) at rank 5, additive with mods like Pressure Point. Current shields: {}; overshields: {} → +{}% damage.",
                r100(n("perShields")),
                r100(n("perOvershields")),
                jsn(shields),
                jsn(overshields),
                r100(bonus)
            )
        }
        "conditionalElement" => format!(
            "On ability cast: adds +{}% Corrosive Damage per stack to melee strikes for {} s at rank 5, up to {} stacks (+{}%), sharing one refreshed timer. Current stacks: {} (+{}% Corrosive damage as a direct element); ability casts are not otherwise simulated.",
            r100(n("perStack")),
            jsn(n("dur")),
            jsn(n("maxStacks")),
            r100(n("perStack") * n("maxStacks")),
            jsn(n("stacks")),
            r100(n("perStack") * n("stacks"))
        ),
        "doughty" => format!(
            "Adds +round(Puncture share x modded Status Chance in percent x 0.1 x {}, one decimal) Critical Multiplier, capped at +50x. Computed from the modded weapon's final Puncture share and total status chance (including mods and stacks), then added flat to the final Critical Multiplier.",
            js_fixed(n("bonus"), 1)
        ),
        "frozenDamageMult" => format!(
            "Deals x{} damage to fully frozen enemies (10 Cold stacks) at rank 5. Rolling to apply Cold around the player is not simulated; the multiplier applies when the target reaches 10 Cold stacks from melee Cold procs (analytic uses the probability of 10 Cold stacks, simulation checks real stacks). Incoming critical damage from freezing is already part of the Cold status curve.",
            jsn(n("mult"))
        ),
        "duplicateCrit" => format!(
            "On Base (yellow, critical tier 1) Critical Hits: {}% chance at rank 5 for the attack to strike a second time, rerolling critical tier and status chance. Modeled as a direct-damage multiplier 1 + chance x P(tier 1) from the current modded crit chance; extra duplicate status rolls and forced-proc exceptions are not separately simulated.",
            r100(n("chance"))
        ),
        "nextShotWeak" => format!(
            "On Weak Point Hit: the next shot deals +{}% damage at rank 5, multiplicative with mods like Serration. Bows only (not crossbows). Modeled as expected next-shot factor 1 + {}% x P(any weak-point pellet in the previous shot) from the Weak point hits setting; first-shot and same-shot multishot edge cases are simplified.",
            r100(n("bonus")),
            r100(n("bonus"))
        ),
        "killStacks" => {
            let per = n("per");
            let max = n("max");
            let pct = r100(per);
            let total = r100(per * max);
            if b("weakOnly") {
                format!(
                    "+{pct}% damage per Weak Point kill stack (up to {max} stacks = +{total}%), {} s and decay one at a time. Rank 5 passive: +{}% headshot multiplier (additive with other headshot bonuses) and -50% recoil (recoil not modelled). Weak Point kills follow the Weak point hits setting.",
                    jsn(n("dur")),
                    r100(n("headshotBonus")),
                    max = jsn(max)
                )
            } else {
                let rl = n("rl");
                let passive = if rl != 0.0 {
                    format!("; passive +{}% reload speed", r100(rl))
                } else {
                    "; the passive reload bonus needs max rank".to_string()
                };
                format!(
                    "+{pct}% damage per kill stack (up to {max} stacks = +{total}%), {} s timer and decay one at a time{passive}",
                    jsn(n("dur")),
                    max = jsn(max)
                )
            }
        }
        _ => format!("No single-target damage effect."),
    }
}

/// Web `exilusOptions(w, entry)`.
pub fn exilus_options(cat: &WebCatalog, w: &WebWeapon, entry: &Value) -> Vec<Value> {
    cat.family_mods(&family_for(w))
        .iter()
        .filter(|m| m.get("exilus") == Some(&Value::Bool(true)) && applicable(m, entry))
        .cloned()
        .collect()
}

/// Web `exilusInfo(m)`.
pub fn exilus_info(m: Option<&Value>) -> String {
    match m {
        Some(m) => {
            let note = get_str(m, "note").unwrap_or("");
            if note.is_empty() {
                "Utility mod.".to_string()
            } else {
                note.to_string()
            }
        }
        None => String::new(),
    }
}

/// Web `isAdversaryWeapon(name)`.
pub fn is_adversary_weapon(name: &str) -> bool {
    let has_prefix = |prefix: &str| -> bool {
        let Some(rest) = name.strip_prefix(prefix) else {
            return false;
        };
        let mut chars = rest.chars();
        let Some(first) = chars.next() else {
            return false;
        };
        if !first.is_whitespace() {
            return false;
        }
        // `\s+\S`: consume at least one whitespace, then require a non-whitespace char.
        let rest2 = rest.trim_start_matches(char::is_whitespace);
        rest2
            .chars()
            .next()
            .map(|c| !c.is_whitespace())
            .unwrap_or(false)
    };
    has_prefix("Kuva") || has_prefix("Tenet") || has_prefix("Coda") || has_prefix("Dual Coda")
}

/* ---------- context / finish ---------- */

/// Web `buildamod` helper: build options for an arcane state.
pub fn context(cat: &WebCatalog, w: &WebWeapon, idx: usize, state: &BuildState) -> BuildContext {
    let entry = w.entries.get(idx).unwrap_or(&w.entries[0]).clone();
    let mut e = entry;
    if !state.elem_bonus.is_empty() && is_adversary_weapon(&w.name) {
        let mut eb = e.clone();
        let base_dmg = truthy_or(e.get("BaseDamage"), 0.0);
        let cur = truthy_or(eb.get(&state.elem_bonus), 0.0);
        let key = state.elem_bonus.clone();
        set_field_str(&mut eb, &key, js_num_str(cur + base_dmg * 0.6));
        e = eb;
    }
    let inc = apply_incarnon(cat, w, &e, state.inc);
    e = inc.0;
    let evo_rl = inc.1;
    let m = crate::web_engine::calc_entry(&e, &w.slot);
    let base = prepare(&e, &m, &w.slot);
    let fam = family_for(w);
    let modelled: Vec<Value> = cat
        .family_mods(&fam)
        .iter()
        .filter(|x| x.get("modeled") != Some(&Value::Bool(false)))
        .cloned()
        .collect();
    let riven = riven_mod(&state.rv);
    let eligible: Vec<Value> = modelled
        .iter()
        .filter(|x| !state.disabled_mods.contains(mod_name(x)))
        .filter(|x| applicable(x, &e))
        .filter(|x| state.cond || !matches!(x.get("conditional"), Some(Value::Bool(true))))
        .filter(|x| {
            !matches!(x.get("requiresWeakPoint"), Some(Value::Bool(true))) || state.weak > 0.0
        })
        .cloned()
        .collect();
    let max_forced = SLOT_COUNT.saturating_sub(if riven.is_some() { 1 } else { 0 });
    let mut seen: HashSet<String> = HashSet::new();
    let mut forced_names: Vec<String> = Vec::new();
    for raw in state.forced_mods.iter().filter(|s| !s.is_empty()) {
        if seen.insert(raw.clone()) {
            forced_names.push(raw.clone());
            if forced_names.len() >= max_forced {
                break;
            }
        }
    }
    let forced: Vec<Value> = forced_names
        .iter()
        .filter_map(|name| {
            eligible
                .iter()
                .find(|x| mod_name(x) == name.as_str())
                .cloned()
        })
        .collect();
    let mut fixed: Vec<Value> = Vec::new();
    if let Some(r) = riven {
        fixed.push(r);
    }
    fixed.extend(forced);
    let fixed_names: HashSet<String> = fixed.iter().map(|x| mod_name(x).to_string()).collect();
    let lib: Vec<Value> = eligible
        .iter()
        .filter(|x| !fixed_names.contains(mod_name(x)))
        .cloned()
        .collect();
    let passive = if state.cond {
        weapon_passive(&w.name)
    } else {
        None
    };
    let opts = BuildOpts {
        reload: state.reload,
        weak_rate: state.weak / 100.0,
        evo_rl,
        arcane: current_arcane(cat, w, &state.arc, &state.arc_state),
        passive,
        cond: state.cond,
    };
    let t = if state.t != 0.0 { state.t } else { 60.0 };
    BuildContext {
        w: w.clone(),
        e,
        m,
        base,
        fam,
        modelled,
        lib,
        fixed,
        opts,
        enemy: current_enemy(cat, state),
        goal: if state.goal.is_empty() {
            GOAL_DPS.to_string()
        } else {
            state.goal.clone()
        },
        t,
        shield_mech: state.shield_mech,
    }
}

fn better_rate(a: f64, b: f64) -> bool {
    better(&[a], &[b])
}

/// Strict total order for sorting candidate scores (best first). Finite scores compare by exact
/// numeric value (`total_cmp`); NaN sorts last. Using the fuzzy `better_rate` directly as a sort
/// comparator is NOT transitive (two scores within 1e-9 tolerance are "equal" even if a third
/// score separates them), which makes Rust's sort panic with "comparison function does not
/// correctly implement a total order" on large near-tied candidate sets (e.g. shot-damage goals).
fn cmp_rate(a: f64, b: f64) -> std::cmp::Ordering {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => std::cmp::Ordering::Equal,
        (true, false) => std::cmp::Ordering::Greater,
        (false, true) => std::cmp::Ordering::Less,
        (false, false) => b.total_cmp(&a),
    }
}

/// Whether `a` is strictly better than `b` for any goal score (same tolerance as the optimizer).
/// Non-finite reference values (e.g. an initial `-inf` best score) are handled without NaN.
pub fn score_better(a: f64, b: f64) -> bool {
    if !a.is_finite() {
        return false;
    }
    if !b.is_finite() {
        return a > b;
    }
    better_rate(a, b)
}

fn opts_with_enemy(opts: &Value, enemy: &Value) -> Value {
    let mut o2 = opts.clone();
    if let Some(m) = o2.as_object_mut() {
        m.insert(
            "faction".to_string(),
            enemy.get("bonusGroup").cloned().unwrap_or(Value::Null),
        );
        m.insert(
            "weakMult".to_string(),
            enemy.get("weakMult").cloned().unwrap_or(Value::from(3.0)),
        );
    }
    o2
}

/// Strips the stack/conditional part of a mod for the cold first-shot profile while keeping
/// its unconditional (always active) bonus. Galvanized mods keep their base value; any other
/// conditional mod is inactive before its condition is met.
fn cold_mod(m: &Value) -> Value {
    if m.get("conditional").and_then(Value::as_bool) != Some(true) {
        return m.clone();
    }
    let mut c = m.clone();
    let name = get_str(m, "name").unwrap_or("");
    let set = |c: &mut Value, key: &str, val: Option<f64>| {
        if let Some(o) = c.as_object_mut() {
            match val {
                Some(v) => {
                    o.insert(key.to_string(), Value::from(v));
                }
                None => {
                    o.remove(key);
                }
            }
        }
    };
    match name {
        "Galvanized Chamber" => set(&mut c, "ms", Some(0.8)),
        "Galvanized Hell" => set(&mut c, "ms", Some(1.1)),
        "Galvanized Diffusion" => set(&mut c, "ms", Some(1.1)),
        "Galvanized Scope" | "Galvanized Crosshairs" => set(&mut c, "cc", Some(1.2)),
        "Galvanized Steel" => set(&mut c, "cd", None),
        "Galvanized Elementalist" => set(&mut c, "sc", Some(0.8)),
        "Galvanized Shot" | "Galvanized Aptitude" | "Galvanized Savvy" => {
            set(&mut c, "dmgPerStatus", None)
        }
        _ => {
            if let Some(o) = c.as_object_mut() {
                for k in [
                    "dmg",
                    "cc",
                    "cd",
                    "ms",
                    "sc",
                    "fr",
                    "frBow",
                    "rl",
                    "mag",
                    "sdmg",
                    "dmgPerStatus",
                    "elem",
                    "element",
                    "fdmg",
                    "wpd",
                    "wpcc",
                    "impact",
                    "puncture",
                    "slash",
                    "dur",
                    "flatBase",
                    "punctureStacks",
                    "procConvert",
                    "forceProc",
                ] {
                    o.remove(k);
                }
            }
        }
    }
    c
}

/// Cold-start options: conditionals off (no Gladiator set stacks) and stack/on-hit arcane kinds
/// removed. Explicit arcane-slot toggles chosen by the user (energy, buffs, etc.) are kept.
fn cold_opts(o2: &Value) -> Value {
    let mut v = o2.clone();
    if let Some(o) = v.as_object_mut() {
        o.insert("cond".to_string(), Value::Bool(false));
        let kind = o
            .get("arcane")
            .and_then(|a| a.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if matches!(
            kind.as_str(),
            "killStacks"
                | "critStacks"
                | "flareStacks"
                | "procStacks"
                | "crux"
                | "chipflip"
                | "nextShotWeak"
                | "encumber"
                | "randomStatus"
                | "punctureCold"
                | "flatOnProc"
                | "ammoEfficiency"
                | "conditionalReload"
        ) {
            o.insert("arcane".to_string(), Value::Null);
        }
    }
    v
}

fn configure_cold(base: &PreparedBase, ord: &[Value], o2: &Value) -> Config {
    let cold: Vec<Value> = ord.iter().map(cold_mod).collect();
    let copts = cold_opts(o2);
    configure(base, &cold, &copts)
}

fn cold_mod_cow(m: &Value) -> std::borrow::Cow<'_, Value> {
    if m.get("conditional").and_then(Value::as_bool) != Some(true) {
        std::borrow::Cow::Borrowed(m)
    } else {
        std::borrow::Cow::Owned(cold_mod(m))
    }
}

fn configure_cold_refs(base: &PreparedBase, ord: &[&Value], o2: &Value, keep_mods: bool) -> Config {
    let cold: Vec<std::borrow::Cow<'_, Value>> = ord.iter().map(|m| cold_mod_cow(m)).collect();
    let refs: Vec<&Value> = cold.iter().map(|c| c.as_ref()).collect();
    let copts = cold_opts(o2);
    if keep_mods {
        configure_refs(base, &refs, &copts)
    } else {
        configure_score(base, &refs, &copts)
    }
}

fn score_ordering(
    base: &PreparedBase,
    ord: &[&Value],
    enemy: &Value,
    env: &Value,
    kind: GoalKind,
    o2: &Value,
) -> f64 {
    match kind {
        GoalKind::Ttk => {
            let cfg = configure_score(base, ord, o2);
            engage(&cfg, enemy, env).rate
        }
        GoalKind::TtkDirect => {
            let cfg = configure_score(base, ord, o2);
            engage_direct(&cfg, enemy, env).rate
        }
        GoalKind::ShotFull => {
            let cfg = configure_score(base, ord, o2);
            shot_damage_full(&cfg, enemy).effective(enemy)
        }
        GoalKind::PelletFull => {
            let cfg = configure_score(base, ord, o2);
            shot_damage_pellet(&cfg, enemy).effective(enemy)
        }
        GoalKind::ShotCold => {
            let cfg = configure_cold_refs(base, ord, o2, false);
            shot_damage_cold(&cfg, enemy).effective(enemy)
        }
        GoalKind::PelletCold => {
            let cfg = configure_cold_refs(base, ord, o2, false);
            shot_damage_pellet_cold(&cfg, enemy).effective(enemy)
        }
    }
}

/// Objective value of a fixed set of mods for any goal (best element ordering), reusing a
/// precomputed `opts_with_enemy` object. Accepts owned mods or references (`&Value`).
pub(crate) fn score_for_goal_refs<M: ModValue>(
    base: &PreparedBase,
    mods: &[M],
    enemy: &Value,
    env: &Value,
    kind: GoalKind,
    o2: &Value,
) -> f64 {
    let mut best: Option<f64> = None;
    let mut refs: Vec<&Value> = Vec::with_capacity(mods.len());
    for ord in ordering_indices(mods, Some(base)) {
        refs.clear();
        refs.extend(ord.iter().map(|&i| mods[i].val()));
        let sc = score_ordering(base, &refs, enemy, env, kind, o2);
        let is_better = match best {
            None => true,
            Some(b) => better_rate(sc, b),
        };
        if is_better {
            best = Some(sc);
        }
    }
    best.unwrap_or(0.0)
}

/// Objective value of a fixed set of mods for any goal (best element ordering). For TTK it is
/// `rate = 1 / TTK`; for the shot goals it is the effective damage of one trigger pull against
/// the enemy's current outer layer.
pub fn score_for_goal(
    base: &PreparedBase,
    mods: &[Value],
    enemy: &Value,
    env: &Value,
    goal: &str,
    opts: &Value,
) -> f64 {
    let o2 = opts_with_enemy(opts, enemy);
    score_for_goal_refs(base, mods, enemy, env, goal_kind(goal), &o2)
}

/// Direct damage of one trigger pull (or one pellet with `GOAL_PELLET`) for a fixed set of mods
/// (best element ordering) under a shot goal. `GOAL_SHOT_COLD` uses the cold first shot;
/// `GOAL_PELLET` uses the full-stack per-pellet profile; any other goal falls back to the
/// full-stack per-shot profile.
pub fn evaluate_shot(
    base: &PreparedBase,
    mods: &[Value],
    enemy: &Value,
    goal: &str,
    opts: &Value,
) -> ShotDamage {
    let o2 = opts_with_enemy(opts, enemy);
    let kind = goal_kind(goal);
    let mut best: Option<ShotDamage> = None;
    let mut best_score = f64::NEG_INFINITY;
    let mut refs: Vec<&Value> = Vec::with_capacity(mods.len());
    for ord in ordering_indices(mods, Some(base)) {
        refs.clear();
        refs.extend(ord.iter().map(|&i| &mods[i]));
        let d = match kind {
            GoalKind::ShotCold => {
                let cfg = configure_cold_refs(base, &refs, &o2, false);
                shot_damage_cold(&cfg, enemy)
            }
            GoalKind::PelletFull => {
                let cfg = configure_score(base, &refs, &o2);
                shot_damage_pellet(&cfg, enemy)
            }
            GoalKind::PelletCold => {
                let cfg = configure_cold_refs(base, &refs, &o2, false);
                shot_damage_pellet_cold(&cfg, enemy)
            }
            _ => {
                let cfg = configure_score(base, &refs, &o2);
                shot_damage_full(&cfg, enemy)
            }
        };
        let sc = d.effective(enemy);
        if best.is_none() || sc > best_score {
            best_score = sc;
            best = Some(d);
        }
    }
    best.unwrap_or_default()
}

/// Web `fight.evaluateBuild(base, mods, enemy, env, goal, opts)`.
///
/// `score` is the objective value for `goal`: `rate = 1 / TTK` for the TTK goal, or the
/// effective damage of one trigger pull for the shot goals. `cfg` and `ev` always describe
/// the chosen build under the standard full-stack analytic engine (useful as reference/display
/// even when the goal is a shot objective).
pub fn evaluate_build(
    base: &PreparedBase,
    mods: &[Value],
    enemy: &Value,
    env: &Value,
    goal: &str,
    opts: &Value,
) -> BestBuild {
    let o2 = opts_with_enemy(opts, enemy);
    let kind = goal_kind(goal);
    let mut refs: Vec<&Value> = Vec::with_capacity(mods.len());
    if kind == GoalKind::Ttk || kind == GoalKind::TtkDirect {
        let direct = kind == GoalKind::TtkDirect;
        // (cfg, ev, score, ordering indices)
        let mut best: Option<(
            Config,
            crate::web_engine::fight::EngageResult,
            f64,
            Vec<usize>,
        )> = None;
        for ord in ordering_indices(mods, Some(base)) {
            refs.clear();
            refs.extend(ord.iter().map(|&i| &mods[i]));
            let cfg = configure_score(base, &refs, &o2);
            let ev = if direct {
                engage_direct(&cfg, enemy, env)
            } else {
                engage(&cfg, enemy, env)
            };
            let sc = ev.rate;
            let is_better = match &best {
                None => true,
                Some(b) => better_rate(sc, b.2),
            };
            if is_better {
                best = Some((cfg, ev, sc, ord));
            }
        }
        if let Some((mut cfg, ev, score, ord)) = best {
            let mods_owned: Vec<Value> = ord.iter().map(|&i| mods[i].clone()).collect();
            cfg.mods = mods_owned.clone();
            return BestBuild {
                cfg,
                ev,
                score,
                mods: mods_owned,
            };
        }
        refs.clear();
        refs.extend(mods.iter());
        let mut cfg = configure_score(base, &refs, &o2);
        cfg.mods = mods.to_vec();
        let ev = if direct {
            engage_direct(&cfg, enemy, env)
        } else {
            engage(&cfg, enemy, env)
        };
        let sc = ev.rate;
        return BestBuild {
            cfg,
            ev,
            score: sc,
            mods: mods.to_vec(),
        };
    }
    let mut best: Option<(f64, Vec<usize>)> = None;
    for ord in ordering_indices(mods, Some(base)) {
        refs.clear();
        refs.extend(ord.iter().map(|&i| &mods[i]));
        let sc = score_ordering(base, &refs, enemy, env, kind, &o2);
        let is_better = match &best {
            None => true,
            Some((b, _)) => better_rate(sc, *b),
        };
        if is_better {
            best = Some((sc, ord));
        }
    }
    let (score, ord) = best.unwrap_or_else(|| (0.0, (0..mods.len()).collect()));
    refs.clear();
    refs.extend(ord.iter().map(|&i| &mods[i]));
    let mods_owned: Vec<Value> = ord.iter().map(|&i| mods[i].clone()).collect();
    let mut cfg = configure_refs(base, &refs, &o2);
    if cfg.mods.is_empty() && !mods_owned.is_empty() {
        cfg.mods = mods_owned.clone();
    }
    let ev = engage(&cfg, enemy, env);
    BestBuild {
        cfg,
        ev,
        score,
        mods: mods_owned,
    }
}

fn env_for_context(ctx: &BuildContext) -> Value {
    json!({
        "T": if ctx.t != 0.0 { ctx.t } else { 60.0 },
        "shieldMech": ctx.shield_mech,
    })
}

/// Web `finish(ctx, chosen, exh = null)`.
pub fn finish(
    _cat: &WebCatalog,
    ctx: &BuildContext,
    chosen: &[Value],
    exh: Option<ExhaustiveInfo>,
) -> BuildResult {
    let env = env_for_context(ctx);
    let opts = ctx.opts.to_json();
    let built = evaluate_build(&ctx.base, chosen, &ctx.enemy, &env, &ctx.goal, &opts);
    let stock_opts = ctx.opts.without_arcane();
    let stock = evaluate_build(&ctx.base, &[], &ctx.enemy, &env, &ctx.goal, &stock_opts);
    // Baseline with every status source stripped.
    let mut no_procs = built.cfg.clone();
    no_procs.lam_t = [0.0; 18];
    no_procs.lam_nat = [0.0; 18];
    no_procs.lam_extra = [0.0; 18];
    no_procs.base_extra = [0.0; 18];
    no_procs.forced_crit.clear();
    no_procs.conv_per_hit.clear();
    no_procs.conv = built.cfg.conv.as_ref().map(|c| {
        let mut x = c.clone();
        x.chance = 0.0;
        x
    });
    no_procs.tau_active = false;
    let ev_none = engage(&no_procs, &ctx.enemy, &env);
    let ev_no_arc = if ctx.opts.arcane.is_some() {
        Some(evaluate_build(&ctx.base, chosen, &ctx.enemy, &env, &ctx.goal, &stock_opts).ev)
    } else {
        None
    };
    let mut contrib: BTreeMap<String, f64> = BTreeMap::new();
    for k in TYPES {
        let idx = sim::ti(k);
        if built.cfg.lam_t[idx] > 1e-6 {
            let cfg_without = without(&built.cfg, k);
            let r0 = engage(&cfg_without, &ctx.enemy, &env).rate;
            let v = if r0 > 0.0 {
                built.ev.rate / r0 - 1.0
            } else {
                0.0
            };
            contrib.insert(k.to_string(), v);
        }
    }
    let armor = get_num(&ctx.enemy, "armor");
    let steady = evaluate(
        &built.cfg,
        &json!({"armor": armor, "T": 60.0, "steps": 48.0, "detail": true}),
    );
    let opts_full = opts_with_enemy(&opts, &ctx.enemy);
    let shot_full = shot_damage_full(&built.cfg, &ctx.enemy);
    let shot_pellet = shot_damage_pellet(&built.cfg, &ctx.enemy);
    let shot_cold = {
        let ord = built.mods.clone();
        let cfg_cold = configure_cold(&ctx.base, &ord, &opts_full);
        shot_damage_cold(&cfg_cold, &ctx.enemy)
    };
    let shot_pellet_cold = {
        let ord = built.mods.clone();
        let cfg_cold = configure_cold(&ctx.base, &ord, &opts_full);
        shot_damage_pellet_cold(&cfg_cold, &ctx.enemy)
    };
    BuildResult {
        w: ctx.w.clone(),
        e: ctx.e.clone(),
        m: ctx.m.clone(),
        base: ctx.base.clone(),
        modelled: ctx.modelled.clone(),
        lib: ctx.lib.clone(),
        chosen: built.mods.clone(),
        built,
        stock,
        ev_none,
        ev_no_arc,
        contrib,
        steady,
        enemy: ctx.enemy.clone(),
        fam: ctx.fam.clone(),
        exh,
        opts: ctx.opts.clone(),
        shield_mech: ctx.shield_mech,
        t: ctx.t,
        goal: ctx.goal.clone(),
        shot_full,
        shot_cold,
        shot_pellet,
        shot_pellet_cold,
    }
}

/// Convenience: analytic + deterministic + Monte Carlo results for the chosen build.
///
/// Defaults mirror the web UI: deterministic `engageDiscrete` with `T = ctx.t` and shield switch;
/// Monte Carlo `fightSim` over `t` seconds with 120 runs (60 when `t >= 120`) and seed 1.
pub fn analyze(
    result: &BuildResult,
    t: Option<f64>,
    runs: Option<usize>,
    seed: Option<u32>,
) -> BuildAnalysis {
    let t0 = Instant::now();
    let t = t.unwrap_or(result.t).max(1.0);
    let armor = get_num(&result.enemy, "armor");
    let analytic = evaluate(
        &result.built.cfg,
        &json!({"armor": armor, "T": 60.0, "steps": 48.0, "detail": true}),
    );
    let det_env = json!({"shieldMech": result.shield_mech});
    let deterministic = engage_discrete(&result.built.cfg, &result.enemy, &det_env);
    let runs = runs.unwrap_or(if t >= 120.0 { 60 } else { 120 });
    let mc_env = json!({"T": t, "shieldMech": result.shield_mech});
    let monte_carlo = fight_sim(
        &result.built.cfg,
        &result.enemy,
        &mc_env,
        runs,
        seed.unwrap_or(1),
    );
    BuildAnalysis {
        analytic,
        deterministic,
        monte_carlo,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    }
}

/* ---------- optimize ---------- */

#[derive(Debug, Clone)]
struct State {
    mods: Vec<Value>,
    score: f64,
}

struct OrderedStates {
    index: HashMap<String, usize>,
    vals: Vec<State>,
}

impl OrderedStates {
    fn new() -> Self {
        Self {
            index: HashMap::new(),
            vals: Vec::new(),
        }
    }
    fn set(&mut self, k: String, st: State) {
        if let Some(&i) = self.index.get(&k) {
            self.vals[i] = st;
        } else {
            self.index.insert(k, self.vals.len());
            self.vals.push(st);
        }
    }
    fn into_sorted(mut self) -> Vec<State> {
        self.vals.sort_by(|a, b| cmp_rate(a.score, b.score));
        self.vals
    }
}

#[derive(Debug, Clone)]
struct DiscEntry {
    ord: Vec<Value>,
    cfg: Config,
    #[allow(dead_code)]
    ev: DiscreteResult,
    score: f64,
}

struct Optimizer<'a> {
    fixed: &'a [Value],
    env_fine: Value,
    env_coarse: Value,
    base: &'a PreparedBase,
    enemy: &'a Value,
    kind: GoalKind,
    opts_json: &'a Value,
    /// Cached `opts_with_enemy(opts_json, enemy)` for scoring.
    o2: Value,
    max_el: usize,
    slots_free: usize,
    lib_pool: Vec<Value>,
}

impl<'a> Optimizer<'a> {
    fn dedupe_key(mods: &[Value]) -> String {
        let mut names: Vec<&str> = mods.iter().map(mod_name).collect();
        names.sort();
        names.join("\u{0001}")
    }

    /// Pure score of `mods` (+ fixed) without memoization, safe to call in parallel.
    fn score_direct(&self, mods: &[Value], coarse: bool) -> f64 {
        let mut refs: Vec<&Value> = Vec::with_capacity(self.fixed.len() + mods.len());
        refs.extend(self.fixed.iter());
        refs.extend(mods.iter());
        let env = if coarse {
            &self.env_coarse
        } else {
            &self.env_fine
        };
        score_for_goal_refs(self.base, &refs, self.enemy, env, self.kind, &self.o2)
    }

    fn expand_beam(&self, seed: &[Value], width: usize, target: usize) -> Vec<State> {
        let mut beam: Vec<State> = vec![State {
            mods: seed.to_vec(),
            score: self.score_direct(seed, false),
        }];
        while !beam.is_empty() && beam[0].mods.len() < target {
            let mut next = OrderedStates::new();
            // States already at the target length are carried over untouched (later duplicates
            // overwrite earlier ones, as in the sequential `next.set` loop).
            for st in &beam {
                if st.mods.len() >= target {
                    next.set(Self::dedupe_key(&st.mods), st.clone());
                }
            }
            let mut seen: HashSet<String> = next.index.keys().cloned().collect();
            let mut cand_mods: Vec<Vec<Value>> = Vec::new();
            for st in &beam {
                if st.mods.len() >= target {
                    continue;
                }
                for cand in &self.lib_pool {
                    if st.mods.iter().any(|x| mod_name(x) == mod_name(cand))
                        || conflicts(cand, &st.mods)
                    {
                        continue;
                    }
                    if is_elem_mod(cand) && elem_count(&st.mods) + 1 > self.max_el {
                        continue;
                    }
                    let mut mods = st.mods.clone();
                    mods.push(cand.clone());
                    let k = Self::dedupe_key(&mods);
                    if seen.contains(&k) {
                        continue;
                    }
                    seen.insert(k);
                    cand_mods.push(mods);
                }
            }
            let scored: Vec<(Vec<Value>, f64)> = cand_mods
                .into_par_iter()
                .map(|mods| {
                    let sc = self.score_direct(&mods, false);
                    (mods, sc)
                })
                .collect();
            for (mods, sc) in scored {
                let k = Self::dedupe_key(&mods);
                next.set(k, State { mods, score: sc });
            }
            if next.vals.is_empty() {
                break;
            }
            let mut sorted = next.into_sorted();
            sorted.truncate(width);
            beam = sorted;
        }
        beam
    }

    fn polish(&self, input: &[Value], cur: f64) -> State {
        let mut chosen = input.to_vec();
        let mut cur_score = cur;
        for _round in 0..4 {
            let mut improved = false;
            for i in 0..chosen.len() {
                let mut best_swap: Option<Value> = None;
                let mut swap_score = cur_score;
                let ignore_name = mod_name(&chosen[i]).to_string();
                for cand in &self.lib_pool {
                    if chosen.iter().any(|x| mod_name(x) == mod_name(cand)) {
                        continue;
                    }
                    if conflicts_ignore(cand, &chosen, Some(&ignore_name)) {
                        continue;
                    }
                    let mut trial = chosen.clone();
                    trial[i] = cand.clone();
                    if elem_count(&trial) > self.max_el {
                        continue;
                    }
                    let sc2 = self.score_direct(&trial, false);
                    if better_rate(sc2, swap_score) {
                        best_swap = Some(cand.clone());
                        swap_score = sc2;
                    }
                }
                if let Some(bs) = best_swap {
                    chosen[i] = bs;
                    cur_score = swap_score;
                    improved = true;
                }
            }
            if chosen.len() < self.slots_free {
                let beam = self.expand_beam(&chosen, 2, self.slots_free);
                if let Some(f) = beam.first() {
                    if better_rate(f.score, cur_score) {
                        chosen = f.mods.clone();
                        cur_score = f.score;
                        improved = true;
                    }
                }
            }
            if !improved {
                break;
            }
        }
        State {
            mods: chosen,
            score: cur_score,
        }
    }

    fn pair_polish(&self, input: &[Value], cur: f64) -> State {
        let mut chosen = input.to_vec();
        let mut best = cur;
        for _round in 0..2 {
            let mut improved = false;
            'outer: for i in 0..chosen.len() {
                for j in (i + 1)..chosen.len() {
                    let seed: Vec<Value> = chosen
                        .iter()
                        .enumerate()
                        .filter(|(k, _)| *k != i && *k != j)
                        .map(|(_, m)| m.clone())
                        .collect();
                    let beam = self.expand_beam(&seed, 2, self.slots_free);
                    if let Some(top) = beam.first() {
                        if better_rate(top.score, best) {
                            chosen = top.mods.clone();
                            best = top.score;
                            improved = true;
                            break 'outer;
                        }
                    }
                }
            }
            if !improved {
                break;
            }
        }
        State {
            mods: chosen,
            score: best,
        }
    }

    /// Deterministic multi-kill screen (`engage_discrete`) for one candidate, as a pure function
    /// so `optimize` can screen all finalists in parallel.
    fn discrete_entries(&self, mods: &[Value]) -> Vec<DiscEntry> {
        let mut screen_env = self.env_fine.clone();
        if let Some(o) = screen_env.as_object_mut() {
            o.insert("maxKills".to_string(), Value::from(10.0));
            o.insert("warmupKills".to_string(), Value::from(5.0));
        }
        let mut combined: Vec<&Value> = Vec::with_capacity(self.fixed.len() + mods.len());
        combined.extend(self.fixed.iter());
        combined.extend(mods.iter());
        let mut entries: Vec<DiscEntry> = Vec::new();
        for ord in ordering_indices(&combined, Some(self.base)) {
            let refs: Vec<&Value> = ord.iter().map(|&i| combined[i]).collect();
            let cfg = configure_score(self.base, &refs, self.opts_json);
            let ev = engage_discrete(&cfg, self.enemy, &screen_env);
            let score = ev.rate;
            let ord_vals: Vec<Value> = ord.iter().map(|&i| combined[i].clone()).collect();
            entries.push(DiscEntry {
                ord: ord_vals,
                cfg,
                ev,
                score,
            });
        }
        entries.sort_by(|a, b| cmp_rate(a.score, b.score));
        entries
    }
}

/// Exact port of `optimize(ctx, lib, env = {}, flags = {})`.
///
/// `env` is mutated exactly like the TS reference (`env.T` defaults to `ctx.T || 60`,
/// `env.shieldMech` defaults to `ctx.shieldMech`). `thorough` mirrors `flags.thorough`.
pub fn optimize(ctx: &BuildContext, lib: &[Value], env: &mut Value, thorough: bool) -> Vec<Value> {
    optimize_with_live(ctx, lib, env, thorough, &mut |_| {})
}

/// Like [`optimize`], emitting a [`LiveBuild`] snapshot at each optimization milestone
/// (analytic beam, fine re-score, polish, discrete screen and final Monte Carlo leader).
pub fn optimize_with_live<L: FnMut(LiveBuild)>(
    ctx: &BuildContext,
    lib: &[Value],
    env: &mut Value,
    thorough: bool,
    on_live: &mut L,
) -> Vec<Value> {
    if !env.is_object() {
        *env = json!({});
    }
    let ctx_t = if ctx.t != 0.0 { ctx.t } else { 60.0 };
    if get_num(env, "T") == 0.0 {
        if let Some(o) = env.as_object_mut() {
            o.insert("T".to_string(), Value::from(ctx_t));
        }
    }
    if matches!(env.get("shieldMech"), None | Some(Value::Null)) {
        if let Some(o) = env.as_object_mut() {
            o.insert("shieldMech".to_string(), Value::Bool(ctx.shield_mech));
        }
    }
    let fixed = &ctx.fixed;
    let slots_free = SLOT_COUNT.saturating_sub(fixed.len());
    let max_el = MAX_ELEMENTS.saturating_sub(elem_count(fixed));
    let lib_pool: Vec<Value> = lib
        .iter()
        .filter(|m| !fixed.iter().any(|f| conflicts(m, std::slice::from_ref(f))))
        .cloned()
        .collect();
    let opts_json = ctx.opts.to_json();
    let o2 = opts_with_enemy(&opts_json, &ctx.enemy);
    let env_fine = env.clone();
    let mut env_coarse = env_fine.clone();
    if let Some(o) = env_coarse.as_object_mut() {
        o.insert("T".to_string(), Value::from(ctx_t));
        o.insert("coarse".to_string(), Value::Bool(true));
    }
    let opt = Optimizer {
        fixed,
        env_fine,
        env_coarse,
        base: &ctx.base,
        enemy: &ctx.enemy,
        kind: goal_kind(&ctx.goal),
        opts_json: &opts_json,
        o2,
        max_el,
        slots_free,
        lib_pool,
    };
    let goal_key = if ctx.goal.is_empty() {
        GOAL_DPS.to_string()
    } else {
        ctx.goal.clone()
    };
    let fixed_names: Vec<String> = fixed.iter().map(|m| mod_name(m).to_string()).collect();
    let live_free =
        |on_live: &mut L, phase: &'static str, free: &[Value], score: f64, provisional: bool| {
            let mut names = fixed_names.clone();
            names.extend(free.iter().map(|m| mod_name(m).to_string()));
            on_live(LiveBuild {
                phase,
                mods: names,
                score,
                goal: goal_key.clone(),
                provisional,
            });
        };
    let live_full =
        |on_live: &mut L, phase: &'static str, full: &[Value], score: f64, provisional: bool| {
            let names: Vec<String> = full.iter().map(|m| mod_name(m).to_string()).collect();
            on_live(LiveBuild {
                phase,
                mods: names,
                score,
                goal: goal_key.clone(),
                provisional,
            });
        };

    let shot_goal = goal_kind(&ctx.goal) != GoalKind::Ttk;
    let beam_width = match (shot_goal, thorough) {
        (true, true) => 64,
        (true, false) => 32,
        (false, true) => 48,
        (false, false) => 20,
    };
    let final_width = match (shot_goal, thorough) {
        (true, true) => 96,
        (true, false) => 48,
        (false, true) => 80,
        (false, false) => 32,
    };

    // Main beam: keep every single and every pair, then W partial builds per following slot.
    let mut beam: Vec<State> = vec![State {
        mods: Vec::new(),
        score: opt.score_direct(&[], true),
    }];
    for step in 1..=slots_free {
        if beam.is_empty() {
            break;
        }
        // Generate the unique candidate sets in beam × pool order (first occurrence wins), then
        // score them in parallel and insert them in that same order.
        let mut seen: HashSet<String> = HashSet::new();
        let mut cand_mods: Vec<Vec<Value>> = Vec::new();
        for st in &beam {
            for cand in &opt.lib_pool {
                if st.mods.iter().any(|x| mod_name(x) == mod_name(cand))
                    || conflicts(cand, &st.mods)
                {
                    continue;
                }
                if is_elem_mod(cand) && elem_count(&st.mods) + 1 > max_el {
                    continue;
                }
                let mut mods = st.mods.clone();
                mods.push(cand.clone());
                let k = Optimizer::dedupe_key(&mods);
                if seen.contains(&k) {
                    continue;
                }
                seen.insert(k);
                cand_mods.push(mods);
            }
        }
        let scored: Vec<(Vec<Value>, f64)> = cand_mods
            .into_par_iter()
            .map(|mods| {
                let sc = opt.score_direct(&mods, true);
                (mods, sc)
            })
            .collect();
        let mut next = OrderedStates::new();
        for (mods, sc) in scored {
            let k = Optimizer::dedupe_key(&mods);
            next.set(k, State { mods, score: sc });
        }
        if next.vals.is_empty() {
            break;
        }
        let sorted = next.into_sorted();
        let keep = if step == 1 || step == slots_free {
            if step == 1 && slots_free > 1 {
                sorted.len()
            } else {
                final_width
            }
        } else {
            beam_width
        };
        beam = sorted.into_iter().take(keep).collect();
    }
    if let Some(b) = beam.first() {
        live_free(on_live, "Haz analítico", &b.mods, b.score, true);
    }

    // Re-score more finalists with the accurate continuous model before polishing.
    let fine_scored: Vec<State> = {
        let mut v: Vec<State> = beam
            .iter()
            .take(final_width)
            .map(|c| State {
                mods: c.mods.clone(),
                score: 0.0,
            })
            .collect();
        v.par_iter_mut().for_each(|s| {
            s.score = opt.score_direct(&s.mods, false);
        });
        v.sort_by(|a, b| cmp_rate(a.score, b.score));
        v
    };
    if let Some(b) = fine_scored.first() {
        live_free(on_live, "Re-score fino", &b.mods, b.score, true);
    }
    let single_polish = (if shot_goal {
        if thorough { 32 } else { 24 }
    } else if thorough {
        24
    } else {
        16
    })
    .min(fine_scored.len());
    let fine_keep: Vec<State> = fine_scored.iter().take(single_polish).cloned().collect();

    // Single-mod rise/fall polish on every shortlisted finalist (in parallel).
    let mut polished: Vec<State> = fine_keep
        .par_iter()
        .map(|c| opt.polish(&c.mods, c.score))
        .collect();
    polished.sort_by(|a, b| cmp_rate(a.score, b.score));
    if let Some(b) = polished.first() {
        live_free(on_live, "Pulido", &b.mods, b.score, true);
    }

    // Pair moves on the best candidate.
    if let Some(first) = polished.first().cloned() {
        let pp = opt.pair_polish(&first.mods, first.score);
        if better_rate(pp.score, first.score) {
            let mut rest: Vec<State> = polished.iter().skip(1).cloned().collect();
            let mut new_polished = vec![pp];
            new_polished.append(&mut rest);
            new_polished.sort_by(|a, b| cmp_rate(a.score, b.score));
            polished = new_polished;
            if let Some(best) = polished.first().cloned() {
                let again = opt.polish(&best.mods, best.score);
                if better_rate(again.score, best.score) {
                    polished[0] = again;
                }
            }
        }
    }

    // Precision final: deterministic multi-kill screen + adaptive Monte Carlo race (TTK goal).
    // Shot goals are exact, instantaneous functions of the configured build, so the best
    // polished candidate is already the final answer; no simulation is needed.
    let final_ord: Vec<Value> = if shot_goal {
        let mut v = fixed.to_vec();
        if let Some(p) = polished.first() {
            v.extend(p.mods.iter().cloned());
        }
        v
    } else {
        let mut screen_mods: Vec<Vec<Value>> = polished.iter().map(|c| c.mods.clone()).collect();
        let mut screened_keys: HashSet<String> = screen_mods
            .iter()
            .map(|m| Optimizer::dedupe_key(m))
            .collect();
        let extra_stop = fine_scored.len().min(single_polish + 8);
        if single_polish < extra_stop {
            for c in fine_scored.iter().take(extra_stop).skip(single_polish) {
                let k = Optimizer::dedupe_key(&c.mods);
                if screened_keys.insert(k) {
                    screen_mods.push(c.mods.clone());
                }
            }
        }
        let mut screen_entries: Vec<DiscEntry> = screen_mods
            .par_iter()
            .flat_map_iter(|m| opt.discrete_entries(m))
            .collect();
        screen_entries.sort_by(|a, b| cmp_rate(a.score, b.score));
        if let Some(first) = screen_entries.first() {
            live_full(on_live, "Cribado discreto", &first.ord, first.score, true);
        }
        let mut final_ord: Vec<Value> = if let Some(first) = screen_entries.first() {
            first.ord.clone()
        } else {
            let mut v = fixed.to_vec();
            if let Some(p) = polished.first() {
                v.extend(p.mods.iter().cloned());
            }
            v
        };
        let mc_k = (if thorough { 12 } else { 8 }).min(screen_entries.len());
        let picked: Vec<DiscEntry> = screen_entries.iter().take(mc_k).cloned().collect();
        if !picked.is_empty() {
            let cands: Vec<McCandidate> = picked
                .iter()
                .enumerate()
                .map(|(i, e)| McCandidate {
                    id: i,
                    cfg: e.cfg.clone(),
                    t: Some(horizon_for_rate(e.ev.rate)),
                })
                .collect();
            let race = race_monte_carlo(
                &cands,
                &McRaceOptions {
                    enemy: &ctx.enemy,
                    env: Some(&opt.env_fine),
                    initial_runs: Some(24),
                    batch_runs: Some(24),
                    max_runs: Some(192),
                    warmup_kills: Some(5.0),
                    z: Some(2.5),
                    seed: Some(1),
                    t: None,
                },
            );
            if let Some(win) = race.into_iter().find(|r| r.finite && r.samples > 0) {
                final_ord = picked[win.id].ord.clone();
            }
        }
        final_ord
    };
    {
        let refs: Vec<&Value> = final_ord.iter().collect();
        let final_score = score_for_goal_refs(
            &ctx.base,
            &refs,
            &ctx.enemy,
            &opt.env_fine,
            opt.kind,
            &opt.o2,
        );
        live_full(
            on_live,
            if shot_goal {
                "Final"
            } else {
                "Carrera Monte Carlo"
            },
            &final_ord,
            final_score,
            false,
        );
    }
    let final_free: Vec<Value> = final_ord
        .into_iter()
        .filter(|m| !fixed.iter().any(|f| mod_name(f) == mod_name(m)))
        .collect();
    let mut out = fixed.to_vec();
    out.extend(final_free);
    out
}

/// Convenience wrapper: optimize with the default env and `thorough = false`.
pub fn optimize_default(ctx: &BuildContext, lib: &[Value]) -> Vec<Value> {
    let mut env = json!({});
    optimize(ctx, lib, &mut env, false)
}

/* ---------- exhaustive search ---------- */

/// Web `binom(n, k)` (rounded double).
pub fn binom(n: i64, k: i64) -> f64 {
    if k < 0 || k > n || n < 0 {
        return 0.0;
    }
    let mut r = 1.0_f64;
    for i in 1..=k {
        r = r * (n - k + i) as f64 / i as f64;
    }
    js_round(r)
}

#[derive(Debug, Clone)]
pub struct ExhaustiveInfo {
    pub complete: bool,
    pub cancelled: bool,
    pub tested: usize,
    pub pool: usize,
    pub lib: usize,
    pub r: usize,
    pub seconds: f64,
    pub improved: bool,
    pub gain: f64,
    pub full_space: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct ExhaustiveProgress {
    pub tested: usize,
    pub fraction: f64,
    pub elapsed: f64,
    pub eta: Option<f64>,
    pub pool: usize,
    pub lib: usize,
    pub r: usize,
    pub upper: f64,
}

/// Iterates every conflict-free combination of `r` mods from `pool` (at most `max_el` elementals).
pub struct Enumerator {
    pub pool: Vec<Value>,
    pub r: usize,
    pub max_el: i64,
    pub n: usize,
    /// Indices into `pool` of the current combination.
    pub chosen: Vec<usize>,
    pub ptr: Vec<usize>,
    pub depth: i64,
    pub ne: i64,
    started: bool,
    names: Vec<String>,
    excludes: Vec<Vec<String>>,
    is_elem: Vec<bool>,
}

fn excludes_of(m: &Value) -> Vec<String> {
    m.get("excludes")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

impl Enumerator {
    pub fn new(pool: Vec<Value>, r: usize, max_el: i64) -> Self {
        let n = pool.len();
        let names: Vec<String> = pool.iter().map(|m| mod_name(m).to_string()).collect();
        let excludes: Vec<Vec<String>> = pool.iter().map(excludes_of).collect();
        let is_elem: Vec<bool> = pool.iter().map(is_elem_mod).collect();
        Self {
            pool,
            r,
            max_el,
            n,
            chosen: Vec::new(),
            ptr: vec![0],
            depth: 0,
            ne: 0,
            started: false,
            names,
            excludes,
            is_elem,
        }
    }

    /// Next valid combination as pool indices (no JSON cloning).
    pub fn next_indices(&mut self) -> Option<Vec<usize>> {
        if self.started {
            self.depth = self.r as i64 - 1;
            if let Some(last) = self.chosen.pop() {
                if self.is_elem[last] {
                    self.ne -= 1;
                }
            }
            if self.depth >= 0 {
                let d = self.depth as usize;
                if self.ptr.len() <= d {
                    self.ptr.resize(d + 1, 0);
                }
                self.ptr[d] += 1;
            }
        }
        self.started = true;
        while self.depth >= 0 {
            if self.depth == self.r as i64 {
                return Some(self.chosen.clone());
            }
            let d = self.depth as usize;
            let mut j = self.ptr[d] as i64;
            let max_j = self.n as i64 - (self.r as i64 - self.depth);
            let mut placed = false;
            while j <= max_j {
                let ju = j as usize;
                let ok = {
                    let cname = &self.names[ju];
                    let cex = &self.excludes[ju];
                    let mut conflict = false;
                    for &ci in &self.chosen {
                        if cex.iter().any(|x| x == &self.names[ci])
                            || self.excludes[ci].iter().any(|x| x == cname)
                        {
                            conflict = true;
                            break;
                        }
                    }
                    !conflict && !(self.is_elem[ju] && self.ne >= self.max_el)
                };
                if ok {
                    if self.is_elem[ju] {
                        self.ne += 1;
                    }
                    self.chosen.push(ju);
                    if self.ptr.len() <= d + 1 {
                        self.ptr.resize(d + 2, 0);
                    }
                    self.ptr[d] = ju;
                    self.ptr[d + 1] = ju + 1;
                    self.depth += 1;
                    placed = true;
                    break;
                }
                j += 1;
            }
            if !placed {
                self.depth -= 1;
                if self.depth < 0 {
                    return None;
                }
                if let Some(last) = self.chosen.pop() {
                    if self.is_elem[last] {
                        self.ne -= 1;
                    }
                }
                self.ptr[self.depth as usize] += 1;
            }
        }
        None
    }

    /// Next valid combination as cloned mod values (public compatibility API).
    pub fn next_combo(&mut self) -> Option<Vec<Value>> {
        let idx = self.next_indices()?;
        Some(idx.into_iter().map(|i| self.pool[i].clone()).collect())
    }

    pub fn fraction(&self) -> f64 {
        let total = binom(self.n as i64, self.r as i64);
        let mut rank = 0.0;
        let mut prev: i64 = -1;
        for d in 0..self.chosen.len() {
            let ptr_d = self.ptr.get(d).copied().unwrap_or(0) as i64;
            let mut j = prev + 1;
            while j < ptr_d {
                rank += binom(self.n as i64 - 1 - j, self.r as i64 - 1 - d as i64);
                j += 1;
            }
            prev = ptr_d;
        }
        if total != 0.0 {
            (rank / total).min(1.0)
        } else {
            1.0
        }
    }
}

fn consider(top: &mut Vec<State>, combo: &[Value], sc: f64) {
    const TOP: usize = 80;
    if top.len() >= TOP && !better_rate(sc, top[top.len() - 1].score) {
        return;
    }
    top.push(State {
        mods: combo.to_vec(),
        score: sc,
    });
    let mut i = top.len() - 1;
    while i > 0 && better_rate(top[i].score, top[i - 1].score) {
        top.swap(i, i - 1);
        i -= 1;
    }
    if top.len() > TOP {
        top.pop();
    }
}

/// Like [`consider`] but stores pool indices, cloning the mods only if the combo enters `top`.
fn consider_idx(top: &mut Vec<State>, pool: &[Value], idxs: &[usize], sc: f64) {
    const TOP: usize = 80;
    if top.len() >= TOP && !better_rate(sc, top[top.len() - 1].score) {
        return;
    }
    let mods: Vec<Value> = idxs.iter().map(|&i| pool[i].clone()).collect();
    consider(top, &mods, sc);
}

fn emit_exhaustive_live<L: FnMut(LiveBuild)>(
    top: &[State],
    last: &mut Option<f64>,
    fixed_names: &[String],
    goal: &str,
    on_live: &mut L,
) {
    let Some(b) = top.first() else {
        return;
    };
    if last.map_or(true, |s| better_rate(b.score, s)) {
        *last = Some(b.score);
        let mut names = fixed_names.to_vec();
        names.extend(b.mods.iter().map(|m| mod_name(m).to_string()));
        on_live(LiveBuild {
            phase: "Exhaustiva",
            mods: names,
            score: b.score,
            goal: goal.to_string(),
            provisional: true,
        });
    }
}

fn exhaustive_impl<P, C, L>(
    ctx: &BuildContext,
    heur_all: &[Value],
    budget: Budget,
    progress: &mut P,
    on_live: &mut L,
    is_cancelled: &C,
) -> (Vec<Value>, ExhaustiveInfo)
where
    P: FnMut(ExhaustiveProgress),
    C: Fn() -> bool,
    L: FnMut(LiveBuild),
{
    let fixed = &ctx.fixed;
    let slots_free = SLOT_COUNT.saturating_sub(fixed.len());
    let max_el = MAX_ELEMENTS as i64 - elem_count(fixed) as i64;
    let heur_mods: Vec<Value> = heur_all
        .iter()
        .filter(|m| !fixed.iter().any(|f| mod_name(f) == mod_name(m)))
        .cloned()
        .collect();
    let base = &ctx.base;
    let lib = &ctx.lib;
    let enemy = &ctx.enemy;
    let goal = &ctx.goal;
    let opts_json = ctx.opts.to_json();
    let size = slots_free.min(lib.len());
    let combos = budget.combos();
    let mut k = lib.len() as i64;
    while k > size.max(heur_mods.len()) as i64 && binom(k, size as i64) > combos {
        k -= 1;
    }
    let kind = goal_kind(goal);
    // Precompute the enemy-aware opts for both scoring environments (coarse scan and fine
    // refinement) and avoid cloning the mod list on every combination.
    let o2_scan = opts_with_enemy(&opts_json, enemy);
    let o2_fine = o2_scan.clone();
    let ev_score = |mods: &[Value], env: &Value, kind: GoalKind, o2: &Value| -> f64 {
        let mut refs: Vec<&Value> = Vec::with_capacity(fixed.len() + mods.len());
        refs.extend(fixed.iter());
        refs.extend(mods.iter());
        score_for_goal_refs(base, &refs, enemy, env, kind, o2)
    };
    let heur_score = ev_score(&heur_mods, &json!({}), kind, &o2_fine);
    let mut pool: Vec<Value> = heur_mods.clone();
    let mut rest: Vec<Value> = lib
        .iter()
        .filter(|x| !pool.iter().any(|p| mod_name(p) == mod_name(x)))
        .cloned()
        .collect();
    if pool.len() + rest.len() > k as usize {
        let mut ranked: Vec<(Value, f64)> = rest
            .par_iter()
            .map(|cand| {
                let mut best_sc: Option<f64> = None;
                if heur_mods.len() < slots_free && !conflicts(cand, &heur_mods) {
                    let mut trial = heur_mods.clone();
                    trial.push(cand.clone());
                    best_sc = Some(ev_score(&trial, &json!({}), kind, &o2_fine));
                }
                for x in &heur_mods {
                    let ignore = mod_name(x);
                    if conflicts_ignore(cand, &heur_mods, Some(ignore)) {
                        continue;
                    }
                    let mods2: Vec<Value> = heur_mods
                        .iter()
                        .map(|y| {
                            if mod_name(y) == ignore {
                                cand.clone()
                            } else {
                                y.clone()
                            }
                        })
                        .collect();
                    let sc = ev_score(&mods2, &json!({}), kind, &o2_fine);
                    if best_sc.is_none() || better_rate(sc, best_sc.unwrap()) {
                        best_sc = Some(sc);
                    }
                }
                (cand.clone(), best_sc.unwrap_or(-1.0))
            })
            .collect();
        ranked.sort_by(|a, b| cmp_rate(a.1, b.1));
        rest = ranked.into_iter().map(|(m, _)| m).collect();
    }
    let take = k.saturating_sub(pool.len() as i64).max(0) as usize;
    pool.extend(rest.into_iter().take(take));
    let r = size.min(pool.len());
    let upper = binom(pool.len() as i64, r as i64);
    let ev_score_idx = |idxs: &[usize], env: &Value, kind: GoalKind, o2: &Value| -> f64 {
        let mut refs: Vec<&Value> = Vec::with_capacity(fixed.len() + idxs.len());
        refs.extend(fixed.iter());
        refs.extend(idxs.iter().map(|&i| &pool[i]));
        score_for_goal_refs(base, &refs, enemy, env, kind, o2)
    };
    let mut en = Enumerator::new(pool.clone(), r, max_el);
    let scan_env = json!({
        "T": if ctx.t != 0.0 { ctx.t } else { 60.0 },
        "coarse": true,
    });
    let mut top: Vec<State> = Vec::new();
    let mut tested = 0usize;
    let mut cancelled = false;
    let t0 = Instant::now();
    let mut last_ui = Duration::ZERO;
    let goal_key = if ctx.goal.is_empty() {
        GOAL_DPS.to_string()
    } else {
        ctx.goal.clone()
    };
    let fixed_names: Vec<String> = fixed.iter().map(|m| mod_name(m).to_string()).collect();
    let mut last_live_score: Option<f64> = None;
    // Evaluate combinations in parallel batches across all cores (Rayon). The batch is scored
    // with `par_iter`, collected in the original enumeration order and fed to `consider`
    // sequentially, so `top`, ties, progress and the final build are identical to a serial scan.
    // The enumerator yields pool indices, so no mod JSON is cloned on the main thread.
    let batch_size = (rayon::current_num_threads() * 16).clamp(64, 512);
    loop {
        if is_cancelled() {
            cancelled = true;
            break;
        }
        let mut batch: Vec<Vec<usize>> = Vec::with_capacity(batch_size);
        while batch.len() < batch_size {
            match en.next_indices() {
                Some(combo) => batch.push(combo),
                None => break,
            }
        }
        if batch.is_empty() {
            break;
        }
        let exhausted = batch.len() < batch_size;
        let scored: Vec<(Vec<usize>, f64)> = batch
            .into_par_iter()
            .map(|idxs| {
                let sc = ev_score_idx(&idxs, &scan_env, kind, &o2_scan);
                (idxs, sc)
            })
            .collect();
        let n = scored.len();
        for (idxs, sc) in scored {
            consider_idx(&mut top, &pool, &idxs, sc);
        }
        tested += n;
        let now = t0.elapsed();
        if exhausted || now.saturating_sub(last_ui) > Duration::from_millis(200) {
            last_ui = now;
            // `fraction()` looks at the enumerator state; once it is exhausted it returns 0,
            // so the final (possibly partial) batch reports completion directly.
            let f = if exhausted { 1.0 } else { en.fraction() };
            let el = now.as_secs_f64();
            progress(ExhaustiveProgress {
                tested,
                fraction: f,
                elapsed: el,
                eta: if f > 0.002 {
                    Some(el * (1.0 - f) / f)
                } else {
                    None
                },
                pool: pool.len(),
                lib: lib.len(),
                r,
                upper,
            });
            emit_exhaustive_live(&top, &mut last_live_score, &fixed_names, &goal_key, on_live);
        }
    }
    let mut best = State {
        mods: heur_mods,
        score: heur_score,
    };
    let mut improved = false;
    for t in &top {
        let e2 = ev_score(&t.mods, &json!({}), kind, &o2_fine);
        if better_rate(e2, best.score) {
            best = State {
                mods: t.mods.clone(),
                score: e2,
            };
            improved = true;
        }
    }
    let info = ExhaustiveInfo {
        complete: !cancelled && pool.len() == lib.len(),
        cancelled,
        tested,
        pool: pool.len(),
        lib: lib.len(),
        r,
        seconds: t0.elapsed().as_secs_f64(),
        improved,
        gain: if improved {
            (best.score / heur_score - 1.0) * 100.0
        } else {
            0.0
        },
        full_space: binom(lib.len() as i64, size as i64),
    };
    let mut out = fixed.to_vec();
    out.extend(best.mods);
    (out, info)
}

/// Web `startExhaustive` synchronous core (no progress/cancel callbacks).
pub fn run_exhaustive(
    ctx: &BuildContext,
    heur_all: &[Value],
    budget: Budget,
) -> (Vec<Value>, ExhaustiveInfo) {
    let mut progress = |_p: ExhaustiveProgress| {};
    let cancelled = || false;
    let mut live = |_l: LiveBuild| {};
    exhaustive_impl(ctx, heur_all, budget, &mut progress, &mut live, &cancelled)
}

/// Web `startExhaustive` with progress and cancellation callbacks.
pub fn run_exhaustive_with<P, C>(
    ctx: &BuildContext,
    heur_all: &[Value],
    budget: Budget,
    progress: &mut P,
    is_cancelled: &C,
) -> (Vec<Value>, ExhaustiveInfo)
where
    P: FnMut(ExhaustiveProgress),
    C: Fn() -> bool,
{
    let mut live = |_l: LiveBuild| {};
    exhaustive_impl(ctx, heur_all, budget, progress, &mut live, is_cancelled)
}

/// Like [`run_exhaustive_with`], also emitting the provisional best build found so far
/// (at the same throttled cadence as progress) through `on_live`.
pub fn run_exhaustive_live<P, C, L>(
    ctx: &BuildContext,
    heur_all: &[Value],
    budget: Budget,
    progress: &mut P,
    on_live: &mut L,
    is_cancelled: &C,
) -> (Vec<Value>, ExhaustiveInfo)
where
    P: FnMut(ExhaustiveProgress),
    C: Fn() -> bool,
    L: FnMut(LiveBuild),
{
    exhaustive_impl(ctx, heur_all, budget, progress, on_live, is_cancelled)
}

/* ---------- cache key / fx text ---------- */

/// Web `rivenKey(state)`.
pub fn riven_key(state: &BuildState) -> String {
    if !state.rv.on {
        return String::new();
    }
    let mut stats = Map::new();
    for (key, v) in &state.rv.stats {
        stats.insert(key.clone(), Value::String(v.clone()));
    }
    serde_json::to_string(&json!([
        state.rv.el.clone(),
        state.rv.fac.clone(),
        Value::Object(stats)
    ]))
    .unwrap_or_default()
}

fn bool_str(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

/// Web `cacheKey(state)`.
pub fn cache_key(state: &BuildState) -> String {
    let c = &state.custom;
    let arc_state_json = serde_json::to_string(&json!({
        "overcharge": state.arc_state.overcharge,
        "accuracy": state.arc_state.accuracy,
        "akimbo": state.arc_state.akimbo,
        "dauntless": state.arc_state.dauntless,
        "scourge": state.arc_state.scourge,
        "kinshipBuffs": state.arc_state.kinship_buffs,
        "primaryOverchargeActive": state.arc_state.primary_overcharge_active,
        "primaryOverchargeEnergy": state.arc_state.primary_overcharge_energy,
        "warframeArmor": state.arc_state.warframe_armor,
        "vendettaClose": state.arc_state.vendetta_close,
        "fractalResetActive": state.arc_state.fractal_reset_active,
        "meleeExposureStacks": state.arc_state.melee_exposure_stacks,
        "retaliationShields": state.arc_state.retaliation_shields,
        "retaliationOvershields": state.arc_state.retaliation_overshields,
    }))
    .unwrap_or_default();
    let disabled: Vec<String> = {
        let mut v: Vec<String> = state.disabled_mods.iter().cloned().collect();
        v.sort();
        v
    };
    let fields: Vec<String> = vec![
        riven_key(state),
        state.w.as_ref().map(|w| w.key.clone()).unwrap_or_default(),
        state.idx.to_string(),
        state.goal.clone(),
        js_num_str(state.t),
        bool_str(state.shield_mech).to_string(),
        bool_str(state.reload).to_string(),
        js_num_str(state.weak),
        bool_str(state.cond).to_string(),
        state.arc.clone(),
        arc_state_json,
        bool_str(state.auto_arc).to_string(),
        state.elem_bonus.clone(),
        bool_str(state.auto_elem).to_string(),
        if state.exh {
            state.budget.key().to_string()
        } else {
            "quick".to_string()
        },
        js_num_str(state.level),
        bool_str(state.eximus).to_string(),
        bool_str(state.sp).to_string(),
        state
            .inc
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(","),
        state.exilus.clone(),
        state.forced_mods.join(","),
        [
            c.faction.clone(),
            js_num_str(c.health),
            js_num_str(c.shield),
            js_num_str(c.armor),
            js_num_str(c.cap),
            js_num_str(c.base),
        ]
        .join(","),
        disabled.join("|"),
    ];
    fields.join("#")
}

fn add_pct(p: &mut Vec<String>, v: f64, label: &str) {
    if v != 0.0 && !v.is_nan() {
        let sign = if v > 0.0 { '+' } else { '−' };
        let mag = js_round((v * 100.0).abs());
        p.push(format!("{sign}{}% {label}", js_num_str(mag)));
    }
}

/// Web `fxText(m, melee, kinboundActive, sacrificialActive)`.
pub fn fx_text(m: &Value, melee: bool, kinbound_active: bool, sacrificial_active: bool) -> String {
    let mut p: Vec<String> = Vec::new();
    let set = get_str(m, "set").unwrap_or("");
    let kin2 = kinbound_active && set == "Kinbound";
    let sac2 = sacrificial_active && set == "Sacrificial";
    let scale = if kin2 || sac2 { 1.25 } else { 1.0 };
    let faction = get_str(m, "faction").unwrap_or("");
    let fdmg = if kin2 && faction == "Sentient" {
        0.70
    } else if sac2 && faction == "Sentient" {
        0.4125
    } else {
        jfield_num(m, "fdmg")
    };
    let dmg = jfield_num(m, "dmg");
    add_pct(
        &mut p,
        if dmg != 0.0 { dmg * scale } else { 0.0 },
        "base damage",
    );
    let elem = jfield_num(m, "elem");
    if elem != 0.0 {
        let el = get_str(m, "element").unwrap_or("Elemental");
        let sign = if elem > 0.0 { '+' } else { '−' };
        p.push(format!(
            "{sign}{}% {el} damage",
            js_num_str(js_round((elem * 100.0).abs()))
        ));
    }
    add_pct(&mut p, jfield_num(m, "impact"), "Impact damage");
    add_pct(&mut p, jfield_num(m, "puncture"), "Puncture damage");
    add_pct(&mut p, jfield_num(m, "slash"), "Slash damage");
    if let Some(ps) = sim::get_truthy_num(m, "punctureStacks") {
        p.push(format!("+{} max Puncture stacks", js_num_str(ps)));
    }
    add_pct(
        &mut p,
        jfield_num(m, "dmgPerStatus"),
        "direct damage per unique status type",
    );
    let cc = jfield_num(m, "cc");
    add_pct(
        &mut p,
        if cc != 0.0 { cc * scale } else { 0.0 },
        "critical chance",
    );
    add_pct(&mut p, jfield_num(m, "cd"), "critical damage");
    add_pct(&mut p, jfield_num(m, "sc"), "status chance");
    let sdmg = jfield_num(m, "sdmg");
    let sd = if sdmg != 0.0 {
        sdmg
    } else {
        jfield_num(m, "statusDamage")
    };
    add_pct(&mut p, sd, "status damage");
    add_pct(&mut p, jfield_num(m, "dur"), "status duration");
    add_pct(&mut p, jfield_num(m, "ms"), "multishot");
    let fr = jfield_num(m, "fr");
    add_pct(
        &mut p,
        if fr != 0.0 { fr * scale } else { 0.0 },
        if melee { "attack speed" } else { "fire rate" },
    );
    add_pct(&mut p, jfield_num(m, "mag"), "magazine capacity");
    add_pct(&mut p, jfield_num(m, "rl"), "reload speed");
    add_pct(&mut p, jfield_num(m, "wpd"), "weak point damage");
    add_pct(&mut p, jfield_num(m, "wpcc"), "weak point critical chance");
    if fdmg != 0.0 && !faction.is_empty() {
        p.push(format!("×{:.2} damage to {faction}", 1.0 + fdmg));
    }
    if let Some(fp) = m.get("forceProc").filter(|v| v.is_object()) {
        let chance = get_num(fp, "chance");
        let on = get_str(fp, "on").unwrap_or("hit");
        let ty = get_str(fp, "type").unwrap_or("");
        p.push(format!(
            "{}% chance on each {} to force a {} status",
            js_num_str(js_round(chance * 100.0)),
            if on == "crit" { "critical hit" } else { "hit" },
            ty
        ));
    }
    if let Some(pc) = m.get("procConvert").filter(|v| v.is_object()) {
        let chance = get_num(pc, "chance");
        let from = get_str(pc, "from").unwrap_or("");
        let to = get_str(pc, "to").unwrap_or("");
        let slow_chance = pc.get("slowChance");
        let slow_txt = match js_truthy_num(slow_chance) {
            Some(sc) => format!(
                " ({}% below {} fire rate)",
                js_num_str(js_round(sc * 100.0)),
                get_num(pc, "slowBelow")
            ),
            None => String::new(),
        };
        p.push(format!(
            "{}% of {} status procs also apply {}{}",
            js_num_str(js_round(chance * 100.0)),
            from,
            to,
            slow_txt
        ));
    }
    if let Some(locks) = m.get("locks").and_then(Value::as_array) {
        for l in locks {
            if let Some(s) = l.as_str() {
                p.push(match s {
                    "fr" => "fire rate cannot be modified".to_string(),
                    "ms" => "multishot cannot be modified".to_string(),
                    other => format!("{other} cannot be modified"),
                });
            }
        }
    }
    if let Some(cond) = get_str(m, "condition") {
        if !cond.is_empty() {
            p.push(format!("Condition: {cond}"));
        }
    }
    p.join(" · ")
}
