//! Exact port of `warframe-autobuild/src/engines/precision.ts`.
//!
//! Adaptive Monte Carlo ranking over the shot-by-shot `fightSim` engine. Candidates are compared
//! with common seeds; batches continue on the leader and every statistically close rival until the
//! gap is larger than the combined standard error (`z = 2.5`) or `maxRuns` is reached.

use crate::web_engine::combat::steady_samples_parallel;
use crate::web_engine::sim::Config;
use rayon::prelude::*;
use serde_json::{Map, Value};

/// Pick a simulation horizon long enough to observe `min_kills` expected kills, stepped in 60 s
/// blocks up to `max_t` (slow melee still gets 20-30 kills instead of a noisy handful).
///
/// Mirrors `horizonForRate(rate, minKills = 30, maxT = 300)`.
pub fn horizon_for_rate(rate: f64) -> f64 {
    horizon_for_rate_with(rate, 30.0, 300.0)
}

/// Mirrors `horizonForRate(rate, minKills, maxT)` with explicit parameters.
pub fn horizon_for_rate_with(rate: f64, min_kills: f64, max_t: f64) -> f64 {
    if !(rate > 0.0) || !rate.is_finite() {
        return max_t;
    }
    let mut t = 60.0_f64;
    while t < max_t && rate * t < min_kills {
        t += 60.0;
    }
    t
}

#[derive(Debug, Clone)]
pub struct McCandidate {
    pub id: usize,
    pub cfg: Config,
    /// Per-candidate horizon overriding `McRaceOptions::t`.
    pub t: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct McRaceOptions<'a> {
    pub enemy: &'a Value,
    pub env: Option<&'a Value>,
    pub initial_runs: Option<usize>,
    pub batch_runs: Option<usize>,
    pub max_runs: Option<usize>,
    pub warmup_kills: Option<f64>,
    pub z: Option<f64>,
    pub seed: Option<u32>,
    pub t: Option<f64>,
}

impl<'a> McRaceOptions<'a> {
    pub fn new(enemy: &'a Value) -> Self {
        Self {
            enemy,
            env: None,
            initial_runs: None,
            batch_runs: None,
            max_runs: None,
            warmup_kills: None,
            z: None,
            seed: None,
            t: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct McStats {
    pub mean: f64,
    pub sd: f64,
    pub se: f64,
    pub runs: usize,
    pub samples: usize,
    pub rate: f64,
    pub finite: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct McResult {
    pub id: usize,
    pub mean: f64,
    pub sd: f64,
    pub se: f64,
    pub runs: usize,
    pub samples: usize,
    pub rate: f64,
    pub finite: bool,
}

impl From<(usize, McStats)> for McResult {
    fn from((id, s): (usize, McStats)) -> Self {
        Self {
            id,
            mean: s.mean,
            sd: s.sd,
            se: s.se,
            runs: s.runs,
            samples: s.samples,
            rate: s.rate,
            finite: s.finite,
        }
    }
}

fn stats_of(samples: &[f64], runs: usize) -> McStats {
    let n = samples.len();
    if n == 0 {
        return McStats {
            mean: f64::INFINITY,
            sd: f64::INFINITY,
            se: f64::INFINITY,
            runs,
            samples: 0,
            rate: 0.0,
            finite: false,
        };
    }
    let mut sum = 0.0;
    for v in samples {
        sum += *v;
    }
    let mean = sum / n as f64;
    if n < 2 {
        return McStats {
            mean,
            sd: f64::INFINITY,
            se: f64::INFINITY,
            runs,
            samples: n,
            rate: if mean > 0.0 { 1.0 / mean } else { 0.0 },
            finite: true,
        };
    }
    let mut sq = 0.0;
    for v in samples {
        let d = *v - mean;
        sq += d * d;
    }
    let sd = (sq / (n as f64 - 1.0)).sqrt();
    let se = sd / (n as f64).sqrt();
    McStats {
        mean,
        sd,
        se,
        runs,
        samples: n,
        rate: if mean > 0.0 { 1.0 / mean } else { 0.0 },
        finite: true,
    }
}

fn same_samples(a: &[f64], b: &[f64]) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    for (x, y) in a.iter().zip(b.iter()) {
        if (x - y).abs() > 1e-12 {
            return false;
        }
    }
    true
}

fn run_seed(seed: u32, runs: usize) -> u32 {
    // JS: (seed + s.runs * 7919) >>> 0
    (seed as u64).wrapping_add((runs as u64).wrapping_mul(7919)) as u32
}

/// Exact port of `raceMonteCarlo(cands, o)`.
///
/// `o.env` is merged into each `fightSim` call with `T`, `warmupKills` and `trace: false`.
pub fn race_monte_carlo(cands: &[McCandidate], o: &McRaceOptions<'_>) -> Vec<McResult> {
    let initial = o.initial_runs.unwrap_or(24).max(2);
    let batch = o.batch_runs.unwrap_or(24).max(1);
    let max_runs = o.max_runs.unwrap_or(192).max(initial);
    let warmup = o.warmup_kills.unwrap_or(5.0).floor().max(0.0);
    let z = o.z.unwrap_or(2.5);
    let seed = o.seed.unwrap_or(1);
    let base_env = o.env;
    let default_t = o.t.unwrap_or(60.0);

    struct State {
        runs: usize,
        samples: Vec<f64>,
    }
    let mut st: Vec<State> = cands
        .iter()
        .map(|_| State {
            runs: 0,
            samples: Vec::new(),
        })
        .collect();

    // Evaluate a batch of runs for candidate `i` (pure function of the already-finished run count).
    let run_batch = |i: usize, count: usize, done_runs: usize| -> (usize, usize, Vec<f64>) {
        let b = count.min(max_runs.saturating_sub(done_runs));
        if b == 0 {
            return (i, 0, Vec::new());
        }
        let t = cands[i].t.unwrap_or(default_t);
        let mut env = match base_env {
            Some(Value::Object(m)) => m.clone(),
            _ => Map::new(),
        };
        env.insert("T".to_string(), Value::from(t));
        env.insert("warmupKills".to_string(), Value::from(warmup));
        env.insert("trace".to_string(), Value::Bool(false));
        let env = Value::Object(env);
        let samples =
            steady_samples_parallel(&cands[i].cfg, o.enemy, &env, b, run_seed(seed, done_runs));
        (i, b, samples)
    };
    let apply = |adds: Vec<(usize, usize, Vec<f64>)>, st: &mut Vec<State>| {
        for (i, b, samples) in adds {
            st[i].runs += b;
            st[i].samples.extend_from_slice(&samples);
        }
    };

    // Initial batch: candidates in parallel, and each candidate's runs in parallel inside
    // `steady_samples_parallel`. Results are applied in candidate/run order (same samples).
    let initial_adds: Vec<(usize, usize, Vec<f64>)> = (0..cands.len())
        .into_par_iter()
        .map(|i| run_batch(i, initial, st[i].runs))
        .collect();
    apply(initial_adds, &mut st);

    for _guard in 0..64 {
        let stats: Vec<McStats> = st.iter().map(|s| stats_of(&s.samples, s.runs)).collect();
        let mut finite_idx: Vec<usize> = stats
            .iter()
            .enumerate()
            .filter(|(_, s)| s.finite)
            .map(|(i, _)| i)
            .collect();
        if finite_idx.is_empty() {
            break;
        }
        finite_idx.sort_by(|&a, &b| {
            stats[a]
                .mean
                .partial_cmp(&stats[b].mean)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let best = finite_idx[0];
        let bs = stats[best];
        let mut hot: Vec<usize> = Vec::new();
        for &i in &finite_idx {
            if i == best {
                continue;
            }
            // Identical per-run samples under the same seeds mean identical kill behaviour on these
            // runs (e.g. several one-shot builds sharing fire rate/reload): extra runs cannot separate them.
            if same_samples(&st[i].samples, &st[best].samples) {
                continue;
            }
            let s = stats[i];
            let se_or_inf = |v: f64| {
                if v == 0.0 || v.is_nan() {
                    f64::INFINITY
                } else {
                    v
                }
            };
            let bse = se_or_inf(bs.se);
            let sse = se_or_inf(s.se);
            let threshold = z * (bse * bse + sse * sse).sqrt();
            if !(s.mean - bs.mean > threshold) {
                hot.push(i);
            }
        }
        if hot.is_empty() {
            break;
        }
        let mut to_run: Vec<usize> = Vec::with_capacity(1 + hot.len());
        to_run.push(best);
        to_run.extend(hot);
        to_run.retain(|&i| st[i].runs < max_runs);
        if to_run.is_empty() {
            break;
        }
        let adds: Vec<(usize, usize, Vec<f64>)> = to_run
            .par_iter()
            .map(|&i| run_batch(i, batch, st[i].runs))
            .collect();
        apply(adds, &mut st);
    }

    let mut out: Vec<McResult> = cands
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let s = stats_of(&st[i].samples, st[i].runs);
            McResult {
                id: c.id,
                mean: s.mean,
                sd: s.sd,
                se: s.se,
                runs: s.runs,
                samples: s.samples,
                rate: s.rate,
                finite: s.finite,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        if a.finite != b.finite {
            return if a.finite {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            };
        }
        a.mean
            .partial_cmp(&b.mean)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}
