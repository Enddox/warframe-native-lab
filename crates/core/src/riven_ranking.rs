//! Weapon-specific Riven stat ranking using the exact web engine.
//!
//! For a fixed weapon attack and target scenario:
//! 1. Optimize the best 8-mod build without a Riven (baseline).
//! 2. Screen every modeled positive Riven stat with a fast analytic evaluation that swaps the
//!    least useful baseline mod for a one-stat Riven, then exactly re-optimize the top candidates
//!    (stratified: generic stats, elements and the target faction) with the same Riven fixed.
//! 3. Exactly evaluate the best legal 2- and 3-positive combinations at their `+2 -1` / `+3 -1`
//!    roll values (with a negative slot assumed; its actual choice is ranked next).
//! 4. Using the best positive combination, exactly evaluate every modeled negative trait at its
//!    least harmful roll and cheaply re-evaluate the same chosen mods at its worst roll.
//!
//! All metrics use the exact engine against the configured enemy. For the TTK goal the
//! objective is the analytic `engage` rate (`effective DPS = enemy pool × kills/s`); for the
//! shot goals (`model::GOAL_SHOT`, `model::GOAL_SHOT_COLD`) it is the effective direct damage
//! of one trigger pull (full stacks or cold first shot). Unmodeled stats are listed separately
//! by their wiki negative ranges and never affect damage.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::riven_shapes::{RivenShape, shape_bonus_value, shape_malus_values};
use crate::riven_stats::{
    RIVEN_ELEMENTS, RIVEN_FACTIONS, RIVEN_STATS, RivenClass, RivenStatRanges, format_ranges,
    is_combined_element, is_spliced_faction, riven_ranges, riven_stat_def,
};
use crate::web_engine::WebCatalog;
use crate::web_engine::model::{self, BuildState, RivenState, WebWeapon};

/// Progress update emitted by [`rank_riven_stats`]. The callback may be invoked from worker
/// threads (inside rayon batches); keep it cheap and thread-safe.
#[derive(Debug, Clone)]
pub struct RankingProgress {
    pub stage: &'static str,
    pub done: usize,
    pub total: usize,
}

/// Live base build shown while the ranking computes its no-Riven baseline.
#[derive(Debug, Clone, Default)]
pub struct RankingLiveBase {
    pub mods: Vec<String>,
    pub score: f64,
    pub provisional: bool,
}

/// One provisional leaderboard row (positive stat, legal combination or negative roll).
#[derive(Debug, Clone, Default)]
pub struct RankingLiveEntry {
    /// Riven stats summary, e.g. `Daño +150 % · Multishot +120 %`.
    pub title: String,
    /// Category/context, e.g. `Combinación +2 -1`.
    pub detail: String,
    /// Objective value (rate for TTK goals, effective damage for shot goals).
    pub score: f64,
    /// Percent change of this candidate versus the base build.
    pub gain_pct: f64,
    /// Optimized mod names for this candidate's build.
    pub mods: Vec<String>,
}

/// Live snapshot of the Riven stat ranking (top 5 provisional candidates and/or base build).
#[derive(Debug, Clone, Default)]
pub struct RankingLive {
    pub phase: &'static str,
    pub goal: String,
    pub base: Option<RankingLiveBase>,
    pub entries: Vec<RankingLiveEntry>,
}

struct LiveBoardInner {
    entries: Vec<RankingLiveEntry>,
    last_emit: Option<Instant>,
}

/// Thread-safe throttled top-5 board (max ~5 emissions/s) shared by the parallel candidate loops.
struct LiveBoard<'a> {
    inner: Mutex<LiveBoardInner>,
    phase: &'static str,
    goal: String,
    base: Option<RankingLiveBase>,
    on_live: &'a (dyn Fn(RankingLive) + Sync),
}

impl<'a> LiveBoard<'a> {
    fn new(
        phase: &'static str,
        goal: String,
        base: Option<RankingLiveBase>,
        on_live: &'a (dyn Fn(RankingLive) + Sync),
    ) -> Self {
        Self {
            inner: Mutex::new(LiveBoardInner {
                entries: Vec::new(),
                last_emit: None,
            }),
            phase,
            goal,
            base,
            on_live,
        }
    }

    fn snapshot(&self, entries: Vec<RankingLiveEntry>) -> RankingLive {
        RankingLive {
            phase: self.phase,
            goal: self.goal.clone(),
            base: self.base.clone(),
            entries,
        }
    }

    fn emit_current(&self) {
        let entries = self
            .inner
            .lock()
            .map(|g| g.entries.clone())
            .unwrap_or_default();
        (self.on_live)(self.snapshot(entries));
    }

    fn push(&self, entry: RankingLiveEntry) {
        let mut g: MutexGuard<'_, LiveBoardInner> = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let qualifies = g.entries.len() < 5
            || g.entries
                .last()
                .map(|last| entry.score > last.score)
                .unwrap_or(true);
        if !qualifies {
            return;
        }
        let pos = g
            .entries
            .iter()
            .position(|e| entry.score > e.score)
            .unwrap_or(g.entries.len());
        g.entries.insert(pos, entry);
        g.entries.truncate(5);
        let now = Instant::now();
        let emit = match g.last_emit {
            None => true,
            Some(t) => now.duration_since(t).as_millis() >= 200,
        };
        if emit {
            g.last_emit = Some(now);
            let entries = g.entries.clone();
            drop(g);
            (self.on_live)(self.snapshot(entries));
        }
    }
}

fn mods_names(mods: &[Value]) -> Vec<String> {
    mods.iter()
        .filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_string))
        .collect()
}

/// How the ranking measures each candidate Riven.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RankingMode {
    /// Riven fixed and the optimizer chooses the other 7 mods; baseline is the best 8-mod build
    /// without Riven.
    #[default]
    WithBuild,
    /// Only the Riven is equipped (no other mods); baseline is the bare weapon with no mods.
    RivenOnly,
}

impl RankingMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::WithBuild => "Con build optimizada",
            Self::RivenOnly => "Solo Riven (sin otros mods)",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PositiveStatRank {
    pub id: String,
    pub label: String,
    pub value: f64,
    pub unit: &'static str,
    pub shape: RivenShape,
    pub dps: f64,
    pub ttk: f64,
    /// Effective damage of one trigger pull (full-stack profile, or the active shot goal).
    pub shot: f64,
    pub gain_pct: f64,
    pub spliced: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PositiveComboEntry {
    pub id: String,
    pub label: String,
    pub value: f64,
    pub unit: &'static str,
    pub spliced: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PositiveComboRank {
    pub shape: RivenShape,
    pub entries: Vec<PositiveComboEntry>,
    pub dps: f64,
    pub ttk: f64,
    pub shot: f64,
    pub gain_pct: f64,
}

#[derive(Debug, Clone, Default)]
pub struct NegativeStatRank {
    pub id: String,
    pub label: String,
    pub unit: &'static str,
    /// Best (least harmful) and worst legal magnitudes, signed as typed in the form.
    pub best_value: f64,
    pub worst_value: f64,
    /// Percent change versus the positive reference: negative = DPS loss, positive = gain.
    pub penalty_best_pct: f64,
    pub penalty_worst_pct: f64,
    pub dps_best: f64,
    pub ttk_best: f64,
    pub shot_best: f64,
    pub note: String,
}

#[derive(Debug, Clone, Default)]
pub struct UnmodeledNegative {
    pub label: String,
    pub range: String,
}

#[derive(Debug, Clone, Default)]
pub struct RivenRecommendation {
    pub shape: RivenShape,
    pub positives: Vec<PositiveComboEntry>,
    pub negative: Option<NegativeStatRank>,
    pub negative_value: Option<f64>,
    pub dps: f64,
    pub ttk: f64,
    pub shot: f64,
    pub gain_pct: f64,
    pub note: String,
}

#[derive(Debug, Clone, Default)]
pub struct RivenRankingReport {
    pub mode: RankingMode,
    /// Optimisation objective key (`"dps"`, `"shot"`, `"shot_cold"`).
    pub goal: String,
    pub weapon_name: String,
    pub slot: String,
    pub attack_name: String,
    pub class: RivenClass,
    pub enemy_name: String,
    pub enemy_faction: String,
    pub enemy_level: f64,
    pub baseline_dps: f64,
    pub baseline_ttk: f64,
    pub baseline_shot: f64,
    pub baseline_mods: Vec<String>,
    pub positives: Vec<PositiveStatRank>,
    pub combos: Vec<PositiveComboRank>,
    pub negatives: Vec<NegativeStatRank>,
    pub unmodeled_negatives: Vec<UnmodeledNegative>,
    pub recommendation: Option<RivenRecommendation>,
}

impl Default for RivenClass {
    fn default() -> Self {
        Self::Rifle
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CandidateKind {
    Generic,
    Element,
    Faction,
}

#[derive(Debug, Clone)]
struct StatCandidate {
    id: String,
    label: String,
    /// Key in `RivenState.stats` (`"dmg"`, `"impact"`, `"status_damage"`, `"elv"`, `"facv"`, ...).
    stat_key: &'static str,
    /// Key in `riven_shapes::shape_ranges`.
    shape_key: &'static str,
    unit: &'static str,
    kind: CandidateKind,
    element: String,
    faction: String,
    spliced: bool,
}

fn shape_key_for_generic(key: &str) -> &'static str {
    match key {
        "impact" | "puncture" | "slash" => "physical",
        _ => {
            // All other modeled generic keys share their key name with the shape table.
            // Static strings avoid allocation; matched explicitly.
            match key {
                "dmg" => "dmg",
                "cc" => "cc",
                "cd" => "cd",
                "sc" => "sc",
                "ms" => "ms",
                "fr" => "fr",
                "rl" => "rl",
                "mag" => "mag",
                "dur" => "dur",
                "status_damage" => "status_damage",
                "weak_point_damage" => "weak_point_damage",
                "weak_point_crit" => "weak_point_crit",
                _ => "",
            }
        }
    }
}

fn generic_label(class: RivenClass, key: &str) -> String {
    let def = riven_stat_def(key).expect("modeled stat definition");
    match (class, key) {
        (RivenClass::Melee, "dmg") => "Daño melee".to_string(),
        (RivenClass::Melee, "cc") => "Prob. crítico (x2 Heavy)".to_string(),
        (RivenClass::Melee, "fr") => "Velocidad de ataque".to_string(),
        _ => def.label.to_string(),
    }
}

fn build_positive_candidates(
    class: RivenClass,
    physical_ok: [bool; 3],
    enemy_bonus: &str,
) -> Vec<StatCandidate> {
    let mut out: Vec<StatCandidate> = Vec::new();
    let generic = [
        "dmg",
        "cc",
        "cd",
        "sc",
        "ms",
        "fr",
        "dur",
        "rl",
        "mag",
        "status_damage",
        "weak_point_damage",
        "weak_point_crit",
    ];
    for key in generic {
        let sk = shape_key_for_generic(key);
        if sk.is_empty() || shape_bonus_value(class, sk, RivenShape::TwoOne).is_none() {
            continue;
        }
        let def = riven_stat_def(key).expect("definition");
        let mut label = generic_label(class, key);
        if def.spliced {
            label.push_str(" (spliced)");
        }
        out.push(StatCandidate {
            id: key.to_string(),
            label,
            stat_key: key,
            shape_key: sk,
            unit: def.unit,
            kind: CandidateKind::Generic,
            element: String::new(),
            faction: String::new(),
            spliced: def.spliced,
        });
    }
    for (i, key) in ["impact", "puncture", "slash"].into_iter().enumerate() {
        if !physical_ok[i] || shape_bonus_value(class, "physical", RivenShape::TwoOne).is_none() {
            continue;
        }
        let def = riven_stat_def(key).expect("physical definition");
        out.push(StatCandidate {
            id: key.to_string(),
            label: def.label.to_string(),
            stat_key: key,
            shape_key: "physical",
            unit: def.unit,
            kind: CandidateKind::Generic,
            element: String::new(),
            faction: String::new(),
            spliced: false,
        });
    }
    for el in RIVEN_ELEMENTS {
        let combined = is_combined_element(el);
        let shape_key = if combined {
            "elv_combined"
        } else {
            "elv_basic"
        };
        if shape_bonus_value(class, shape_key, RivenShape::TwoOne).is_none() {
            continue;
        }
        let label = if combined {
            format!("Elemento {el} (spliced)")
        } else {
            format!("Elemento {el}")
        };
        out.push(StatCandidate {
            id: format!("elv:{el}"),
            label,
            stat_key: "elv",
            shape_key,
            unit: "%",
            kind: CandidateKind::Element,
            element: el.to_string(),
            faction: String::new(),
            spliced: combined,
        });
    }
    if !enemy_bonus.is_empty()
        && RIVEN_FACTIONS.contains(&enemy_bonus)
        && shape_bonus_value(class, "facv", RivenShape::TwoOne).is_some()
    {
        let spliced = is_spliced_faction(enemy_bonus);
        let label = if spliced {
            format!("Daño vs {enemy_bonus} (spliced)")
        } else {
            format!("Daño vs {enemy_bonus}")
        };
        out.push(StatCandidate {
            id: format!("facv:{enemy_bonus}"),
            label,
            stat_key: "facv",
            shape_key: "facv",
            unit: "%",
            kind: CandidateKind::Faction,
            element: String::new(),
            faction: enemy_bonus.to_string(),
            spliced,
        });
    }
    out
}

fn insert_candidate(rv: &mut RivenState, c: &StatCandidate, value: f64) {
    match c.stat_key {
        "elv" => {
            rv.el = c.element.clone();
            rv.stats.insert("elv".to_string(), format!("{value}"));
        }
        "facv" => {
            rv.fac = c.faction.clone();
            rv.stats.insert("facv".to_string(), format!("{value}"));
        }
        key => {
            rv.stats.insert(key.to_string(), format!("{value}"));
        }
    }
}

fn make_riven(
    positives: &[(&StatCandidate, f64)],
    negative: Option<(&StatCandidate, f64)>,
) -> RivenState {
    let mut rv = RivenState {
        on: true,
        el: String::new(),
        fac: String::new(),
        stats: BTreeMap::new(),
    };
    for (c, v) in positives {
        insert_candidate(&mut rv, c, *v);
    }
    if let Some((c, v)) = negative {
        insert_candidate(&mut rv, c, v);
    }
    rv
}

struct EvalOutcome {
    /// Objective value for the active goal: kill rate (TTK) or effective shot damage.
    score: f64,
    /// Analytic kill rate (reference even for shot goals).
    rate: f64,
    ttk: f64,
    /// Effective damage of one trigger pull (shot-goal metric, or full-stack reference for TTK).
    shot: f64,
    chosen: Vec<Value>,
}

fn pct_change(v: f64, base: f64) -> f64 {
    if base.abs() > 1e-12 {
        (v / base - 1.0) * 100.0
    } else {
        0.0
    }
}

fn with_metrics(score: f64, rate: f64, ttk: f64, shot: f64, chosen: Vec<Value>) -> EvalOutcome {
    EvalOutcome {
        score,
        rate,
        ttk,
        shot,
        chosen,
    }
}

struct ExactPos {
    cand: StatCandidate,
    value: f64,
    score: f64,
    ttk: f64,
    shot: f64,
    dps: f64,
    gain_pct: f64,
}

struct ExactCombo {
    rank: PositiveComboRank,
    entries: Vec<(StatCandidate, f64)>,
    score: f64,
}

fn eval_env(ctx: &model::BuildContext) -> Value {
    json!({
        "T": if ctx.t != 0.0 { ctx.t } else { 60.0 },
        "shieldMech": ctx.shield_mech,
    })
}

/// Shot damage for display: for shot goals it is the objective (`score`); for TTK it is the
/// full-stack single-shot reference of the same build.
fn display_shot(ctx: &model::BuildContext, mods: &[Value], score: f64, opts: &Value) -> f64 {
    if matches!(
        model::goal_kind(&ctx.goal),
        model::GoalKind::Ttk | model::GoalKind::TtkDirect
    ) {
        model::evaluate_shot(&ctx.base, mods, &ctx.enemy, model::GOAL_SHOT, opts)
            .effective(&ctx.enemy)
    } else {
        score
    }
}

fn optimized_for_state(
    cat: &WebCatalog,
    w: &WebWeapon,
    base: &BuildState,
    rv: RivenState,
) -> EvalOutcome {
    let mut st = base.clone();
    st.rv = rv;
    st.rv.on = true;
    let ctx = model::context(cat, w, st.idx, &st);
    let mut env = json!({});
    let chosen = model::optimize(&ctx, &ctx.lib, &mut env, false);
    let opts = ctx.opts.to_json();
    let wb = model::evaluate_build(
        &ctx.base,
        &chosen,
        &ctx.enemy,
        &eval_env(&ctx),
        &ctx.goal,
        &opts,
    );
    let shot = display_shot(&ctx, &chosen, wb.score, &opts);
    with_metrics(wb.score, wb.ev.rate, wb.ev.ttk, shot, chosen)
}

/// Evaluates the Riven as the only equipped mod (no optimizer) with the exact analytic engine.
fn fast_riven_outcome(ctx: &model::BuildContext, rv: &RivenState) -> EvalOutcome {
    let mods: Vec<Value> = model::riven_mod(rv).into_iter().collect();
    let opts = ctx.opts.to_json();
    let wb = model::evaluate_build(
        &ctx.base,
        &mods,
        &ctx.enemy,
        &eval_env(ctx),
        &ctx.goal,
        &opts,
    );
    let shot = display_shot(ctx, &mods, wb.score, &opts);
    with_metrics(wb.score, wb.ev.rate, wb.ev.ttk, shot, mods)
}

fn fast_bare_baseline(ctx: &model::BuildContext) -> EvalOutcome {
    let opts = ctx.opts.to_json();
    let wb = model::evaluate_build(&ctx.base, &[], &ctx.enemy, &eval_env(ctx), &ctx.goal, &opts);
    let shot = display_shot(ctx, &[], wb.score, &opts);
    with_metrics(wb.score, wb.ev.rate, wb.ev.ttk, shot, Vec::new())
}

fn evaluate_mode(
    cat: &WebCatalog,
    w: &WebWeapon,
    base: &BuildState,
    base_ctx: &model::BuildContext,
    mode: RankingMode,
    rv: RivenState,
) -> EvalOutcome {
    match mode {
        RankingMode::WithBuild => optimized_for_state(cat, w, base, rv),
        RankingMode::RivenOnly => fast_riven_outcome(base_ctx, &rv),
    }
}

/// Detects whether the optimized build uses a mod that locks the given stat (fire rate or
/// multishot). Those mods force `b.fr = 0` / `b.ms = 0` in `configure`, so the Riven negative
/// has literally no effect in that build.
fn lock_note(chosen: &[Value], stat_key: &str) -> Option<String> {
    let (lock, what) = match stat_key {
        "fr" => ("fr", "la cadencia de disparo"),
        "ms" => ("ms", "el multishot"),
        _ => return None,
    };
    for m in chosen {
        let locked = m
            .get("locks")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().any(|x| x.as_str() == Some(lock)))
            .unwrap_or(false);
        if locked {
            return Some(format!(
                "La build óptima usa {} (bloquea {}); el negativo no le afecta.",
                mod_name(m),
                what
            ));
        }
    }
    None
}

fn mod_name(m: &Value) -> &str {
    m.get("name").and_then(Value::as_str).unwrap_or("")
}

/// Runs the complete ranking for the weapon in `base` (must have `base.w = Some(weapon)`) against
/// its configured enemy/scenario. Returns `Ok(None)` if cancelled.
pub fn rank_riven_stats(
    cat: &WebCatalog,
    base: &BuildState,
    mode: RankingMode,
    on_progress: &(dyn Fn(RankingProgress) + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Option<RivenRankingReport>, String> {
    rank_riven_stats_live(cat, base, mode, on_progress, &|_| {}, cancelled)
}

/// Like [`rank_riven_stats`], also emitting [`RankingLive`] snapshots (base build and provisional
/// top 5) while the ranking runs.
pub fn rank_riven_stats_live(
    cat: &WebCatalog,
    base: &BuildState,
    mode: RankingMode,
    on_progress: &(dyn Fn(RankingProgress) + Sync),
    on_live: &(dyn Fn(RankingLive) + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Option<RivenRankingReport>, String> {
    let Some(w) = base.w.clone() else {
        return Err("Selecciona un arma válida.".to_string());
    };
    if cancelled() {
        return Ok(None);
    }
    let class = RivenClass::from_weapon(&w);
    let mut base = base.clone();
    base.rv = RivenState::default();
    base.auto_arc = false;
    base.auto_elem = false;
    if base.t == 0.0 {
        base.t = 60.0;
    }
    let idx = base.idx.min(w.entries.len().saturating_sub(1));
    base.idx = idx;

    let base_stage = match mode {
        RankingMode::WithBuild => "Optimizando build base sin Riven",
        RankingMode::RivenOnly => "Evaluando arma base sin mods",
    };
    on_progress(RankingProgress {
        stage: base_stage,
        done: 0,
        total: 1,
    });
    let base_ctx = model::context(cat, &w, idx, &base);
    let goal = base.goal.clone();
    let goal_key = if goal.is_empty() {
        model::GOAL_DPS.to_string()
    } else {
        goal.clone()
    };
    let (baseline, baseline_mods, enemy) = match mode {
        RankingMode::WithBuild => {
            let mut env = json!({});
            let mut last_base_emit: Option<Instant> = None;
            let mut base_live = |lb: model::LiveBuild| {
                let now = Instant::now();
                if let Some(t) = last_base_emit {
                    if now.duration_since(t).as_millis() < 200 {
                        return;
                    }
                }
                last_base_emit = Some(now);
                on_live(RankingLive {
                    phase: base_stage,
                    goal: goal_key.clone(),
                    base: Some(RankingLiveBase {
                        mods: lb.mods,
                        score: lb.score,
                        provisional: lb.provisional,
                    }),
                    entries: Vec::new(),
                });
            };
            let base_chosen = model::optimize_with_live(
                &base_ctx,
                &base_ctx.lib,
                &mut env,
                false,
                &mut base_live,
            );
            let base_res = model::finish(cat, &base_ctx, &base_chosen, None);
            let mods: Vec<String> = base_res
                .chosen
                .iter()
                .map(|m| mod_name(m).to_string())
                .collect();
            let opts = base_ctx.opts.to_json();
            let shot = display_shot(&base_ctx, &base_chosen, base_res.built.score, &opts);
            let out = with_metrics(
                base_res.built.score,
                base_res.built.ev.rate,
                base_res.built.ev.ttk,
                shot,
                base_chosen,
            );
            (out, mods, base_res.enemy.clone())
        }
        RankingMode::RivenOnly => {
            on_live(RankingLive {
                phase: base_stage,
                goal: goal_key.clone(),
                base: None,
                entries: Vec::new(),
            });
            let out = fast_bare_baseline(&base_ctx);
            (out, Vec::new(), base_ctx.enemy.clone())
        }
    };
    let baseline_score = baseline.score;
    let baseline_rate = baseline.rate;
    let baseline_ttk = baseline.ttk;
    let baseline_shot = baseline.shot;
    let live_base = if mode == RankingMode::WithBuild {
        Some(RankingLiveBase {
            mods: baseline_mods.clone(),
            score: baseline_score,
            provisional: false,
        })
    } else {
        None
    };
    let pool = enemy.get("pool").and_then(Value::as_f64).unwrap_or(0.0);
    let baseline_dps = pool * baseline_rate;
    let enemy_name = enemy
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Enemigo")
        .to_string();
    let enemy_faction = enemy
        .get("faction")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let enemy_bonus = enemy
        .get("bonusGroup")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    on_progress(RankingProgress {
        stage: base_stage,
        done: 1,
        total: 1,
    });
    if cancelled() {
        return Ok(None);
    }

    // Physical damage traits usually require >= 25% base physical share of that type.
    let physical_ok = [
        base_ctx.base.share[0] >= 0.25 - 1e-9,
        base_ctx.base.share[1] >= 0.25 - 1e-9,
        base_ctx.base.share[2] >= 0.25 - 1e-9,
    ];
    let candidates = build_positive_candidates(class, physical_ok, &enemy_bonus);
    if candidates.is_empty() {
        return Err("No hay estadísticas de Riven modeladas para este arma.".to_string());
    }
    let ref_shape = RivenShape::TwoOne;
    let positive_jobs: Vec<(usize, f64)> = candidates
        .iter()
        .enumerate()
        .filter_map(|(i, c)| shape_bonus_value(class, c.shape_key, ref_shape).map(|v| (i, v)))
        .collect();

    // ---------- evaluate every modeled positive candidate (no screening bias) ----------
    on_progress(RankingProgress {
        stage: "Evaluando stats positivas",
        done: 0,
        total: positive_jobs.len(),
    });
    let board = LiveBoard::new(
        "Stats positivas y combinaciones",
        goal_key.clone(),
        live_base.clone(),
        on_live,
    );
    board.emit_current();
    let pos_done = AtomicUsize::new(0);
    let pos_results: Vec<Option<ExactPos>> = positive_jobs
        .par_iter()
        .map(|&(ci, value)| {
            if cancelled() {
                return None;
            }
            let cand = &candidates[ci];
            let rv = make_riven(&[(cand, value)], None);
            let out = evaluate_mode(cat, &w, &base, &base_ctx, mode, rv);
            let d = pos_done.fetch_add(1, Ordering::SeqCst) + 1;
            on_progress(RankingProgress {
                stage: "Evaluando stats positivas",
                done: d,
                total: positive_jobs.len(),
            });
            let gain_pct = pct_change(out.score, baseline_score);
            let mods = mods_names(&out.chosen);
            board.push(RankingLiveEntry {
                title: format!("{} {}", cand.label, format_value(value, cand.unit)),
                detail: "Stat positiva".to_string(),
                score: out.score,
                gain_pct,
                mods: mods.clone(),
            });
            Some(ExactPos {
                cand: cand.clone(),
                value,
                score: out.score,
                ttk: out.ttk,
                shot: out.shot,
                dps: pool * out.rate,
                gain_pct,
            })
        })
        .collect();
    if cancelled() {
        return Ok(None);
    }
    let mut exact_pos: Vec<ExactPos> = pos_results.into_iter().flatten().collect();
    exact_pos.sort_by(|a, b| b.score.total_cmp(&a.score));
    let positives: Vec<PositiveStatRank> = exact_pos
        .iter()
        .map(|p| PositiveStatRank {
            id: p.cand.id.clone(),
            label: p.cand.label.clone(),
            value: p.value,
            unit: p.cand.unit,
            shape: ref_shape,
            dps: p.dps,
            ttk: p.ttk,
            shot: p.shot,
            gain_pct: p.gain_pct,
            spliced: p.cand.spliced,
        })
        .collect();

    // ---------- legal positive combinations (pairs and triples) ----------
    let pool_size = match mode {
        RankingMode::WithBuild => 6,
        RankingMode::RivenOnly => 10,
    };
    let generic_quota = match mode {
        RankingMode::WithBuild => 3,
        RankingMode::RivenOnly => 5,
    };
    let element_quota = match mode {
        RankingMode::WithBuild => 2,
        RankingMode::RivenOnly => 3,
    };
    let mut pool_indices: Vec<usize> = Vec::new();
    let add_idx = |i: usize, v: &mut Vec<usize>| {
        if v.len() < pool_size && !v.contains(&i) {
            v.push(i);
        }
    };
    let mut n_generic = 0;
    for (i, p) in exact_pos.iter().enumerate() {
        if p.cand.kind == CandidateKind::Generic {
            add_idx(i, &mut pool_indices);
            n_generic += 1;
            if n_generic >= generic_quota {
                break;
            }
        }
    }
    let mut n_elements = 0;
    for (i, p) in exact_pos.iter().enumerate() {
        if p.cand.kind == CandidateKind::Element {
            let before = pool_indices.len();
            add_idx(i, &mut pool_indices);
            if pool_indices.len() > before {
                n_elements += 1;
                if n_elements >= element_quota {
                    break;
                }
            }
        }
    }
    if let Some((i, _)) = exact_pos
        .iter()
        .enumerate()
        .find(|(_, p)| p.cand.kind == CandidateKind::Faction)
    {
        add_idx(i, &mut pool_indices);
    }
    for i in 0..exact_pos.len() {
        if pool_indices.len() >= pool_size {
            break;
        }
        add_idx(i, &mut pool_indices);
    }

    let combo_legal = |items: &[usize]| -> bool {
        let mut keys: HashSet<&'static str> = HashSet::new();
        let mut spliced = 0;
        for &i in items {
            let c = &exact_pos[i].cand;
            if !keys.insert(c.stat_key) {
                return false;
            }
            if c.spliced {
                spliced += 1;
            }
        }
        spliced <= 1
    };
    let heuristic = |items: &[usize]| -> f64 {
        items
            .iter()
            .map(|&i| 1.0 + exact_pos[i].gain_pct / 100.0)
            .product()
    };
    let mut pairs: Vec<Vec<usize>> = Vec::new();
    for a in 0..pool_indices.len() {
        for b in (a + 1)..pool_indices.len() {
            let items = vec![pool_indices[a], pool_indices[b]];
            if combo_legal(&items) {
                pairs.push(items);
            }
        }
    }
    let mut triples: Vec<Vec<usize>> = Vec::new();
    for a in 0..pool_indices.len() {
        for b in (a + 1)..pool_indices.len() {
            for c in (b + 1)..pool_indices.len() {
                let items = vec![pool_indices[a], pool_indices[b], pool_indices[c]];
                if combo_legal(&items) {
                    triples.push(items);
                }
            }
        }
    }
    pairs.sort_by(|a, b| heuristic(b).total_cmp(&heuristic(a)));
    triples.sort_by(|a, b| heuristic(b).total_cmp(&heuristic(a)));
    let mut combo_item_sets: Vec<Vec<usize>> = pairs;
    combo_item_sets.extend(triples);

    let mut combo_jobs: Vec<(RivenShape, Vec<(StatCandidate, f64)>)> = Vec::new();
    for items in &combo_item_sets {
        let shape = if items.len() == 2 {
            RivenShape::TwoOne
        } else {
            RivenShape::ThreeOne
        };
        let mut entries: Vec<(StatCandidate, f64)> = Vec::new();
        let mut ok = true;
        for &i in items {
            let c = &exact_pos[i].cand;
            match shape_bonus_value(class, c.shape_key, shape) {
                Some(v) => entries.push((c.clone(), v)),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && entries.len() == items.len() {
            combo_jobs.push((shape, entries));
        }
    }
    on_progress(RankingProgress {
        stage: "Evaluando combinaciones positivas",
        done: 0,
        total: combo_jobs.len(),
    });
    let combo_done = AtomicUsize::new(0);
    let combo_results: Vec<Option<ExactCombo>> = combo_jobs
        .par_iter()
        .map(|(shape, entries)| {
            if cancelled() {
                return None;
            }
            let refs: Vec<(&StatCandidate, f64)> = entries.iter().map(|(c, v)| (c, *v)).collect();
            let rv = make_riven(&refs, None);
            let out = evaluate_mode(cat, &w, &base, &base_ctx, mode, rv);
            let d = combo_done.fetch_add(1, Ordering::SeqCst) + 1;
            on_progress(RankingProgress {
                stage: "Evaluando combinaciones positivas",
                done: d,
                total: combo_jobs.len(),
            });
            let rank_entries: Vec<PositiveComboEntry> = entries
                .iter()
                .map(|(c, v)| PositiveComboEntry {
                    id: c.id.clone(),
                    label: c.label.clone(),
                    value: *v,
                    unit: c.unit,
                    spliced: c.spliced,
                })
                .collect();
            let gain_pct = pct_change(out.score, baseline_score);
            let mods = mods_names(&out.chosen);
            let title = entries
                .iter()
                .map(|(c, v)| format!("{} {}", c.label, format_value(*v, c.unit)))
                .collect::<Vec<_>>()
                .join(" · ");
            board.push(RankingLiveEntry {
                title,
                detail: format!("Combinación {}", shape.label()),
                score: out.score,
                gain_pct,
                mods: mods.clone(),
            });
            Some(ExactCombo {
                rank: PositiveComboRank {
                    shape: *shape,
                    entries: rank_entries,
                    dps: pool * out.rate,
                    ttk: out.ttk,
                    shot: out.shot,
                    gain_pct,
                },
                entries: entries.clone(),
                score: out.score,
            })
        })
        .collect();
    if cancelled() {
        return Ok(None);
    }
    let mut exact_combos: Vec<ExactCombo> = combo_results.into_iter().flatten().collect();
    exact_combos.sort_by(|a, b| b.score.total_cmp(&a.score));
    let combos: Vec<PositiveComboRank> = exact_combos.iter().map(|c| c.rank.clone()).collect();

    // ---------- modeled negative ranking against the best positive combination ----------
    let mut negatives: Vec<NegativeStatRank> = Vec::new();
    let mut recommendation = None;
    if let Some(best) = exact_combos.first() {
        let shape = best.rank.shape;
        let pos_keys: HashSet<&'static str> =
            best.entries.iter().map(|(c, _)| c.stat_key).collect();
        let pos_has_faction = pos_keys.contains("facv");
        let mut neg_cands: Vec<StatCandidate> = Vec::new();
        for key in [
            "dmg",
            "cc",
            "cd",
            "sc",
            "ms",
            "fr",
            "rl",
            "mag",
            "dur",
            "status_damage",
            "weak_point_damage",
            "weak_point_crit",
        ] {
            if pos_keys.contains(key) {
                continue;
            }
            let sk = shape_key_for_generic(key);
            if sk.is_empty() || shape_malus_values(class, sk, shape).is_none() {
                continue;
            }
            let def = riven_stat_def(key).expect("definition");
            neg_cands.push(StatCandidate {
                id: key.to_string(),
                label: generic_label(class, key),
                stat_key: key,
                shape_key: sk,
                unit: def.unit,
                kind: CandidateKind::Generic,
                element: String::new(),
                faction: String::new(),
                spliced: false,
            });
        }
        for (i, key) in ["impact", "puncture", "slash"].into_iter().enumerate() {
            if !physical_ok[i] || pos_keys.contains(key) {
                continue;
            }
            if shape_malus_values(class, "physical", shape).is_none() {
                continue;
            }
            let def = riven_stat_def(key).expect("physical definition");
            neg_cands.push(StatCandidate {
                id: key.to_string(),
                label: def.label.to_string(),
                stat_key: key,
                shape_key: "physical",
                unit: def.unit,
                kind: CandidateKind::Generic,
                element: String::new(),
                faction: String::new(),
                spliced: false,
            });
        }
        if !pos_has_faction && shape_malus_values(class, "facv", shape).is_some() {
            for fac in ["Grineer", "Corpus", "Infested"] {
                neg_cands.push(StatCandidate {
                    id: format!("facv:{fac}"),
                    label: format!("Daño vs {fac}"),
                    stat_key: "facv",
                    shape_key: "facv",
                    unit: "%",
                    kind: CandidateKind::Faction,
                    element: String::new(),
                    faction: fac.to_string(),
                    spliced: false,
                });
            }
        }
        struct NegJob {
            cand: StatCandidate,
            best: f64,
            worst: f64,
        }
        let mut neg_jobs: Vec<NegJob> = Vec::new();
        for c in neg_cands {
            if let Some((best_v, worst_v)) = shape_malus_values(class, c.shape_key, shape) {
                neg_jobs.push(NegJob {
                    cand: c,
                    best: best_v,
                    worst: worst_v,
                });
            }
        }
        let pos_entries: Vec<(StatCandidate, f64)> = best.entries.clone();
        let pos_refs: Vec<(&StatCandidate, f64)> =
            pos_entries.iter().map(|(c, v)| (c, *v)).collect();
        let ref_score = best.score;
        let ttk_goal = matches!(
            model::goal_kind(&goal),
            model::GoalKind::Ttk | model::GoalKind::TtkDirect
        );
        let weak_hits = base.weak > 0.0;
        on_progress(RankingProgress {
            stage: "Evaluando stats negativas",
            done: 0,
            total: neg_jobs.len(),
        });
        let neg_board = LiveBoard::new(
            "Stats negativas",
            goal_key.clone(),
            live_base.clone(),
            on_live,
        );
        neg_board.emit_current();
        let neg_done = AtomicUsize::new(0);
        let neg_results: Vec<NegativeStatRank> = neg_jobs
            .par_iter()
            .filter_map(|job| {
                if cancelled() {
                    return None;
                }
                let rv_best = make_riven(&pos_refs, Some((&job.cand, job.best)));
                let out_best = evaluate_mode(cat, &w, &base, &base_ctx, mode, rv_best);
                if cancelled() {
                    return None;
                }
                let rv_worst = make_riven(&pos_refs, Some((&job.cand, job.worst)));
                let out_worst = evaluate_mode(cat, &w, &base, &base_ctx, mode, rv_worst);
                let d = neg_done.fetch_add(1, Ordering::SeqCst) + 1;
                on_progress(RankingProgress {
                    stage: "Evaluando stats negativas",
                    done: d,
                    total: neg_jobs.len(),
                });
                let penalty_best = pct_change(out_best.score, ref_score);
                let penalty_worst = pct_change(out_worst.score, ref_score);
                neg_board.push(RankingLiveEntry {
                    title: format!(
                        "{} {}",
                        job.cand.label,
                        format_value(job.best, job.cand.unit)
                    ),
                    detail: "Negativo · mejor tirada sobre la mejor combinación".to_string(),
                    score: out_best.score,
                    gain_pct: pct_change(out_best.score, baseline_score),
                    mods: mods_names(&out_best.chosen),
                });
                let mut notes: Vec<String> = Vec::new();
                if job.cand.stat_key == "facv" {
                    if !enemy_bonus.is_empty() && job.cand.faction == enemy_bonus {
                        notes.push(format!("Afecta al objetivo actual ({})", job.cand.faction));
                    } else {
                        notes.push(format!(
                            "No afecta a este objetivo; sí contra {}",
                            job.cand.faction
                        ));
                    }
                }
                // Fire-rate locks only matter for the TTK metric; shot goals ignore fire rate
                // (and reload/ammo/statuses) by definition, which the notes explain below.
                if ttk_goal || job.cand.stat_key == "ms" {
                    if let Some(lock) = lock_note(&out_best.chosen, job.cand.stat_key) {
                        notes.push(lock);
                    }
                }
                if penalty_best.abs() < 0.005 && notes.is_empty() {
                    let noun = match model::goal_kind(&goal) {
                        model::GoalKind::Ttk => "DPS",
                        model::GoalKind::TtkDirect => "DPS directo",
                        model::GoalKind::PelletFull | model::GoalKind::PelletCold => {
                            "daño por perdigón"
                        }
                        _ => "daño por disparo",
                    };
                    let msg: Option<String> = match job.cand.stat_key {
                        "fr" if !ttk_goal => Some(format!(
                            "Sin efecto en {noun}: la cadencia no entra en la métrica."
                        )),
                        "rl" if !ttk_goal => Some(format!(
                            "Sin efecto en {noun}: la recarga no entra en la métrica."
                        )),
                        "mag" if !ttk_goal => Some(format!(
                            "Sin efecto en {noun}: el cargador no entra en la métrica."
                        )),
                        "dur" if !ttk_goal => {
                            Some(format!("Sin efecto en {noun}: no hay DoTs en la métrica."))
                        }
                        "status_damage" if !ttk_goal => {
                            Some(format!("Sin efecto en {noun}: no hay DoTs en la métrica."))
                        }
                        "sc" if !ttk_goal => Some(format!(
                            "Sin efecto en {noun}: la prob. de estado no altera el golpe directo."
                        )),
                        "weak_point_damage" | "weak_point_crit" if !weak_hits => {
                            Some("Sin efecto: 0 % de puntos débiles en el escenario.".to_string())
                        }
                        _ if !ttk_goal => Some(format!(
                            "Sin efecto en la métrica de {noun} con esta build."
                        )),
                        _ => Some("Sin efecto en el DPS con esta build.".to_string()),
                    };
                    if let Some(m) = msg {
                        notes.push(m);
                    }
                }
                Some(NegativeStatRank {
                    id: job.cand.id.clone(),
                    label: job.cand.label.clone(),
                    unit: job.cand.unit,
                    best_value: job.best,
                    worst_value: job.worst,
                    penalty_best_pct: penalty_best,
                    penalty_worst_pct: penalty_worst,
                    dps_best: pool * out_best.rate,
                    ttk_best: out_best.ttk,
                    shot_best: out_best.shot,
                    note: notes.join(" "),
                })
            })
            .collect();
        if cancelled() {
            return Ok(None);
        }
        let mut negs: Vec<NegativeStatRank> = neg_results;
        negs.sort_by(|a, b| {
            b.penalty_best_pct
                .total_cmp(&a.penalty_best_pct)
                .then_with(|| b.penalty_worst_pct.total_cmp(&a.penalty_worst_pct))
                .then_with(|| a.label.cmp(&b.label))
        });

        let rec_positive_entries = best.rank.entries.clone();
        let best_neg = negs.first().cloned();
        let (rec_dps, rec_ttk, rec_shot, rec_gain, rec_neg_value, rec_note) = match &best_neg {
            Some(n) => {
                let gain = if matches!(
                    model::goal_kind(&goal),
                    model::GoalKind::Ttk | model::GoalKind::TtkDirect
                ) {
                    pct_change(n.dps_best, baseline_dps)
                } else {
                    pct_change(n.shot_best, baseline_shot)
                };
                let mut note = match mode {
                    RankingMode::WithBuild => format!(
                        "Forma {}: negativos al mejor roll ({}), re-optimizando los 7 mods. ",
                        shape.label(),
                        format_value(n.best_value, n.unit)
                    ),
                    RankingMode::RivenOnly => format!(
                        "Forma {} (solo Riven): negativo al mejor roll ({}). ",
                        shape.label(),
                        format_value(n.best_value, n.unit)
                    ),
                };
                if !n.note.is_empty() {
                    note.push_str(&n.note);
                }
                (
                    n.dps_best,
                    n.ttk_best,
                    n.shot_best,
                    gain,
                    Some(n.best_value),
                    note,
                )
            }
            None => (
                best.rank.dps,
                best.rank.ttk,
                best.rank.shot,
                best.rank.gain_pct,
                None,
                format!("Forma {} sin negativo modelado.", shape.label()),
            ),
        };
        recommendation = Some(RivenRecommendation {
            shape,
            positives: rec_positive_entries,
            negative: best_neg,
            negative_value: rec_neg_value,
            dps: rec_dps,
            ttk: rec_ttk,
            shot: rec_shot,
            gain_pct: rec_gain,
            note: rec_note,
        });
        negatives = negs;
    }

    // ---------- unmodeled negatives (informational; zero effect in the engine) ----------
    let mut unmodeled_negatives: Vec<UnmodeledNegative> = Vec::new();
    for def in RIVEN_STATS.iter() {
        if def.modeled || def.selector {
            continue;
        }
        if let Some(r) = riven_ranges(class, def.key) {
            if let Some(m) = r.malus {
                let only_malus = RivenStatRanges {
                    bonus: None,
                    malus: Some(m),
                };
                let mut range = format_ranges(&only_malus, def.unit, false);
                if let Some(stripped) = range.strip_suffix(" (solo -)") {
                    range = stripped.to_string();
                }
                if !def.unit.is_empty() {
                    range.push(' ');
                    range.push_str(def.unit);
                }
                unmodeled_negatives.push(UnmodeledNegative {
                    label: def.label.to_string(),
                    range,
                });
            }
        }
    }

    let attack_name = w
        .entry(idx)
        .get("AttackName")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("Normal Attack")
        .to_string();
    Ok(Some(RivenRankingReport {
        mode,
        goal,
        weapon_name: w.name.clone(),
        slot: w.slot.clone(),
        attack_name,
        class,
        enemy_name,
        enemy_faction,
        enemy_level: base.level,
        baseline_dps,
        baseline_ttk,
        baseline_shot,
        baseline_mods,
        positives,
        combos,
        negatives,
        unmodeled_negatives,
        recommendation,
    }))
}

fn format_value(v: f64, unit: &str) -> String {
    let body = if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
    };
    let signed = if v > 0.0 { format!("+{body}") } else { body };
    if unit.is_empty() {
        signed
    } else {
        format!("{signed}{unit}")
    }
}
