//! Build configuration: applies mods, elements, arcanes and Incarnon perks to a weapon.

use crate::beam::{BeamProfile, beam_profile};
use crate::types::{
    Arcane, DataStore, DotInfo, ForceProc, Mod, PRIMARY_ELEMENTS, ProcConvert, Slot, Weapon,
    WeaponEntry, base_duration, clamp, cold_bonus, dot_info, duration_scales, field_f64,
    type_index,
};
use std::collections::HashSet;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BuildOptions {
    pub faction: Option<String>,
    pub weak_rate: f64,
    pub weak_mult: f64,
    pub shield_gate: bool,
    pub cond: bool,
    pub arcane_active: bool,
    pub kinship_buffs: f64,
    pub warframe_armor: f64,
    pub shields: f64,
    pub overshields: f64,
    pub melee_exposure_stacks: f64,
    pub primary_overcharge_energy: f64,
    pub progenitor: Option<String>,
    pub incarnon: [i32; 3],
    pub evo_rl_override: f64,
}

impl Default for BuildOptions {
    fn default() -> Self {
        Self {
            faction: None,
            weak_rate: 0.0,
            weak_mult: 3.0,
            shield_gate: false,
            cond: true,
            arcane_active: true,
            kinship_buffs: 3.0,
            warframe_armor: 1500.0,
            shields: 2800.0,
            overshields: 1600.0,
            melee_exposure_stacks: 4.0,
            primary_overcharge_energy: 1000.0,
            progenitor: None,
            incarnon: [-1, -1, -1],
            evo_rl_override: 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConfiguredBuild {
    pub weapon_name: String,
    pub slot: Slot,
    pub attack_name: String,
    pub entry: WeaponEntry,
    pub mods: Vec<Mod>,
    pub arcane: Option<Arcane>,
    pub opts: BuildOptions,
    pub a: [f64; 18],
    pub sum_a: f64,
    pub w: [f64; 18],
    pub b0: f64,
    pub mod_base: f64,
    pub bonus: [f64; 18],
    pub proc_bonus: [f64; 18],
    pub cc: f64,
    pub cc_wp: f64,
    pub cm: f64,
    pub sc: f64,
    pub p: f64,
    pub p_max: usize,
    pub fire_rate: f64,
    pub sustained_rate: f64,
    pub h: f64,
    pub mag: Option<u32>,
    pub reload: Option<f64>,
    pub ammo_cost: f64,
    pub fm: f64,
    pub dot_mult: f64,
    pub sdmg: f64,
    pub dur_mult: f64,
    pub gs: f64,
    pub wp_mult: f64,
    pub weak_rate: f64,
    pub vig_p: f64,
    pub beam: Option<BeamProfile>,
    pub microwave: bool,
    pub forced: Vec<ForceProc>,
    pub conv: Option<ProcConvert>,
    pub arc_flat: f64,
    pub arc_output_mult: f64,
    pub crit_stacks: bool,
    pub crit_bonus_per_hit: f64,
    pub crit_reset: usize,
    pub no_mag_bonus: bool,
    pub flat_base: f64,
}

impl ConfiguredBuild {
    pub fn dur_of(&self, type_name: &str) -> f64 {
        base_duration(type_name)
            * if duration_scales(type_name) {
                self.dur_mult
            } else {
                1.0
            }
    }

    pub fn ticks_of(&self, type_name: &str) -> u32 {
        if !duration_scales(type_name) {
            return 6;
        }
        (6.0 * self.dur_mult + 1e-9).floor().max(0.0) as u32
    }

    pub fn dot(&self, type_name: &str) -> Option<DotInfo> {
        dot_info(type_name)
    }

    /// Unconditional expected critical multiplier after Puncture stacks and optional Cold stacks.
    pub fn crit_expectation(&self, e_pun: f64, cold_stacks: usize) -> f64 {
        let cold = cold_bonus(cold_stacks);
        let cc = (self.cc + e_pun).max(0.0);
        let cc_wp = (self.cc_wp + e_pun).max(0.0);
        let hit_prob = |c: f64| c.clamp(0.0, 1.0);
        let body = 1.0 + (cc + self.vig_p * hit_prob(cc)) * (self.cm - 1.0 + cold);
        let wp = 1.0 + (cc_wp + self.vig_p * hit_prob(cc_wp)) * (self.cm - 1.0 + cold);
        (1.0 - self.weak_rate) * body + self.weak_rate * wp
    }

    pub fn crit_direct(&self, e_pun: f64, cold_stacks: usize) -> f64 {
        let cold = cold_bonus(cold_stacks);
        let cc = (self.cc + e_pun).max(0.0);
        let cc_wp = (self.cc_wp + e_pun).max(0.0);
        let hit_prob = |c: f64| c.clamp(0.0, 1.0);
        let body = 1.0 + (cc + self.vig_p * hit_prob(cc)) * (self.cm - 1.0 + cold);
        let wp = 1.0 + (cc_wp + self.vig_p * hit_prob(cc_wp)) * (self.cm - 1.0 + cold);
        (1.0 - self.weak_rate) * body + self.weak_rate * self.wp_mult * wp
    }

    pub fn p_crit(&self, e_pun: f64) -> f64 {
        let body = (self.cc + e_pun).clamp(0.0, 1.0);
        let wp = (self.cc_wp + e_pun).clamp(0.0, 1.0);
        (1.0 - self.weak_rate) * body + self.weak_rate * wp
    }
}

fn is_primary_element(el: &str) -> bool {
    PRIMARY_ELEMENTS.contains(&el)
}

fn combined_element(a: &str, b: &str) -> &'static str {
    let (x, y) = if a < b { (a, b) } else { (b, a) };
    match (x, y) {
        ("Cold", "Heat") => "Blast",
        ("Electricity", "Heat") => "Radiation",
        ("Heat", "Toxin") => "Gas",
        ("Cold", "Electricity") => "Magnetic",
        ("Cold", "Toxin") => "Viral",
        ("Electricity", "Toxin") => "Corrosive",
        _ => "Blast",
    }
}

fn combine_elements(
    mod_primary: &[(String, f64)],
    native_primary: &[(String, f64)],
    b0: f64,
) -> Vec<(String, f64, f64)> {
    // mod elements first, then native elements (the order used by the web reference model)
    let mut pool: Vec<(String, f64, f64)> = mod_primary
        .iter()
        .map(|(el, frac)| (el.clone(), b0 * *frac, *frac))
        .collect();
    for (el, amt) in native_primary {
        pool.push((el.clone(), *amt, 0.0));
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < pool.len() {
        if i + 1 < pool.len() {
            let (e1, a1, b1) = &pool[i];
            let (e2, a2, b2) = &pool[i + 1];
            let combined = combined_element(e1, e2);
            out.push((combined.to_owned(), a1 + a2, b1 + b2));
            i += 2;
        } else {
            let (e, a, b) = &pool[i];
            out.push((e.clone(), *a, *b));
            i += 1;
        }
    }
    out
}

fn apply_incarnon_and_progenitor(
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    opts: &BuildOptions,
) -> (WeaponEntry, f64) {
    let mut entry = weapon
        .entries
        .get(attack_index)
        .cloned()
        .unwrap_or_else(|| weapon.main().clone());
    let attack_lower = entry.attack_name.to_lowercase();
    let is_inc = attack_lower.contains("incarnon");
    let is_aoe = attack_lower.contains("aoe");

    if let Some(el) = &opts.progenitor {
        let adversary = weapon.name.starts_with("Kuva ")
            || weapon.name.starts_with("Tenet ")
            || weapon.name.starts_with("Coda ")
            || weapon.name.starts_with("Dual Coda ");
        if adversary {
            let base = entry.damage.sum();
            entry.damage.add(el, base * 0.6);
            entry.total_damage = (entry.total_damage + base * 0.6).max(entry.damage.sum());
        }
    }

    let mut evo_rl = 0.0;
    let mut changed = false;
    if let Some(inc) = data.incarnon_for(&weapon.name) {
        if opts.incarnon[0] >= 0
            && let Some(perk) = inc.evo2.get(opts.incarnon[0] as usize)
        {
            if !is_aoe {
                let old_base = entry.damage.sum().max(1e-9);
                let mut new_base = old_base;
                if let Some(flat) = perk.dmg_per_pellet {
                    if flat > 0.0 {
                        new_base += flat;
                    }
                }
                let scale = new_base / old_base;
                if (scale - 1.0).abs() > 1e-12 {
                    for v in &mut entry.damage.0 {
                        *v *= scale;
                    }
                    changed = true;
                }
                if let (Some(ms_stack), Some(max_stacks)) = (perk.ms_per_stack, perk.max_stacks) {
                    entry.multishot += ms_stack * max_stacks;
                    changed = true;
                }
                if changed {
                    entry.total_damage = new_base * entry.multishot;
                }
            }
        }
        if opts.incarnon[1] >= 0
            && let Some(perk) = inc.evo3.get(opts.incarnon[1] as usize)
        {
            if !is_inc {
                if let Some(rl) = perk.reload_speed {
                    evo_rl = rl;
                }
            }
        }
        if opts.incarnon[2] >= 0
            && let Some(perk) = inc.evo4.get(opts.incarnon[2] as usize)
        {
            if let Some(cc) = perk.base_crit {
                entry.crit_chance += cc;
                changed = true;
            }
            if is_inc {
                if let Some(sc) = perk.incarnon_status {
                    entry.status_chance += sc;
                    changed = true;
                }
            } else if let Some(sc) = perk.base_status {
                entry.status_chance += sc;
                changed = true;
            }
        }
        if changed {
            let crit_eff = 1.0 + entry.crit_chance * (entry.crit_multiplier - 1.0);
            entry.avg_shot_dmg = Some(entry.total_damage * crit_eff);
        }
    }
    (entry, evo_rl)
}

fn mod_elem(mod_: &Mod) -> Option<(&str, f64)> {
    let el = mod_.element()?;
    let amt = mod_.element_value();
    if amt > 0.0 { Some((el, amt)) } else { None }
}

/// Configure a weapon + ordered mod list into all stats used by the analytic and event engines.
pub fn configure(
    data: &DataStore,
    weapon: &Weapon,
    attack_index: usize,
    mods: &[Mod],
    arcane: Option<&Arcane>,
    opts: &BuildOptions,
) -> ConfiguredBuild {
    let (entry, evo_rl) = apply_incarnon_and_progenitor(data, weapon, attack_index, opts);
    let slot = weapon.slot;
    let melee = slot == Slot::Melee;
    let is_bow = entry.class == "Bow";
    let no_mag_bonus = is_bow
        || weapon.name == "Epitaph"
        || weapon.name == "Epitaph Prime"
        || entry.attack_name.to_lowercase().contains("incarnon");

    let kin_n = mods
        .iter()
        .filter(|m| m.set.as_deref() == Some("Kinbound"))
        .count();
    let sac_n = mods
        .iter()
        .filter(|m| m.set.as_deref() == Some("Sacrificial"))
        .count();
    let glad_n = mods
        .iter()
        .filter(|m| m.set.as_deref() == Some("Gladiator"))
        .count();
    let vig_n = mods
        .iter()
        .filter(|m| m.set.as_deref() == Some("Vigilante"))
        .count();
    let mut locks = HashSet::new();
    for m in mods {
        for l in &m.locks {
            locks.insert(l.as_str());
        }
    }

    let mut b_dmg = 0.0_f64;
    let mut b_sc = 0.0_f64;
    let mut b_cc = 0.0_f64;
    let mut b_cd = 0.0_f64;
    let mut b_ms = 0.0_f64;
    let mut b_fr = 0.0_f64;
    let mut b_mag = 0.0_f64;
    let mut b_rl = 0.0_f64;
    let mut b_phys = [0.0_f64; 3];
    let mut b_punc_stacks = 0usize;
    let mut gs = 0.0_f64;
    let mut sdmg = 0.0_f64;
    let mut b_wpd = 0.0_f64;
    let mut b_wpcc = 0.0_f64;
    let mut dur = 0.0_f64;
    let mut fm = 0.0_f64;
    let mut primary_els: Vec<(String, f64)> = Vec::new();
    let mut direct_els: Vec<(String, f64)> = Vec::new();
    let mut conv: Option<ProcConvert> = None;
    let mut forced: Vec<ForceProc> = Vec::new();

    for m in mods {
        if m.conditional && !opts.cond {
            continue;
        }
        let kin2 = m.set.as_deref() == Some("Kinbound") && kin_n >= 2;
        let sac2 = m.set.as_deref() == Some("Sacrificial") && sac_n >= 2;
        let scale = if kin2 || sac2 { 1.25 } else { 1.0 };
        b_dmg += m.num("dmg").unwrap_or(0.0) * scale;
        b_sc += m.num("sc").unwrap_or(0.0);
        b_cc += m.num("cc").unwrap_or(0.0) * scale;
        b_cd += m.num("cd").unwrap_or(0.0);
        b_ms += m.num("ms").unwrap_or(0.0);
        b_fr += if is_bow {
            m.num("frBow").or_else(|| m.num("fr")).unwrap_or(0.0)
        } else {
            m.num("fr").unwrap_or(0.0) * scale
        };
        b_mag += m.num("mag").unwrap_or(0.0);
        b_rl += m.num("rl").unwrap_or(0.0);
        b_phys[0] += m.num("impact").unwrap_or(0.0);
        b_phys[1] += m.num("puncture").unwrap_or(0.0);
        b_phys[2] += m.num("slash").unwrap_or(0.0);
        b_punc_stacks += m.num("punctureStacks").unwrap_or(0.0).max(0.0) as usize;
        gs += m.num("dmgPerStatus").unwrap_or(0.0);
        sdmg += m
            .num("sdmg")
            .or_else(|| m.num("statusDamage"))
            .unwrap_or(0.0);
        b_wpd += m.num("wpd").unwrap_or(0.0);
        b_wpcc += m.num("wpcc").unwrap_or(0.0);
        dur += m.num("dur").unwrap_or(0.0);
        if let Some(fac) = &m.faction {
            if opts.faction.as_deref() == Some(fac.as_str()) {
                let fd = if fac == "Sentient" && kin2 {
                    0.4125
                } else {
                    m.num("fdmg").unwrap_or(0.0)
                };
                fm += fd;
            }
        }
        if let Some(c) = m.proc_convert() {
            conv = Some(c);
        }
        if let Some(f) = m.force_proc() {
            forced.push(f);
        }
        if let Some((el, amt)) = mod_elem(m) {
            if el == "Tau" {
                direct_els.push(("Tau".to_owned(), amt));
            } else if is_primary_element(el) {
                primary_els.push((el.to_owned(), amt));
            } else {
                direct_els.push((el.to_owned(), amt));
            }
        }
    }

    if opts.cond && glad_n > 0 {
        b_cc += 0.10 * 11.0 * (glad_n.min(6) as f64);
    }
    if no_mag_bonus {
        b_mag = 0.0;
    }
    b_rl += evo_rl + opts.evo_rl_override;
    if locks.contains("fr") {
        b_fr = 0.0;
    }
    if locks.contains("ms") {
        b_ms = 0.0;
    }
    let vig_p = if slot == Slot::Primary {
        0.05 * (vig_n.min(6) as f64)
    } else {
        0.0
    };

    let mut arc_flat = 0.0_f64;
    let mut arc_output_mult = 1.0_f64;
    let mut arc_headshot_bonus = 0.0_f64;
    let mut doughty_rank = 0.0_f64;
    let mut duplicate_chance = 0.0_f64;
    let mut crit_stacks = false;
    let mut crit_bonus_per_hit = 0.0_f64;
    let mut crit_reset = 1usize;
    let mut flat_base = 0.0_f64;

    let rank_num = |arc: &Arcane, key: &str| arc.rank_num(key);
    if let Some(arc) = arcane.filter(|a| a.modeled) {
        match arc.kind.as_str() {
            "killStacks" => {
                let per = rank_num(arc, "damagePerStack").unwrap_or(0.0);
                let max = arc.max_stacks.max(1.0);
                b_dmg += per * max * 0.85;
                if let Some(rl) = rank_num(arc, "reloadSpeed") {
                    b_rl += rl;
                }
                if let Some(hs) = field_f64(&arc.raw, "headshotBonus") {
                    arc_headshot_bonus += hs;
                }
            }
            "critStacks" => {
                crit_stacks = true;
                crit_bonus_per_hit = arc.crit_per_hit.max(0.0);
                crit_reset = rank_num(arc, "resetBigCrits").unwrap_or(6.0).max(1.0) as usize;
            }
            "flatOnProc" => arc_flat += rank_num(arc, "flatDamage").unwrap_or(0.0),
            "flareStacks" => {
                let maxd = rank_num(arc, "maxDamage").unwrap_or(0.0);
                b_dmg += 0.7 * maxd;
            }
            "conditionalCrit" => {
                if opts.arcane_active {
                    b_cc += rank_num(arc, "bonus").unwrap_or(0.0);
                }
            }
            "weakCrit" => {
                if opts.arcane_active && opts.weak_rate > 0.0 {
                    b_wpcc += rank_num(arc, "critChance").unwrap_or(0.0);
                }
            }
            "buffCrit" => {
                if opts.arcane_active {
                    b_cc += rank_num(arc, "critChancePerBuff").unwrap_or(0.0) * opts.kinship_buffs;
                }
            }
            "conjVoltage" => {
                let st = 10.0;
                b_ms += rank_num(arc, "multishotPerStack").unwrap_or(0.0) * st;
                b_rl += rank_num(arc, "reloadSpeedPerStack").unwrap_or(0.0) * st;
            }
            "shiver" => {
                b_dmg += rank_num(arc, "damagePerStack").unwrap_or(0.0) * 2.0;
            }
            "procStacks" => {
                let st = 0.5 * arc.max_stacks.max(1.0);
                b_cd += rank_num(arc, "criticalDamagePerStack").unwrap_or(0.0) * st;
                b_ms += rank_num(arc, "multishotPerStack").unwrap_or(0.0) * st;
            }
            "crux" => {
                if opts.weak_rate > 0.0 {
                    let st = (opts.weak_rate * arc.max_stacks.max(1.0)).min(10.0);
                    b_sc += rank_num(arc, "statusChancePerStack").unwrap_or(0.0) * st;
                }
            }
            "platedRound" => {
                if let (Some(mag0), true) = (entry.magazine, !melee && !is_bow) {
                    let rate0 = entry.rate(slot).max(1e-9);
                    let mag_size = (mag0 * (1.0 + b_mag)).round().max(1.0);
                    let full = 15.0 * (5.0 * mag_size).sqrt() / 100.0;
                    let fire_time = mag_size / rate0;
                    let dur_plated = rank_num(arc, "durationS").unwrap_or(10.0);
                    let overlap = dur_plated.min(fire_time) / fire_time.max(1e-9);
                    b_dmg += full * overlap;
                }
            }
            "duplicateCrit" => {
                if opts.arcane_active {
                    duplicate_chance = rank_num(arc, "chance").unwrap_or(1.0);
                }
            }
            "conditionalElement" => {
                if opts.arcane_active {
                    let stacks = opts.melee_exposure_stacks.max(0.0);
                    if let Some(v) = rank_num(arc, "corrosiveDamagePerStack") {
                        if stacks > 0.0 && v > 0.0 {
                            direct_els.push(("Corrosive".to_owned(), v * stacks));
                        }
                    }
                }
            }
            "conditionalReload" => {
                if opts.arcane_active {
                    b_rl += rank_num(arc, "reloadSpeed").unwrap_or(0.0);
                }
            }
            "conditionalMultishotEnergy" => {
                if opts.arcane_active && !locks.contains("ms") {
                    let cap = rank_num(arc, "multishotCap").unwrap_or(0.0);
                    let max_energy = rank_num(arc, "maxEnergyCap").unwrap_or(1000.0);
                    b_ms += cap * (opts.primary_overcharge_energy / max_energy.max(1.0)).min(1.0);
                }
            }
            "conditionalMultishotReload" => {
                if opts.arcane_active {
                    if !locks.contains("ms") {
                        b_ms += rank_num(arc, "multishot").unwrap_or(0.0);
                    }
                    b_rl += rank_num(arc, "reloadSpeed").unwrap_or(0.0);
                }
            }
            "nextShotWeak" => {
                if opts.weak_rate > 0.0 {
                    b_dmg += rank_num(arc, "damageBonus").unwrap_or(0.0) * opts.weak_rate;
                }
            }
            "doughty" => doughty_rank = rank_num(arc, "critMultiplierBonus").unwrap_or(1.0),
            "baseDamage" => flat_base += rank_num(arc, "baseDamage").unwrap_or(0.0),
            "shieldDamage" => {
                if opts.arcane_active {
                    let a = rank_num(arc, "percentPer200Shields").unwrap_or(0.0)
                        * (opts.shields / 200.0).floor().max(0.0);
                    let b = rank_num(arc, "percentPer200Overshields").unwrap_or(0.0)
                        * (opts.overshields / 200.0).floor().max(0.0);
                    b_dmg += a + b;
                }
            }
            _ => {}
        }
    }

    // Base damage per pellet before multishot. Data rows sum their damage types to BaseDamage.
    let base_sum = entry.damage.sum().max(0.0);
    let b0 = (if base_sum > 0.0 {
        base_sum
    } else {
        entry.total_damage.max(1.0)
    }) + flat_base;
    let share = if base_sum > 0.0 {
        entry.damage.0.map(|v| v / base_sum)
    } else {
        let mut s = [0.0; 18];
        s[0] = 1.0;
        s
    };

    let mut a = [0.0_f64; 18];
    let mut bonus = [0.0_f64; 18];
    let mut native_primary: Vec<(String, f64)> = Vec::new();
    let use_native_combo = !primary_els.is_empty();
    for (idx, name) in crate::types::DAMAGE_TYPES.iter().enumerate() {
        let base = b0 * share[idx];
        if (0..3).contains(&idx) {
            a[idx] = base * (1.0 + b_dmg + b_phys[idx]).max(0.0);
        } else if is_primary_element(name) && use_native_combo {
            let native = base * (1.0 + b_dmg).max(0.0);
            if native > 0.0 {
                native_primary.push(((*name).to_owned(), native));
            }
        } else {
            a[idx] = base * (1.0 + b_dmg).max(0.0);
        }
    }
    // Native primary elements enter the combination after mod elements, in canonical order.
    native_primary
        .sort_by_key(|(el, _)| PRIMARY_ELEMENTS.iter().position(|x| x == el).unwrap_or(99));
    for (el, amt, bon) in combine_elements(&primary_els, &native_primary, b0) {
        if let Some(i) = type_index(&el) {
            a[i] += amt;
            bonus[i] += bon;
        }
    }
    for (el, amt) in &direct_els {
        if let Some(i) = type_index(el) {
            a[i] += b0 * *amt;
            bonus[i] += *amt;
        }
    }

    let sum_a = a.iter().sum::<f64>();
    let mut w = [0.0_f64; 18];
    if sum_a > 0.0 {
        for i in 0..18 {
            w[i] = a[i] / sum_a;
        }
    } else {
        w[0] = 1.0;
    }

    let p = if melee {
        1.0
    } else {
        entry.multishot * (1.0 + b_ms).max(0.0)
    };
    let cc_raw = entry.crit_chance * (1.0 + b_cc).max(0.0);
    let cc_wp_raw = entry.crit_chance * (1.0 + b_cc + b_wpcc).max(0.0);
    // Secondary Enervate: approximate the cycle average as flat crit chance added after mods.
    let (cc, cc_wp) = if crit_stacks {
        let approx_stacks = ((crit_reset as f64) * 0.75).min(10.0);
        let add = crit_bonus_per_hit * approx_stacks;
        (cc_raw + add, cc_wp_raw + add)
    } else {
        (cc_raw, cc_wp_raw)
    };
    let sc = entry.status_chance * (1.0 + b_sc).max(0.0);
    let fire_rate = entry.rate(slot) * (1.0 + b_fr).max(0.1);
    let mag = if melee {
        None
    } else {
        entry
            .magazine
            .map(|m| ((m * (1.0 + b_mag)).round() as i64).max(1) as u32)
    };
    let reload = if melee {
        None
    } else {
        entry.reload.map(|r| r / (1.0 + b_rl + evo_rl).max(0.05))
    };
    let sustained_rate = if let (Some(m), Some(rel), true) = (mag, reload, fire_rate > 0.0) {
        let mf = m as f64;
        mf / (mf / fire_rate + rel).max(1e-9)
    } else {
        fire_rate
    };
    let h = sustained_rate * p;

    let mut cm = entry.crit_multiplier * (1.0 + b_cd + 0.0).max(0.05);
    if doughty_rank > 0.0 {
        let punct = a[1] / sum_a.max(1e-9);
        let bonus_cd = (punct * (sc * 100.0) * 0.1 * doughty_rank * 10.0).round() / 10.0;
        cm += bonus_cd.clamp(0.0, 50.0);
    }
    if duplicate_chance > 0.0 {
        let tier1 = |c: f64| {
            if c <= 0.0 {
                0.0
            } else if c <= 1.0 {
                c
            } else if c < 2.0 {
                2.0 - c
            } else {
                0.0
            }
        };
        let p_t1 = (1.0 - opts.weak_rate) * tier1(cc) + opts.weak_rate * tier1(cc_wp);
        arc_output_mult *= 1.0 + duplicate_chance * p_t1;
    }

    let weak_rate = clamp(opts.weak_rate, 0.0, 1.0);
    let weak_mult = if opts.weak_mult > 0.0 {
        opts.weak_mult
    } else {
        3.0
    };
    let wp_mult = (weak_mult + 1.5 * b_wpd) * (1.0 + arc_headshot_bonus);
    let p_max = 5 + b_punc_stacks;
    let beam = beam_profile(&entry);
    let microwave = beam.is_some_and(|b| b.microwave);
    let ammo_cost = if entry.ammo_cost > 0.0 {
        entry.ammo_cost
    } else {
        1.0
    };

    ConfiguredBuild {
        weapon_name: weapon.name.clone(),
        slot,
        attack_name: entry.attack_name.clone(),
        entry,
        mods: mods.to_vec(),
        arcane: arcane.cloned(),
        opts: opts.clone(),
        a,
        sum_a,
        w,
        b0,
        mod_base: b0 * (1.0 + b_dmg).max(0.0),
        bonus,
        proc_bonus: bonus,
        cc,
        cc_wp,
        cm,
        sc,
        p,
        p_max,
        fire_rate,
        sustained_rate,
        h,
        mag,
        reload,
        ammo_cost,
        fm: 1.0 + fm,
        dot_mult: if beam.is_some() { p } else { 1.0 },
        sdmg,
        dur_mult: 1.0 + dur,
        gs,
        wp_mult,
        weak_rate,
        vig_p,
        beam,
        microwave,
        forced,
        conv,
        arc_flat,
        arc_output_mult,
        crit_stacks,
        crit_bonus_per_hit,
        crit_reset,
        no_mag_bonus,
        flat_base,
    }
}
