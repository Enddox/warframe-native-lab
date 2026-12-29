//! Port of `warframe-autobuild/src/lib/build/compare.ts`.
//!
//! Includes the verdict helper (`verdictOf`), Riven state helpers and the full two-Riven
//! comparison flow (`compareRivens`): each Riven is fitted into the weapon by the precision-first
//! autobuild (`optimize` around the fixed Riven), then both builds and their no-Riven variants are
//! compared with paired Monte Carlo studies on common seeds, and a winner is declared only when
//! the 95% CI of the paired difference excludes zero.

use crate::web_engine::WebCatalog;
use crate::web_engine::combat::run_fight_sim;
use crate::web_engine::marginal::{
    MarginalEstimate, MarginalProgress, MarginalRunOutput, MarginalStudyOptions, MarginalVariant,
    SteadySummary, run_marginal_study_with, steady_summary,
};
use crate::web_engine::model::{
    BuildResult, BuildState, LiveBuild, RivenState, WebWeapon, context, evaluate_build, finish,
    optimize_with_live, rv_num,
};
use crate::web_engine::precision::horizon_for_rate;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WinnerKind {
    A,
    B,
    Tie,
    None,
}

impl WinnerKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            WinnerKind::A => "a",
            WinnerKind::B => "b",
            WinnerKind::Tie => "tie",
            WinnerKind::None => "none",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompareVerdict {
    pub winner: WinnerKind,
    /// Positive advantage of the winner over the other Riven, when available.
    pub advantage: Option<MarginalEstimate>,
    /// Signed A-vs-B estimate: positive means Riven A is faster (T_B / T_A - 1).
    pub signed: Option<MarginalEstimate>,
}

/// Web `emptyCompareRiven()`.
pub fn empty_compare_riven() -> RivenState {
    RivenState::empty_compare()
}

/// Web `rivenHasStats(rv)`, extended to every Riven stat key supported by the desktop form.
pub fn riven_has_stats(rv: &RivenState) -> bool {
    crate::riven_stats::RIVEN_STATS.iter().any(|def| {
        let raw = rv.stats.get(def.key);
        match raw {
            Some(s) if !s.is_empty() => rv_num(rv, def.key) != 0.0,
            _ => false,
        }
    })
}

/// Web `verdictOf(aOverB, bOverA)`.
///
/// `a_over_b` = paired study with full build A and variant B: gain > 0 means A kills faster.
/// `b_over_a` = paired study with full build B and variant A: gain > 0 means B kills faster.
pub fn verdict_of(
    a_over_b: Option<&MarginalEstimate>,
    b_over_a: Option<&MarginalEstimate>,
) -> CompareVerdict {
    let a = a_over_b;
    let b = b_over_a;
    if let Some(a) = a {
        if let Some(g) = a.gain {
            let ci = a.ci;
            if g > 0.0 && (ci.is_none() || g - ci.unwrap() > 0.0) {
                return CompareVerdict {
                    winner: WinnerKind::A,
                    advantage: Some(a.clone()),
                    signed: Some(a.clone()),
                };
            }
            if g < 0.0 && (ci.is_none() || g + ci.unwrap() < 0.0) {
                let adv = match b {
                    Some(b) if b.gain.map(|x| x > 0.0).unwrap_or(false) => Some(b.clone()),
                    _ => None,
                };
                return CompareVerdict {
                    winner: WinnerKind::B,
                    advantage: adv,
                    signed: Some(a.clone()),
                };
            }
            if ci.is_some() {
                return CompareVerdict {
                    winner: WinnerKind::Tie,
                    advantage: None,
                    signed: Some(a.clone()),
                };
            }
            if g > 0.0 {
                return CompareVerdict {
                    winner: WinnerKind::A,
                    advantage: Some(a.clone()),
                    signed: Some(a.clone()),
                };
            }
            if g < 0.0 {
                let adv = match b {
                    Some(b) if b.gain.map(|x| x > 0.0).unwrap_or(false) => Some(b.clone()),
                    _ => None,
                };
                return CompareVerdict {
                    winner: WinnerKind::B,
                    advantage: adv,
                    signed: Some(a.clone()),
                };
            }
            return CompareVerdict {
                winner: WinnerKind::Tie,
                advantage: None,
                signed: Some(a.clone()),
            };
        }
    }
    if let Some(b) = b {
        if let Some(g) = b.gain {
            if g > 0.0 {
                return CompareVerdict {
                    winner: WinnerKind::B,
                    advantage: Some(b.clone()),
                    signed: Some(b.clone()),
                };
            }
            if g < 0.0 {
                return CompareVerdict {
                    winner: WinnerKind::A,
                    advantage: None,
                    signed: Some(b.clone()),
                };
            }
            return CompareVerdict {
                winner: WinnerKind::Tie,
                advantage: None,
                signed: Some(b.clone()),
            };
        }
    }
    if let Some(a) = a {
        if a.missing_variant > 0 {
            return CompareVerdict {
                winner: WinnerKind::A,
                advantage: None,
                signed: Some(a.clone()),
            };
        }
    }
    if let Some(b) = b {
        if b.missing_variant > 0 {
            return CompareVerdict {
                winner: WinnerKind::B,
                advantage: None,
                signed: Some(b.clone()),
            };
        }
    }
    CompareVerdict {
        winner: WinnerKind::None,
        advantage: None,
        signed: None,
    }
}

#[derive(Debug, Clone)]
pub struct ComparedBuild {
    pub rv: RivenState,
    pub chosen: Vec<Value>,
    pub result: BuildResult,
    pub summary: SteadySummary,
    pub marginal: Option<MarginalEstimate>,
}

#[derive(Debug, Clone)]
pub struct CompareResult {
    pub w: WebWeapon,
    pub idx: usize,
    pub horizon: f64,
    pub enemy_name: String,
    pub pool: f64,
    pub a: ComparedBuild,
    pub b: ComparedBuild,
    pub a_over_b: Option<MarginalEstimate>,
    pub b_over_a: Option<MarginalEstimate>,
    pub verdict: CompareVerdict,
}

fn is_riven_mod(m: &Value) -> bool {
    matches!(m.get("isRiven"), Some(Value::Bool(true)))
}

fn study_full(
    o: &MarginalStudyOptions<'_>,
    full_samples: &mut Vec<Option<f64>>,
) -> Option<BTreeMap<String, MarginalEstimate>> {
    run_marginal_study_with(
        o,
        |cfg, enemy, env, runs, seed| {
            MarginalRunOutput::from_fight_sim(&run_fight_sim(cfg, enemy, env, runs, seed))
        },
        || {},
        |_e: &BTreeMap<String, MarginalEstimate>, _p: MarginalProgress| {},
        |s| {
            *full_samples = s.to_vec();
        },
        || false,
    )
}

/// Live state of one side (Riven A or B) while the comparison runs.
#[derive(Debug, Clone, Default)]
pub struct CompareSideLive {
    pub phase: &'static str,
    pub mods: Vec<String>,
    pub score: f64,
    pub provisional: bool,
}

/// Live snapshot of the two-Riven comparison (no winner/advantage until the final result).
#[derive(Debug, Clone, Default)]
pub struct CompareLive {
    pub phase: &'static str,
    pub goal: String,
    pub a: Option<CompareSideLive>,
    pub b: Option<CompareSideLive>,
}

fn mod_names_of(mods: &[Value]) -> Vec<String> {
    mods.iter()
        .filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_string))
        .collect()
}

/// Full port of the Riven Compare page flow (`runCompare` in `RivenComparePage.tsx`).
///
/// `base` follows `parseCompareState` conventions: shared weapon/scenario options are kept, while
/// Riven, forced mods, auto arcane/element and exhaustive flag are cleared exactly like the web
/// page's base state.
pub fn compare_rivens(
    cat: &WebCatalog,
    w: &WebWeapon,
    base: &BuildState,
    a: &RivenState,
    b: &RivenState,
) -> Result<CompareResult, String> {
    compare_rivens_with_live(cat, w, base, a, b, &|_| {})
}

/// Like [`compare_rivens`], emitting [`CompareLive`] snapshots while each Riven is optimized and
/// while the paired studies run. Never declares a winner before the final verdict.
pub fn compare_rivens_with_live(
    cat: &WebCatalog,
    w: &WebWeapon,
    base: &BuildState,
    a: &RivenState,
    b: &RivenState,
    on_live: &(dyn Fn(CompareLive) + Sync),
) -> Result<CompareResult, String> {
    let mut base = base.clone();
    base.rv = RivenState::default();
    base.forced_mods.clear();
    base.auto_arc = false;
    base.auto_elem = false;
    base.elem_bonus.clear();
    base.exh = false;

    let goal_key = if base.goal.is_empty() {
        "dps".to_string()
    } else {
        base.goal.clone()
    };
    let mut live = CompareLive {
        phase: "Optimizando Riven A",
        goal: goal_key.clone(),
        a: None,
        b: None,
    };
    on_live(live.clone());

    let mut state_a = base.clone();
    let mut rv_a = a.clone();
    rv_a.on = true;
    state_a.rv = rv_a;
    state_a.forced_mods.clear();
    let ctx_a = context(cat, w, base.idx, &state_a);
    let mut env_a = json!({});
    let chosen_a = {
        let mut cb = |lb: LiveBuild| {
            live.a = Some(CompareSideLive {
                phase: lb.phase,
                mods: lb.mods,
                score: lb.score,
                provisional: lb.provisional,
            });
            on_live(live.clone());
        };
        optimize_with_live(&ctx_a, &ctx_a.lib, &mut env_a, false, &mut cb)
    };
    let res_a = finish(cat, &ctx_a, &chosen_a, None);
    live.a = Some(CompareSideLive {
        phase: "Build A lista",
        mods: mod_names_of(&res_a.chosen),
        score: res_a.built.score,
        provisional: false,
    });
    live.phase = "Optimizando Riven B";
    on_live(live.clone());

    let mut state_b = base.clone();
    let mut rv_b = b.clone();
    rv_b.on = true;
    state_b.rv = rv_b;
    state_b.forced_mods.clear();
    let ctx_b = context(cat, w, base.idx, &state_b);
    let mut env_b = json!({});
    let chosen_b = {
        let mut cb = |lb: LiveBuild| {
            live.b = Some(CompareSideLive {
                phase: lb.phase,
                mods: lb.mods,
                score: lb.score,
                provisional: lb.provisional,
            });
            on_live(live.clone());
        };
        optimize_with_live(&ctx_b, &ctx_b.lib, &mut env_b, false, &mut cb)
    };
    let res_b = finish(cat, &ctx_b, &chosen_b, None);
    live.b = Some(CompareSideLive {
        phase: "Build B lista",
        mods: mod_names_of(&res_b.chosen),
        score: res_b.built.score,
        provisional: false,
    });
    live.phase = "Comparando rendimiento";
    on_live(live.clone());

    let horizon = horizon_for_rate(res_a.built.ev.rate.min(res_b.built.ev.rate));
    let eval_env = json!({"T": horizon, "shieldMech": base.shield_mech});
    let goal = goal_key.as_str();

    let chosen_a_no_riven: Vec<Value> = chosen_a
        .iter()
        .filter(|m| !is_riven_mod(m))
        .cloned()
        .collect();
    let chosen_b_no_riven: Vec<Value> = chosen_b
        .iter()
        .filter(|m| !is_riven_mod(m))
        .cloned()
        .collect();
    let wb_a0 = evaluate_build(
        &res_a.base,
        &chosen_a_no_riven,
        &res_a.enemy,
        &eval_env,
        goal,
        &res_a.opts.to_json(),
    );
    let wb_b0 = evaluate_build(
        &res_b.base,
        &chosen_b_no_riven,
        &res_b.enemy,
        &eval_env,
        goal,
        &res_b.opts.to_json(),
    );

    let common_env = json!({"shieldMech": base.shield_mech});
    let opts_a = MarginalStudyOptions {
        full_cfg: &res_a.built.cfg,
        enemy: &res_a.enemy,
        env: Some(&common_env),
        variants: vec![
            MarginalVariant {
                key: "B".to_string(),
                cfg: res_b.built.cfg.clone(),
            },
            MarginalVariant {
                key: "A0".to_string(),
                cfg: wb_a0.cfg.clone(),
            },
        ],
        t: horizon,
        warmup_kills: Some(5.0),
        initial_runs: Some(48.0),
        batch_runs: Some(24.0),
        max_runs: Some(192.0),
        seed: Some(1),
        abs_tol: None,
        rel_tol: None,
    };
    let mut full_a: Vec<Option<f64>> = Vec::new();
    let study_a =
        study_full(&opts_a, &mut full_a).ok_or_else(|| "Marginal study A cancelled".to_string())?;

    let opts_b = MarginalStudyOptions {
        full_cfg: &res_b.built.cfg,
        enemy: &res_b.enemy,
        env: Some(&common_env),
        variants: vec![
            MarginalVariant {
                key: "A".to_string(),
                cfg: res_a.built.cfg.clone(),
            },
            MarginalVariant {
                key: "B0".to_string(),
                cfg: wb_b0.cfg.clone(),
            },
        ],
        t: horizon,
        warmup_kills: Some(5.0),
        initial_runs: Some(48.0),
        batch_runs: Some(24.0),
        max_runs: Some(192.0),
        seed: Some(1),
        abs_tol: None,
        rel_tol: None,
    };
    let mut full_b: Vec<Option<f64>> = Vec::new();
    let study_b =
        study_full(&opts_b, &mut full_b).ok_or_else(|| "Marginal study B cancelled".to_string())?;

    let pool = crate::web_engine::sim::get_num(&res_a.enemy, "pool");
    let enemy_name = crate::web_engine::sim::get_str(&res_a.enemy, "name")
        .unwrap_or("")
        .to_string();
    let a_over_b = study_a.get("B").cloned();
    let b_over_a = study_b.get("A").cloned();
    let verdict = verdict_of(a_over_b.as_ref(), b_over_a.as_ref());
    let marginal_a = study_a.get("A0").cloned();
    let marginal_b = study_b.get("B0").cloned();

    Ok(CompareResult {
        w: w.clone(),
        idx: base.idx,
        horizon,
        enemy_name,
        pool,
        a: ComparedBuild {
            rv: a.clone(),
            chosen: chosen_a,
            summary: steady_summary(&full_a, pool),
            marginal: marginal_a,
            result: res_a,
        },
        b: ComparedBuild {
            rv: b.clone(),
            chosen: chosen_b,
            summary: steady_summary(&full_b, pool),
            marginal: marginal_b,
            result: res_b,
        },
        a_over_b,
        b_over_a,
        verdict,
    })
}
