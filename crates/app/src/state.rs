use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use warframe_core::Slot;
use warframe_core::enemy::EnemyConfig as FormEnemyConfig;
use warframe_core::riven::RivenStats;
use warframe_core::web_engine::compare::{CompareResult, riven_has_stats};
use warframe_core::web_engine::model::{
    self, ArcaneState, Budget, BuildAnalysis, BuildResult, BuildState,
    EnemyConfig as WebEnemyConfig, ExhaustiveProgress, RivenState,
};
use warframe_core::web_engine::{WebCatalog, WebWeapon};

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

/// Everything the Build page needs after the exact engine has run.
#[derive(Debug, Clone)]
pub struct BuildOutcome {
    pub result: BuildResult,
    pub analysis: BuildAnalysis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BuildForm {
    pub weapon_slot: Slot,
    pub weapon_name: String,
    pub attack_index: usize,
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
    pub arcane_active: bool,
}

impl Default for BuildForm {
    fn default() -> Self {
        Self {
            weapon_slot: Slot::Primary,
            weapon_name: "Strun Wraith".to_owned(),
            attack_index: 0,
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
            arcane_active: true,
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
        rv.on = self.use_riven && riven_has_stats(&rv);
        let mut state = BuildState::default();
        state.w = Some(weapon.clone());
        state.idx = idx;
        state.inc = [
            i64::from(self.incarnon[0]),
            i64::from(self.incarnon[1]),
            i64::from(self.incarnon[2]),
        ];
        state.t = 60.0;
        state.reload = true;
        state.auto_arc = false;
        state.auto_elem = false;
        state.elem_bonus = self.progenitor.clone();
        state.seed = 1;
        state.exilus = self.exilus_name.clone();
        state.arc = self.arcane_name.clone();
        state.arc_state = arc_state_for(self.arcane_active);
        state.weak = self.weak;
        state.cond = self.cond;
        state.exh = exhaustive;
        state.budget = budget_from_number(budget);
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

/// Web `DEFAULT_ARC_STATE` when conditions are active; otherwise every conditional source is off.
pub fn arc_state_for(active: bool) -> ArcaneState {
    if active {
        ArcaneState::default()
    } else {
        ArcaneState {
            overcharge: false,
            accuracy: false,
            akimbo: false,
            dauntless: false,
            scourge: false,
            kinship_buffs: 0,
            primary_overcharge_active: false,
            primary_overcharge_energy: 0.0,
            warframe_armor: 0.0,
            vendetta_close: false,
            fractal_reset_active: false,
            melee_exposure_stacks: 0.0,
            retaliation_shields: 0.0,
            retaliation_overshields: 0.0,
        }
    }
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
    let mut put = |key: &str, v: f64| {
        if v != 0.0 && v.is_finite() {
            stats.insert(key.to_owned(), format!("{v}"));
        }
    };
    put("dmg", r.dmg);
    put("cc", r.cc);
    put("cd", r.cd);
    put("sc", r.sc);
    put("ms", r.ms);
    put("fr", r.fr);
    put("rl", r.rl);
    put("mag", r.mag);
    put("dur", r.status_duration);
    put("impact", r.impact);
    put("puncture", r.puncture);
    put("slash", r.slash);
    put("elv", r.elem_pct);
    put("facv", r.faction_pct);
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
            enemy: default_enemy(),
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
        state.t = 60.0;
        state.reload = true;
        state.auto_arc = false;
        state.auto_elem = false;
        state.elem_bonus = self.progenitor.clone();
        state.seed = 1;
        state.arc = self.arcane_name.clone();
        state.arc_state = arc_state_for(self.arcane_active);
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

/// Usable (modeled) arcane names for a weapon, in catalog family order.
pub fn usable_arcane_names(cat: &WebCatalog, weapon: &WebWeapon) -> Vec<String> {
    model::arcane_options(cat, weapon)
        .iter()
        .filter(|a| a.get("modeled") != Some(&Value::Bool(false)))
        .filter(|a| a.get("kind").and_then(Value::as_str) != Some("unmodeled"))
        .filter_map(|a| a.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect()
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

pub fn arcane_note<'a>(cat: &'a WebCatalog, name: &str) -> Option<&'a str> {
    cat.arcane_list()
        .iter()
        .find(|a| a.get("name").and_then(Value::as_str) == Some(name))
        .and_then(|a| a.get("note").and_then(Value::as_str))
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

#[derive(Debug)]
pub enum WorkerMsg {
    Build(Result<BuildOutcome, String>),
    Exhaustive(Result<BuildOutcome, String>),
    ExhaustiveProgress(ExhaustiveProgress),
    Riven(Result<CompareResult, String>),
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
        f.arcane_active = false;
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
        assert!(!st.arc_state.overcharge);
        assert_eq!(st.arc_state.kinship_buffs, 0);
        assert!(!st.arc_state.primary_overcharge_active);
    }

    #[test]
    fn riven_form_maps_base_and_both_rivens() {
        let cat = catalog().expect("catalog");
        let mut rf = RivenForm::default();
        rf.ensure_weapon(cat);
        rf.a.element = "(ninguno)".into();
        rf.a.faction = "Grineer".into();
        rf.a.faction_pct = 30.0;
        rf.a.status_duration = 40.0;
        rf.b.element = "Heat".into();
        rf.b.elem_pct = 60.0;
        let (w, base, a, b) = rf.to_web_compare(cat).unwrap();
        assert_eq!(w.name, "Strun Wraith");
        assert!(!base.rv.on);
        assert!(base.forced_mods.is_empty());
        assert!(riven_has_stats(&a));
        assert!(riven_has_stats(&b));
        assert_eq!(a.el, "");
        assert_eq!(a.fac, "Grineer");
        assert_eq!(a.stat("facv"), "30");
        assert_eq!(a.stat("dur"), "40");
        assert_eq!(a.stat("dmg"), "200");
        assert_eq!(b.el, "Heat");
        assert_eq!(b.stat("elv"), "60");
        assert!(b.on && a.on);

        rf.a = RivenStats::default();
        rf.a.element = "Heat".into();
        let (_, _, a, _) = rf.to_web_compare(cat).unwrap();
        assert!(!riven_has_stats(&a));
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
}
