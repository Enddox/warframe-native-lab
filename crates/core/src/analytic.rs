//! Analytic expected-value model: status stacks, armour strip, viral, DoTs and direct DPS.

use crate::build::ConfiguredBuild;
use crate::types::EnemyStats;
use crate::types::{
    BLAST_K, DAMAGE_TYPES, armor_factor, clamp, cold_bonus, corrosive_strip, dot_info, exp_min,
    puncture_cc, viral_mult,
};

#[derive(Debug, Clone, Default)]
pub struct TypeDps {
    pub name: String,
    pub dps: f64,
    pub stacks: f64,
}

#[derive(Debug, Clone, Default)]
pub struct AnalyticResult {
    pub direct: f64,
    pub dot: f64,
    pub dps: f64,
    pub ttk: f64,
    pub steady_dps: f64,
    pub steady_direct: f64,
    pub steady_dot: f64,
    pub per_type: Vec<TypeDps>,
    pub proc_rates: [f64; 18],
    pub crit_eff: f64,
    pub armor_mult: f64,
    pub viral_mult: f64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct StatePoint {
    pub e_pun: f64,
    pub viral_e: f64,
    pub armor_e: f64,
    pub cold_e: f64,
    pub crit_e: f64,
    pub crit_direct: f64,
    pub p_crit: f64,
    pub unique_statuses: f64,
}

fn hit_prob(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

fn crit_values(cfg: &ConfiguredBuild, e_pun: f64, cold_bonus_value: f64) -> (f64, f64, f64) {
    let cc = (cfg.cc + e_pun).max(0.0);
    let cc_wp = (cfg.cc_wp + e_pun).max(0.0);
    let body = 1.0 + (cc + cfg.vig_p * hit_prob(cc)) * (cfg.cm - 1.0 + cold_bonus_value);
    let wp = 1.0 + (cc_wp + cfg.vig_p * hit_prob(cc_wp)) * (cfg.cm - 1.0 + cold_bonus_value);
    let crit_e = (1.0 - cfg.weak_rate) * body + cfg.weak_rate * wp;
    let crit_direct = (1.0 - cfg.weak_rate) * body + cfg.weak_rate * cfg.wp_mult * wp;
    let p_crit = (1.0 - cfg.weak_rate) * hit_prob(cc) + cfg.weak_rate * hit_prob(cc_wp);
    (crit_e, crit_direct, p_crit)
}

/// Expected per-hit conversion probability for the configured build (per pellet, or per merged beam tick).
pub fn conversion_per_unit(cfg: &ConfiguredBuild, conv: &crate::types::ProcConvert) -> f64 {
    let c = match (conv.slow_chance, conv.slow_below) {
        (Some(slow), Some(below)) if cfg.fire_rate < below => slow,
        _ => conv.chance,
    };
    let from_idx = match crate::types::type_index(&conv.from) {
        Some(i) => i,
        None => return 0.0,
    };
    let mu = if cfg.beam.is_some() {
        cfg.p * cfg.sc.max(0.0) * cfg.w[from_idx]
    } else {
        cfg.sc.max(0.0) * cfg.w[from_idx]
    };
    if !(mu > 0.0) {
        return 0.0;
    }
    let nf = mu.floor();
    let fr = mu - nf;
    (1.0 - (1.0 - c).powf(nf) * (1.0 - fr * c)).clamp(0.0, 1.0)
}

/// Total status proc rate per second by type including forced-on-crit and conversion events,
/// plus the rate already multiplied by the effective critical multiplier of each proc.
pub fn proc_rate_arrays(cfg: &ConfiguredBuild, p_crit: f64, crit_e: f64) -> ([f64; 18], [f64; 18]) {
    let mut rate = [0.0_f64; 18];
    let mut weighted = [0.0_f64; 18];
    let natural_total = cfg.h * cfg.sc.max(0.0);
    for i in 0..18 {
        let r = natural_total * cfg.w[i];
        rate[i] = r;
        weighted[i] = r * crit_e;
    }
    let src_rate = if cfg.beam.is_some() {
        cfg.sustained_rate
    } else {
        cfg.h
    };
    let mut fc_types = [false; 18];
    for f in &cfg.forced {
        if f.on_crit {
            if let Some(i) = crate::types::type_index(&f.proc_type) {
                fc_types[i] = true;
            }
        }
    }
    let mut conv_to = None;
    let mut conv_b = 0.0;
    if let Some(conv) = &cfg.conv {
        let b = conversion_per_unit(cfg, conv);
        if b > 1e-12 {
            if let Some(i) = crate::types::type_index(&conv.to) {
                conv_to = Some(i);
                conv_b = b;
                fc_types[i] = true;
            }
        }
    }
    let m_cond = if p_crit > 1e-12 {
        1.0 + (crit_e - 1.0) / p_crit
    } else {
        1.0
    };
    for i in 0..18 {
        if !fc_types[i] {
            continue;
        }
        let mut keep = 1.0;
        for f in &cfg.forced {
            if f.on_crit && crate::types::type_index(&f.proc_type) == Some(i) {
                keep *= 1.0 - clamp(p_crit * f.chance, 0.0, 1.0);
            }
        }
        let a = 1.0 - keep;
        let b = if conv_to == Some(i) { conv_b } else { 0.0 };
        let union = a + b - a * b;
        if union <= 1e-12 {
            continue;
        }
        let part_crit = a + p_crit * b - a * b;
        let part_non = (1.0 - p_crit) * b;
        rate[i] += src_rate * union;
        weighted[i] += src_rate * (part_crit * m_cond + part_non);
    }
    (rate, weighted)
}

/// Status-proc rate by type at time t (natural procs are used for Puncture/Tau ramps in the analytic search).
pub fn proc_rates_at(
    cfg: &ConfiguredBuild,
    enemy: &EnemyStats,
    t: f64,
) -> (StatePoint, [f64; 18], [f64; 18]) {
    let natural = cfg.h * cfg.sc.max(0.0);
    let mut natural_rates = [0.0_f64; 18];
    for i in 0..18 {
        natural_rates[i] = natural * cfg.w[i];
    }
    // Puncture ramp from expected natural/forced Puncture procs (forced Puncture is currently unused by data).
    let (base_rates, _) = proc_rate_arrays(cfg, 0.0, 1.0);
    // Self-consistent first pass at t=0 then use a simple fixed-point for Puncture's tiny effect on crit.
    let mut e_pun = 0.0;
    let mut crit_e = 1.0;
    let mut p_crit = 0.0;
    for _ in 0..3 {
        let pun = base_rates[1];
        let mu = pun * t.min(cfg.dur_of("Puncture"));
        e_pun = exp_min(mu, cfg.p_max, |n| puncture_cc(n, cfg.p_max));
        let (ce, _, pc) = crit_values(cfg, e_pun, 0.0);
        crit_e = ce;
        p_crit = pc;
    }
    let (_rates, _) = proc_rate_arrays(cfg, p_crit, crit_e);
    let (rates, weighted) = proc_rate_arrays(cfg, p_crit, crit_e);

    let mu_viral = rates[index("Viral")] * t.min(cfg.dur_of("Viral"));
    let viral_e = exp_min(mu_viral, 10, viral_mult);
    let mu_cold = rates[index("Cold")] * t.min(cfg.dur_of("Cold"));
    let cold_e = exp_min(mu_cold, 10, |n| cold_bonus(n) as f64);

    let mu_corr = rates[index("Corrosive")] * t.min(cfg.dur_of("Corrosive"));
    let p_heat = 1.0 - (-rates[index("Heat")] * t.min(cfg.dur_of("Heat"))).exp();
    let armor_e = if enemy.armor > 0.0 {
        exp_min(mu_corr, 10, |n| {
            let a = enemy.armor * (1.0 - corrosive_strip(n));
            (1.0 - p_heat) * armor_factor(a) + p_heat * armor_factor(a * 0.5)
        })
    } else {
        1.0
    };
    let (crit_e2, crit_direct, p_crit2) = crit_values(cfg, e_pun, cold_e);
    let mut unique = 0.0;
    for i in 0..18 {
        if rates[i] > 1e-12 {
            unique += 1.0 - (-rates[i] * t.min(cfg.dur_of(DAMAGE_TYPES[i]))).exp();
        }
    }
    if cfg.microwave && t > 0.0 {
        unique += 1.0;
    }
    let state = StatePoint {
        e_pun,
        viral_e,
        armor_e,
        cold_e,
        crit_e: crit_e2,
        crit_direct,
        p_crit: p_crit2,
        unique_statuses: unique,
    };
    (state, rates, weighted)
}

fn index(name: &str) -> usize {
    crate::types::type_index(name).unwrap_or(0)
}

fn dps_at(
    cfg: &ConfiguredBuild,
    enemy: &EnemyStats,
    t: f64,
    per_type: Option<&mut Vec<TypeDps>>,
) -> (f64, f64) {
    let (st, rates, weighted) = proc_rates_at(cfg, enemy, t);
    let out_mult = cfg.arc_output_mult;
    let base_direct = cfg.sum_a + cfg.b0 * cfg.gs * st.unique_statuses;
    let mut direct =
        cfg.h * base_direct.max(0.0) * st.crit_direct * cfg.fm * st.armor_e * st.viral_e * out_mult;
    let total_rate: f64 = rates.iter().sum();
    direct += cfg.arc_flat * total_rate * cfg.fm * out_mult;

    let dot_base = cfg.mod_base * cfg.dot_mult;
    let fm_dot = cfg.fm * cfg.fm;
    let mut dot = 0.0;
    let mut list = Vec::new();
    for i in 0..18 {
        let name = DAMAGE_TYPES[i];
        if rates[i] <= 1e-12 && name != "Blast" {
            continue;
        }
        if let Some(info) = dot_info(name) {
            let avg_crit = if rates[i] > 1e-12 {
                weighted[i] / rates[i]
            } else {
                st.crit_e
            };
            let duration = cfg.dur_of(name);
            let ticks = cfg.ticks_of(name) as f64;
            let win = clamp(t - info.delay, 0.0, ticks).min(duration);
            let stacks = if info.cap.is_finite() {
                exp_min(rates[i] * win, info.cap as usize, |n| n as f64)
            } else {
                rates[i] * win
            };
            let armor = if info.armor { st.armor_e } else { 1.0 };
            let v = info.k
                * dot_base
                * (1.0 + cfg.proc_bonus[i]).max(0.0)
                * avg_crit
                * fm_dot
                * armor
                * st.viral_e
                * stacks
                * out_mult
                * (1.0 + cfg.sdmg);
            dot += v;
            if rates[i] > 1e-12 {
                list.push(TypeDps {
                    name: name.to_owned(),
                    dps: v,
                    stacks,
                });
            }
        }
    }
    // Blast: stored charge detonates after the fuse; the analytic model counts the discharge rate.
    if rates[index("Blast")] > 1e-12 && t >= cfg.dur_of("Blast") {
        let i = index("Blast");
        let avg_crit = weighted[i] / rates[i];
        let v = rates[i]
            * BLAST_K
            * dot_base
            * (1.0 + cfg.proc_bonus[i]).max(0.0)
            * avg_crit
            * fm_dot
            * st.armor_e
            * st.viral_e
            * out_mult
            * (1.0 + cfg.sdmg);
        dot += v;
        list.push(TypeDps {
            name: "Blast".to_owned(),
            dps: v,
            stacks: rates[i] * cfg.dur_of("Blast"),
        });
    }
    if let Some(dest) = per_type {
        dest.extend(list);
    }
    (direct, dot)
}

/// Evaluate the expected damage over a fight window and at steady state.
pub fn evaluate_analytic(cfg: &ConfiguredBuild, enemy: &EnemyStats) -> AnalyticResult {
    let horizon = 60.0;
    let steps = 24usize;
    let dt = horizon / steps as f64;
    let mut direct = 0.0;
    let mut dot = 0.0;
    for i in 0..steps {
        let t = (i as f64 + 0.5) * dt;
        let (d, o) = dps_at(cfg, enemy, t, None);
        direct += d;
        dot += o;
    }
    direct /= steps as f64;
    dot /= steps as f64;
    let mut per_type = Vec::new();
    let (steady_direct, steady_dot) = dps_at(cfg, enemy, 1.0e6, Some(&mut per_type));
    let steady_dps = steady_direct + steady_dot;
    let dps = direct + dot;
    let (st, rates, _) = proc_rates_at(cfg, enemy, 30.0);
    AnalyticResult {
        direct,
        dot,
        dps,
        ttk: if steady_dps > 1e-9 {
            enemy.pool / steady_dps
        } else {
            f64::INFINITY
        },
        steady_dps,
        steady_direct,
        steady_dot,
        per_type,
        proc_rates: rates,
        crit_eff: st.crit_e,
        armor_mult: st.armor_e,
        viral_mult: st.viral_e,
    }
}

/// Lightweight scoring pass used by the beam search (fewer time samples).
pub fn score_analytic(cfg: &ConfiguredBuild, enemy: &EnemyStats) -> f64 {
    let horizon = 30.0;
    let steps = 10usize;
    let dt = horizon / steps as f64;
    let mut sum = 0.0;
    for i in 0..steps {
        let t = (i as f64 + 0.5) * dt;
        let (d, o) = dps_at(cfg, enemy, t, None);
        sum += d + o;
    }
    let avg = sum / steps as f64;
    // Add a small steady-state weight so late-ramping DoT builds are not undervalued.
    let (sd, so) = dps_at(cfg, enemy, 1.0e6, None);
    avg * 0.75 + (sd + so) * 0.25
}
