//! Exact port of the webapp analytical engines (`src/engines/sim.ts` and `fight.ts`).
//!
//! This module is intentionally additive: the existing native engine modules are untouched.
//! It exposes the same `prepare` / `configure` / `evaluate` / `engage` pipeline as the
//! TypeScript reference, plus a small embedded-data catalog for configuring from weapon and
//! mod names.

pub mod buff_report;
pub mod combat;
pub mod compare;
pub mod enemy;
pub mod fight;
pub mod marginal;
pub mod model;
pub mod precision;
pub mod sim;

pub use buff_report::{BuffObserved, BuffReportRow, dynamic_buff_report};
pub use combat::{
    BuffExt, DiscreteResult, FightSimResult, ReloadEvent, Rng, Trace, TraceDamage, TraceSummary,
    discrete_once, discrete_sustained, engage_discrete, engage_discrete_once, fight_sim,
    run_fight_sim,
};
pub use compare::{
    CompareLive, CompareResult, CompareSideLive, CompareVerdict, WinnerKind, compare_rivens,
    compare_rivens_with_live, empty_compare_riven, riven_has_stats, verdict_of,
};
pub use fight::{
    EngageResult, LayerParts, Layers, engage, engage_once, layer_rate_parts, layer_rates,
    state_at as fight_state_at,
};
pub use marginal::{
    MarginalEstimate, MarginalProgress, MarginalRunOutput, MarginalStudyOptions, MarginalVariant,
    PairedGain, SteadySummary, marginal_tolerance, paired_gain, run_marginal_study,
    run_marginal_study_exact, run_marginal_study_with, steady_summary,
};
pub use model::{
    BuildAnalysis, BuildContext, BuildOpts, BuildResult, BuildState, EnemyConfig, ExhaustiveInfo,
    ExhaustiveProgress, LiveBuild, RivenState, WebWeapon, analyze, apply_incarnon, arcane_info,
    cache_key, conflicts, context, current_arcane, current_enemy, elem_count, exilus_info,
    exilus_options, finish, forced_mod_choices, forced_mod_options, fx_text, optimize,
    optimize_default, optimize_with_live, riven_mod, run_exhaustive, run_exhaustive_live,
    run_exhaustive_with, set_summary, without,
};
pub use precision::{
    McCandidate, McRaceOptions, McResult, McStats, horizon_for_rate, horizon_for_rate_with,
    race_monte_carlo,
};
pub use sim::{
    Config, EvalResult, PreparedBase, configure, evaluate, orderings, prepare, profile, rates_at,
    weighted_crit_rates,
};

use serde_json::Value;
use std::sync::OnceLock;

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

fn parse_float_opt(s: &str) -> Option<f64> {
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

fn cnum(v: Option<&Value>) -> Option<f64> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => n.as_f64().filter(|x| x.is_finite()),
        Some(Value::String(s)) => {
            if s.is_empty() {
                None
            } else {
                parse_float_opt(s)
            }
        }
        _ => None,
    }
}

fn cfield(e: &Value, key: &str) -> Option<f64> {
    cnum(e.get(key))
}

/// Port of the webapp `calc(entry, slot)`.
pub fn calc_entry(e: &Value, slot: &str) -> Value {
    let melee = slot == "Melee";
    let cc = cfield(e, "CritChance").unwrap_or(0.0);
    let cm = cfield(e, "CritMultiplier").unwrap_or(1.0);
    let crit_eff = 1.0 + cc * (cm - 1.0);
    let total = cfield(e, "TotalDamage").unwrap_or(0.0);
    let ms = if melee {
        1.0
    } else {
        cfield(e, "Multishot").unwrap_or(1.0)
    };
    let sc = cfield(e, "StatusChance").unwrap_or(0.0);
    let exp_dmg = cfield(e, "AvgShotDmg").unwrap_or(total * ms * crit_eff);
    let rate = if melee {
        cfield(e, "FireRate").unwrap_or(0.0)
    } else {
        cfield(e, "EffectiveFireRate")
            .filter(|v| *v != 0.0)
            .or_else(|| cfield(e, "FireRate").filter(|v| *v != 0.0))
            .unwrap_or(0.0)
    };
    let base_shot = if crit_eff > 0.0 {
        exp_dmg / crit_eff
    } else {
        exp_dmg
    };
    let exp_dps = exp_dmg * rate;
    let base_dps = base_shot * rate;
    let procs_shot = cfield(e, "AvgProcCount").unwrap_or(sc.min(1.0) * ms);
    let mag = if melee {
        None
    } else {
        cfield(e, "Magazine").filter(|v| *v > 0.0)
    };
    let reload = if melee { None } else { cfield(e, "Reload") };
    let ammo_max = if melee { None } else { cfield(e, "AmmoMax") };
    let ammo_cost = cfield(e, "AmmoCost").filter(|v| *v != 0.0).unwrap_or(1.0);
    let burst = if melee {
        None
    } else {
        Some(cfield(e, "BurstDps").unwrap_or(exp_dps))
    };
    let mut sustained = if melee {
        None
    } else {
        cfield(e, "SustainedDps")
    };
    if !melee && sustained.is_none() {
        if let Some(m) = mag {
            if rate != 0.0 {
                sustained = Some(exp_dmg * m / (m / rate + reload.unwrap_or(0.0)));
            }
        }
    }
    let mut lifetime = if melee {
        None
    } else {
        cfield(e, "LifetimeDmg")
    };
    if !melee && lifetime.is_none() {
        if let (Some(am), Some(m)) = (ammo_max, mag) {
            lifetime = Some(exp_dmg * (am + m) / ammo_cost);
        }
    }
    let mag_dmg = mag.map(|m| exp_dmg * m);
    serde_json::json!({
        "total": total,
        "cc": cc,
        "cm": cm,
        "sc": sc,
        "ms": ms,
        "rate": rate,
        "reload": reload,
        "mag": mag,
        "critEff": crit_eff,
        "expDmg": exp_dmg,
        "baseShot": base_shot,
        "baseDps": base_dps,
        "expDps": exp_dps,
        "critBonus": exp_dps - base_dps,
        "procs": procs_shot * rate,
        "procsShot": procs_shot,
        "crits": cc.min(1.0) * ms * rate,
        "burst": burst,
        "sustained": sustained,
        "magDmg": mag_dmg,
        "lifetime": lifetime,
    })
}

/// Embedded raw asset catalog used to configure the web engine by weapon/mod names.
#[derive(Debug, Clone)]
pub struct WebCatalog {
    pub primary: Value,
    pub secondary: Value,
    pub melee: Value,
    pub robotic: Value,
    pub mods: Value,
    pub arcanes: Value,
    pub enemies: Value,
    pub incarnon: Value,
}

impl WebCatalog {
    pub fn load_embedded() -> Result<Self, String> {
        let parse = |src: &str, name: &str| -> Result<Value, String> {
            serde_json::from_str(src).map_err(|e| format!("no se pudo leer {name}: {e}"))
        };
        Ok(Self {
            primary: parse(PRIMARY_JSON, "primary_weapons.json")?,
            secondary: parse(SECONDARY_JSON, "secondary_weapons.json")?,
            melee: parse(MELEE_JSON, "melee_weapons.json")?,
            robotic: parse(ROBOTIC_JSON, "robotic_weapons.json")?,
            mods: parse(MODS_JSON, "mods.json")?,
            arcanes: parse(ARCANES_JSON, "arcanes.json")?,
            enemies: parse(ENEMIES_JSON, "enemies.json")?,
            incarnon: parse(INCARNON_JSON, "incarnon.json")?,
        })
    }

    /// Raw weapon rows for a slot (`Primary`, `Secondary`, `Melee`, `Robotic`).
    pub fn weapon_rows(&self, slot: &str) -> Option<&Vec<Value>> {
        self.dataset(slot)?.get("weapons")?.as_array()
    }

    /// All attack rows for the named weapon, preserving dataset order (web `Weapon.entries`).
    pub fn weapon_entries(&self, slot: &str, name: &str) -> Option<Vec<Value>> {
        let rows = self.weapon_rows(slot)?;
        let out: Vec<Value> = rows
            .iter()
            .filter(|e| e.get("Name").and_then(Value::as_str) == Some(name))
            .cloned()
            .collect();
        if out.is_empty() { None } else { Some(out) }
    }

    /// Weapon names in dataset order for a slot (grouped by first appearance, as in `catalog.ts`).
    pub fn weapon_names(&self, slot: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        if let Some(rows) = self.weapon_rows(slot) {
            for e in rows {
                if let Some(n) = e.get("Name").and_then(Value::as_str) {
                    if !n.is_empty() && !out.iter().any(|x| x == n) {
                        out.push(n.to_string());
                    }
                }
            }
        }
        out
    }

    /// Arcane definitions (`arcanes.json` -> `arcanes`).
    pub fn arcane_list(&self) -> &[Value] {
        self.arcanes
            .get("arcanes")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Enemy factions object (`enemies.json` -> `factions`).
    pub fn factions(&self) -> Option<&Value> {
        self.enemies.get("factions")
    }

    /// Incarnon weapons map (`incarnon.json` -> `weapons`).
    pub fn incarnon_weapons(&self) -> Option<&Value> {
        self.incarnon.get("weapons")
    }

    /// Mod family array (`mods.json` -> `families[fam].mods`).
    pub fn family_mods(&self, fam: &str) -> &[Value] {
        self.mods
            .get("families")
            .and_then(|f| f.get(fam))
            .and_then(|f| f.get("mods"))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Mod sets object (`mods.json` -> `sets`).
    pub fn sets(&self) -> Option<&Value> {
        self.mods.get("sets")
    }

    fn dataset(&self, slot: &str) -> Option<&Value> {
        match slot {
            "Primary" => Some(&self.primary),
            "Secondary" => Some(&self.secondary),
            "Melee" => Some(&self.melee),
            "Robotic" => Some(&self.robotic),
            _ => None,
        }
    }

    /// First attack row matching `name` in the slot dataset (matches `w.entries[0]`).
    pub fn weapon_entry(&self, slot: &str, name: &str) -> Option<Value> {
        let list = self.dataset(slot)?.get("weapons")?.as_array()?;
        list.iter()
            .find(|e| e.get("Name").and_then(Value::as_str) == Some(name))
            .cloned()
    }

    pub fn calculate(&self, slot: &str, name: &str) -> Option<Value> {
        let entry = self.weapon_entry(slot, name)?;
        Some(calc_entry(&entry, slot))
    }

    /// Equivalent to `S.prepare(w.entries[0], w.m, w.slot)` for the fixture weapons.
    pub fn prepare_weapon(&self, slot: &str, name: &str) -> Option<PreparedBase> {
        let entry = self.weapon_entry(slot, name)?;
        let m = calc_entry(&entry, slot);
        Some(prepare(&entry, &m, slot))
    }

    pub fn mod_by_name(&self, name: &str) -> Option<Value> {
        let families = self.mods.get("families")?.as_object()?;
        for family in families.values() {
            if let Some(arr) = family.get("mods").and_then(Value::as_array) {
                if let Some(found) = arr
                    .iter()
                    .find(|m| m.get("name").and_then(Value::as_str) == Some(name))
                {
                    return Some(found.clone());
                }
            }
        }
        None
    }

    pub fn mods_by_names(&self, names: &[String]) -> Result<Vec<Value>, String> {
        let mut out = Vec::with_capacity(names.len());
        for name in names {
            let m = self
                .mod_by_name(name)
                .ok_or_else(|| format!("Missing mod {name}"))?;
            out.push(m);
        }
        Ok(out)
    }

    /// Convenience: weapon name + mod names + opts -> configured build.
    pub fn configure_weapon(
        &self,
        slot: &str,
        weapon: &str,
        mod_names: &[String],
        opts: &Value,
    ) -> Result<Config, String> {
        let base = self
            .prepare_weapon(slot, weapon)
            .ok_or_else(|| format!("Missing weapon {slot}|{weapon}"))?;
        let mods = self.mods_by_names(mod_names)?;
        Ok(configure(&base, &mods, opts))
    }
}

static CATALOG: OnceLock<Result<WebCatalog, String>> = OnceLock::new();

pub fn catalog() -> Result<&'static WebCatalog, String> {
    CATALOG
        .get_or_init(WebCatalog::load_embedded)
        .as_ref()
        .map_err(|e| e.clone())
}

/// Best elemental ordering by evaluated DPS (web `sim.evaluateBuild`).
pub fn evaluate_build(
    base: &PreparedBase,
    mods: &[Value],
    env: &Value,
    opts: &Value,
) -> Option<(Config, EvalResult, Vec<Value>)> {
    let mut best: Option<(Config, EvalResult, Vec<Value>)> = None;
    for ord in orderings(mods, Some(base)) {
        let cfg = configure(base, &ord, opts);
        let ev = evaluate(&cfg, env);
        let sc = sim::score_of(&ev);
        let better = match &best {
            None => true,
            Some((_, bev, _)) => sim::better(&sc, &sim::score_of(bev)),
        };
        if better {
            best = Some((cfg, ev, ord));
        }
    }
    best
}
