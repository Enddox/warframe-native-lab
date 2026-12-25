//! Precision-first build optimizer: beam search on the analytic model, deterministic event
//! screening, an adaptive Monte Carlo race with the stochastic event engine and an optional
//! exhaustive enumerator with a hard evaluation budget.

use crate::analytic::{AnalyticResult, evaluate_analytic, score_analytic};
use crate::build::{BuildOptions, ConfiguredBuild, configure};
use crate::combat::{FightResult, simulate, steady_samples};
use crate::types::{Arcane, DataStore, EnemyStats, Mod, Weapon};
use rayon::prelude::*;
use std::collections::HashSet;
use std::time::Instant;

pub const SLOT_COUNT: usize = 8;
pub const MAX_ELEMENTS: usize = 4;

#[derive(Debug, Clone)]
pub struct OptimizeConfig {
    pub beam_width: usize,
    pub final_width: usize,
    pub polish_top: usize,
    pub polish_rounds: usize,
    pub mc_initial_runs: usize,
    pub mc_batch_runs: usize,
    pub mc_max_runs: usize,
    pub mc_candidates: usize,
    pub seed: u64,
    pub warmup_kills: usize,
    pub max_kills: usize,
    pub budget: Option<usize>,
}

impl Default for OptimizeConfig {
    fn default() -> Self {
        Self {
            beam_width: 20,
            final_width: 28,
            polish_top: 5,
            polish_rounds: 2,
            mc_initial_runs: 24,
            mc_batch_runs: 24,
            mc_max_runs: 96,
            mc_candidates: 4,
            seed: 1,
            warmup_kills: 5,
            max_kills: 40,
            budget: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RaceEntry {
    pub mods: Vec<Mod>,
    pub runs: usize,
    pub mean_ttk: f64,
    pub se: f64,
    pub finite: bool,
}

#[derive(Debug, Clone)]
pub struct OptimizeResult {
    pub mods: Vec<Mod>,
    pub cfg: ConfiguredBuild,
    pub analytic: AnalyticResult,
    pub deterministic: FightResult,
    pub monte_carlo: Option<FightResult>,
    pub race: Vec<RaceEntry>,
    pub elapsed_ms: f64,
    pub candidates_evaluated: usize,
    pub exhaustive: bool,
    pub budget_hit: bool,
}

fn conflicts(candidate: &Mod, chosen: &[Mod]) -> bool {
    chosen.iter().any(|c| {
        candidate.name == c.name
            || candidate.excludes.iter().any(|x| x == &c.name)
            || c.excludes.iter().any(|x| x == &candidate.name)
    })
}

fn elem_count(mods: &[Mod]) -> usize {
    mods.iter().filter(|m| m.element().is_some()).count()
}

fn trigger_ok(mod_: &Mod, weapon: &Weapon, attack_index: usize) -> bool {
    let entry = weapon
        .entries
        .get(attack_index)
        .unwrap_or_else(|| weapon.main());
    if let Some(req) = &mod_.requires_trigger {
        if !entry.trigger.to_lowercase().contains(&req.to_lowercase()) {
            return false;
        }
    }
    if let Some(req) = &mod_.requires_weapon {
        if &weapon.name != req {
            return false;
        }
    }
    if !mod_.requires_weapons.is_empty() && !mod_.requires_weapons.iter().any(|x| x == &weapon.name)
    {
        return false;
    }
    if mod_.exclude_weapons.iter().any(|x| x == &weapon.name) {
        return false;
    }
    if !mod_.only_classes.is_empty() && !mod_.only_classes.iter().any(|x| x == &entry.class) {
        return false;
    }
    if mod_.exclude_classes.iter().any(|x| x == &entry.class) {
        return false;
    }
    !mod_.requires_weak_point
}

pub fn eligible_mods(
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    opts: &BuildOptions,
) -> Vec<Mod> {
    data.mods_for_weapon(weapon)
        .iter()
        .filter(|m| {
            m.modeled
                && !m.exilus
                && (!m.conditional || opts.cond)
                && (!m.requires_weak_point || opts.weak_rate > 0.0)
                && trigger_ok(m, weapon, attack_index)
        })
        .cloned()
        .collect()
}

fn dedupe_key(mods: &[Mod]) -> String {
    let mut names: Vec<&str> = mods.iter().map(|m| m.name.as_str()).collect();
    names.sort_unstable();
    names.join("\u{1f}")
}

fn horizon_for_rate(rate: f64, min_kills: f64, max_t: f64) -> f64 {
    if !(rate > 0.0) || !rate.is_finite() {
        return max_t;
    }
    let mut t = 60.0;
    while t < max_t && rate * t < min_kills {
        t += 60.0;
    }
    t
}

fn full_mods(fixed: &[Mod], free: &[Mod]) -> Vec<Mod> {
    let mut out = Vec::with_capacity(fixed.len() + free.len());
    out.extend_from_slice(fixed);
    out.extend_from_slice(free);
    out
}

fn configure_and_eval(
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    enemy: &EnemyStats,
    opts: &BuildOptions,
    arcane: Option<&Arcane>,
    mods: &[Mod],
) -> (ConfiguredBuild, AnalyticResult) {
    let cfg = configure(data, weapon, attack_index, mods, arcane, opts);
    let an = evaluate_analytic(&cfg, enemy);
    (cfg, an)
}

fn score_for(
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    enemy: &EnemyStats,
    opts: &BuildOptions,
    arcane: Option<&Arcane>,
    mods: &[Mod],
) -> f64 {
    let cfg = configure(data, weapon, attack_index, mods, arcane, opts);
    score_analytic(&cfg, enemy)
}

#[derive(Debug, Clone)]
struct Candidate {
    mods: Vec<Mod>,
    score: f64,
}

fn polish(
    start: &[Mod],
    fixed: &[Mod],
    lib: &[Mod],
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    enemy: &EnemyStats,
    opts: &BuildOptions,
    arcane: Option<&Arcane>,
    rounds: usize,
) -> Candidate {
    let mut chosen = start.to_vec();
    let mut cur = score_for(
        data,
        weapon,
        attack_index,
        enemy,
        opts,
        arcane,
        &full_mods(fixed, &chosen),
    );
    for _ in 0..rounds {
        let mut improved = false;
        for i in 0..chosen.len() {
            let mut best_mod: Option<Mod> = None;
            let mut best_score = cur;
            for cand in lib {
                if conflicts(cand, fixed) {
                    continue;
                }
                if chosen
                    .iter()
                    .enumerate()
                    .any(|(j, c)| j != i && c.name == cand.name)
                {
                    continue;
                }
                let mut trial = chosen.clone();
                trial[i] = cand.clone();
                if elem_count(&trial) > MAX_ELEMENTS {
                    continue;
                }
                let sc = score_for(
                    data,
                    weapon,
                    attack_index,
                    enemy,
                    opts,
                    arcane,
                    &full_mods(fixed, &trial),
                );
                if sc > best_score + 1e-9 {
                    best_score = sc;
                    best_mod = Some(cand.clone());
                }
            }
            if let Some(m) = best_mod {
                chosen[i] = m;
                cur = best_score;
                improved = true;
            }
        }
        if !improved {
            break;
        }
    }
    Candidate {
        mods: chosen,
        score: cur,
    }
}

fn select_by_beam(
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    enemy: &EnemyStats,
    opts: &BuildOptions,
    arcane: Option<&Arcane>,
    fixed: &[Mod],
    lib: &[Mod],
    cfg: &OptimizeConfig,
) -> (Vec<Candidate>, usize, bool) {
    let slots_free = SLOT_COUNT.saturating_sub(fixed.len());
    if slots_free == 0 {
        let score = score_for(data, weapon, attack_index, enemy, opts, arcane, fixed);
        return (
            vec![Candidate {
                mods: Vec::new(),
                score,
            }],
            1,
            false,
        );
    }
    let mut beam: Vec<Candidate> = vec![Candidate {
        mods: Vec::new(),
        score: score_for(data, weapon, attack_index, enemy, opts, arcane, fixed),
    }];
    let mut evaluated = 0usize;
    let budget = cfg.budget.unwrap_or(usize::MAX);
    let mut budget_hit = false;
    for _step in 1..=slots_free {
        let mut next: Vec<Candidate> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        'beam: for st in &beam {
            for cand in lib {
                if conflicts(cand, fixed) || conflicts(cand, &st.mods) {
                    continue;
                }
                let mut trial = st.mods.clone();
                trial.push(cand.clone());
                if elem_count(&trial) > MAX_ELEMENTS {
                    continue;
                }
                if !seen.insert(dedupe_key(&trial)) {
                    continue;
                }
                if evaluated >= budget {
                    budget_hit = true;
                    break 'beam;
                }
                evaluated += 1;
                let sc = score_for(
                    data,
                    weapon,
                    attack_index,
                    enemy,
                    opts,
                    arcane,
                    &full_mods(fixed, &trial),
                );
                next.push(Candidate {
                    mods: trial,
                    score: sc,
                });
            }
        }
        if next.is_empty() {
            break;
        }
        next.sort_by(|a, b| b.score.total_cmp(&a.score));
        next.truncate(cfg.beam_width.max(1));
        beam = next;
    }
    beam.retain(|c| c.mods.len() == slots_free);
    (beam, evaluated, budget_hit)
}

fn run_stochastic_batch(
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    enemy: &EnemyStats,
    opts: &BuildOptions,
    arcane: Option<&Arcane>,
    mods: &[Mod],
    horizon: f64,
    count: usize,
    start_run: usize,
    seed: u64,
) -> Vec<Option<f64>> {
    let cfg = configure(data, weapon, attack_index, mods, arcane, opts);
    let seed_start = seed.wrapping_add((start_run as u64).wrapping_mul(7919));
    steady_samples(&cfg, enemy, horizon, count, seed_start)
}

fn stats_of(samples: &[Option<f64>]) -> (usize, f64, f64, bool) {
    let finite: Vec<f64> = samples.iter().filter_map(|x| *x).collect();
    let n = finite.len();
    if n == 0 {
        return (0, f64::INFINITY, f64::INFINITY, false);
    }
    let mean = finite.iter().sum::<f64>() / n as f64;
    if n < 2 {
        return (n, mean, f64::INFINITY, true);
    }
    let var = finite.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n as f64 - 1.0);
    (n, mean, (var / n as f64).sqrt(), true)
}

fn race_monte_carlo(
    candidates: &[Vec<Mod>],
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    enemy: &EnemyStats,
    opts: &BuildOptions,
    arcane: Option<&Arcane>,
    horizon: f64,
    cfg: &OptimizeConfig,
) -> (Option<usize>, Vec<RaceEntry>) {
    let n_cands = candidates.len();
    let mut samples: Vec<Vec<Option<f64>>> = vec![Vec::new(); n_cands];
    let mut runs = vec![0usize; n_cands];
    let initial = cfg.mc_initial_runs.max(2);
    let initial_results: Vec<(usize, Vec<Option<f64>>)> = (0..n_cands)
        .into_par_iter()
        .map(|i| {
            let s = run_stochastic_batch(
                data,
                weapon,
                attack_index,
                enemy,
                opts,
                arcane,
                &candidates[i],
                horizon,
                initial,
                0,
                cfg.seed,
            );
            (i, s)
        })
        .collect();
    for (i, s) in initial_results {
        runs[i] = initial;
        samples[i] = s;
    }
    let mut batches = 0usize;
    while batches < 64 {
        let stats: Vec<(usize, f64, f64, bool)> = samples.iter().map(|s| stats_of(s)).collect();
        let mut finite: Vec<usize> = (0..n_cands).filter(|i| stats[*i].3).collect();
        finite.sort_by(|a, b| stats[*a].1.total_cmp(&stats[*b].1));
        let Some(&leader) = finite.first() else {
            break;
        };
        let mut hot = vec![leader];
        for &i in finite.iter().skip(1) {
            let s = stats[i];
            let ls = stats[leader];
            if !s.2.is_finite() || !ls.2.is_finite() {
                hot.push(i);
                continue;
            }
            let threshold = 2.5 * (s.2 * s.2 + ls.2 * ls.2).sqrt();
            if s.1 - ls.1 <= threshold {
                hot.push(i);
            }
        }
        hot.retain(|i| runs[*i] < cfg.mc_max_runs);
        if hot.is_empty() {
            break;
        }
        let batch_plan: Vec<(usize, usize)> = hot
            .iter()
            .map(|&i| (i, cfg.mc_batch_runs.min(cfg.mc_max_runs - runs[i])))
            .filter(|(_, b)| *b > 0)
            .collect();
        let batch_results: Vec<(usize, usize, Vec<Option<f64>>)> = batch_plan
            .into_par_iter()
            .map(|(i, b)| {
                let s = run_stochastic_batch(
                    data,
                    weapon,
                    attack_index,
                    enemy,
                    opts,
                    arcane,
                    &candidates[i],
                    horizon,
                    b,
                    runs[i],
                    cfg.seed,
                );
                (i, b, s)
            })
            .collect();
        for (i, b, s) in batch_results {
            runs[i] += b;
            samples[i].extend(s);
        }
        batches += 1;
    }
    let entries: Vec<RaceEntry> = candidates
        .iter()
        .enumerate()
        .map(|(i, mods)| {
            let (n, mean, se, finite) = stats_of(&samples[i]);
            RaceEntry {
                mods: mods.clone(),
                runs: runs[i].min(n),
                mean_ttk: mean,
                se,
                finite,
            }
        })
        .collect();
    let winner = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.finite)
        .min_by(|a, b| a.1.mean_ttk.total_cmp(&b.1.mean_ttk))
        .map(|(i, _)| i);
    (winner, entries)
}

#[allow(clippy::too_many_arguments)]
fn finish_from_pool(
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    enemy: &EnemyStats,
    opts: &BuildOptions,
    arcane: Option<&Arcane>,
    fixed: &[Mod],
    mut pool: Vec<Candidate>,
    cfg: &OptimizeConfig,
    started: Instant,
    evaluated: usize,
    exhaustive: bool,
    budget_hit: bool,
) -> OptimizeResult {
    let mut seen = HashSet::new();
    pool.sort_by(|a, b| b.score.total_cmp(&a.score));
    pool.retain(|c| seen.insert(dedupe_key(&c.mods)));
    pool.truncate(cfg.final_width.max(1));
    if pool.is_empty() {
        let mods = fixed.to_vec();
        let (cfg_b, an) =
            configure_and_eval(data, weapon, attack_index, enemy, opts, arcane, &mods);
        let det = simulate(
            &cfg_b,
            enemy,
            false,
            60.0,
            1,
            cfg.seed,
            cfg.warmup_kills,
            cfg.max_kills,
        );
        return OptimizeResult {
            mods,
            cfg: cfg_b,
            analytic: an,
            deterministic: det,
            monte_carlo: None,
            race: Vec::new(),
            elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
            candidates_evaluated: evaluated,
            exhaustive,
            budget_hit,
        };
    }
    let finals: Vec<(ConfiguredBuild, AnalyticResult, Vec<Mod>)> = pool
        .par_iter()
        .map(|c| {
            let mods = full_mods(fixed, &c.mods);
            let (cfg_b, an) =
                configure_and_eval(data, weapon, attack_index, enemy, opts, arcane, &mods);
            (cfg_b, an, mods)
        })
        .collect();
    let t_horizon = finals
        .iter()
        .map(|(_, an, _)| {
            let rate = if an.ttk.is_finite() && an.ttk > 0.0 {
                1.0 / an.ttk
            } else {
                0.0
            };
            horizon_for_rate(rate, 25.0, 240.0)
        })
        .fold(60.0_f64, f64::max);
    let mut ranked: Vec<(usize, FightResult)> = finals
        .par_iter()
        .enumerate()
        .map(|(i, (cfg_b, _, _))| {
            let det = simulate(
                cfg_b,
                enemy,
                false,
                t_horizon,
                1,
                cfg.seed,
                cfg.warmup_kills,
                cfg.max_kills,
            );
            (i, det)
        })
        .collect();
    ranked.sort_by(|a, b| {
        let ta = a.1.steady_ttk.unwrap_or(f64::INFINITY);
        let tb = b.1.steady_ttk.unwrap_or(f64::INFINITY);
        ta.total_cmp(&tb)
    });
    let mc_indices: Vec<usize> = ranked
        .iter()
        .take(cfg.mc_candidates.max(1))
        .map(|(i, _)| *i)
        .collect();
    let mc_candidates_mods: Vec<Vec<Mod>> =
        mc_indices.iter().map(|&i| finals[i].2.clone()).collect();
    let (winner_local, race) = race_monte_carlo(
        &mc_candidates_mods,
        data,
        weapon,
        attack_index,
        enemy,
        opts,
        arcane,
        t_horizon,
        cfg,
    );
    let winner_final_idx = winner_local
        .and_then(|w| mc_indices.get(w).copied())
        .unwrap_or_else(|| ranked.first().map(|(i, _)| *i).unwrap_or(0));
    let (cfg_final, analytic_final, mods_final) = finals
        .get(winner_final_idx)
        .cloned()
        .unwrap_or_else(|| finals[0].clone());
    let det_final = ranked
        .iter()
        .find(|(i, _)| *i == winner_final_idx)
        .map(|(_, d)| d.clone())
        .unwrap_or_else(|| {
            simulate(
                &cfg_final,
                enemy,
                false,
                t_horizon,
                1,
                cfg.seed,
                cfg.warmup_kills,
                cfg.max_kills,
            )
        });
    let mc_final = winner_local.map(|w| {
        let entry = &race[w];
        FightResult {
            runs: entry.runs,
            kills: 0.0,
            mean_ttk: None,
            steady_ttk: if entry.finite {
                Some(entry.mean_ttk)
            } else {
                None
            },
            steady_rate: if entry.finite && entry.mean_ttk > 0.0 {
                1.0 / entry.mean_ttk
            } else {
                0.0
            },
            direct_dps: 0.0,
            dot_dps: 0.0,
            dps: 0.0,
            steady_per_run: Vec::new(),
            capped: false,
        }
    });
    OptimizeResult {
        mods: mods_final,
        cfg: cfg_final,
        analytic: analytic_final,
        deterministic: det_final,
        monte_carlo: mc_final,
        race,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        candidates_evaluated: evaluated,
        exhaustive,
        budget_hit,
    }
}

/// Precision-first build optimization for one weapon/attack and enemy.
pub fn optimize(
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    enemy: &EnemyStats,
    opts: &BuildOptions,
    arcane: Option<&Arcane>,
    fixed: &[Mod],
    cfg: &OptimizeConfig,
) -> OptimizeResult {
    let started = Instant::now();
    let lib_all = eligible_mods(data, weapon, attack_index, opts);
    let fixed_names: HashSet<&str> = fixed.iter().map(|m| m.name.as_str()).collect();
    let lib: Vec<Mod> = lib_all
        .into_iter()
        .filter(|m| !fixed_names.contains(m.name.as_str()))
        .collect();
    let (beam, beam_evaluated, beam_budget_hit) = select_by_beam(
        data,
        weapon,
        attack_index,
        enemy,
        opts,
        arcane,
        fixed,
        &lib,
        cfg,
    );
    let polish_inputs: Vec<Vec<Mod>> = beam
        .iter()
        .take(cfg.polish_top.max(1))
        .map(|c| c.mods.clone())
        .collect();
    let polished: Vec<Candidate> = polish_inputs
        .into_par_iter()
        .map(|mods| {
            polish(
                &mods,
                fixed,
                &lib,
                data,
                weapon,
                attack_index,
                enemy,
                opts,
                arcane,
                cfg.polish_rounds,
            )
        })
        .collect();
    let polish_evals = polished.len() * cfg.polish_rounds * SLOT_COUNT * lib.len();
    let mut pool = polished;
    pool.extend(beam);
    finish_from_pool(
        data,
        weapon,
        attack_index,
        enemy,
        opts,
        arcane,
        fixed,
        pool,
        cfg,
        started,
        beam_evaluated + polish_evals,
        false,
        beam_budget_hit,
    )
}

/// Deterministic exhaustive enumeration of all compatible mod combinations up to `budget`
/// analytic evaluations. The best analytic candidates are then screened deterministically and
/// raced with Monte Carlo exactly like the beam optimizer.
pub fn exhaustive_search(
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    enemy: &EnemyStats,
    opts: &BuildOptions,
    arcane: Option<&Arcane>,
    fixed: &[Mod],
    budget: usize,
) -> OptimizeResult {
    let started = Instant::now();
    let lib_all = eligible_mods(data, weapon, attack_index, opts);
    let fixed_names: HashSet<&str> = fixed.iter().map(|m| m.name.as_str()).collect();
    let lib: Vec<Mod> = lib_all
        .into_iter()
        .filter(|m| !fixed_names.contains(m.name.as_str()))
        .collect();
    let slots_free = SLOT_COUNT.saturating_sub(fixed.len());
    let mut pool: Vec<Candidate> = Vec::new();
    let mut evaluated = 0usize;
    let mut budget_hit = false;
    const POOL_KEEP: usize = 28;
    let mut chosen: Vec<Mod> = Vec::with_capacity(slots_free);
    fn rec(
        lib: &[Mod],
        start: usize,
        need: usize,
        chosen: &mut Vec<Mod>,
        fixed: &[Mod],
        pool: &mut Vec<Candidate>,
        evaluated: &mut usize,
        budget: usize,
        budget_hit: &mut bool,
        data: &DataStore,
        weapon: &Weapon,
        attack_index: usize,
        enemy: &EnemyStats,
        opts: &BuildOptions,
        arcane: Option<&Arcane>,
    ) {
        if *budget_hit {
            return;
        }
        if need == 0 {
            if *evaluated >= budget {
                *budget_hit = true;
                return;
            }
            *evaluated += 1;
            let all = full_mods(fixed, chosen);
            let sc = score_for(data, weapon, attack_index, enemy, opts, arcane, &all);
            if pool.len() < POOL_KEEP || pool.last().is_some_and(|worst| sc > worst.score) {
                pool.push(Candidate {
                    mods: chosen.clone(),
                    score: sc,
                });
                pool.sort_by(|a, b| b.score.total_cmp(&a.score));
                pool.truncate(POOL_KEEP);
            }
            return;
        }
        for i in start..lib.len() {
            let cand = &lib[i];
            if conflicts(cand, fixed) || conflicts(cand, chosen) {
                continue;
            }
            chosen.push(cand.clone());
            if elem_count(chosen) <= MAX_ELEMENTS {
                rec(
                    lib,
                    i + 1,
                    need - 1,
                    chosen,
                    fixed,
                    pool,
                    evaluated,
                    budget,
                    budget_hit,
                    data,
                    weapon,
                    attack_index,
                    enemy,
                    opts,
                    arcane,
                );
            }
            chosen.pop();
            if *budget_hit {
                return;
            }
        }
    }
    rec(
        &lib,
        0,
        slots_free,
        &mut chosen,
        fixed,
        &mut pool,
        &mut evaluated,
        budget,
        &mut budget_hit,
        data,
        weapon,
        attack_index,
        enemy,
        opts,
        arcane,
    );
    let cfg = OptimizeConfig::default();
    finish_from_pool(
        data,
        weapon,
        attack_index,
        enemy,
        opts,
        arcane,
        fixed,
        pool,
        &cfg,
        started,
        evaluated,
        true,
        budget_hit,
    )
}
