//! Event-driven deterministic and stochastic combat simulation.
//!
//! The simulator runs real shot/reload timings, enemy layers, status stacks/timers and DoT ticks.
//! Deterministic mode applies expected direct damage and expected proc counts per shot/tick;
//! stochastic mode rolls crit tiers, multishot pellets, status procs and conversion procs.

use crate::analytic::conversion_per_unit;
use crate::build::ConfiguredBuild;
use crate::types::EnemyStats;
use crate::types::{
    BLAST_K, DAMAGE_TYPES, armor_factor, clamp, cold_bonus, corrosive_strip, dot_info, puncture_cc,
};

const EPS: f64 = 1e-9;
const INF: f64 = f64::INFINITY;

#[derive(Debug, Clone, Copy)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: seed.max(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03,
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    pub fn chance(&mut self, p: f64) -> bool {
        p > 0.0 && self.f64() < p
    }
}

#[derive(Debug, Clone)]
struct DotEvent {
    next_t: f64,
    remaining: u32,
    damage: f64,
    type_idx: usize,
    ignore_armor: bool,
}

#[derive(Debug, Clone)]
pub struct RunStats {
    pub first_ttk: Option<f64>,
    pub steady_ttk: Option<f64>,
    pub kills: usize,
    pub kill_times: Vec<f64>,
    pub direct_damage: f64,
    pub dot_damage: f64,
    pub duration: f64,
}

#[derive(Debug, Clone, Default)]
pub struct FightResult {
    pub runs: usize,
    pub kills: f64,
    pub mean_ttk: Option<f64>,
    pub steady_ttk: Option<f64>,
    pub steady_rate: f64,
    pub direct_dps: f64,
    pub dot_dps: f64,
    pub dps: f64,
    pub steady_per_run: Vec<Option<f64>>,
    pub capped: bool,
}

struct FightState<'a> {
    cfg: &'a ConfiguredBuild,
    enemy: &'a EnemyStats,
    stochastic: bool,
    rng: Rng,
    // Enemy layers
    overguard: f64,
    shield: f64,
    health: f64,
    spawn_t: f64,
    gate_until: f64,
    // Target status stacks: (expiry, amount)
    stacks: [Vec<(f64, f64)>; 18],
    heat_until: f64,
    dots: Vec<DotEvent>,
    // Weapon schedule
    ammo_left: u32,
    reload_until: Option<f64>,
    next_shot: f64,
    // Results
    kills: Vec<f64>,
    direct_total: f64,
    dot_total: f64,
    max_kills: usize,
}

impl<'a> FightState<'a> {
    fn new(
        cfg: &'a ConfiguredBuild,
        enemy: &'a EnemyStats,
        stochastic: bool,
        rng: Rng,
        max_kills: usize,
    ) -> Self {
        Self {
            cfg,
            enemy,
            stochastic,
            rng,
            overguard: enemy.overguard,
            shield: enemy.shield,
            health: enemy.health,
            spawn_t: 0.0,
            gate_until: -INF,
            stacks: std::array::from_fn(|_| Vec::new()),
            heat_until: -INF,
            dots: Vec::new(),
            ammo_left: cfg.mag.unwrap_or(0),
            reload_until: None,
            next_shot: 0.0,
            kills: Vec::new(),
            direct_total: 0.0,
            dot_total: 0.0,
            max_kills,
        }
    }

    fn active(&self, idx: usize, t: f64) -> f64 {
        self.stacks[idx]
            .iter()
            .filter(|(exp, _)| *exp > t + EPS)
            .map(|(_, amt)| *amt)
            .sum()
    }

    fn add_stacks(&mut self, idx: usize, amt: f64, t: f64, dur: f64, cap: f64) {
        if !(amt > 1e-12) {
            return;
        }
        let active = self.active(idx, t);
        let add = amt.min((cap - active).max(0.0));
        if add <= 1e-12 {
            return;
        }
        self.stacks[idx].retain(|(exp, _)| *exp > t + EPS);
        self.stacks[idx].push((t + dur, add));
    }

    fn cold_bonus(&self, t: f64) -> f64 {
        cold_bonus(self.active(4, t).round() as usize)
    }

    fn p_crit_now(&self, t: f64) -> f64 {
        let e_pun = puncture_cc(self.active(1, t).round() as usize, self.cfg.p_max);
        let body = (self.cfg.cc + e_pun).clamp(0.0, 1.0);
        let wp = (self.cfg.cc_wp + e_pun).clamp(0.0, 1.0);
        (1.0 - self.cfg.weak_rate) * body + self.cfg.weak_rate * wp
    }

    fn crit_direct_now(&self, t: f64) -> f64 {
        let e_pun = puncture_cc(self.active(1, t).round() as usize, self.cfg.p_max);
        self.cfg
            .crit_direct(e_pun, self.active(4, t).round() as usize)
    }

    fn crit_expected_now(&self, t: f64) -> f64 {
        let e_pun = puncture_cc(self.active(1, t).round() as usize, self.cfg.p_max);
        self.cfg
            .crit_expectation(e_pun, self.active(4, t).round() as usize)
    }

    /// Apply a per-type damage packet. Returns the total effective damage dealt and whether the target died.
    fn apply_packet(
        &mut self,
        packet: &[f64; 18],
        t: f64,
        is_dot: bool,
        ignore_armor: bool,
        count_damage: bool,
    ) -> (f64, bool) {
        let mut dealt = 0.0;
        let heat_factor = if self.heat_until > t { 0.5 } else { 1.0 };
        let corr = self.active(10, t).round() as usize;
        let armor = self.enemy.armor * (1.0 - corrosive_strip(corr)) * heat_factor;
        let armor_mult = if ignore_armor {
            1.0
        } else {
            armor_factor(armor)
        };
        for i in 0..18 {
            let mut rem = packet[i];
            if !(rem > 1e-12) {
                continue;
            }
            let mod_mult = self.enemy.mods.0[i];
            let name = DAMAGE_TYPES[i];
            // Overguard layer: all damage applies, no armour mitigation.
            if self.overguard > 0.0 {
                let dmg = rem * mod_mult;
                if dmg >= self.overguard {
                    let used = self.overguard / mod_mult.max(1e-12);
                    rem = (rem - used).max(0.0);
                    dealt += self.overguard;
                    self.overguard = 0.0;
                } else {
                    self.overguard -= dmg;
                    dealt += dmg;
                    rem = 0.0;
                }
            }
            // Shield layer: Toxin bypasses it.
            if rem > 0.0 && self.shield > 0.0 && name != "Toxin" {
                let dmg = rem * mod_mult;
                if dmg >= self.shield {
                    let used = self.shield / mod_mult.max(1e-12);
                    rem = (rem - used).max(0.0);
                    dealt += self.shield;
                    let had_shield = self.shield > 0.0;
                    self.shield = 0.0;
                    if had_shield {
                        self.gate_until = t + 0.1;
                    }
                } else {
                    self.shield -= dmg;
                    dealt += dmg;
                    rem = 0.0;
                }
            }
            if rem > 0.0 && self.health > 0.0 {
                let mut m = mod_mult * armor_mult;
                if !is_dot && self.cfg.opts.shield_gate && t < self.gate_until {
                    m *= 0.05;
                }
                let dmg = rem * m;
                let before = self.health.max(0.0);
                self.health -= dmg;
                dealt += dmg.min(before);
            }
        }
        if count_damage {
            if is_dot {
                self.dot_total += dealt;
            } else {
                self.direct_total += dealt;
            }
        }
        (dealt, self.health <= 1e-9)
    }

    fn respawn(&mut self, t: f64) {
        self.overguard = self.enemy.overguard;
        self.shield = self.enemy.shield;
        self.health = self.enemy.health;
        self.spawn_t = t;
        self.gate_until = -INF;
        self.heat_until = -INF;
        for list in &mut self.stacks {
            list.clear();
        }
        self.dots.clear();
    }

    fn handle_kill(&mut self, t: f64) {
        self.kills.push(t);
        self.respawn(t);
    }

    fn schedule_dot(&mut self, type_idx: usize, per_tick: f64, t: f64) {
        let name = DAMAGE_TYPES[type_idx];
        if let Some(info) = dot_info(name) {
            let ticks = self.cfg.ticks_of(name);
            if ticks == 0 || !(per_tick > 1e-12) {
                return;
            }
            self.dots.push(DotEvent {
                next_t: t + info.delay,
                remaining: ticks,
                damage: per_tick,
                type_idx,
                ignore_armor: name == "Slash",
            });
        } else if name == "Blast" {
            let fuse = self.cfg.dur_of("Blast");
            self.dots.push(DotEvent {
                next_t: t + fuse,
                remaining: 1,
                damage: per_tick,
                type_idx,
                ignore_armor: false,
            });
        }
    }

    /// Apply one status proc (or a fractional expected amount of a proc type).
    fn apply_status(
        &mut self,
        type_idx: usize,
        amount: f64,
        crit_mult: f64,
        proc_scale: f64,
        t: f64,
    ) -> bool {
        if !(amount > 1e-12) {
            return false;
        }
        let cfg = self.cfg;
        let name = DAMAGE_TYPES[type_idx];
        let dur = cfg.dur_of(name);
        match name {
            "Viral" => self.add_stacks(11, amount, t, dur, 10.0),
            "Corrosive" => self.add_stacks(10, amount, t, dur, 10.0),
            "Puncture" => self.add_stacks(1, amount, t, dur, cfg.p_max as f64),
            "Cold" => self.add_stacks(4, amount, t, dur, 10.0),
            "Impact" => {}
            "Magnetic" | "Radiation" | "Void" | "Tau" | "Bind" | "Marrow" | "Rend" => {}
            _ => {
                let Some(info) = dot_info(name) else {
                    return false;
                };
                if name == "Heat" {
                    self.heat_until = self.heat_until.max(t + dur);
                }
                let raw_proc = info.k
                    * cfg.mod_base
                    * proc_scale
                    * (1.0 + cfg.proc_bonus[type_idx]).max(0.0)
                    * crit_mult
                    * cfg.fm
                    * cfg.fm
                    * (1.0 + cfg.sdmg)
                    * cfg.arc_output_mult;
                // For Gas, a proc is a cloud whose ticks are capped by the 10-instance model in the analytic
                // engine; in the event engine each proc is an independent short DoT instance.
                self.schedule_dot(type_idx, raw_proc * amount, t);
            }
        }
        false
    }

    fn apply_blast(&mut self, amount: f64, crit_mult: f64, proc_scale: f64, t: f64) {
        if !(amount > 1e-12) {
            return;
        }
        let cfg = self.cfg;
        let i = crate::types::type_index("Blast").unwrap_or(7);
        let raw = BLAST_K
            * cfg.mod_base
            * proc_scale
            * (1.0 + cfg.proc_bonus[i]).max(0.0)
            * crit_mult
            * cfg.fm
            * cfg.fm
            * (1.0 + cfg.sdmg)
            * cfg.arc_output_mult
            * amount;
        self.schedule_dot(i, raw, t);
    }

    fn unique_status_count(&self, t: f64) -> f64 {
        let mut count = 0.0;
        for i in 0..18 {
            if self.cfg.w[i] > 1e-9 && self.active(i, t) > 1e-9 {
                count += 1.0;
            }
        }
        if self.cfg.microwave && t >= 0.0 {
            count += 1.0;
        }
        count
    }

    fn direct_packet(&self, t: f64, crit_mult: f64, scale: f64) -> [f64; 18] {
        let mut p = [0.0; 18];
        let gs_factor = if self.cfg.gs > 0.0 && self.cfg.sum_a > 1e-9 {
            1.0 + self.cfg.b0 * self.cfg.gs * self.unique_status_count(t) / self.cfg.sum_a
        } else {
            1.0
        };
        let factor = crit_mult * self.cfg.fm * self.cfg.arc_output_mult * scale * gs_factor;
        for i in 0..18 {
            p[i] = self.cfg.a[i] * factor;
        }
        p
    }

    /// Expected proc amounts and their effective critical multipliers for one shot (or beam tick).
    fn expected_statuses(&self, t: f64, proc_scale: f64) -> Vec<(usize, f64, f64, f64)> {
        // (type, amount, crit_mult, proc_scale) for non-Blast and Blast separately.
        let cfg = self.cfg;
        let crit_e = self.crit_expected_now(t);
        let p_crit = self.p_crit_now(t);
        let natural_unit = cfg.p; // per shot pellets or merged beam status multiplier
        let src_unit = if cfg.beam.is_some() { 1.0 } else { cfg.p };
        let mut out: Vec<(usize, f64, f64, f64)> = Vec::new();
        let mut fc = [false; 18];
        for f in &cfg.forced {
            if f.on_crit {
                if let Some(i) = crate::types::type_index(&f.proc_type) {
                    fc[i] = true;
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
                    fc[i] = true;
                }
            }
        }
        let m_cond = if p_crit > 1e-12 {
            1.0 + (crit_e - 1.0) / p_crit
        } else {
            1.0
        };
        for i in 0..18 {
            if DAMAGE_TYPES[i] == "Blast" {
                continue;
            }
            let mut amount = cfg.sc.max(0.0) * natural_unit * cfg.w[i];
            let mut weighted = amount * crit_e;
            if fc[i] {
                let mut keep = 1.0;
                for f in &cfg.forced {
                    if f.on_crit && crate::types::type_index(&f.proc_type) == Some(i) {
                        keep *= 1.0 - clamp(p_crit * f.chance, 0.0, 1.0);
                    }
                }
                let a = 1.0 - keep;
                let b = if conv_to == Some(i) { conv_b } else { 0.0 };
                let union = a + b - a * b;
                let part_crit = a + p_crit * b - a * b;
                let part_non = (1.0 - p_crit) * b;
                amount += src_unit * union;
                weighted += src_unit * (part_crit * m_cond + part_non);
            }
            if amount > 1e-12 {
                out.push((i, amount, weighted / amount, proc_scale));
            }
        }
        let blast_idx = crate::types::type_index("Blast").unwrap_or(7);
        let blast_amt = cfg.sc.max(0.0) * natural_unit * cfg.w[blast_idx];
        if blast_amt > 1e-12 {
            out.push((blast_idx, blast_amt, crit_e, proc_scale));
        }
        out
    }

    fn roll_crit_tier(&mut self, t: f64, is_weak: bool) -> u32 {
        let e_pun = puncture_cc(self.active(1, t).round() as usize, self.cfg.p_max);
        let cc = if is_weak { self.cfg.cc_wp } else { self.cfg.cc } + e_pun;
        let c = cc.max(0.0);
        let base = c.floor();
        let mut tier = base as u32 + u32::from(self.rng.chance(c - base));
        if tier > 0 && self.cfg.vig_p > 0.0 && self.rng.chance(self.cfg.vig_p) {
            tier += 1;
        }
        tier
    }

    fn fire_stochastic(&mut self, t: f64) -> bool {
        let cfg = self.cfg;
        let ramp = cfg.beam.map(|b| b.ramp_at(t - self.spawn_t)).unwrap_or(1.0);
        let cm_eff = cfg.cm - 1.0 + self.cold_bonus(t);
        let mut killed = false;
        // Forced proc types already applied by this shot/tick (dedup per type).
        if let Some(_beam) = cfg.beam {
            // Merged multishot tick: one crit roll, direct uses K×ramp, status count uses K×status.
            let full = cfg.p.floor();
            let frac = cfg.p - full;
            let k = full as u32 + u32::from(self.rng.chance(frac));
            if k == 0 {
                return false;
            }
            let is_weak = cfg.weak_rate > 0.0 && self.rng.chance(cfg.weak_rate);
            let tier = self.roll_crit_tier(t, is_weak);
            let crit_mult = 1.0 + tier as f64 * cm_eff;
            let scale = k as f64 * ramp;
            let pkt = self.direct_packet(t, crit_mult, scale);
            let (_, is_dead) = self.apply_packet(&pkt, t, false, false, true);
            if is_dead {
                return true;
            }
            let n_chance = k as f64 * cfg.sc.max(0.0);
            let nf = n_chance.floor();
            let fr = n_chance - nf;
            let n_proc = nf as u32 + u32::from(self.rng.chance(fr));
            let mut forced = [false; 18];
            let conv_chance = cfg
                .conv
                .as_ref()
                .map(|c| match (c.slow_chance, c.slow_below) {
                    (Some(s), Some(b)) if cfg.fire_rate < b => s,
                    _ => c.chance,
                })
                .unwrap_or(0.0);
            for _ in 0..n_proc {
                let ty = self.sample_type();
                if DAMAGE_TYPES[ty] == "Blast" {
                    self.apply_blast(1.0, crit_mult, scale, t);
                    self.dot_total += 0.0;
                } else {
                    self.apply_status(ty, 1.0, crit_mult, scale, t);
                }
                if let Some(c) = &cfg.conv {
                    if DAMAGE_TYPES[ty] == c.from && self.rng.chance(conv_chance) {
                        if let Some(i) = crate::types::type_index(&c.to) {
                            forced[i] = true;
                        }
                    }
                }
            }
            if tier >= 1 {
                for f in &cfg.forced {
                    if f.on_crit && self.rng.chance(f.chance) {
                        if let Some(i) = crate::types::type_index(&f.proc_type) {
                            forced[i] = true;
                        }
                    }
                }
            }
            for i in 0..18 {
                if forced[i] {
                    if DAMAGE_TYPES[i] == "Blast" {
                        self.apply_blast(1.0, crit_mult, scale, t);
                    } else {
                        self.apply_status(i, 1.0, crit_mult, scale, t);
                    }
                }
            }
            let _ = &mut forced;
            return killed;
        }

        // Non-beam: roll actual pellets and crit/status per pellet.
        let full = cfg.p.floor();
        let frac = cfg.p - full;
        let pellets = full as u32 + u32::from(self.rng.chance(frac));
        for _ in 0..pellets {
            let is_weak = cfg.weak_rate > 0.0 && self.rng.chance(cfg.weak_rate);
            let tier = self.roll_crit_tier(t, is_weak);
            let crit_mult = 1.0 + tier as f64 * cm_eff;
            let pkt = self.direct_packet(t, crit_mult, 1.0);
            let (_, dead) = self.apply_packet(&pkt, t, false, false, true);
            if dead {
                killed = true;
                break;
            }
            let sc = cfg.sc.max(0.0);
            let nf = sc.floor();
            let fr = sc - nf;
            let n_proc = nf as u32 + u32::from(self.rng.chance(fr));
            let mut forced = [false; 18];
            for _ in 0..n_proc {
                let ty = self.sample_type();
                if DAMAGE_TYPES[ty] == "Blast" {
                    self.apply_blast(1.0, crit_mult, 1.0, t);
                } else {
                    self.apply_status(ty, 1.0, crit_mult, 1.0, t);
                }
                if let Some(c) = &cfg.conv {
                    if DAMAGE_TYPES[ty] == c.from && self.rng.chance(self.conv_chance(c)) {
                        if let Some(i) = crate::types::type_index(&c.to) {
                            forced[i] = true;
                        }
                    }
                }
            }
            if tier >= 1 {
                for f in &cfg.forced {
                    if f.on_crit && self.rng.chance(f.chance) {
                        if let Some(i) = crate::types::type_index(&f.proc_type) {
                            forced[i] = true;
                        }
                    }
                }
            }
            for i in 0..18 {
                if forced[i] {
                    if DAMAGE_TYPES[i] == "Blast" {
                        self.apply_blast(1.0, crit_mult, 1.0, t);
                    } else {
                        self.apply_status(i, 1.0, crit_mult, 1.0, t);
                    }
                }
            }
        }
        killed
    }

    fn conv_chance(&self, c: &crate::types::ProcConvert) -> f64 {
        match (c.slow_chance, c.slow_below) {
            (Some(s), Some(b)) if self.cfg.fire_rate < b => s,
            _ => c.chance,
        }
    }

    fn sample_type(&mut self) -> usize {
        let mut u = self.rng.f64();
        for i in 0..18 {
            u -= self.cfg.w[i];
            if u <= 0.0 {
                return i;
            }
        }
        17
    }

    fn fire_expected(&mut self, t: f64) -> bool {
        let cfg = self.cfg;
        let ramp = cfg.beam.map(|b| b.ramp_at(t - self.spawn_t)).unwrap_or(1.0);
        let crit_direct = self.crit_direct_now(t);
        let proc_scale = if cfg.beam.is_some() {
            cfg.p * ramp
        } else {
            1.0
        };
        let direct_scale = if cfg.beam.is_some() {
            cfg.p * ramp
        } else {
            cfg.p
        };
        let pkt = self.direct_packet(t, crit_direct, direct_scale);
        let (_, dead) = self.apply_packet(&pkt, t, false, false, true);
        if dead {
            return true;
        }
        let statuses = self.expected_statuses(t, proc_scale);
        let mut killed = false;
        for (i, amount, crit_mult, pscale) in statuses {
            if DAMAGE_TYPES[i] == "Blast" {
                self.apply_blast(amount, crit_mult, pscale, t);
            } else {
                self.apply_status(i, amount, crit_mult, pscale, t);
            }
        }
        killed |= false;
        killed
    }

    fn process_dots(&mut self, t: f64) -> bool {
        // Process all DoT ticks due at or before t.
        loop {
            let Some((idx, _)) = self
                .dots
                .iter()
                .enumerate()
                .filter(|(_, d)| d.next_t <= t + 1e-7)
                .min_by(|a, b| a.1.next_t.total_cmp(&b.1.next_t))
                .map(|(i, d)| (i, d.next_t))
            else {
                break;
            };
            let mut ev = self.dots.swap_remove(idx);
            let mut pkt = [0.0; 18];
            pkt[ev.type_idx] = ev.damage;
            let (_, killed) = self.apply_packet(&pkt, ev.next_t, true, ev.ignore_armor, true);
            if killed {
                return true;
            }
            ev.remaining = ev.remaining.saturating_sub(1);
            if ev.remaining > 0 {
                ev.next_t += 1.0;
                self.dots.push(ev);
            }
        }
        false
    }

    fn run(mut self, horizon: f64) -> RunStats {
        let mut t = 0.0;
        let mut last_event = 0.0;
        while t <= horizon + EPS && self.kills.len() < self.max_kills {
            // Reload completion
            if let Some(until) = self.reload_until {
                if until <= t + 1e-7 {
                    self.ammo_left = self.cfg.mag.unwrap_or(0);
                    self.reload_until = None;
                    self.next_shot = until;
                }
            }
            let next_dot = self.dots.iter().map(|d| d.next_t).fold(INF, f64::min);
            let next_shot = if self.reload_until.is_some() {
                INF
            } else {
                self.next_shot
            };
            let next_reload = self.reload_until.unwrap_or(INF);
            let next = next_dot.min(next_shot).min(next_reload);
            if !next.is_finite() || next > horizon + EPS {
                break;
            }
            t = next.max(last_event);
            last_event = t;
            // Finish reload if due.
            if let Some(until) = self.reload_until {
                if until <= t + 1e-7 {
                    self.ammo_left = self.cfg.mag.unwrap_or(0);
                    self.reload_until = None;
                    self.next_shot = t;
                }
            }
            // DoT ticks first when simultaneous (the shot is a new hit at the same timestamp).
            let mut dead = self.process_dots(t);
            if dead {
                self.handle_kill(t);
                continue;
            }
            // Fire if due and not reloading.
            if self.reload_until.is_none() && self.next_shot <= t + 1e-7 {
                if let Some(mag) = self.cfg.mag {
                    if self.ammo_left == 0 {
                        if let Some(rel) = self.cfg.reload {
                            self.reload_until = Some(t + rel);
                        } else {
                            self.ammo_left = mag;
                        }
                        continue;
                    }
                    self.ammo_left = self.ammo_left.saturating_sub(1);
                }
                dead = if self.stochastic {
                    self.fire_stochastic(t)
                } else {
                    self.fire_expected(t)
                };
                let interval = if self.cfg.fire_rate > 1e-9 {
                    1.0 / self.cfg.fire_rate
                } else {
                    INF
                };
                self.next_shot = t + interval;
                if dead {
                    self.handle_kill(t);
                }
            }
        }
        let duration = if self.kills.is_empty() {
            horizon
        } else {
            *self.kills.last().unwrap_or(&horizon)
        };
        let mean_ttk = mean_interval(&self.kills, if self.kills.len() > 10 { 5 } else { 0 });
        let steady = mean_ttk;
        RunStats {
            first_ttk: self.kills.first().copied(),
            steady_ttk: steady,
            kills: self.kills.len(),
            kill_times: self.kills,
            direct_damage: self.direct_total,
            dot_damage: self.dot_total,
            duration,
        }
    }
}

fn mean_interval(kills: &[f64], warmup: usize) -> Option<f64> {
    if kills.is_empty() {
        return None;
    }
    let warm = warmup.min(kills.len().saturating_sub(2));
    let intervals = (warm..kills.len())
        .map(|i| {
            if i == 0 {
                kills[0]
            } else {
                kills[i] - kills[i - 1]
            }
        })
        .filter(|v| v.is_finite());
    let (sum, n) = intervals.fold((0.0, 0usize), |(s, n), v| (s + v, n + 1));
    if n > 0 { Some(sum / n as f64) } else { None }
}

/// Run `runs` fights. Deterministic mode uses one run (runs is ignored).
pub fn simulate(
    cfg: &ConfiguredBuild,
    enemy: &EnemyStats,
    stochastic: bool,
    horizon: f64,
    runs: usize,
    seed: u64,
    warmup_kills: usize,
    max_kills: usize,
) -> FightResult {
    let run_count = if stochastic { runs.max(1) } else { 1 };
    let mut steady_samples = Vec::with_capacity(run_count);
    let mut kills_total = 0usize;
    let mut direct_dps_sum = 0.0;
    let mut dot_dps_sum = 0.0;
    let mut first_sum = 0.0;
    let mut first_n = 0usize;
    let mut capped = false;
    for r in 0..run_count {
        let seed_r = seed.wrapping_add((r as u64).wrapping_mul(7919));
        let state = FightState::new(cfg, enemy, stochastic, Rng::new(seed_r), max_kills);
        let stats = state.run(horizon);
        kills_total += stats.kills;
        let dur = stats.duration.max(1e-6);
        direct_dps_sum += stats.direct_damage / dur;
        dot_dps_sum += stats.dot_damage / dur;
        if let Some(first) = stats.first_ttk {
            first_sum += first;
            first_n += 1;
        }
        if stats.kills == 0 {
            capped = true;
        }
        // Steady interval with the requested warm-up kills per run.
        steady_samples.push(mean_interval(&stats.kill_times, warmup_kills));
    }
    let n = run_count as f64;
    let kills = kills_total as f64 / n;
    let mean_ttk = if first_n > 0 {
        Some(first_sum / first_n as f64)
    } else {
        None
    };
    let finite: Vec<f64> = steady_samples.iter().filter_map(|x| *x).collect();
    let steady_ttk = if finite.is_empty() {
        None
    } else {
        Some(finite.iter().sum::<f64>() / finite.len() as f64)
    };
    let direct_dps = direct_dps_sum / n;
    let dot_dps = dot_dps_sum / n;
    let dps = direct_dps + dot_dps;
    FightResult {
        runs: run_count,
        kills,
        mean_ttk,
        steady_ttk,
        steady_rate: steady_ttk
            .map(|t| if t > 0.0 { 1.0 / t } else { 0.0 })
            .unwrap_or(0.0),
        direct_dps,
        dot_dps,
        dps,
        steady_per_run: steady_samples,
        capped,
    }
}

/// Sample one steady-state interval per stochastic run (for paired Monte Carlo studies).
pub fn steady_samples(
    cfg: &ConfiguredBuild,
    enemy: &EnemyStats,
    horizon: f64,
    runs: usize,
    seed: u64,
) -> Vec<Option<f64>> {
    (0..runs.max(1))
        .map(|r| {
            let seed_r = seed.wrapping_add((r as u64).wrapping_mul(7919));
            let state = FightState::new(cfg, enemy, true, Rng::new(seed_r), 40);
            let stats = state.run(horizon);
            mean_interval(&stats.kill_times, 5)
        })
        .collect()
}
