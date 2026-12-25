//! Exact port of `warframe-autobuild/src/engines/marginal.ts`.
//!
//! Paired Monte Carlo % DPS contributions: each variant ("this build without slot X") runs the same
//! seeds and horizon as the full build, discards the same warm-up kills and compares steady
//! inter-kill intervals run by run (`gain_r = T_without[r] / T_full[r] - 1`). Common random numbers
//! make the paired estimate much tighter than two independent simulations.
//!
//! The web version is async (`runMarginalStudy` yields to the UI). The desktop core exposes the
//! exact same sequencing synchronously: `run_marginal_study` uses the real `fightSim` runner,
//! while `run_marginal_study_with` accepts a custom runner/callbacks (used by tests and the UI to
//! receive progress, full-build samples and cancellation).

use crate::web_engine::combat::{BuffExt, FightSimResult, run_fight_sim};
use crate::web_engine::sim::Config;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};

pub const MARGINAL_Z95: f64 = 1.96;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PairedGain {
    /// Mean paired kill-speed gain, in percent. Positive means removing the slot slows the fight.
    pub gain: Option<f64>,
    /// 95% confidence half-width, in percentage points.
    pub ci: Option<f64>,
    /// Paired run positions examined (min of both sample lengths).
    pub runs: usize,
    /// Pairs where both the full build and the variant killed at least once.
    pub valid: usize,
    pub missing_full: usize,
    pub missing_variant: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MarginalEstimate {
    pub gain: Option<f64>,
    pub ci: Option<f64>,
    pub runs: usize,
    pub valid: usize,
    pub missing_full: usize,
    pub missing_variant: usize,
    pub converged: bool,
    pub at_max: bool,
}

impl MarginalEstimate {
    pub fn from_paired(pg: PairedGain, converged: bool, at_max: bool) -> Self {
        Self {
            gain: pg.gain,
            ci: pg.ci,
            runs: pg.runs,
            valid: pg.valid,
            missing_full: pg.missing_full,
            missing_variant: pg.missing_variant,
            converged,
            at_max,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MarginalVariant {
    pub key: String,
    pub cfg: Config,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MarginalProgress {
    pub full_runs: usize,
    pub done: bool,
}

/// Result of one runner call. `per_run` mirrors `FightSimResult::steady_per_run` (index-aligned,
/// `None` when the run killed nobody). When `per_run` is `None`, `samples` is used as-is
/// (compatibility for custom runners in tests, as in the TS `perRunOf` helper).
#[derive(Debug, Clone, Default)]
pub struct MarginalRunOutput {
    pub per_run: Option<Vec<Option<f64>>>,
    pub samples: Vec<f64>,
}

impl MarginalRunOutput {
    pub fn from_fight_sim(sim: &FightSimResult) -> Self {
        Self {
            per_run: Some(sim.steady_per_run.clone()),
            samples: sim.steady_samples.clone(),
        }
    }

    fn per_run_of(&self) -> Vec<Option<f64>> {
        match &self.per_run {
            Some(v) => v.clone(),
            None => self.samples.iter().map(|x| Some(*x)).collect(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MarginalStudyOptions<'a> {
    pub full_cfg: &'a Config,
    pub enemy: &'a Value,
    pub env: Option<&'a Value>,
    pub variants: Vec<MarginalVariant>,
    pub t: f64,
    pub warmup_kills: Option<f64>,
    pub initial_runs: Option<f64>,
    pub batch_runs: Option<f64>,
    pub max_runs: Option<f64>,
    pub seed: Option<u32>,
    pub abs_tol: Option<f64>,
    pub rel_tol: Option<f64>,
}

impl<'a> MarginalStudyOptions<'a> {
    pub fn new(
        full_cfg: &'a Config,
        enemy: &'a Value,
        t: f64,
        variants: Vec<MarginalVariant>,
    ) -> Self {
        Self {
            full_cfg,
            enemy,
            env: None,
            variants,
            t,
            warmup_kills: None,
            initial_runs: None,
            batch_runs: None,
            max_runs: None,
            seed: None,
            abs_tol: None,
            rel_tol: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SteadySummary {
    pub runs: usize,
    pub valid: usize,
    pub ttk: Option<f64>,
    pub dps: Option<f64>,
    pub kpm: Option<f64>,
}

/// Mirrors `pairedGain(full, variant)`.
pub fn paired_gain(full: &[Option<f64>], variant: &[Option<f64>]) -> PairedGain {
    let n = full.len().min(variant.len());
    let mut ratios: Vec<f64> = Vec::new();
    let mut missing_full = 0usize;
    let mut missing_variant = 0usize;
    for i in 0..n {
        let tf = full[i];
        let tv = variant[i];
        let f_ok = matches!(tf, Some(v) if v.is_finite() && v > 0.0);
        let v_ok = matches!(tv, Some(v) if v.is_finite() && v > 0.0);
        if !f_ok {
            missing_full += 1;
            continue;
        }
        if !v_ok {
            missing_variant += 1;
            continue;
        }
        ratios.push(tv.unwrap() / tf.unwrap() - 1.0);
    }
    if ratios.is_empty() {
        return PairedGain {
            gain: None,
            ci: None,
            runs: n,
            valid: 0,
            missing_full,
            missing_variant,
        };
    }
    let mean = ratios.iter().sum::<f64>() / ratios.len() as f64;
    let mut ci = None;
    if ratios.len() >= 2 {
        let mut sq = 0.0;
        for v in &ratios {
            let d = *v - mean;
            sq += d * d;
        }
        let sd = (sq / (ratios.len() as f64 - 1.0)).sqrt();
        let se = sd / (ratios.len() as f64).sqrt();
        ci = Some(MARGINAL_Z95 * se * 100.0);
    }
    PairedGain {
        gain: Some(mean * 100.0),
        ci,
        runs: n,
        valid: ratios.len(),
        missing_full,
        missing_variant,
    }
}

/// Mean steady inter-kill interval and effective DPS vs an enemy with the given health pool.
pub fn steady_summary(samples: &[Option<f64>], pool: f64) -> SteadySummary {
    let mut vals: Vec<f64> = Vec::new();
    for v in samples {
        if let Some(x) = v {
            if x.is_finite() && *x > 0.0 {
                vals.push(*x);
            }
        }
    }
    if vals.is_empty() {
        return SteadySummary {
            runs: samples.len(),
            valid: 0,
            ttk: None,
            dps: None,
            kpm: None,
        };
    }
    let ttk = vals.iter().sum::<f64>() / vals.len() as f64;
    SteadySummary {
        runs: samples.len(),
        valid: vals.len(),
        ttk: Some(ttk),
        dps: if pool > 0.0 { Some(pool / ttk) } else { None },
        kpm: Some(60.0 / ttk),
    }
}

/// Mirrors `marginalTolerance(gain, absTol = 0.5, relTol = 0.02)`.
pub fn marginal_tolerance(gain: f64, abs_tol: f64, rel_tol: f64) -> f64 {
    abs_tol.max(rel_tol * gain.abs())
}

fn seed_for(seed0: u32, start: usize) -> u32 {
    // JS: (seed0 + start * 7919) >>> 0
    (seed0 as u64).wrapping_add((start as u64).wrapping_mul(7919)) as u32
}

fn build_env(o: &MarginalStudyOptions<'_>, warmup: f64) -> Value {
    let mut map = match o.env {
        Some(Value::Object(m)) => m.clone(),
        _ => Map::new(),
    };
    map.insert("T".to_string(), Value::from(o.t));
    map.insert("warmupKills".to_string(), Value::from(warmup));
    map.insert("trace".to_string(), Value::Bool(false));
    map.insert("trackStats".to_string(), Value::Bool(false));
    Value::Object(map)
}

fn ensure_full<R, Y, C>(
    target: usize,
    max_runs: usize,
    full: &mut Vec<Option<f64>>,
    full_cfg: &Config,
    enemy: &Value,
    env: &Value,
    seed0: u32,
    runner: &mut R,
    yield_control: &mut Y,
    is_cancelled: &C,
) -> bool
where
    R: FnMut(&Config, &Value, &Value, usize, u32) -> MarginalRunOutput,
    Y: FnMut(),
    C: Fn() -> bool,
{
    while full.len() < target && full.len() < max_runs {
        if is_cancelled() {
            return false;
        }
        let count = (target - full.len()).min(max_runs - full.len());
        let sim = runner(full_cfg, enemy, env, count, seed_for(seed0, full.len()));
        full.extend(sim.per_run_of());
        if is_cancelled() {
            return false;
        }
        yield_control();
    }
    !is_cancelled()
}

/// Exact port of `runMarginalStudy` with custom runner and callbacks.
///
/// Returns `None` when cancelled. Progress and full-sample callbacks mirror the web options;
/// `yield_control` is called at the same points as the TS `await yieldControl()`.
pub fn run_marginal_study_with<R, Y, P, S, C>(
    o: &MarginalStudyOptions<'_>,
    mut runner: R,
    mut yield_control: Y,
    mut on_progress: P,
    mut on_full_samples: S,
    is_cancelled: C,
) -> Option<BTreeMap<String, MarginalEstimate>>
where
    R: FnMut(&Config, &Value, &Value, usize, u32) -> MarginalRunOutput,
    Y: FnMut(),
    P: FnMut(&BTreeMap<String, MarginalEstimate>, MarginalProgress),
    S: FnMut(&[Option<f64>]),
    C: Fn() -> bool,
{
    let variants = &o.variants;
    let mut estimates: BTreeMap<String, MarginalEstimate> = BTreeMap::new();
    if variants.is_empty() {
        on_progress(
            &estimates,
            MarginalProgress {
                full_runs: 0,
                done: true,
            },
        );
        return Some(estimates);
    }
    let max_runs = o.max_runs.unwrap_or(192.0).floor().max(1.0) as usize;
    let initial = o
        .initial_runs
        .unwrap_or(48.0)
        .floor()
        .min(max_runs as f64)
        .max(2.0) as usize;
    let batch = o.batch_runs.unwrap_or(24.0).floor().max(1.0) as usize;
    let warmup = o.warmup_kills.unwrap_or(5.0).floor().max(0.0);
    let seed0 = o.seed.unwrap_or(1);
    let abs_tol = o.abs_tol.unwrap_or(0.5);
    let rel_tol = o.rel_tol.unwrap_or(0.02);
    let env = build_env(o, warmup);

    let mut full_samples: Vec<Option<f64>> = Vec::new();
    let mut variant_samples: BTreeMap<String, Vec<Option<f64>>> = BTreeMap::new();
    for v in variants {
        variant_samples.insert(v.key.clone(), Vec::new());
    }
    let mut active: HashSet<String> = variants.iter().map(|v| v.key.clone()).collect();

    let mut target = initial;
    while !active.is_empty() && target <= max_runs {
        if !ensure_full(
            target,
            max_runs,
            &mut full_samples,
            o.full_cfg,
            o.enemy,
            &env,
            seed0,
            &mut runner,
            &mut yield_control,
            &is_cancelled,
        ) {
            return None;
        }
        on_full_samples(&full_samples);
        for v in variants {
            if !active.contains(&v.key) {
                continue;
            }
            if is_cancelled() {
                return None;
            }
            let samples = variant_samples.get_mut(&v.key).expect("variant samples");
            let need = target.min(max_runs).saturating_sub(samples.len());
            if need > 0 {
                let sim = runner(&v.cfg, o.enemy, &env, need, seed_for(seed0, samples.len()));
                samples.extend(sim.per_run_of());
                if is_cancelled() {
                    return None;
                }
            }
            let pg = paired_gain(&full_samples, samples);
            let tol = match pg.gain {
                None => 0.0,
                Some(g) => marginal_tolerance(g, abs_tol, rel_tol),
            };
            let converged = pg.ci.is_some() && pg.gain.is_some() && pg.ci.unwrap() <= tol;
            let at_max = pg.runs >= max_runs;
            estimates.insert(
                v.key.clone(),
                MarginalEstimate::from_paired(pg, converged, at_max),
            );
            if converged || at_max {
                active.remove(&v.key);
            }
            on_progress(
                &estimates,
                MarginalProgress {
                    full_runs: full_samples.len(),
                    done: active.is_empty(),
                },
            );
            yield_control();
        }
        if target >= max_runs {
            break;
        }
        target = (target + batch).min(max_runs);
    }
    Some(estimates)
}

/// Convenience: exact `runMarginalStudy` using the real shot-by-shot `fightSim` runner and no
/// callbacks (desktop synchronous execution).
pub fn run_marginal_study(
    o: &MarginalStudyOptions<'_>,
) -> Option<BTreeMap<String, MarginalEstimate>> {
    run_marginal_study_with(
        o,
        |cfg, enemy, env, runs, seed| {
            let sim = run_fight_sim(cfg, enemy, env, runs, seed);
            MarginalRunOutput::from_fight_sim(&sim)
        },
        || {},
        |_e, _p| {},
        |_s| {},
        || false,
    )
}

/// Same exact study as [`run_marginal_study`], with cancellation and progress callbacks for the
/// UI. The runner is the real `run_fight_sim` and the yield hook is a no-op, so the sequence of
/// simulation calls and seeds matches [`run_marginal_study`] exactly.
pub fn run_marginal_study_exact<C, P>(
    o: &MarginalStudyOptions<'_>,
    is_cancelled: C,
    on_progress: P,
) -> Option<BTreeMap<String, MarginalEstimate>>
where
    C: Fn() -> bool,
    P: FnMut(&BTreeMap<String, MarginalEstimate>, MarginalProgress),
{
    run_marginal_study_with(
        o,
        |cfg, enemy, env, runs, seed| {
            let sim = run_fight_sim(cfg, enemy, env, runs, seed);
            MarginalRunOutput::from_fight_sim(&sim)
        },
        || {},
        on_progress,
        |_s| {},
        is_cancelled,
    )
}

/// Re-exported helper for callers that want the observed buff map from a simulation.
pub fn observed_from_sim(sim: &FightSimResult) -> &std::collections::HashMap<String, BuffExt> {
    &sim.buff_stats
}
