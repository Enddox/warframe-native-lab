//! Faithful port of the webapp fight/engage engine (`warframe-autobuild/src/engines/fight.ts`).

use crate::web_engine::sim::{self, Config};
use serde_json::Value;
use std::collections::HashMap;

const MAGNETIC_CAP: f64 = 10.0;

fn enemy_mod(enemy: &Value, ty: &str) -> f64 {
    enemy
        .get("mods")
        .and_then(|m| m.get(ty))
        .map(sim::vnum)
        .unwrap_or(1.0)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FightState {
    pub crit_e: f64,
    pub crit_direct: f64,
    pub viral_e: f64,
    pub mag_e: f64,
    pub arm_e: f64,
    pub u: f64,
    pub e_pun: f64,
    pub cold_stacks: f64,
    pub frozen_prob: f64,
    pub p_heat: f64,
}

pub fn state_at(cfg: &Config, enemy: &Value, t: f64) -> FightState {
    let l = sim::rates_at(cfg, t);
    let p_max = cfg.p_max;
    let pun_idx = sim::ti("Puncture");
    let e_pun = sim::exp_min(
        l[pun_idx] * t.min(sim::dur_of(cfg, "Puncture")),
        p_max,
        |n| sim::puncture_cc(n, p_max),
    );
    let cold_win = t.min(sim::dur_of(cfg, "Cold"));
    let e_cold;
    let cold_stacks;
    let frozen_prob;
    if let Some(cryo) = &cfg.arc_cryo {
        let cold_base_rate = (l[sim::ti("Cold")] - cryo.extra_cold).max(0.0);
        let mu_cold = cold_base_rate * cold_win;
        let mu_puncture = l[pun_idx] * cold_win;
        e_cold =
            sim::batch_stack_expectation(mu_cold, mu_puncture, cryo.stacks, 10.0, sim::cold_bonus);
        cold_stacks = sim::batch_stack_expectation(mu_cold, mu_puncture, cryo.stacks, 10.0, |n| n);
        frozen_prob = sim::batch_stack_expectation(mu_cold, mu_puncture, cryo.stacks, 10.0, |n| {
            if n >= 10.0 { 1.0 } else { 0.0 }
        });
    } else {
        let cold_mu = l[sim::ti("Cold")] * cold_win;
        e_cold = sim::exp_min(cold_mu, 10.0, sim::cold_bonus);
        cold_stacks = sim::exp_min(cold_mu, 10.0, |n| n);
        frozen_prob = sim::poisson_at_least(cold_mu, 10.0);
    }
    let vig = cfg.vig_p;
    let cc_body = cfg.cc + e_pun;
    let cc_wp = cfg.cc_wp + e_pun;
    let crit_body = 1.0
        + (sim::cc_eff_opt(cfg.arc_crit.as_ref(), cc_body)
            + vig * sim::hit_crit_prob(cc_body, cfg.arc_crit.as_ref()))
            * (cfg.cm - 1.0 + e_cold);
    let crit_wp = 1.0
        + (sim::cc_eff_opt(cfg.arc_crit.as_ref(), cc_wp)
            + vig * sim::hit_crit_prob(cc_wp, cfg.arc_crit.as_ref()))
            * (cfg.cm - 1.0 + e_cold);
    let r = cfg.weak_rate;
    let crit_e = (1.0 - r) * crit_body + r * crit_wp;
    let crit_direct = (1.0 - r) * crit_body + r * cfg.wp_mult * crit_wp;
    let viral_e = sim::exp_min(
        l[sim::ti("Viral")] * t.min(sim::dur_of(cfg, "Viral")),
        10.0,
        sim::viral_mult,
    );
    let mag_e = sim::exp_min(
        l[sim::ti("Magnetic")] * t.min(sim::dur_of(cfg, "Magnetic")),
        MAGNETIC_CAP,
        sim::viral_mult,
    );
    let p_heat = 1.0 - (-l[sim::ti("Heat")] * t.min(sim::dur_of(cfg, "Heat"))).exp();
    let arm_e = sim::armor_expect(
        sim::get_num(enemy, "armor"),
        l[sim::ti("Corrosive")] * t.min(sim::dur_of(cfg, "Corrosive")),
        p_heat,
    );
    let mut u = 0.0;
    if cfg.gs != 0.0 {
        for i in 0..18 {
            if l[i] > 0.0 {
                u += 1.0 - (-l[i] * t.min(sim::dur_of(cfg, sim::TYPES[i]))).exp();
            }
        }
    }
    if cfg.microwave && t > 0.0 {
        u += 1.0;
    }
    FightState {
        crit_e,
        crit_direct,
        viral_e,
        mag_e,
        arm_e,
        u,
        e_pun,
        cold_stacks,
        frozen_prob,
        p_heat,
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Layers {
    pub o: f64,
    pub s: f64,
    pub h_tox: f64,
    pub h_non: f64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LayerParts {
    pub direct: Layers,
    pub dot: Layers,
}

pub fn layer_rate_parts(
    cfg: &Config,
    enemy: &Value,
    t: f64,
    n: Option<f64>,
    flare_pct: Option<f64>,
) -> LayerParts {
    let n = n.unwrap_or(0.0);
    let flare_pct = flare_pct.unwrap_or(0.0);
    let st = state_at(cfg, enemy, t);
    let l = sim::rates_at(cfg, t);
    let crit_rate = sim::weighted_crit_rates(cfg, t, st.e_pun, st.crit_e);
    let avg_crit = |k: &str| -> f64 {
        let idx = sim::ti(k);
        if l[idx] > 1e-12 {
            crit_rate[idx] / l[idx]
        } else {
            st.crit_e
        }
    };
    let mut direct = Layers::default();
    let mut dot = Layers::default();
    let out_mult = cfg.arc_output_mult
        * if let Some(fm) = cfg.arc_frozen_mult {
            1.0 + (fm - 1.0) * st.frozen_prob
        } else {
            1.0
        };
    let shiver_bonus = cfg
        .arc_shiver
        .as_ref()
        .map(|sh| sh.per * st.cold_stacks)
        .unwrap_or(0.0);
    let flare_bonus = if cfg.arc_flare.is_some() {
        if flare_pct > 0.0 {
            flare_pct
        } else {
            cfg.arc_flare_pct
        }
    } else {
        0.0
    };
    let mult_shiver = match &cfg.arc_shiver {
        Some(sh) if sh.mult => shiver_bonus,
        _ => 0.0,
    };
    let additive = cfg.arc.as_ref().map(|a| a.per * n).unwrap_or(0.0)
        + (match &cfg.arc_shiver {
            Some(sh) if !sh.mult => shiver_bonus,
            _ => 0.0,
        })
        + flare_bonus
        + cfg.arc_plated.as_ref().map(|p| p.avg).unwrap_or(0.0);
    let f = if cfg.sum_a > 0.0 {
        ((cfg.sum_a + cfg.b0 * (cfg.gs * st.u + additive)) / cfg.sum_a) * (1.0 + mult_shiver)
    } else {
        1.0
    };
    let arc_dot = if cfg.arc_shiver.as_ref().map(|sh| sh.mult).unwrap_or(false) {
        1.0 + shiver_bonus
    } else if additive > 0.0 {
        (1.0 + cfg.dmg_b + additive).max(0.0) / (1.0 + cfg.dmg_b).max(1e-9)
    } else {
        1.0
    };
    let surge_mult = cfg.arc_surge_mult;
    let fortifier_mult = cfg.arc_fortifier.as_ref().map(|f| f.mult).unwrap_or(1.0);
    let proc_bonus = &cfg.proc_bonus;

    let add_to = |r: &mut Layers, raw: f64, ty: &str, tru: bool, armor: bool| {
        if !(raw > 0.0) {
            return;
        }
        let raw = raw * surge_mult * out_mult;
        let m = if tru { 1.0 } else { enemy_mod(enemy, ty) };
        r.o += raw * st.mag_e * fortifier_mult;
        let h = raw * m * if armor { st.arm_e } else { 1.0 } * st.viral_e;
        if ty == "Toxin" {
            r.h_tox += h;
        } else {
            r.s += raw * m * st.mag_e;
            r.h_non += h;
        }
    };

    for i in 0..18 {
        if cfg.a[i] > 0.0 {
            add_to(
                &mut direct,
                cfg.h * cfg.a[i] * f * st.crit_direct * cfg.fm,
                sim::TYPES[i],
                false,
                true,
            );
        }
    }
    for k in ["Slash", "Heat", "Toxin", "Electricity", "Gas"] {
        let idx = sim::ti(k);
        if !(l[idx] > 0.0) {
            continue;
        }
        let d = sim::dot_info(k).unwrap();
        let win = sim::clamp(t - d.delay, 0.0, sim::ticks_of(cfg, k));
        let stacks = if d.cap.is_infinite() {
            l[idx] * win
        } else {
            sim::exp_min(l[idx] * win, d.cap, |n| n)
        };
        let dot_mult = if cfg.dot_mult != 0.0 {
            cfg.dot_mult
        } else {
            1.0
        };
        let sdmg = if cfg.sdmg != 0.0 { 1.0 + cfg.sdmg } else { 1.0 };
        add_to(
            &mut dot,
            d.k * cfg.mod_base
                * dot_mult
                * (1.0 + proc_bonus[idx])
                * avg_crit(k)
                * stacks
                * cfg.fm
                * cfg.fm
                * sdmg
                * arc_dot,
            k,
            k == "Slash",
            d.armor,
        );
    }
    let blast_t = sim::dur_of(cfg, "Blast");
    if l[sim::ti("Blast")] > 0.0 && t >= blast_t {
        let idx = sim::ti("Blast");
        let dot_mult = if cfg.dot_mult != 0.0 {
            cfg.dot_mult
        } else {
            1.0
        };
        let sdmg = if cfg.sdmg != 0.0 { 1.0 + cfg.sdmg } else { 1.0 };
        add_to(
            &mut dot,
            l[idx]
                * sim::BLAST_K
                * cfg.mod_base
                * dot_mult
                * (1.0 + proc_bonus[idx])
                * avg_crit("Blast")
                * cfg.fm
                * cfg.fm
                * sdmg
                * arc_dot,
            "Blast",
            false,
            true,
        );
    }
    if cfg.arc_flat > 0.0 {
        for i in 0..18 {
            if l[i] > 0.0 {
                add_to(
                    &mut dot,
                    cfg.arc_flat * l[i] * cfg.fm,
                    sim::TYPES[i],
                    false,
                    true,
                );
            }
        }
    }
    LayerParts { direct, dot }
}

pub fn layer_rates(
    cfg: &Config,
    enemy: &Value,
    t: f64,
    n: Option<f64>,
    flare_pct: Option<f64>,
) -> Layers {
    let parts = layer_rate_parts(cfg, enemy, t, n, flare_pct);
    Layers {
        o: parts.direct.o + parts.dot.o,
        s: parts.direct.s + parts.dot.s,
        h_tox: parts.direct.h_tox + parts.dot.h_tox,
        h_non: parts.direct.h_non + parts.dot.h_non,
    }
}

/// Direct-hit rates only (no DoT ticks): used by the "TTK · solo daño directo" goal.
pub fn layer_rates_direct(
    cfg: &Config,
    enemy: &Value,
    t: f64,
    n: Option<f64>,
    flare_pct: Option<f64>,
) -> Layers {
    layer_rate_parts(cfg, enemy, t, n, flare_pct).direct
}

/* ---------- single-shot damage (goals: full stacks / cold first shot) ---------- */

/// Expected direct damage of ONE trigger pull (all pellets, expected crit, weak-point and
/// faction multipliers) after enemy type/armor modifiers, split by enemy layer. Excludes DoT
/// ticks, fire rate, reload and ammo.
#[derive(Debug, Clone, Copy, Default)]
pub struct ShotDamage {
    /// Damage against Overguard (all damage types).
    pub overguard: f64,
    /// Damage against Shields (non-Toxin hits).
    pub shield: f64,
    /// Toxin damage that bypasses Shields and hits Health after armor.
    pub health_tox: f64,
    /// Non-Toxin damage against Health after armor (only applies once Shields are down).
    pub health: f64,
    /// Raw typed damage of the shot before enemy modifiers.
    pub raw: f64,
}

impl ShotDamage {
    /// Total Health damage of one trigger pull after armor.
    pub fn health_total(&self) -> f64 {
        self.health_tox + self.health
    }

    /// Effective damage of one trigger pull against the enemy's current outer layer:
    /// Overguard if present, else Shields (+ Toxin bypass to Health), else Health.
    pub fn effective(&self, enemy: &Value) -> f64 {
        if sim::get_num(enemy, "overguard") > 0.0 {
            self.overguard
        } else if sim::get_num(enemy, "shield") > 0.0 {
            self.shield + self.health_tox
        } else {
            self.health_total()
        }
    }
}

/// Steady-state horizon for the "full stacks" shot: longer than any status or stack duration
/// in the engine, so every ramping stack is saturated.
pub const SHOT_STEADY_T: f64 = 3600.0;

fn shot_direct_layers(
    cfg: &Config,
    enemy: &Value,
    st: &FightState,
    pellets: f64,
    f: f64,
    out_mult: f64,
) -> ShotDamage {
    let surge_mult = cfg.arc_surge_mult;
    let fortifier_mult = cfg.arc_fortifier.as_ref().map(|f| f.mult).unwrap_or(1.0);
    let mut d = ShotDamage::default();
    for i in 0..18 {
        if !(cfg.a[i] > 0.0) {
            continue;
        }
        let raw = pellets * cfg.a[i] * f * st.crit_direct * cfg.fm;
        if !(raw > 0.0) {
            continue;
        }
        let raw = raw * surge_mult * out_mult;
        let ty = sim::TYPES[i];
        let m = enemy_mod(enemy, ty);
        d.raw += raw;
        d.overguard += raw * st.mag_e * fortifier_mult;
        let h = raw * m * st.arm_e * st.viral_e;
        if ty == "Toxin" {
            d.health_tox += h;
        } else {
            d.shield += raw * m * st.mag_e;
            d.health += h;
        }
    }
    d
}

/// Direct damage of one trigger pull with every stack at maximum: target debuffs (Viral,
/// Corrosive strip, Heat, Cold, Puncture, unique statuses for Galvanized Shot/Aptitude), full
/// kill-stack arcanes and the full-stack mod values baked into `cfg`. No DoT ticks.
pub fn shot_damage_full(cfg: &Config, enemy: &Value) -> ShotDamage {
    shot_damage_full_pellets(cfg, enemy, cfg.p_pellets)
}

/// Direct damage of a single pellet/projectile with full stacks: same profile as
/// [`shot_damage_full`] but for one pellet only. The base pellet count and multishot are not
/// multiplied in, and the target's steady-state proc rates are also taken per pellet, so
/// multishot mods do not change this metric at all.
pub fn shot_damage_pellet(cfg: &Config, enemy: &Value) -> ShotDamage {
    let pellets = cfg.p_pellets.max(1e-12);
    let mut per_pellet = cfg.clone();
    if (pellets - 1.0).abs() > 1e-12 {
        let inv = 1.0 / pellets;
        per_pellet.h *= inv;
        per_pellet.lam *= inv;
        for i in 0..18 {
            per_pellet.lam_t[i] *= inv;
            per_pellet.lam_nat[i] *= inv;
            per_pellet.lam_extra[i] *= inv;
            per_pellet.base_extra[i] *= inv;
        }
        per_pellet.proc_src_rate *= inv;
    }
    shot_damage_full_pellets(&per_pellet, enemy, 1.0)
}

fn shot_damage_full_pellets(cfg: &Config, enemy: &Value, pellets: f64) -> ShotDamage {
    let st = state_at(cfg, enemy, SHOT_STEADY_T);
    let n = cfg.arc.as_ref().map(|a| a.max).unwrap_or(0.0);
    let out_mult = cfg.arc_output_mult
        * if let Some(fm) = cfg.arc_frozen_mult {
            1.0 + (fm - 1.0) * st.frozen_prob
        } else {
            1.0
        };
    let shiver_bonus = cfg
        .arc_shiver
        .as_ref()
        .map(|sh| sh.per * st.cold_stacks)
        .unwrap_or(0.0);
    let flare_bonus = if cfg.arc_flare.is_some() {
        cfg.arc_flare_pct
    } else {
        0.0
    };
    let mult_shiver = match &cfg.arc_shiver {
        Some(sh) if sh.mult => shiver_bonus,
        _ => 0.0,
    };
    let additive = cfg.arc.as_ref().map(|a| a.per * n).unwrap_or(0.0)
        + (match &cfg.arc_shiver {
            Some(sh) if !sh.mult => shiver_bonus,
            _ => 0.0,
        })
        + flare_bonus
        + cfg.arc_plated.as_ref().map(|p| p.avg).unwrap_or(0.0);
    let f = if cfg.sum_a > 0.0 {
        ((cfg.sum_a + cfg.b0 * (cfg.gs * st.u + additive)) / cfg.sum_a) * (1.0 + mult_shiver)
    } else {
        1.0
    };
    shot_direct_layers(cfg, enemy, &st, pellets, f, out_mult)
}

/// Target/player state of the very first trigger pull from a cold start: no statuses or debuff
/// stacks on the target and no arcane crit stacks.
fn cold_state(cfg: &Config, enemy: &Value) -> FightState {
    let vig = cfg.vig_p;
    let crit_body = 1.0 + (cfg.cc + vig * sim::hit_crit_prob(cfg.cc, None)) * (cfg.cm - 1.0);
    let crit_wp = 1.0 + (cfg.cc_wp + vig * sim::hit_crit_prob(cfg.cc_wp, None)) * (cfg.cm - 1.0);
    let r = cfg.weak_rate;
    FightState {
        crit_e: (1.0 - r) * crit_body + r * crit_wp,
        crit_direct: (1.0 - r) * crit_body + r * cfg.wp_mult * crit_wp,
        viral_e: 1.0,
        mag_e: 1.0,
        arm_e: sim::armor_expect(sim::get_num(enemy, "armor"), 0.0, 0.0),
        u: 0.0,
        e_pun: 0.0,
        cold_stacks: 0.0,
        frozen_prob: 0.0,
        p_heat: 0.0,
    }
}

/// Direct damage of the first trigger pull from a cold start. `cfg_cold` must be configured
/// from cold mods/options (conditional stack bonuses stripped, see `model` cold helpers) so
/// only unconditional bonuses remain.
pub fn shot_damage_cold(cfg_cold: &Config, enemy: &Value) -> ShotDamage {
    shot_damage_cold_pellets(cfg_cold, enemy, cfg_cold.p_pellets)
}

/// Direct damage of the first pellet/projectile from a cold start (one pellet only; no
/// multishot/pellet-count factor). Same cold profile as [`shot_damage_cold`].
pub fn shot_damage_pellet_cold(cfg_cold: &Config, enemy: &Value) -> ShotDamage {
    shot_damage_cold_pellets(cfg_cold, enemy, 1.0)
}

fn shot_damage_cold_pellets(cfg_cold: &Config, enemy: &Value, pellets: f64) -> ShotDamage {
    let st = cold_state(cfg_cold, enemy);
    let out_mult = cfg_cold.arc_output_mult;
    let additive = cfg_cold.arc_plated.as_ref().map(|p| p.avg).unwrap_or(0.0);
    let f = if cfg_cold.sum_a > 0.0 {
        (cfg_cold.sum_a + cfg_cold.b0 * additive) / cfg_cold.sum_a
    } else {
        1.0
    };
    shot_direct_layers(cfg_cold, enemy, &st, pellets, f, out_mult)
}

/* ---------- shield helpers (ported from shield.ts) ---------- */
pub const SHIELD_GATE_DURATION: f64 = 0.1;
pub const SHIELD_GATE_LEAK: f64 = 0.05;
pub const SHIELD_RECHARGE_MAX_DELAY: f64 = 3.0;
pub const SHIELD_RECHARGE_MIN_DELAY: f64 = 1.0;
pub const SHIELD_RECHARGE_ACCEL_CAP: f64 = 3.0;

pub fn shield_recharge_delay(accum_frac: f64) -> f64 {
    if !(accum_frac > 0.0) {
        return 0.0;
    }
    let t = (accum_frac / 2.0).max(0.0).min(1.0);
    SHIELD_RECHARGE_MIN_DELAY + (SHIELD_RECHARGE_MAX_DELAY - SHIELD_RECHARGE_MIN_DELAY) * t
}
pub fn shield_recharge_pct_per_sec(level: f64) -> f64 {
    let lv = level.max(1.0);
    0.04 + 0.0005 * lv.min(80.0) + 0.0015 * (lv - 80.0).max(0.0)
}
pub fn shield_recharge_acceleration(elapsed: f64) -> f64 {
    (1.0 + 0.25 * elapsed.max(0.0)).min(SHIELD_RECHARGE_ACCEL_CAP)
}
pub fn shield_recharge_integral(from: f64, to: f64) -> f64 {
    let prim = |e: f64| -> f64 {
        let x = e.max(0.0);
        let edge = (SHIELD_RECHARGE_ACCEL_CAP - 1.0) / 0.25;
        if x <= edge {
            x + 0.125 * x * x
        } else {
            edge + 0.125 * edge * edge + SHIELD_RECHARGE_ACCEL_CAP * (x - edge)
        }
    };
    (prim(to) - prim(from)).max(0.0)
}
pub fn shield_gate_multiplier(bypass_frac: f64, leak: f64) -> f64 {
    let b = (if bypass_frac.is_nan() {
        0.0
    } else {
        bypass_frac
    })
    .max(0.0)
    .min(1.0);
    b + (1.0 - b) * leak
}

#[derive(Debug, Clone)]
pub struct EngageResult {
    pub ttk: f64,
    pub rate: f64,
    pub progress: f64,
    pub capped: bool,
    pub t_overguard: Option<f64>,
    pub t_shield: Option<f64>,
    pub arc_start: Option<f64>,
    pub arc_avg: Option<f64>,
}

impl EngageResult {
    fn base(ttk: f64, rate: f64, progress: f64) -> Self {
        Self {
            ttk,
            rate,
            progress,
            capped: false,
            t_overguard: None,
            t_shield: None,
            arc_start: None,
            arc_avg: None,
        }
    }
}

fn engage_once_shield(cfg: &Config, enemy: &Value, env: &Value, direct_only: bool) -> EngageResult {
    let max_t = {
        let v = sim::get_num(env, "maxT");
        if v != 0.0 { v } else { 600.0 }
    };
    let mut o = sim::get_num(enemy, "overguard");
    let mut sh = sim::get_num(enemy, "shield");
    let mut h = sim::get_num(enemy, "health");
    let mut t = 0.0;
    let mut t_o: Option<f64> = None;
    let mut t_s: Option<f64> = None;
    let total = o + sh + h;
    let coarse = env.get("coarse").and_then(Value::as_bool).unwrap_or(false);
    if !(cfg.h > 0.0) || total <= 0.0 {
        return EngageResult::base(f64::INFINITY, 0.0, 0.0);
    }
    let max_sh = sim::get_num(enemy, "shield");
    let level = {
        let v = sim::get_num(enemy, "level");
        if v != 0.0 { v } else { 1.0 }
    };
    let mut shield_accum = 0.0;
    let mut shield_last_hit = f64::NEG_INFINITY;
    let mut gate_until = f64::NEG_INFINITY;
    let mut recharge_start: Option<f64> = None;
    while t < max_t {
        let dt = if coarse {
            sim::clamp(0.3 + 0.2 * t, 0.3, 10.0)
        } else {
            sim::clamp(0.1 + 0.08 * t, 0.1, 5.0)
        };
        let tm = t + dt / 2.0;
        let n_stk = cfg
            .arc
            .as_ref()
            .map(|a| {
                let s0 = sim::get_num(env, "stack0");
                (s0 - (tm / a.dur).floor()).max(0.0)
            })
            .unwrap_or(0.0);
        let mut parts = layer_rate_parts(cfg, enemy, tm, Some(n_stk), Some(cfg.arc_flare_pct));
        if direct_only {
            parts.dot = Layers::default();
        }
        if let Some(beam) = &cfg.beam {
            let ramp = sim::beam_ramp_at(beam, tm);
            if ramp != 1.0 {
                parts.direct.o *= ramp;
                parts.direct.s *= ramp;
                parts.direct.h_tox *= ramp;
                parts.direct.h_non *= ramp;
                parts.dot.o *= ramp;
                parts.dot.s *= ramp;
                parts.dot.h_tox *= ramp;
                parts.dot.h_non *= ramp;
            }
        }
        let p = parts.direct;
        let d = parts.dot;
        let l = sim::rates_at(cfg, tm);
        let st = state_at(cfg, enemy, tm);
        let bypass_frac = if st.crit_direct > 1e-12 {
            sim::clamp(1.0 - st.crit_e / st.crit_direct, 0.0, 1.0)
        } else {
            0.0
        };
        let leak_mult = shield_gate_multiplier(bypass_frac, SHIELD_GATE_LEAK);
        let p_mag = if l[sim::ti("Magnetic")] > 0.0 {
            1.0 - (-l[sim::ti("Magnetic")] * tm.min(sim::dur_of(cfg, "Magnetic"))).exp()
        } else {
            0.0
        };
        let mut rem = dt;
        let mut cur = t;
        let mut left_o = o;
        let mut left_sh = sh;
        let mut left_h = h;
        let mut killed_at: Option<f64> = None;

        if max_sh > 0.0 && left_sh < max_sh - 1e-9 {
            let delay = shield_recharge_delay(shield_accum);
            if cur >= shield_last_hit + delay - 1e-9 {
                if recharge_start.is_none() {
                    recharge_start = Some(cur);
                }
                let rs = recharge_start.unwrap();
                let e0 = (cur - rs).max(0.0);
                let e1 = (cur + dt - rs).max(0.0);
                let gain = max_sh
                    * shield_recharge_pct_per_sec(level)
                    * shield_recharge_integral(e0, e1)
                    * (1.0 - p_mag);
                left_sh = (left_sh + gain).min(max_sh);
                if left_sh >= max_sh - 1e-9 {
                    left_sh = max_sh;
                    shield_accum = 0.0;
                    recharge_start = None;
                }
            }
        }

        if left_o > 0.0 {
            let o_rate = p.o + d.o;
            if o_rate > 0.0 {
                let to_break = left_o / o_rate;
                if to_break >= rem {
                    left_o -= o_rate * rem;
                    rem = 0.0;
                } else {
                    left_o = 0.0;
                    t_o = Some(cur + to_break);
                    cur += to_break;
                    rem -= to_break;
                }
            }
        }

        if rem > 0.0 && left_sh > 0.0 {
            let s_rate = p.s + d.s;
            let tox_rate = p.h_tox + d.h_tox;
            if s_rate > 0.0 {
                let to_break = left_sh / s_rate;
                if to_break >= rem {
                    let absorbed = s_rate * rem;
                    left_sh = (left_sh - absorbed).max(0.0);
                    shield_accum = (shield_accum + absorbed / max_sh).min(2.0);
                    shield_last_hit = cur + rem;
                    recharge_start = None;
                    if left_sh <= 1e-9 {
                        left_sh = 0.0;
                        shield_accum = shield_accum.max(2.0);
                        t_s = Some(cur + rem);
                        gate_until = gate_until.max(cur + rem + 0.1);
                    }
                    if tox_rate > 0.0 {
                        let hd = tox_rate * rem;
                        if hd >= left_h {
                            killed_at = Some(cur + rem * (left_h / hd));
                            left_h = 0.0;
                            rem = 0.0;
                        } else {
                            left_h -= hd;
                            cur += rem;
                            rem = 0.0;
                        }
                    } else {
                        cur += rem;
                        rem = 0.0;
                    }
                } else {
                    let absorbed = left_sh;
                    left_sh = 0.0;
                    t_s = Some(cur + to_break);
                    shield_accum = (shield_accum + absorbed / max_sh).max(2.0);
                    shield_last_hit = cur + to_break;
                    recharge_start = None;
                    gate_until = gate_until.max(cur + to_break + 0.1);
                    if tox_rate > 0.0 {
                        let hd_t = tox_rate * to_break;
                        if hd_t >= left_h {
                            killed_at = Some(cur + to_break * (left_h / hd_t));
                            left_h = 0.0;
                        } else {
                            left_h -= hd_t;
                        }
                    }
                    if killed_at.is_none() {
                        cur += to_break;
                        rem -= to_break;
                    } else {
                        rem = 0.0;
                    }
                }
            } else if tox_rate > 0.0 {
                let hd = tox_rate * rem;
                if hd >= left_h {
                    killed_at = Some(cur + rem * (left_h / hd));
                    left_h = 0.0;
                } else {
                    left_h -= hd;
                }
                rem = 0.0;
            } else {
                cur += rem;
                rem = 0.0;
            }
        }

        if killed_at.is_none() && rem > 0.0 {
            let dir_rate = p.h_non;
            let dot_rate = d.h_non;
            let tox_rate = p.h_tox + d.h_tox;
            let gate_span = if gate_until > cur {
                rem.min(gate_until - cur)
            } else {
                0.0
            };
            let h1 = tox_rate * gate_span + dir_rate * gate_span * leak_mult + dot_rate * gate_span;
            let h2 = (tox_rate + dir_rate + dot_rate) * (rem - gate_span);
            if h1 + h2 >= left_h {
                if h1 >= left_h && h1 > 0.0 {
                    killed_at = Some(cur + gate_span * (left_h / h1));
                } else {
                    killed_at =
                        Some(cur + gate_span + (rem - gate_span) * ((left_h - h1) / h2.max(1e-12)));
                }
                left_h = 0.0;
            } else {
                left_h -= h1 + h2;
            }
        }

        if let Some(k) = killed_at {
            let ttk = k;
            let mut res = EngageResult::base(ttk, if ttk > 0.0 { 1.0 / ttk } else { 1e6 }, 1.0);
            res.t_overguard = t_o;
            res.t_shield = t_s;
            return res;
        }
        o = left_o;
        sh = left_sh;
        h = left_h;
        t += dt;
        if h <= 1e-9 {
            let ttk = t;
            let mut res = EngageResult::base(ttk, 1.0 / ttk, 1.0);
            res.t_overguard = t_o;
            res.t_shield = t_s;
            return res;
        }
    }
    let progress = sim::clamp((total - (o + sh + h)) / total, 1e-9, 1.0);
    let est = max_t / progress;
    let mut res = EngageResult::base(est, 1.0 / est, progress);
    res.capped = true;
    res.t_overguard = t_o;
    res.t_shield = t_s;
    res
}

pub fn engage_once(cfg: &Config, enemy: &Value, env: &Value) -> EngageResult {
    engage_once_mode(cfg, enemy, env, false)
}

fn engage_once_mode(cfg: &Config, enemy: &Value, env: &Value, direct_only: bool) -> EngageResult {
    if env
        .get("shieldMech")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return engage_once_shield(cfg, enemy, env, direct_only);
    }
    let max_t = {
        let v = sim::get_num(env, "maxT");
        if v != 0.0 { v } else { 600.0 }
    };
    let mut o = sim::get_num(enemy, "overguard");
    let mut sh = sim::get_num(enemy, "shield");
    let mut h = sim::get_num(enemy, "health");
    let mut t = 0.0;
    let mut t_o: Option<f64> = None;
    let mut t_s: Option<f64> = None;
    let total = o + sh + h;
    let coarse = env.get("coarse").and_then(Value::as_bool).unwrap_or(false);
    if !(cfg.h > 0.0) || total <= 0.0 {
        return EngageResult::base(f64::INFINITY, 0.0, 0.0);
    }
    while t < max_t {
        let dt = if coarse {
            sim::clamp(0.3 + 0.2 * t, 0.3, 10.0)
        } else {
            sim::clamp(0.1 + 0.08 * t, 0.1, 5.0)
        };
        let tm = t + dt / 2.0;
        let n_stk = cfg
            .arc
            .as_ref()
            .map(|a| {
                let s0 = sim::get_num(env, "stack0");
                (s0 - (tm / a.dur).floor()).max(0.0)
            })
            .unwrap_or(0.0);
        let mut r = if direct_only {
            layer_rates_direct(cfg, enemy, tm, Some(n_stk), Some(cfg.arc_flare_pct))
        } else {
            layer_rates(cfg, enemy, tm, Some(n_stk), Some(cfg.arc_flare_pct))
        };
        if let Some(beam) = &cfg.beam {
            let ramp = sim::beam_ramp_at(beam, tm);
            if ramp != 1.0 {
                r.o *= ramp;
                r.s *= ramp;
                r.h_tox *= ramp;
                r.h_non *= ramp;
            }
        }
        let mut carry = 1.0;
        if o > 0.0 {
            let ro = r.o * dt;
            if ro <= o {
                o -= ro;
                carry = 0.0;
            } else {
                carry = (ro - o) / ro;
                o = 0.0;
                t_o = Some(t + dt * (1.0 - carry));
            }
        }
        if carry > 0.0 {
            let hd;
            if sh > 0.0 {
                let rs = carry * r.s * dt;
                let byp = carry * r.h_tox * dt;
                if rs <= sh {
                    sh -= rs;
                    hd = byp;
                } else {
                    let c2 = (rs - sh) / rs;
                    sh = 0.0;
                    t_s = Some(t + dt);
                    hd = byp + carry * c2 * r.h_non * dt;
                }
            } else {
                hd = carry * (r.h_tox + r.h_non) * dt;
            }
            if hd >= h {
                let ttk = t + dt * (h / hd);
                let mut res = EngageResult::base(ttk, 1.0 / ttk, 1.0);
                res.t_overguard = t_o;
                res.t_shield = t_s;
                return res;
            }
            h -= hd;
        }
        t += dt;
    }
    let progress = sim::clamp((total - (o + sh + h)) / total, 1e-9, 1.0);
    let est = max_t / progress;
    let mut res = EngageResult::base(est, 1.0 / est, progress);
    res.capped = true;
    res.t_overguard = t_o;
    res.t_shield = t_s;
    res
}

fn stack_average(s0: f64, ttk: f64, dur: f64) -> f64 {
    let mut area = 0.0;
    let mut j = 0.0;
    while j < s0 {
        let span = dur.min(ttk - j * dur).max(0.0);
        area += (s0 - j) * span;
        j += 1.0;
    }
    if ttk > 0.0 { area / ttk } else { s0 }
}

fn engage_kill_stacks(cfg: &Config, enemy: &Value, env: &Value, direct_only: bool) -> EngageResult {
    let arc = cfg.arc.as_ref().unwrap();
    let mut memo: HashMap<String, EngageResult> = HashMap::new();
    let mut one = |s0: f64| -> EngageResult {
        let key = format!("{}", s0);
        if let Some(r) = memo.get(&key) {
            return r.clone();
        }
        let mut env2 = env.clone();
        if !env2.is_object() {
            env2 = serde_json::json!({});
        }
        if let Some(obj) = env2.as_object_mut() {
            obj.insert("stack0".to_string(), Value::from(s0));
        }
        let res = engage_once_mode(cfg, enemy, &env2, direct_only);
        memo.insert(key, res.clone());
        res
    };
    let mut s = 0.0;
    let mut hist: Vec<(f64, f64)> = Vec::new();
    for _k in 0..40 {
        let r = one(s);
        hist.push((s, r.ttk));
        if !r.ttk.is_finite() {
            break;
        }
        s = arc.max.min((s - (r.ttk / arc.dur).floor()).max(0.0) + 1.0);
    }
    let start = hist.len().saturating_sub(20);
    let tail = &hist[start..];
    let mut total = 0.0;
    for h in tail {
        total += h.1;
    }
    let ttk = total / (tail.len() as f64);
    let last = tail[tail.len() - 1];
    let mut res = one(last.0);
    let mut avg_start = 0.0;
    let mut avg_during = 0.0;
    for h in tail {
        avg_start += h.0 / (tail.len() as f64);
        avg_during += stack_average(h.0, h.1, arc.dur) / (tail.len() as f64);
    }
    res.ttk = ttk;
    res.rate = if ttk.is_finite() && ttk > 0.0 {
        1.0 / ttk
    } else {
        0.0
    };
    res.arc_start = Some(avg_start);
    res.arc_avg = Some(avg_during);
    res
}

fn engage_weak_point_kills(
    cfg: &Config,
    enemy: &Value,
    env: &Value,
    direct_only: bool,
) -> EngageResult {
    let arc = cfg.arc.as_ref().unwrap();
    let max = arc.max;
    let dur = arc.dur;
    let p = sim::clamp(cfg.weak_rate, 0.0, 1.0);
    let mut memo: HashMap<String, EngageResult> = HashMap::new();
    let mut one = |s0: f64| -> EngageResult {
        let key = format!("{}", s0);
        if let Some(r) = memo.get(&key) {
            return r.clone();
        }
        let mut env2 = env.clone();
        if !env2.is_object() {
            env2 = serde_json::json!({});
        }
        if let Some(obj) = env2.as_object_mut() {
            obj.insert("stack0".to_string(), Value::from(s0));
        }
        let res = engage_once_mode(cfg, enemy, &env2, direct_only);
        memo.insert(key, res.clone());
        res
    };
    if !(p > 0.0) || !(max > 0.0) {
        let mut res = one(0.0);
        res.arc_start = Some(0.0);
        res.arc_avg = Some(0.0);
        return res;
    }
    let max_i = max as usize;
    let mut dist = vec![0.0_f64; max_i + 1];
    dist[0] = 1.0;
    for _it in 0..200 {
        let mut next = vec![0.0_f64; max_i + 1];
        for s in 0..=max_i {
            if !(dist[s] > 1e-14) {
                continue;
            }
            let ttk = one(s as f64).ttk;
            if !ttk.is_finite() {
                next[s] += dist[s];
                continue;
            }
            let remain = ((s as f64) - (ttk / dur).floor()).max(0.0);
            let ri = remain as usize;
            let ri = ri.min(max_i);
            next[ri] += dist[s] * (1.0 - p);
            next[(remain + 1.0).min(max).min(max_i as f64) as usize] += dist[s] * p;
        }
        let mut diff = 0.0;
        for s in 0..=max_i {
            diff += (next[s] - dist[s]).abs();
        }
        dist = next;
        if diff < 1e-10 {
            break;
        }
    }
    let mut ttk = 0.0;
    let mut avg_start = 0.0;
    let mut avg_during = 0.0;
    let mut finite = true;
    for s in 0..=max_i {
        if !(dist[s] > 0.0) {
            continue;
        }
        let r = one(s as f64);
        avg_start += dist[s] * (s as f64);
        if !r.ttk.is_finite() {
            finite = false;
            continue;
        }
        ttk += dist[s] * r.ttk;
        avg_during += dist[s] * stack_average(s as f64, r.ttk, dur);
    }
    let mut res = one(sim::js_round(avg_start));
    res.ttk = if finite { ttk } else { f64::INFINITY };
    res.rate = if finite && ttk > 0.0 { 1.0 / ttk } else { 0.0 };
    res.arc_start = Some(avg_start);
    res.arc_avg = Some(avg_during);
    res
}

pub fn engage(cfg: &Config, enemy: &Value, env: &Value) -> EngageResult {
    engage_mode(cfg, enemy, env, false)
}

/// Like [`engage`] but counting only direct-hit damage: DoT ticks (Slash/Heat/Toxin/
/// Electricity/Gas/Blast) do not reduce the enemy's health. Used by the direct-damage TTK goal.
pub fn engage_direct(cfg: &Config, enemy: &Value, env: &Value) -> EngageResult {
    engage_mode(cfg, enemy, env, true)
}

fn engage_mode(cfg: &Config, enemy: &Value, env: &Value, direct_only: bool) -> EngageResult {
    if cfg.arc.is_none() {
        return engage_once_mode(cfg, enemy, env, direct_only);
    }
    let arc = cfg.arc.as_ref().unwrap();
    if arc.weak_only {
        engage_weak_point_kills(cfg, enemy, env, direct_only)
    } else {
        engage_kill_stacks(cfg, enemy, env, direct_only)
    }
}

pub fn score_of(ev: &EngageResult) -> [f64; 1] {
    [ev.rate]
}
