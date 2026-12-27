//! Faithful port of the webapp analytical engine (`warframe-autobuild/src/engines/sim.ts`).
//!
//! This module intentionally mirrors the TypeScript implementation formula by formula,
//! using `serde_json::Value` for the dynamic weapon/mod/opts records.

use serde_json::{Value, json};

/// Lets hot-path functions accept either owned mods (`&[Value]`) or borrowed mods (`&[&Value]`)
/// without cloning the JSON objects.
pub trait ModValue {
    fn val(&self) -> &Value;
}
impl ModValue for Value {
    #[inline]
    fn val(&self) -> &Value {
        self
    }
}
impl ModValue for &Value {
    #[inline]
    fn val(&self) -> &Value {
        *self
    }
}

pub const TYPES: [&str; 18] = [
    "Impact",
    "Puncture",
    "Slash",
    "Heat",
    "Cold",
    "Electricity",
    "Toxin",
    "Blast",
    "Radiation",
    "Gas",
    "Magnetic",
    "Viral",
    "Corrosive",
    "Void",
    "Tau",
    "Bind",
    "Marrow",
    "Rend",
];
pub const PHYS: [&str; 3] = ["Impact", "Puncture", "Slash"];
pub const PRIMARY: [&str; 4] = ["Heat", "Cold", "Electricity", "Toxin"];
pub const RANDOM_STATUS: [&str; 13] = [
    "Impact",
    "Puncture",
    "Slash",
    "Heat",
    "Cold",
    "Electricity",
    "Toxin",
    "Blast",
    "Corrosive",
    "Magnetic",
    "Viral",
    "Gas",
    "Radiation",
];
const DOT_KEYS: [&str; 5] = ["Slash", "Heat", "Toxin", "Electricity", "Gas"];
pub const BLAST_K: f64 = 0.3;
pub const BLAST_DELAY: f64 = 1.5;
pub const DOT_TICKS: f64 = 6.0;

pub fn ti(name: &str) -> usize {
    TYPES.iter().position(|t| *t == name).unwrap_or(0)
}

pub fn vnum(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()).unwrap_or(0.0),
        Value::String(s) => parse_float(s),
        _ => 0.0,
    }
}

fn parse_float(s: &str) -> f64 {
    let t = s.trim_start();
    let bytes = t.as_bytes();
    let mut i = 0;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let mut digits = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return 0.0;
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        let save = i;
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            i = save;
        }
    }
    t[..i]
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .unwrap_or(0.0)
}

pub fn get_num(v: &Value, key: &str) -> f64 {
    v.get(key).map(vnum).unwrap_or(0.0)
}

pub fn get_truthy_num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).map(vnum).filter(|x| *x != 0.0 && !x.is_nan())
}

pub fn get_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

pub fn opt_num_value(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        Value::String(s) => Some(parse_float(s)),
        _ => None,
    }
}

fn or_num(obj: &Value, key: &str, default: f64) -> f64 {
    let x = get_num(obj, key);
    if x != 0.0 && !x.is_nan() { x } else { default }
}

fn nullish_num(obj: &Value, key: &str, default: f64) -> f64 {
    match obj.get(key) {
        None | Some(Value::Null) => default,
        Some(v) => opt_num_value(v).unwrap_or(default),
    }
}

pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

pub fn clamp(x: f64, a: f64, b: f64) -> f64 {
    if x < a {
        a
    } else if x > b {
        b
    } else {
        x
    }
}

/* ---------- stack effect curves ---------- */
pub fn cold_bonus(n: f64) -> f64 {
    if n <= 0.0 {
        0.0
    } else if n >= 10.0 {
        1.0
    } else {
        0.1 + 0.05 * (n - 1.0)
    }
}
pub fn puncture_cc(n: f64, max: f64) -> f64 {
    0.05 * n.min(max)
}
pub fn viral_mult(n: f64) -> f64 {
    if n <= 0.0 {
        1.0
    } else {
        1.0 + (1.0 + 0.25 * (n.min(10.0) - 1.0)).min(3.25)
    }
}
pub fn corr_strip(n: f64) -> f64 {
    if n <= 0.0 {
        0.0
    } else {
        (0.26 + 0.06 * (n.min(10.0) - 1.0)).min(0.8)
    }
}
pub fn armor_factor(a: f64) -> f64 {
    1.0 - 0.9 * (a.max(0.0).min(2700.0) / 2700.0).sqrt()
}

pub fn exp_min<F: Fn(f64) -> f64>(mu: f64, cap: f64, f: F) -> f64 {
    if !(mu > 1e-12) {
        return f(0.0);
    }
    let mut pm = (-mu).exp();
    let mut cum = 0.0;
    let mut s = 0.0;
    let cap_i = cap as i64;
    let mut k = 0i64;
    while k < cap_i.max(0) {
        let kf = k as f64;
        s += pm * f(kf);
        cum += pm;
        pm *= mu / (kf + 1.0);
        k += 1;
    }
    s + (1.0 - cum) * f(cap)
}

pub fn poisson_at_least(mu: f64, n: f64) -> f64 {
    if !(mu > 0.0) {
        return if n <= 0.0 { 1.0 } else { 0.0 };
    }
    if n <= 0.0 {
        return 1.0;
    }
    let mut pm = (-mu).exp();
    let mut cum = 0.0;
    let n_i = n as i64;
    for k in 0..n_i.max(0) {
        cum += pm;
        pm *= mu / ((k + 1) as f64);
    }
    (1.0 - cum).max(0.0)
}

pub fn armor_expect(a: f64, mu_corr: f64, p_heat: f64) -> f64 {
    if a <= 0.0 {
        return 1.0;
    }
    exp_min(mu_corr, 10.0, |n| {
        let armor = a * (1.0 - corr_strip(n));
        (1.0 - p_heat) * armor_factor(armor) + p_heat * armor_factor(armor * 0.5)
    })
}

pub fn encumber_per_shot(status_chance: f64, pellets: f64, chance: f64) -> f64 {
    if !(status_chance > 0.0) || !(pellets > 0.0) || !(chance > 0.0) {
        return 0.0;
    }
    let c = clamp(chance, 0.0, 1.0);
    let m = status_chance.floor();
    let f = status_chance - m;
    let no_pellet = (1.0 - c).powf(m) * (1.0 - c * f);
    let n = pellets.floor();
    let q = pellets - n;
    let no_shot = no_pellet.powf(n) * (1.0 - q * (1.0 - no_pellet));
    1.0 - no_shot
}

pub fn batch_stack_expectation<F: Fn(f64) -> f64>(
    mu1: f64,
    mu2: f64,
    batch: f64,
    cap: f64,
    f: F,
) -> f64 {
    let mu1a = mu1.max(0.0);
    let mu2a = mu2.max(0.0);
    if !(mu1a > 1e-12) && !(mu2a > 1e-12) {
        return f(0.0);
    }
    let pmf1 = |k: i64| -> f64 {
        let mut p = (-mu1a).exp();
        for i in 1..=k {
            p *= mu1a / (i as f64);
        }
        p
    };
    let pmf2 = |k: i64| -> f64 {
        let mut p = (-mu2a).exp();
        for i in 1..=k {
            p *= mu2a / (i as f64);
        }
        p
    };
    let mut sum = 0.0;
    let mut less = 0.0;
    let cap_i = cap as i64;
    for n in 0..cap_i.max(0) {
        let mut prob = 0.0;
        let p2 = if batch > 0.0 { pmf2(0) } else { 0.0 };
        let mut pk2 = p2;
        let max_k = if batch > 0.0 {
            ((n as f64) / batch).floor() as i64
        } else {
            0
        };
        for k in 0..=max_k {
            prob += pk2 * pmf1(n - (batch as i64) * k);
            if k < max_k {
                pk2 *= mu2a / ((k + 1) as f64);
            }
        }
        if !(batch > 0.0) {
            prob = pmf1(n) * (-mu2a).exp();
        }
        sum += prob * f(n as f64);
        less += prob;
    }
    sum + (1.0 - less).max(0.0) * f(cap)
}

pub fn shared_stacks(rate: f64, dur: f64, cap: f64) -> f64 {
    if !(rate > 0.0) || !(dur > 0.0) || !(cap > 0.0) {
        return 0.0;
    }
    let p = 1.0 - (-rate * dur).exp();
    let q = 1.0 - p;
    let mut sum = 0.0;
    let mut pj = 1.0;
    let cap_i = cap as i64;
    for j in 1..=cap_i.max(0) {
        pj *= p;
        sum += (j as f64) * pj;
    }
    q * sum + cap * p.powf(cap + 1.0)
}

/* ---------- critical stacking arcane (Secondary Enervate) ---------- */
fn p_big(c: f64) -> f64 {
    if c < 1.0 {
        0.0
    } else if c < 2.0 {
        c - 1.0
    } else {
        1.0
    }
}

fn enervate_exact(x: f64, n: usize, bonus: f64) -> (f64, f64) {
    let mut v = vec![0.0_f64; n.max(1)];
    v[0] = 1.0;
    let mut l = 0.0;
    let mut csum = 0.0;
    let mut psum = 0.0;
    for st in 0..400 {
        let c = x + bonus * (st as f64);
        let q = p_big(c);
        let mut nxt = vec![0.0_f64; v.len()];
        let mut mass = 0.0;
        for b in 0..v.len() {
            let vv = v[b];
            if vv == 0.0 {
                continue;
            }
            mass += vv;
            l += vv;
            csum += vv * c;
            psum += vv * c.min(1.0);
            if b + 1 < v.len() {
                nxt[b + 1] += vv * q;
            }
            nxt[b] += vv * (1.0 - q);
        }
        v = nxt;
        if mass < 1e-13 && st > 5 {
            break;
        }
    }
    (csum / l, psum / l)
}

pub fn crit_stack_stats(x: f64, n: usize, bonus: f64) -> (f64, f64) {
    let mut x = x;
    if !(x > 0.0) {
        x = 0.0;
    }
    if x >= 2.0 {
        return (x + bonus * ((n as f64) - 1.0) / 2.0, 1.0);
    }
    const STEP: f64 = 0.005;
    let p = x / STEP;
    let i = p.floor();
    let f = p - i;
    let a = enervate_exact(i * STEP, n, bonus);
    let b2 = enervate_exact((i + 1.0).min(400.0) * STEP, n, bonus);
    (a.0 + (b2.0 - a.0) * f, a.1 + (b2.1 - a.1) * f)
}

pub fn crit_stack_avg(x: f64, n: usize, bonus: f64) -> f64 {
    crit_stack_stats(x, n, bonus).0
}

pub fn hit_crit_prob(x: f64, arc_crit: Option<&CritStacks>) -> f64 {
    match arc_crit {
        Some(a) => crit_stack_stats(x, a.reset, a.bonus).1,
        None => clamp(x, 0.0, 1.0),
    }
}

pub fn cc_eff_opt(arc_crit: Option<&CritStacks>, x: f64) -> f64 {
    match arc_crit {
        Some(a) => crit_stack_avg(x, a.reset, a.bonus),
        None => x,
    }
}

/* ---------- status duration / ticks ---------- */
pub fn base_duration(k: &str) -> f64 {
    match k {
        "Blast" => 1.5,
        "Radiation" => 12.0,
        "Corrosive" => 8.0,
        "Tau" => 8.0,
        _ => 6.0,
    }
}
pub fn duration_scales(k: &str) -> bool {
    matches!(
        k,
        "Puncture"
            | "Cold"
            | "Magnetic"
            | "Corrosive"
            | "Viral"
            | "Heat"
            | "Slash"
            | "Toxin"
            | "Gas"
            | "Electricity"
            | "Radiation"
            | "Blast"
    )
}
pub fn dur_of(cfg: &Config, k: &str) -> f64 {
    base_duration(k)
        * if duration_scales(k) {
            if cfg.dur_mult != 0.0 {
                cfg.dur_mult
            } else {
                1.0
            }
        } else {
            1.0
        }
}
pub fn ticks_of(cfg: &Config, k: &str) -> f64 {
    let m = if duration_scales(k) {
        if cfg.dur_mult != 0.0 {
            cfg.dur_mult
        } else {
            1.0
        }
    } else {
        1.0
    };
    (DOT_TICKS * m + 1e-9).floor().max(0.0)
}

#[derive(Debug, Clone, Copy)]
pub struct DotInfo {
    pub k: f64,
    pub delay: f64,
    pub cap: f64,
    pub armor: bool,
}
pub fn dot_info(k: &str) -> Option<DotInfo> {
    match k {
        "Slash" => Some(DotInfo {
            k: 0.35,
            delay: 1.0,
            cap: f64::INFINITY,
            armor: false,
        }),
        "Heat" => Some(DotInfo {
            k: 0.5,
            delay: 1.0,
            cap: f64::INFINITY,
            armor: true,
        }),
        "Toxin" => Some(DotInfo {
            k: 0.5,
            delay: 1.0,
            cap: f64::INFINITY,
            armor: true,
        }),
        "Electricity" => Some(DotInfo {
            k: 0.5,
            delay: 0.0,
            cap: f64::INFINITY,
            armor: true,
        }),
        "Gas" => Some(DotInfo {
            k: 0.5,
            delay: 0.0,
            cap: 10.0,
            armor: true,
        }),
        _ => None,
    }
}

/* ---------- beam profiles ---------- */
#[derive(Debug, Clone, Copy)]
pub struct BeamProfile {
    pub ramp_start: f64,
    pub ramp_time: f64,
    pub decay_delay: f64,
    pub decay_time: f64,
    pub ammo_per_tick: f64,
    pub microwave: bool,
}

fn ramp_start(name: &str) -> Option<f64> {
    Some(match name {
        "Ignis" | "Ignis Wraith" => 0.35,
        "Amprex" | "Quanta" | "Quanta Vandal" | "Tenet Quanta" => 0.30,
        "Phantasma" | "Phantasma Prime" => 0.15,
        "Flux Rifle" => 0.25,
        "Phage" => 0.70,
        "Coda Synapse" | "Synapse" | "Tenet Glaxion" | "Glaxion" => 0.20,
        "Glaxion Vandal" => 0.30,
        "Atomos" => 0.35,
        "Catabolyst" | "Coda Catabolyst" | "Ocucor" => 0.20,
        "Nukor" | "Kuva Nukor" => 0.30,
        "Cycron" | "Tenet Cycron" => 0.30,
        "Gammacor" => 0.25,
        "Synoid Gammacor" => 0.30,
        "Embolist" => 0.45,
        "Spectra" | "Spectra Vandal" => 0.25,
        "Basmu" => 0.20,
        _ => return None,
    })
}

pub fn beam_profile(entry: &Value) -> Option<BeamProfile> {
    if get_str(entry, "Trigger") != Some("Held") || get_str(entry, "ShotType") != Some("Hit-Scan") {
        return None;
    }
    let name = get_str(entry, "Name").unwrap_or("");
    let atk = get_str(entry, "AttackName").unwrap_or("");
    let table_cost = match entry.get("AmmoCost") {
        Some(v) => vnum(v),
        None => 0.0,
    };
    let ammo_per_tick = match name {
        "Kuva Nukor" => 0.5,
        "Basmu" => 1.0,
        _ if table_cost > 0.0 => table_cost,
        _ => 0.5,
    };
    let ramp_override = match (name, atk) {
        ("Convectrix", "Normal Attack") => Some(0.60),
        ("Convectrix", "Alt-Fire") => Some(0.80),
        _ => None,
    };
    let rs = ramp_override.or_else(|| ramp_start(name)).unwrap_or(0.20);
    Some(BeamProfile {
        ramp_start: rs,
        ramp_time: if name == "Basmu" { 0.5 } else { 0.6 },
        decay_delay: 0.8,
        decay_time: 2.0,
        ammo_per_tick,
        microwave: name == "Nukor" || name == "Kuva Nukor",
    })
}

pub fn beam_ramp_at(beam: &BeamProfile, elapsed: f64) -> f64 {
    (beam.ramp_start + (1.0 - beam.ramp_start) * elapsed.max(0.0) / beam.ramp_time).min(1.0)
}

/* ---------- preparation ---------- */
#[derive(Debug, Clone)]
pub struct PreparedBase {
    pub b0: f64,
    pub share: [f64; 18],
    pub ms0: f64,
    pub cc0: f64,
    pub cm0: f64,
    pub sc0: f64,
    pub rate0: f64,
    pub mag0: Option<f64>,
    pub reload0: Option<f64>,
    pub melee: bool,
    pub primary: bool,
    pub is_bow: bool,
    pub battery: bool,
    pub beam: Option<BeamProfile>,
    pub ammo_base: f64,
    pub no_mag_bonus: bool,
    /// Galvanic Reload (Incarnon EVO3, Normal form only): chance per shot to restore one round
    /// into the magazine when the target is affected by Electricity.
    pub galvanic_reload: f64,
}

pub fn prepare(entry: &Value, m: &Value, slot: &str) -> PreparedBase {
    let mut t = [0.0_f64; 18];
    let mut sum = 0.0;
    for (i, k) in TYPES.iter().enumerate() {
        let v = entry.get(*k).map(vnum).unwrap_or(0.0);
        if v > 0.0 {
            t[i] = v;
            sum += v;
        }
    }
    if sum == 0.0 {
        t = [0.0_f64; 18];
        t[ti("Impact")] = 1.0;
        sum = 1.0;
    }
    let mut share = [0.0_f64; 18];
    for i in 0..18 {
        if t[i] != 0.0 {
            share[i] = t[i] / sum;
        }
    }
    let ms0 = {
        let v = get_num(m, "ms");
        if v != 0.0 { v } else { 1.0 }
    };
    let name = get_str(entry, "Name").unwrap_or("");
    let cls = get_str(entry, "Class").unwrap_or("");
    let beam = beam_profile(entry);
    let attack_name = get_str(entry, "AttackName").unwrap_or("");
    let b0 = get_num(m, "baseShot") / ms0;
    PreparedBase {
        b0,
        share,
        ms0,
        cc0: get_num(m, "cc"),
        cm0: get_num(m, "cm"),
        sc0: get_num(m, "sc"),
        rate0: get_num(m, "rate"),
        mag0: m.get("mag").and_then(opt_num_value),
        reload0: m.get("reload").and_then(opt_num_value),
        melee: slot == "Melee",
        primary: slot == "Primary",
        is_bow: cls == "Bow",
        battery: get_str(entry, "AmmoType") == Some("None"),
        beam,
        ammo_base: beam.map(|b| b.ammo_per_tick).unwrap_or(1.0),
        no_mag_bonus: cls == "Bow"
            || name == "Epitaph"
            || name == "Epitaph Prime"
            || attack_name.to_lowercase().contains("incarnon"),
        galvanic_reload: get_num(entry, "galvanicReload"),
    }
}

/* ---------- element combination ---------- */
#[derive(Debug, Clone)]
pub struct ElementAmount {
    pub el: String,
    pub amt: f64,
    pub bonus: f64,
}

#[derive(Debug, Clone)]
pub struct ElementResult {
    pub type_: String,
    pub parts: Vec<String>,
    pub amt: f64,
    pub bonus: f64,
    pub direct: bool,
}

fn combo_static(a: &str, b: &str) -> Option<&'static str> {
    let (x, y) = if a <= b { (a, b) } else { (b, a) };
    Some(match (x, y) {
        ("Cold", "Heat") => "Blast",
        ("Electricity", "Heat") => "Radiation",
        ("Heat", "Toxin") => "Gas",
        ("Cold", "Electricity") => "Magnetic",
        ("Cold", "Toxin") => "Viral",
        ("Electricity", "Toxin") => "Corrosive",
        _ => return None,
    })
}

fn combo_name(a: &str, b: &str) -> String {
    combo_static(a, b).unwrap_or(a).to_string()
}

pub fn element_outcome(
    mod_els: &[ElementAmount],
    native_els: &[ElementAmount],
) -> Vec<ElementResult> {
    let mut order: Vec<String> = Vec::new();
    let mut amt = [0.0_f64; 18];
    let mut bon = [0.0_f64; 18];
    for x in mod_els.iter().chain(native_els.iter()) {
        let idx = ti(&x.el);
        if !order.contains(&x.el) {
            order.push(x.el.clone());
        }
        amt[idx] += x.amt;
        bon[idx] += x.bonus;
    }
    let mut res = Vec::new();
    let mut i = 0;
    while i < order.len() {
        let a = order[i].clone();
        if i + 1 < order.len() {
            let c = order[i + 1].clone();
            let ty = combo_name(&a, &c);
            let ia = ti(&a);
            let ic = ti(&c);
            res.push(ElementResult {
                type_: ty,
                parts: vec![a, c],
                amt: amt[ia] + amt[ic],
                bonus: bon[ia] + bon[ic],
                direct: false,
            });
        } else {
            let ia = ti(&a);
            res.push(ElementResult {
                type_: a.clone(),
                parts: vec![a],
                amt: amt[ia],
                bonus: bon[ia],
                direct: false,
            });
        }
        i += 2;
    }
    res
}

pub fn pick_tau_phys<M: ModValue>(mods: &[M], base: &PreparedBase) -> Option<&'static str> {
    for m in mods {
        let m = m.val();
        for k in PHYS {
            let key = k.to_lowercase();
            let v = match m.get(&key) {
                Some(Value::Number(n)) => n.as_f64(),
                _ => None,
            };
            if let Some(v) = v {
                if v != 0.0 && base.share[ti(k)] > 0.0 {
                    return Some(k);
                }
            }
        }
    }
    None
}

/* ---------- config types ---------- */
#[derive(Debug, Clone)]
pub struct CritStacks {
    pub name: Option<String>,
    pub bonus: f64,
    pub reset: usize,
}

#[derive(Debug, Clone)]
pub struct KillStacksArc {
    pub name: Option<String>,
    pub per: f64,
    pub max: f64,
    pub dur: f64,
    pub weak_only: bool,
}

#[derive(Debug, Clone)]
pub struct FlareArc {
    pub name: Option<String>,
    pub per: f64,
    pub max: f64,
    pub dur: f64,
    pub trigger_rate: f64,
    pub stacks: f64,
}

#[derive(Debug, Clone)]
pub struct ChipflipArc {
    pub name: Option<String>,
    pub pellets: f64,
    pub crit_chance: f64,
    pub crit_damage: f64,
    pub dur: f64,
    pub p_head: f64,
    pub p_tail: f64,
    pub up_head: f64,
    pub up_tail: f64,
    pub shots: f64,
    pub base_cc: f64,
    pub base_cc_wp: f64,
    pub base_cm: f64,
    pub cc_per: f64,
    pub cm_per: f64,
}

#[derive(Debug, Clone)]
pub struct CryoArc {
    pub stacks: f64,
    pub radius: f64,
    pub extra_cold: f64,
    pub base_cold: f64,
    pub puncture_rate: f64,
}

#[derive(Debug, Clone)]
pub struct EncumberArc {
    pub chance: f64,
    pub per_shot: f64,
}

#[derive(Debug, Clone)]
pub struct ShiverArc {
    pub per: f64,
    pub mult: bool,
}

#[derive(Debug, Clone)]
pub struct FortifierArc {
    pub mult: f64,
}

#[derive(Debug, Clone)]
pub struct VoltageArc {
    pub name: Option<String>,
    pub per_rl: f64,
    pub per_ms: f64,
    pub dur: f64,
    pub cap: f64,
    pub stacks: f64,
}

#[derive(Debug, Clone)]
pub struct ProcSetArc {
    pub name: Option<String>,
    pub trigger: String,
    pub per_cd: f64,
    pub per_ms: f64,
    pub dur: f64,
    pub cap: f64,
    pub stacks: f64,
}

#[derive(Debug, Clone)]
pub struct CruxArc {
    pub name: Option<String>,
    pub per_sc: f64,
    pub per_ammo: f64,
    pub dur: f64,
    pub cap: f64,
    pub stacks: f64,
    pub ammo_eff: f64,
}

#[derive(Debug, Clone)]
pub struct NextShotArc {
    pub bonus: f64,
    pub p_weak_shot: f64,
    pub factor: f64,
}

#[derive(Debug, Clone)]
pub struct PlatedArc {
    pub name: Option<String>,
    pub mag_size: f64,
    pub full: f64,
    pub overlap: f64,
    pub avg: f64,
    pub dur: f64,
}

#[derive(Debug, Clone)]
pub struct RandomArc {
    pub chance: f64,
    pub statuses: f64,
}

#[derive(Debug, Clone)]
pub struct ConvConfig {
    pub from: String,
    pub to: String,
    pub chance: f64,
    pub slow_chance: Option<f64>,
    pub slow_below: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct ForceProcCfg {
    pub proc_type: String,
    pub chance: f64,
    pub on_crit: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct GalvRule {
    pub dur: f64,
    pub max: f64,
    pub per: f64,
}

/// Snapshot of the webapp `dynamic` object (`configure()` -> `cfg.dyn`) consumed by
/// `combat.ts` / the event engine. Purely additive: derived with the same expressions.
#[derive(Debug, Clone, Default)]
pub struct DynConfig {
    pub p_base: f64,
    pub allow_ms: bool,
    pub ms0: f64,
    pub ms_base: f64,
    pub galv_ms: Option<GalvRule>,
    pub galv_cc: Option<GalvRule>,
    pub galv_cd: Option<GalvRule>,
    pub galv_sc: Option<GalvRule>,
    pub galv_gs: Option<GalvRule>,
    pub cc_static: f64,
    pub cc_wp_static: f64,
    pub cm_static: f64,
    pub sc_static_pct: f64,
    pub gs_static: f64,
    pub sc0: f64,
    pub cc0: f64,
    pub cm0: f64,
    pub cc_per_galv: f64,
    pub cm_per_galv: f64,
    pub sc_per_galv: f64,
    pub gs_per_galv: f64,
    pub ms_per_galv: f64,
    pub reload_denom_base: f64,
    pub reload_base: f64,
    pub ammo_base: f64,
    pub mag_capacity: Option<f64>,
    pub ammo_eff_static: f64,
    pub dmg_b: f64,
    pub no_mag_bonus: bool,
    pub melee: bool,
    pub battery: bool,
    pub arc_proc_set: Option<ProcSetArc>,
    pub arc_voltage: Option<VoltageArc>,
    pub arc_crux: Option<CruxArc>,
    pub arc_flare: Option<FlareArc>,
    pub arc_chip: Option<ChipflipArc>,
    pub arc_plated: Option<PlatedArc>,
    pub arc_next_shot: Option<NextShotArc>,
    pub arc_duplicate_chance: f64,
    pub doughty_rank: f64,
    pub puncture_share: f64,
    pub flare_expected: f64,
}

fn galv_rule_for<M: ModValue>(mods: &[M], rules: &[(&str, f64, f64, f64)]) -> Option<GalvRule> {
    for m in mods {
        let name = get_str(m.val(), "name").unwrap_or("");
        for (n, max, per, dur) in rules {
            if name == *n {
                return Some(GalvRule {
                    dur: *dur,
                    max: *max,
                    per: *per,
                });
            }
        }
    }
    None
}

fn galv_rule_sum<M: ModValue>(mods: &[M], rules: &[(&str, f64, f64, f64)]) -> f64 {
    let mut full = 0.0;
    for m in mods {
        let name = get_str(m.val(), "name").unwrap_or("");
        for (n, max, per, _dur) in rules {
            if name == *n {
                full += max * per;
            }
        }
    }
    full
}

#[derive(Debug, Clone)]
pub struct Config {
    pub a: [f64; 18],
    pub sum_a: f64,
    pub w: [f64; 18],
    pub b0: f64,
    pub mod_base: f64,
    pub bonus: [f64; 18],
    pub proc_bonus: [f64; 18],
    pub raw_el_bonus: [f64; 18],
    pub gs: f64,
    pub sdmg: f64,
    pub fm: f64,
    pub dur_mult: f64,
    pub arc: Option<KillStacksArc>,
    pub arc_flare: Option<FlareArc>,
    pub dmg_b: f64,
    pub forced: Vec<ForceProcCfg>,
    pub p_crit: f64,
    pub weak_rate: f64,
    pub wp_mult: f64,
    pub cc_wp: f64,
    pub conv: Option<ConvConfig>,
    pub conv_chance: f64,
    pub cc: f64,
    pub cm: f64,
    pub sc: f64,
    pub p: f64,
    pub p_pellets: f64,
    pub rate: f64,
    pub r: f64,
    pub mag: Option<f64>,
    pub reload: Option<f64>,
    pub h: f64,
    pub lam: f64,
    pub lam_t: [f64; 18],
    pub lam_nat: [f64; 18],
    pub lam_extra: [f64; 18],
    pub p_max: f64,
    pub tau_active: bool,
    pub arc_random: Option<RandomArc>,
    pub arc_chip: Option<ChipflipArc>,
    pub arc_flat: f64,
    pub arc_flare_pct: f64,
    pub arc_cryo: Option<CryoArc>,
    pub arc_encumber: Option<EncumberArc>,
    pub arc_shiver: Option<ShiverArc>,
    pub arc_fortifier: Option<FortifierArc>,
    pub arc_surge_mult: f64,
    pub arc_headshot_bonus: f64,
    pub arc_voltage: Option<VoltageArc>,
    pub arc_proc_set: Option<ProcSetArc>,
    pub arc_crux: Option<CruxArc>,
    pub arc_next_shot: Option<NextShotArc>,
    pub arc_plated: Option<PlatedArc>,
    pub arc_armor_bonus: f64,
    pub arc_doughty: f64,
    pub arc_duplicated: f64,
    pub arc_output_mult: f64,
    pub arc_frozen_mult: Option<f64>,
    pub forced_crit: Vec<(String, Vec<f64>)>,
    pub conv_per_hit: Vec<(String, f64)>,
    pub base_extra: [f64; 18],
    pub proc_src_rate: f64,
    pub has_extra_procs: bool,
    pub vig_p: f64,
    pub beam: Option<BeamProfile>,
    pub microwave: bool,
    pub dot_mult: f64,
    pub ammo_base: f64,
    pub base_crit_eff: f64,
    pub arc_crit: Option<CritStacks>,
    pub cc_avg: f64,
    pub ms: f64,
    pub arc_ammo_eff: f64,
    /// Galvanic Reload chance per shot (0 = not equipped / Incarnon form).
    pub galvanic_reload: f64,
    pub mods: Vec<Value>,
    pub elem_result: Vec<ElementResult>,
    pub melee: bool,
    pub dyn_cfg: DynConfig,
}

#[derive(Default)]
struct BStats {
    dmg: f64,
    sc: f64,
    cc: f64,
    cd: f64,
    ms: f64,
    fr: f64,
    mag: f64,
    rl: f64,
    impact: f64,
    puncture: f64,
    slash: f64,
    gs: f64,
    sdmg: f64,
    wpd: f64,
    wpcc: f64,
    dur: f64,
    fm: f64,
    punc_max: f64,
}
impl BStats {
    fn phys(&self, k: &str) -> f64 {
        match k {
            "Impact" => self.impact,
            "Puncture" => self.puncture,
            "Slash" => self.slash,
            _ => 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Cycle {
    mag: Option<f64>,
    reload: Option<f64>,
    r: f64,
}

fn compute_cycle(
    base: &PreparedBase,
    b: &BStats,
    reload_ok: bool,
    rate: f64,
    ammo_base: f64,
    ammo_eff: f64,
    extra_rl: f64,
) -> Cycle {
    let mut m = None;
    let mut rel = None;
    let mut eff = rate;
    if !base.melee && reload_ok && base.mag0.map_or(false, |v| v != 0.0) && rate > 0.0 {
        let mag0 = base.mag0.unwrap_or(0.0);
        let ammo_cost = ammo_base * (1.0 - ammo_eff).max(0.25);
        let effective_mag = mag0 * (1.0 + b.mag) / ammo_cost;
        let mv = js_round(effective_mag).max(1.0);
        let rel_val = base.reload0.unwrap_or(0.0) / (1.0 + b.rl + extra_rl).max(0.05);
        eff = mv / (mv / rate + rel_val);
        m = Some(mv);
        rel = Some(rel_val);
    }
    Cycle {
        mag: m,
        reload: rel,
        r: eff,
    }
}

fn forced_crit_get<'a>(cfg: &'a Config, ty: &str) -> Option<&'a Vec<f64>> {
    cfg.forced_crit
        .iter()
        .find(|(t, _)| t == ty)
        .map(|(_, v)| v)
}
fn conv_per_hit_get(cfg: &Config, ty: &str) -> f64 {
    cfg.conv_per_hit
        .iter()
        .find(|(t, _)| t == ty)
        .map(|(_, v)| *v)
        .unwrap_or(0.0)
}

pub fn p_crit_at(cfg: &Config, e_pun: f64) -> f64 {
    let wr = cfg.weak_rate;
    let pc_body = hit_crit_prob(cfg.cc + e_pun, cfg.arc_crit.as_ref());
    let pc_wp = hit_crit_prob(cfg.cc_wp + e_pun, cfg.arc_crit.as_ref());
    (1.0 - wr) * pc_body + wr * pc_wp
}

fn forced_event_at(cfg: &Config, ty: &str, pc: f64) -> f64 {
    let mut keep = 1.0;
    if let Some(list) = forced_crit_get(cfg, ty) {
        for ch in list {
            keep *= 1.0 - clamp(pc * ch, 0.0, 1.0);
        }
    }
    1.0 - keep
}

pub fn tau_mult_at(cfg: &Config, t: f64) -> f64 {
    let c = if cfg.tau_active {
        cfg.lam_nat[ti("Tau")]
    } else {
        0.0
    };
    if !(c > 0.0) {
        return 1.0;
    }
    let dur = 8.0;
    let cap = 10.0;
    let grow = |x: f64| -> f64 {
        let e = (0.1 * c * x).min(8.0).exp() - 1.0;
        (e / 0.1).min(cap)
    };
    let n;
    if t <= dur {
        n = grow(t);
    } else {
        let n8 = grow(dur);
        let denom = 1.0 - 0.8 * c;
        let nss = if denom > 1e-9 {
            (8.0 * c / denom).min(cap)
        } else {
            cap
        };
        n = nss - (nss - n8) * (-(t - dur) / dur).exp();
    }
    1.0 + 0.1 * n.max(0.0).min(cap)
}

/* ---------- configuration ---------- */

/// Standard configure: stores the mods in `Config.mods` (needed by `buff_report`/display paths).
pub fn configure(base: &PreparedBase, mods: &[Value], opts: &Value) -> Config {
    configure_impl(base, mods, opts, true)
}

/// Configure from borrowed mods, storing the mod list in `Config` (used by `evaluate_build` and
/// other paths whose `Config` is kept for the final result).
pub(crate) fn configure_refs(base: &PreparedBase, mods: &[&Value], opts: &Value) -> Config {
    configure_impl(base, mods, opts, true)
}

/// Configure for scoring only: identical `Config` values, but skips cloning the mod list into
/// `Config.mods` (the exhaustive/optimizer scoring paths discard the `Config` after `engage` or
/// `shot_damage_*`).
pub(crate) fn configure_score(base: &PreparedBase, mods: &[&Value], opts: &Value) -> Config {
    configure_impl(base, mods, opts, false)
}

fn configure_impl<M: ModValue>(
    base: &PreparedBase,
    mods: &[M],
    opts: &Value,
    keep_mods: bool,
) -> Config {
    let mut b = BStats::default();
    let mut els: Vec<(String, f64)> = Vec::new();
    let mut direct: Vec<(String, f64)> = Vec::new();
    let mut tau_mods: Vec<(String, f64)> = Vec::new();
    let mut locks_fr = false;
    let mut locks_ms = false;
    let mut conv: Option<ConvConfig> = None;
    let mut forced: Vec<ForceProcCfg> = Vec::new();
    let mut vig_n = 0i64;
    let mut tau_sum = 0.0;
    let kin_n = mods
        .iter()
        .filter(|m| get_str(m.val(), "set") == Some("Kinbound"))
        .count();
    let sac_n = mods
        .iter()
        .filter(|m| get_str(m.val(), "set") == Some("Sacrificial"))
        .count();
    let glad_n = mods
        .iter()
        .filter(|m| get_str(m.val(), "set") == Some("Gladiator"))
        .count();
    let opts_faction = get_str(opts, "faction");

    for m in mods {
        let m = m.val();
        let set = get_str(m, "set");
        let kin2 = set == Some("Kinbound") && kin_n >= 2;
        let sac2 = set == Some("Sacrificial") && sac_n >= 2;
        let scale = if kin2 || sac2 { 1.25 } else { 1.0 };
        b.dmg += get_truthy_num(m, "dmg").map(|x| x * scale).unwrap_or(0.0);
        b.sc += get_num(m, "sc");
        b.cc += get_truthy_num(m, "cc").map(|x| x * scale).unwrap_or(0.0);
        b.cd += get_num(m, "cd");
        b.ms += get_num(m, "ms");
        b.fr += if base.is_bow && get_truthy_num(m, "frBow").is_some() {
            get_num(m, "frBow")
        } else {
            get_truthy_num(m, "fr").map(|x| x * scale).unwrap_or(0.0)
        };
        if set == Some("Vigilante") {
            vig_n += 1;
        }
        b.mag += get_num(m, "mag");
        b.rl += get_num(m, "rl");
        b.impact += get_num(m, "impact");
        b.puncture += get_num(m, "puncture");
        b.slash += get_num(m, "slash");
        b.punc_max += get_num(m, "punctureStacks");
        b.gs += get_num(m, "dmgPerStatus");
        b.sdmg += {
            let a = get_truthy_num(m, "sdmg");
            if let Some(v) = a {
                v
            } else {
                get_truthy_num(m, "statusDamage").unwrap_or(0.0)
            }
        };
        b.wpd += get_num(m, "wpd");
        b.wpcc += get_num(m, "wpcc");
        b.dur += get_num(m, "dur");
        let m_faction = get_str(m, "faction");
        let fd = if m_faction == Some("Sentient") && kin2 {
            0.70
        } else if m_faction == Some("Sentient") && sac2 {
            0.4125
        } else {
            get_num(m, "fdmg")
        };
        if fd != 0.0 && !fd.is_nan() {
            if let (Some(mf), Some(of)) = (m_faction, opts_faction) {
                if mf == of {
                    b.fm += fd;
                }
            }
        }
        if let Some(arr) = m.get("locks").and_then(Value::as_array) {
            for l in arr {
                if let Some(s) = l.as_str() {
                    if s == "fr" {
                        locks_fr = true;
                    }
                    if s == "ms" {
                        locks_ms = true;
                    }
                }
            }
        }
        if let Some(pc) = m.get("procConvert").filter(|v| v.is_object()) {
            conv = Some(ConvConfig {
                from: get_str(pc, "from").unwrap_or("").to_string(),
                to: get_str(pc, "to").unwrap_or("").to_string(),
                chance: get_num(pc, "chance"),
                slow_chance: pc.get("slowChance").and_then(opt_num_value),
                slow_below: pc.get("slowBelow").and_then(opt_num_value),
            });
        }
        if let Some(fp) = m.get("forceProc").filter(|v| v.is_object()) {
            forced.push(ForceProcCfg {
                proc_type: get_str(fp, "type").unwrap_or("").to_string(),
                chance: get_num(fp, "chance"),
                on_crit: get_str(fp, "on").unwrap_or("crit") == "crit",
            });
        }
        let elem_val = get_truthy_num(m, "elem");
        if let Some(ev) = elem_val {
            let el = get_str(m, "element").unwrap_or("Heat").to_string();
            if el == "Tau" {
                tau_mods.push((el, ev));
                tau_sum += ev;
            } else if PRIMARY.contains(&el.as_str()) {
                els.push((el, ev));
            } else {
                direct.push((el, ev));
            }
        }
    }
    let cond_on = !matches!(opts.get("cond"), Some(Value::Bool(false)));
    if cond_on && glad_n > 0 {
        b.cc += 0.10 * 11.0 * (glad_n.min(6) as f64);
    }
    if base.no_mag_bonus {
        b.mag = 0.0;
    }
    let evo_rl = get_num(opts, "evoRl");
    b.rl += evo_rl;
    if let Some(passive) = opts.get("passive").filter(|v| v.is_object()) {
        if let Some(cd) = get_truthy_num(passive, "cd") {
            b.cd += cd;
        }
    }
    if locks_fr {
        b.fr = 0.0;
    }
    if locks_ms {
        b.ms = 0.0;
    }
    let vig_p = if base.primary {
        0.05 * (vig_n.min(6) as f64)
    } else {
        0.0
    };

    // Weapon arcane effects.
    let arc_v = opts.get("arcane").filter(|v| v.is_object());
    let ak = arc_v.and_then(|a| get_str(a, "kind")).unwrap_or("");
    let arc_name = arc_v
        .and_then(|a| get_str(a, "name"))
        .map(|s| s.to_string());
    let mut arc_crit: Option<CritStacks> = None;
    let mut arc_flat = 0.0;
    let mut arc_flare: Option<FlareArc> = None;
    let mut arc_flare_pct = 0.0;
    let mut arc_ammo_eff = 0.0;
    let mut arc_chip: Option<ChipflipArc> = None;
    let mut arc_random: Option<RandomArc> = None;
    let mut arc_add_crit = 0.0;
    let mut arc_add_cd = 0.0;
    let mut arc_weak_crit = 0.0;
    let mut arc_encumber: Option<EncumberArc> = None;
    let mut arc_cryo: Option<CryoArc> = None;
    let mut arc_shiver: Option<ShiverArc> = None;
    let mut arc_fortifier: Option<FortifierArc> = None;
    let mut arc_surge_mult = 1.0;
    let mut arc_headshot_bonus = 0.0;
    let mut arc_voltage: Option<VoltageArc> = None;
    let mut flat_base = 0.0;
    let mut arc_proc_set: Option<ProcSetArc> = None;
    let mut arc_crux: Option<CruxArc> = None;
    let mut arc_doughty_rank = 0.0;
    let mut arc_frozen_mult: Option<f64> = None;
    let mut arc_duplicate_chance = 0.0;
    let mut arc_next_shot: Option<NextShotArc> = None;
    let mut arc_plated: Option<PlatedArc> = None;
    let mut arc_armor_bonus = 0.0;
    let mut arc = None;

    let sa = arc_v.unwrap_or(&Value::Null);
    match ak {
        "critStacks" => {
            let bonus = or_num(sa, "bonus", 0.1);
            let reset = or_num(sa, "reset", 1.0).max(1.0) as usize;
            arc_crit = Some(CritStacks {
                name: arc_name.clone(),
                bonus,
                reset,
            });
        }
        "flatOnProc" => arc_flat = get_num(sa, "flat"),
        "flareStacks" => {
            arc_flare = Some(FlareArc {
                name: arc_name.clone(),
                per: get_num(sa, "per"),
                max: get_num(sa, "max"),
                dur: or_num(sa, "dur", 10.0),
                trigger_rate: 0.0,
                stacks: 0.0,
            });
        }
        "conditionalCrit" => arc_add_crit += get_num(sa, "bonus"),
        "weakCrit" => arc_weak_crit += get_num(sa, "bonus"),
        "buffCrit" => arc_add_crit += get_num(sa, "bonus"),
        "outburst" => {
            arc_add_crit += get_num(sa, "bonus");
            let bcd = nullish_num(sa, "bonusCd", nullish_num(sa, "bonus", 0.0));
            arc_add_cd += bcd;
        }
        "surge" => arc_surge_mult = or_num(sa, "mult", 8.0),
        "punctureCold" => {
            arc_cryo = Some(CryoArc {
                stacks: or_num(sa, "stacks", 3.0),
                radius: or_num(sa, "radius", 15.0),
                extra_cold: 0.0,
                base_cold: 0.0,
                puncture_rate: 0.0,
            });
        }
        "encumber" => {
            arc_encumber = Some(EncumberArc {
                chance: or_num(sa, "chance", 0.24),
                per_shot: 0.0,
            });
        }
        "overguardDamage" => {
            arc_fortifier = Some(FortifierArc {
                mult: or_num(sa, "mult", 8.0),
            });
        }
        "shiver" => {
            arc_shiver = Some(ShiverArc {
                per: or_num(sa, "per", 0.45),
                mult: sa
                    .get("mult")
                    .map(|v| v.as_bool().unwrap_or(false))
                    .unwrap_or(false),
            });
        }
        "baseDamage" => flat_base = get_num(sa, "flatBase"),
        "conjVoltage" => {
            arc_voltage = Some(VoltageArc {
                name: arc_name.clone(),
                per_rl: get_num(sa, "rlPer"),
                per_ms: get_num(sa, "msPer"),
                dur: or_num(sa, "dur", 12.0),
                cap: or_num(sa, "max", 40.0),
                stacks: 0.0,
            });
        }
        "ammoEfficiency" => arc_ammo_eff = get_num(sa, "ammoEff").min(0.75),
        "chipflip" => {
            arc_chip = Some(ChipflipArc {
                name: arc_name.clone(),
                pellets: or_num(sa, "pellets", 3.0),
                crit_chance: or_num(sa, "critChance", 1.5),
                crit_damage: or_num(sa, "critDamage", 1.5),
                dur: or_num(sa, "dur", 5.0),
                p_head: 0.0,
                p_tail: 0.0,
                up_head: 0.0,
                up_tail: 0.0,
                shots: 0.0,
                base_cc: 0.0,
                base_cc_wp: 0.0,
                base_cm: 0.0,
                cc_per: 0.0,
                cm_per: 0.0,
            });
        }
        "randomStatus" => {
            arc_random = Some(RandomArc {
                chance: or_num(sa, "chance", 0.15),
                statuses: or_num(sa, "statuses", 7.0),
            });
        }
        "killStacks" => {
            arc_headshot_bonus = get_num(sa, "headshotBonus");
            b.rl += get_num(sa, "rl");
            let melee_only = sa
                .get("meleeOnly")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !melee_only {
                arc = Some(KillStacksArc {
                    name: arc_name.clone(),
                    per: get_num(sa, "per"),
                    max: or_num(sa, "max", 1.0),
                    dur: or_num(sa, "dur", 4.0),
                    weak_only: sa.get("weakOnly").and_then(Value::as_bool).unwrap_or(false),
                });
            }
        }
        "procStacks" => {
            arc_proc_set = Some(ProcSetArc {
                name: arc_name.clone(),
                trigger: get_str(sa, "trigger").unwrap_or("Cold").to_string(),
                per_cd: get_num(sa, "perCd"),
                per_ms: get_num(sa, "perMs"),
                dur: or_num(sa, "dur", 12.0),
                cap: or_num(sa, "cap", 40.0),
                stacks: 0.0,
            });
        }
        "crux" => {
            arc_crux = Some(CruxArc {
                name: arc_name.clone(),
                per_sc: get_num(sa, "perSc"),
                per_ammo: get_num(sa, "perAmmo"),
                dur: or_num(sa, "dur", 10.0),
                cap: or_num(sa, "cap", 10.0),
                stacks: 0.0,
                ammo_eff: 0.0,
            });
        }
        "warframeArmorDamage" => {
            let armor = get_num(sa, "armor");
            let per_armor = get_num(sa, "perArmor");
            arc_armor_bonus = get_num(sa, "cap").min(((armor - 1000.0).max(0.0)) * per_armor);
            b.dmg += arc_armor_bonus;
        }
        "platedRound" => {
            let mag_size = base
                .mag0
                .map(|m| js_round(m * (1.0 + b.mag)).max(1.0))
                .unwrap_or(0.0);
            let rate0 = (base.rate0 * (1.0 + b.fr)).max(0.0);
            let dur = or_num(sa, "dur", 10.0);
            if mag_size > 0.0 && rate0 > 0.0 && !base.melee && !base.is_bow && !base.battery {
                let full = 15.0 * (5.0 * mag_size).sqrt() / 100.0;
                let fire_time = mag_size / rate0;
                let overlap = dur.min(fire_time) / fire_time;
                arc_plated = Some(PlatedArc {
                    name: arc_name.clone(),
                    mag_size,
                    full,
                    overlap,
                    avg: full * overlap,
                    dur,
                });
            } else {
                arc_plated = Some(PlatedArc {
                    name: arc_name.clone(),
                    mag_size,
                    full: 0.0,
                    overlap: 0.0,
                    avg: 0.0,
                    dur,
                });
            }
        }
        "conditionalMultishotEnergy" => {
            let active = sa.get("active").and_then(Value::as_bool).unwrap_or(false);
            let bonus = if active {
                let cap = get_num(sa, "cap");
                let energy = get_num(sa, "energy");
                let max_energy = or_num(sa, "maxEnergy", 1000.0).max(1.0);
                cap * (energy / max_energy).min(1.0)
            } else {
                0.0
            };
            if !locks_ms {
                b.ms += bonus;
            }
        }
        "conditionalMultishotReload" => {
            let active = sa.get("active").and_then(Value::as_bool).unwrap_or(false);
            if active {
                if !locks_ms {
                    b.ms += get_num(sa, "multishot");
                }
                b.rl += get_num(sa, "reloadSpeed");
            }
        }
        "conditionalReload" => {
            let active = sa.get("active").and_then(Value::as_bool).unwrap_or(false);
            if active {
                b.rl += get_num(sa, "reloadSpeed");
            }
        }
        "shieldDamage" => {
            let per_shields = get_num(sa, "perShields");
            let per_overshields = get_num(sa, "perOvershields");
            let bonus = per_shields * (get_num(sa, "shields") / 200.0).floor()
                + per_overshields * (get_num(sa, "overshields") / 200.0).floor();
            b.dmg += bonus;
        }
        "conditionalElement" => {
            let st = get_num(sa, "stacks");
            let per_stack = get_num(sa, "perStack");
            if st > 0.0 && per_stack > 0.0 {
                direct.push((
                    get_str(sa, "element").unwrap_or("Corrosive").to_string(),
                    per_stack * st,
                ));
            }
        }
        "doughty" => arc_doughty_rank = or_num(sa, "bonus", 1.0),
        "frozenDamageMult" => arc_frozen_mult = Some(or_num(sa, "mult", 2.5)),
        "duplicateCrit" => arc_duplicate_chance = nullish_num(sa, "chance", 1.0),
        "nextShotWeak" => {
            arc_next_shot = Some(NextShotArc {
                bonus: or_num(sa, "bonus", 3.0),
                p_weak_shot: 0.0,
                factor: 1.0,
            });
        }
        _ => {}
    }

    let b0 = base.b0 + flat_base;

    // Native damage distribution / elemental combination.
    let mut a = [0.0_f64; 18];
    let mut bonus = [0.0_f64; 18];
    let use_native = !els.is_empty();
    let mut native_els: Vec<ElementAmount> = Vec::new();
    for i in 0..18 {
        let k = TYPES[i];
        if base.share[i] != 0.0 {
            let native = b0 * base.share[i] * (1.0 + b.dmg).max(0.0);
            if use_native && PRIMARY.contains(&k) {
                native_els.push(ElementAmount {
                    el: k.to_string(),
                    amt: native,
                    bonus: 0.0,
                });
                continue;
            }
            let extra = if PHYS.contains(&k) { b.phys(k) } else { 0.0 };
            a[i] = b0 * base.share[i] * (1.0 + b.dmg + extra).max(0.0);
        }
    }
    native_els.sort_by_key(|x| PRIMARY.iter().position(|p| *p == x.el).unwrap_or(99));
    let mut elem_result: Vec<ElementResult> = Vec::new();
    if use_native {
        let mod_els: Vec<ElementAmount> = els
            .iter()
            .map(|(el, amt)| ElementAmount {
                el: el.clone(),
                amt: b0 * *amt,
                bonus: *amt,
            })
            .collect();
        elem_result = element_outcome(&mod_els, &native_els);
        for r in &elem_result {
            let idx = ti(&r.type_);
            a[idx] += r.amt;
            bonus[idx] += r.bonus;
        }
    }
    for (el, dm) in &direct {
        let idx = ti(el);
        a[idx] += b0 * *dm;
        bonus[idx] += *dm;
        if let Some(same) = elem_result.iter_mut().find(|r| r.type_ == *el) {
            same.amt += b0 * *dm;
            same.bonus += *dm;
            same.direct = true;
        } else {
            elem_result.push(ElementResult {
                type_: el.clone(),
                parts: vec![el.clone()],
                amt: b0 * *dm,
                bonus: *dm,
                direct: true,
            });
        }
    }
    let tau_amt = b0 * tau_sum;
    let mut tau_combo: Option<String> = None;
    if tau_amt > 0.0 {
        let pair = if !tau_mods.is_empty() {
            pick_tau_phys(mods, base)
        } else {
            None
        };
        if let Some(pair) = pair {
            if PHYS.contains(&pair) && base.share[ti(pair)] > 0.0 {
                let phys_amt = a[ti(pair)];
                if phys_amt > 0.0 {
                    let combo = match pair {
                        "Impact" => "Bind",
                        "Puncture" => "Marrow",
                        "Slash" => "Rend",
                        _ => "Tau",
                    };
                    tau_combo = Some(combo.to_string());
                    let ci = ti(combo);
                    a[ci] += phys_amt + tau_amt;
                    bonus[ci] += b.phys(pair) + tau_sum;
                    elem_result.push(ElementResult {
                        type_: combo.to_string(),
                        parts: vec![pair.to_string(), "Tau".to_string()],
                        amt: phys_amt + tau_amt,
                        bonus: b.phys(pair) + tau_sum,
                        direct: false,
                    });
                    a[ti(pair)] = 0.0;
                }
            }
        }
        if tau_combo.is_none() {
            a[ti("Tau")] += tau_amt;
            bonus[ti("Tau")] += tau_sum;
            elem_result.push(ElementResult {
                type_: "Tau".to_string(),
                parts: vec!["Tau".to_string()],
                amt: tau_amt,
                bonus: tau_sum,
                direct: true,
            });
        }
    }
    for k in PHYS {
        bonus[ti(k)] += b.phys(k);
    }
    let sum_a: f64 = a.iter().sum();
    let mut w = [0.0_f64; 18];
    for i in 0..18 {
        w[i] = if sum_a > 0.0 { a[i] / sum_a } else { 0.0 };
    }

    let rate = (base.rate0 * (1.0 + b.fr)).max(0.0);
    let ammo_base = if base.ammo_base != 0.0 {
        base.ammo_base
    } else {
        1.0
    };
    let reload_ok = !matches!(opts.get("reload"), Some(Value::Bool(false)));
    let weak_rate = get_num(opts, "weakRate");
    let weak_mult = or_num(opts, "weakMult", 3.0);
    let mut p_pellets = if base.melee {
        1.0
    } else {
        base.ms0 * (1.0 + b.ms)
    };

    let mut cyc = compute_cycle(base, &b, reload_ok, rate, ammo_base, arc_ammo_eff, 0.0);
    let allow_ms = !locks_ms;

    if let Some(mut crux) = arc_crux.clone() {
        let mut stacks = 0.0;
        let mut eff = 0.0;
        for _it in 0..40 {
            let lam_wp = cyc.r * p_pellets * weak_rate;
            let stk = shared_stacks(lam_wp, crux.dur, crux.cap);
            let next_eff = (stk * crux.per_ammo).min(0.75);
            let next_cyc = compute_cycle(base, &b, reload_ok, rate, ammo_base, next_eff, 0.0);
            let diff = (stk - stacks).abs() + (next_cyc.r - cyc.r).abs();
            stacks = stk;
            eff = next_eff;
            arc_ammo_eff = next_eff;
            cyc = next_cyc;
            if diff < 1e-10 {
                break;
            }
        }
        crux.stacks = stacks;
        crux.ammo_eff = eff;
        arc_crux = Some(crux);
        b.sc += stacks * arc_crux.as_ref().map(|c| c.per_sc).unwrap_or(0.0);
    }
    let sc = base.sc0 * (1.0 + b.sc);
    let p = sc.max(0.0);

    let mut doughty_bonus = 0.0;
    if arc_doughty_rank != 0.0 {
        let share = if sum_a > 0.0 {
            a[ti("Puncture")] / sum_a
        } else {
            0.0
        };
        doughty_bonus =
            50.0_f64.min(js_round(share * (p * 100.0) * 0.1 * arc_doughty_rank * 10.0) / 10.0);
    }
    if let Some(mut v) = arc_voltage.clone() {
        for _it in 0..30 {
            let cycle = compute_cycle(
                base,
                &b,
                reload_ok,
                rate,
                ammo_base,
                arc_ammo_eff,
                v.stacks * v.per_rl,
            );
            let lam_elec = cycle.r * p_pellets * p * w[ti("Electricity")];
            let stk = shared_stacks(lam_elec, v.dur, v.cap);
            let next_p = if base.melee {
                1.0
            } else {
                base.ms0 * (1.0 + b.ms + if allow_ms { stk * v.per_ms } else { 0.0 })
            };
            let next_cycle = compute_cycle(
                base,
                &b,
                reload_ok,
                rate,
                ammo_base,
                arc_ammo_eff,
                stk * v.per_rl,
            );
            let diff = (next_p - p_pellets).abs() + (next_cycle.r - cycle.r).abs();
            v.stacks = stk;
            p_pellets = next_p;
            cyc = next_cycle;
            if diff < 1e-10 {
                break;
            }
        }
        arc_voltage = Some(v);
    }
    if let Some(mut ps) = arc_proc_set.clone() {
        let mut stacks = 0.0;
        for _it in 0..50 {
            let lam_trig = cyc.r * p_pellets * p * w.get(ti(&ps.trigger)).copied().unwrap_or(0.0);
            let stk = shared_stacks(lam_trig, ps.dur, ps.cap);
            let next_p = if base.melee {
                1.0
            } else {
                base.ms0 * (1.0 + b.ms + if allow_ms { stk * ps.per_ms } else { 0.0 })
            };
            let next_cyc = compute_cycle(base, &b, reload_ok, rate, ammo_base, arc_ammo_eff, 0.0);
            let diff =
                (next_p - p_pellets).abs() + (stk - stacks).abs() + (next_cyc.r - cyc.r).abs();
            stacks = stk;
            p_pellets = next_p;
            cyc = next_cyc;
            if diff < 1e-10 {
                break;
            }
        }
        ps.stacks = stacks;
        arc_add_cd += stacks * ps.per_cd;
        arc_proc_set = Some(ps);
    }

    // Galvanic Reload (Incarnon EVO3, Normal form): each shot has `chance * P(Electricity
    // active on target)` to restore one round into the magazine (once per shot regardless of
    // pellets/multishot). More rounds per magazine lower the reload frequency; the higher
    // effective fire rate in turn raises the Electricity proc rate, so iterate to a fixed point.
    if base.galvanic_reload > 0.0 {
        if let (Some(mv), Some(rel)) = (cyc.mag, cyc.reload) {
            if mv > 0.0 && rate > 0.0 && reload_ok {
                let dur_e = base_duration("Electricity")
                    * if duration_scales("Electricity") {
                        if 1.0 + b.dur != 0.0 { 1.0 + b.dur } else { 1.0 }
                    } else {
                        1.0
                    };
                let w_e = w[ti("Electricity")];
                let mut rr = cyc.r;
                for _ in 0..40 {
                    let lam_e = rr * p_pellets * p * w_e;
                    let uptime = if lam_e > 1e-12 && dur_e > 0.0 {
                        1.0 - (-lam_e * dur_e).exp()
                    } else {
                        0.0
                    };
                    let restore = (base.galvanic_reload * uptime).clamp(0.0, 0.95);
                    let shots = (mv / (1.0 - restore)).max(mv);
                    let eff = shots / (shots / rate + rel);
                    let diff = (eff - rr).abs();
                    rr = eff;
                    cyc.r = eff;
                    if diff < 1e-11 {
                        break;
                    }
                }
            }
        }
    }

    let r = cyc.r;
    let mag = cyc.mag;
    let reload = cyc.reload;

    let mut arc_next_factor = 1.0;
    if let Some(mut ns) = arc_next_shot.clone() {
        let wr = weak_rate;
        let p_weak_shot = if wr > 0.0 {
            1.0 - (1.0 - wr).powf(p_pellets)
        } else {
            0.0
        };
        ns.p_weak_shot = p_weak_shot;
        ns.factor = 1.0 + ns.bonus * p_weak_shot;
        arc_next_factor = ns.factor;
        arc_next_shot = Some(ns);
    }

    let mut cc = base.cc0 * (1.0 + b.cc + arc_add_crit);
    let mut cm = base.cm0 * (1.0 + b.cd + arc_add_cd) + doughty_bonus;
    let mut cc_wp = base.cc0 * (1.0 + b.cc + b.wpcc + arc_add_crit + arc_weak_crit);

    if let Some(mut chip) = arc_chip.clone() {
        let n_base = p_pellets.floor();
        let n_frac = p_pellets - n_base;
        let binom = |n: f64, k: f64| -> f64 {
            let mut val = 1.0;
            let mut i = 1.0;
            while i <= k {
                val = val * (n - k + i) / i;
                i += 1.0;
            }
            val
        };
        let ge3 = |n: f64, p0: f64| -> f64 {
            let mut s = 0.0;
            let mut x = 3.0;
            while x <= n {
                s += binom(n, x) * p0.powf(x) * (1.0 - p0).powf(n - x);
                x += 1.0;
            }
            s
        };
        let trig =
            |p0: f64| -> f64 { (1.0 - n_frac) * ge3(n_base, p0) + n_frac * ge3(n_base + 1.0, p0) };
        let wr = weak_rate;
        let p_head = trig(wr);
        let p_tail = trig(1.0 - wr);
        let shots = if rate > 0.0 {
            ((chip.dur * rate - 1e-9).ceil() - 1.0).max(0.0)
        } else {
            0.0
        };
        let up = |p0: f64| -> f64 {
            if p0 > 0.0 && shots > 0.0 {
                1.0 - (1.0 - p0.min(1.0)).powf(shots)
            } else {
                0.0
            }
        };
        let up_head = up(p_head);
        let up_tail = up(p_tail);
        let base_cc = cc;
        let base_cc_wp = cc_wp;
        let base_cm = cm;
        let cc_per = base.cc0 * chip.crit_chance;
        let cm_per = base.cm0 * chip.crit_damage;
        cc += cc_per * up_head;
        cc_wp += cc_per * up_head;
        cm += cm_per * up_tail;
        chip.p_head = p_head;
        chip.p_tail = p_tail;
        chip.up_head = up_head;
        chip.up_tail = up_tail;
        chip.shots = shots;
        chip.base_cc = base_cc;
        chip.base_cc_wp = base_cc_wp;
        chip.base_cm = base_cm;
        chip.cc_per = cc_per;
        chip.cm_per = cm_per;
        arc_chip = Some(chip);
    }

    let mut arc_duplicate_factor = 1.0;
    if arc_duplicate_chance != 0.0 {
        let p_tier1 = |c: f64| -> f64 {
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
        let wr = weak_rate;
        arc_duplicate_factor =
            1.0 + arc_duplicate_chance * ((1.0 - wr) * p_tier1(cc) + wr * p_tier1(cc_wp));
    }
    let arc_output_mult = arc_duplicate_factor * arc_next_factor;
    let dot_mult = if base.beam.is_some() { p_pellets } else { 1.0 };
    let p_max = 5.0 + (b.punc_max.max(0.0)).floor();
    let h = r * p_pellets;
    let mut lam = h * p;
    let mut lam_t = [0.0_f64; 18];
    for i in 0..18 {
        lam_t[i] = lam * w[i];
    }
    let lam_nat = lam_t;

    let mut conv_chance = 0.0;
    if let Some(cv) = &conv {
        if lam_t[ti(&cv.from)] > 0.0 {
            conv_chance = match (cv.slow_below, cv.slow_chance) {
                (Some(below), Some(slow)) if rate < below => slow,
                _ => cv.chance,
            };
        }
    }

    let wp_mult = (weak_mult + 1.5 * b.wpd) * (1.0 + arc_headshot_bonus);
    let has_puncture = base.share[ti("Puncture")] > 0.0;
    let pun_bonus = if has_puncture {
        puncture_cc(p_max, p_max)
    } else {
        0.0
    };
    let wr = weak_rate;
    let p_crit = (1.0 - wr) * hit_crit_prob(cc + pun_bonus, arc_crit.as_ref())
        + wr * hit_crit_prob(cc_wp + pun_bonus, arc_crit.as_ref());

    let mut forced_crit: Vec<(String, Vec<f64>)> = Vec::new();
    for fp in &forced {
        if fp.on_crit {
            let k = &fp.proc_type;
            let ch = clamp(fp.chance, 0.0, 1.0);
            if let Some((_, list)) = forced_crit.iter_mut().find(|(t, _)| t == k) {
                list.push(ch);
            } else {
                forced_crit.push((k.clone(), vec![ch]));
            }
        }
    }
    let mut conv_per_hit: Vec<(String, f64)> = Vec::new();
    let conv_unit = if base.beam.is_some() { r } else { h };
    if let Some(cv) = &conv {
        if conv_chance > 0.0 && h > 0.0 {
            let mu_conv = lam_t[ti(&cv.from)] / conv_unit;
            let n_floor = mu_conv.floor();
            let n_frac = mu_conv - n_floor;
            let val = 1.0 - (1.0 - conv_chance).powf(n_floor) * (1.0 - n_frac * conv_chance);
            conv_per_hit.push((cv.to.clone(), val));
        }
    }
    let proc_src_rate = if base.beam.is_some() { r } else { h };
    let forced_event_prob = |ty: &str, pc: f64| -> f64 {
        let mut keep = 1.0;
        if let Some(list) = forced_crit.iter().find(|(t, _)| t == ty).map(|(_, v)| v) {
            for ch in list {
                keep *= 1.0 - clamp(pc * ch, 0.0, 1.0);
            }
        }
        1.0 - keep
    };
    let mut fc_types: Vec<String> = Vec::new();
    for (t, _) in &forced_crit {
        if !fc_types.contains(t) {
            fc_types.push(t.clone());
        }
    }
    for (t, _) in &conv_per_hit {
        if !fc_types.contains(t) {
            fc_types.push(t.clone());
        }
    }
    for t in &fc_types {
        let fa = forced_event_prob(t, p_crit);
        let fb = conv_per_hit
            .iter()
            .find(|(k, _)| k == t)
            .map(|(_, v)| *v)
            .unwrap_or(0.0);
        let extra = proc_src_rate * (fa + fb - fa * fb);
        let idx = ti(t);
        lam_t[idx] += extra;
        lam += extra;
    }

    let mut base_extra = [0.0_f64; 18];
    if let Some(ar) = &arc_random {
        if base.melee {
            let per = h * ar.chance * ar.statuses / (RANDOM_STATUS.len() as f64);
            for t in RANDOM_STATUS {
                let idx = ti(t);
                lam_t[idx] += per;
                base_extra[idx] += per;
                lam += per;
            }
        }
    }
    if let Some(ae) = arc_encumber.clone() {
        let per_shot = if base.beam.is_some() {
            encumber_per_shot(p * p_pellets, 1.0, ae.chance)
        } else {
            encumber_per_shot(p, p_pellets, ae.chance)
        };
        let mut ae2 = ae;
        if per_shot > 0.0 && r > 0.0 {
            let extra = r * per_shot;
            let per = extra / (RANDOM_STATUS.len() as f64);
            for t in RANDOM_STATUS {
                let idx = ti(t);
                lam_t[idx] += per;
                base_extra[idx] += per;
                lam += extra;
            }
            ae2.per_shot = per_shot;
        }
        arc_encumber = Some(ae2);
    }
    if let Some(mut cryo) = arc_cryo.clone() {
        if lam_t[ti("Puncture")] > 0.0 {
            let extra = cryo.stacks * lam_t[ti("Puncture")];
            cryo.extra_cold = extra;
            cryo.base_cold = lam_t[ti("Cold")];
            cryo.puncture_rate = lam_t[ti("Puncture")];
            lam_t[ti("Cold")] += extra;
            base_extra[ti("Cold")] += extra;
            lam += extra;
        }
        arc_cryo = Some(cryo);
    }
    let has_extra_procs = !forced_crit.is_empty()
        || !conv_per_hit.is_empty()
        || (0..18).any(|i| base_extra[i] > 1e-12);
    let mut lam_extra = [0.0_f64; 18];
    for i in 0..18 {
        lam_extra[i] = lam_t[i] - lam_nat[i];
    }
    let tau_active = lam_nat[ti("Tau")] > 0.0;

    if let Some(mut afl) = arc_flare.clone() {
        let w_heat = w[ti("Heat")];
        let p_heat_shot;
        if base.beam.is_some() {
            let no_for_k = |k: f64| -> f64 {
                let q = k * p;
                let nf = (q + 1e-9).floor();
                let fr = q - nf;
                (1.0 - w_heat).powf(nf) * (1.0 - fr * w_heat)
            };
            let n_b = (p_pellets + 1e-9).floor();
            let n_f = p_pellets - n_b;
            p_heat_shot = 1.0 - ((1.0 - n_f) * no_for_k(n_b) + n_f * no_for_k(n_b + 1.0));
        } else {
            let n_floor = (p + 1e-9).floor();
            let n_frac = p - n_floor;
            let p_no_heat_pellet = (1.0 - w_heat).powf(n_floor) * (1.0 - n_frac * w_heat);
            p_heat_shot = 1.0 - p_no_heat_pellet.powf(p_pellets);
        }
        afl.trigger_rate = r * p_heat_shot;
        let heat_stacks = shared_stacks(afl.trigger_rate, afl.dur, afl.max);
        arc_flare_pct = heat_stacks * afl.per;
        afl.stacks = heat_stacks;
        arc_flare = Some(afl);
    }

    let mut raw_el_bonus = [0.0_f64; 18];
    for (el, amt) in &els {
        raw_el_bonus[ti(el)] += *amt;
    }
    for (el, amt) in &direct {
        raw_el_bonus[ti(el)] += *amt;
    }
    let mut proc_bonus = [0.0_f64; 18];
    for k in ["Heat", "Toxin", "Electricity", "Gas", "Blast"] {
        proc_bonus[ti(k)] = raw_el_bonus[ti(k)];
    }

    let base_crit_eff = 1.0
        + (if let Some(ac) = &arc_crit {
            crit_stack_avg(cc, ac.reset, ac.bonus)
        } else {
            cc
        }) * (cm - 1.0)
        + vig_p * hit_crit_prob(cc, arc_crit.as_ref()) * (cm - 1.0);
    let cc_avg = if let Some(ac) = &arc_crit {
        crit_stack_avg(cc, ac.reset, ac.bonus)
    } else {
        cc
    };

    // --- dynamic snapshot (mirrors sim.ts `const dynamic = {...}` used by combat.ts) ---
    let galv_ms_rules = [
        ("Galvanized Chamber", 5.0, 0.3, 20.0),
        ("Galvanized Hell", 4.0, 0.3, 20.0),
        ("Galvanized Diffusion", 4.0, 0.3, 20.0),
    ];
    let galv_cc_rules = [
        ("Galvanized Crosshairs", 5.0, 0.4, 12.0),
        ("Galvanized Scope", 5.0, 0.4, 12.0),
    ];
    let galv_cd_rules = [("Galvanized Steel", 4.0, 0.3, 20.0)];
    let galv_sc_rules = [("Galvanized Elementalist", 4.0, 0.3, 20.0)];
    let galv_gs_rules = [
        ("Galvanized Shot", 3.0, 0.4, 14.0),
        ("Galvanized Aptitude", 2.0, 0.4, 20.0),
        ("Galvanized Savvy", 2.0, 0.4, 20.0),
    ];
    let galv_ms_rule = galv_rule_for(mods, &galv_ms_rules);
    let galv_cc_rule = galv_rule_for(mods, &galv_cc_rules);
    let galv_cd_rule = galv_rule_for(mods, &galv_cd_rules);
    let galv_sc_rule = galv_rule_for(mods, &galv_sc_rules);
    let galv_gs_rule = galv_rule_for(mods, &galv_gs_rules);
    let galv_ms_full = galv_rule_sum(mods, &galv_ms_rules);
    let galv_cc_full = galv_rule_sum(mods, &galv_cc_rules);
    let galv_cd_full = galv_rule_sum(mods, &galv_cd_rules);
    let galv_sc_full = galv_rule_sum(mods, &galv_sc_rules);
    let galv_gs_full = galv_rule_sum(mods, &galv_gs_rules);
    let cm0_d = base.cm0;
    let cc0_d = base.cc0;
    let cm_static = cm0_d * (1.0 + b.cd + arc_add_cd) + doughty_bonus
        - cm0_d * galv_cd_full
        - arc_proc_set
            .as_ref()
            .map(|ps| cm0_d * ps.stacks * ps.per_cd)
            .unwrap_or(0.0);
    let cc_static = cc0_d * (1.0 + b.cc + arc_add_crit) - cc0_d * galv_cc_full;
    let cc_wp_static =
        cc0_d * (1.0 + b.cc + b.wpcc + arc_add_crit + arc_weak_crit) - cc0_d * galv_cc_full;
    let sc_static_pct = b.sc
        - galv_sc_full
        - arc_crux
            .as_ref()
            .map(|c| c.stacks * c.per_sc)
            .unwrap_or(0.0);
    let gs_static = b.gs - galv_gs_full;
    let p_base = if base.melee {
        1.0
    } else {
        base.ms0 * (1.0 + if locks_ms { 0.0 } else { b.ms - galv_ms_full })
    };
    let static_ammo_eff = if ak == "ammoEfficiency" {
        get_num(sa, "ammoEff")
    } else {
        0.0
    };
    let dyn_cfg = DynConfig {
        p_base,
        allow_ms: !locks_ms,
        ms0: if base.ms0 != 0.0 { base.ms0 } else { 1.0 },
        ms_base: p_base,
        galv_ms: galv_ms_rule,
        galv_cc: galv_cc_rule,
        galv_cd: galv_cd_rule,
        galv_sc: galv_sc_rule,
        galv_gs: galv_gs_rule,
        cc_static,
        cc_wp_static,
        cm_static,
        sc_static_pct,
        gs_static,
        sc0: base.sc0,
        cc0: cc0_d,
        cm0: cm0_d,
        cc_per_galv: cc0_d * galv_cc_rule.map(|r| r.per).unwrap_or(0.0),
        cm_per_galv: cm0_d * galv_cd_rule.map(|r| r.per).unwrap_or(0.0),
        sc_per_galv: galv_sc_rule.map(|r| r.per).unwrap_or(0.0),
        gs_per_galv: galv_gs_rule.map(|r| r.per).unwrap_or(0.0),
        ms_per_galv: galv_ms_rule.map(|r| r.per).unwrap_or(0.0),
        reload_denom_base: 1.0 + b.rl,
        reload_base: base.reload0.unwrap_or(0.0),
        ammo_base,
        mag_capacity: base.mag0.map(|m0| js_round(m0 * (1.0 + b.mag)).max(1.0)),
        ammo_eff_static: static_ammo_eff,
        dmg_b: b.dmg,
        no_mag_bonus: base.no_mag_bonus,
        melee: base.melee,
        battery: base.battery,
        arc_proc_set: arc_proc_set.clone(),
        arc_voltage: arc_voltage.clone(),
        arc_crux: arc_crux.clone(),
        arc_flare: arc_flare.clone(),
        arc_chip: arc_chip.clone(),
        arc_plated: arc_plated.clone(),
        arc_next_shot: arc_next_shot.clone(),
        arc_duplicate_chance,
        doughty_rank: arc_doughty_rank,
        puncture_share: if sum_a > 0.0 {
            a[ti("Puncture")] / sum_a
        } else {
            0.0
        },
        flare_expected: arc_flare.as_ref().map(|f| f.stacks * f.per).unwrap_or(0.0),
    };

    Config {
        a,
        sum_a,
        w,
        b0,
        mod_base: b0 * (1.0 + b.dmg).max(0.0),
        bonus,
        proc_bonus,
        raw_el_bonus,
        gs: b.gs,
        sdmg: b.sdmg,
        fm: 1.0 + b.fm,
        dur_mult: 1.0 + b.dur,
        arc,
        arc_flare,
        dmg_b: b.dmg,
        forced,
        p_crit,
        weak_rate,
        wp_mult,
        cc_wp,
        conv,
        conv_chance,
        cc,
        cm,
        sc,
        p,
        p_pellets,
        rate,
        r,
        mag,
        reload,
        h,
        lam,
        lam_t,
        lam_nat,
        lam_extra,
        p_max,
        tau_active,
        arc_random,
        arc_chip,
        arc_flat,
        arc_flare_pct,
        arc_cryo,
        arc_encumber,
        arc_shiver,
        arc_fortifier,
        arc_surge_mult,
        arc_headshot_bonus,
        arc_voltage,
        arc_proc_set,
        arc_crux,
        arc_next_shot,
        arc_plated,
        arc_armor_bonus,
        arc_doughty: doughty_bonus,
        arc_duplicated: arc_duplicate_factor,
        arc_output_mult,
        arc_frozen_mult,
        forced_crit,
        conv_per_hit,
        base_extra,
        proc_src_rate,
        has_extra_procs,
        vig_p,
        beam: base.beam,
        microwave: base.beam.map(|b| b.microwave).unwrap_or(false),
        dot_mult,
        ammo_base,
        base_crit_eff,
        arc_crit,
        cc_avg,
        ms: p_pellets,
        arc_ammo_eff,
        galvanic_reload: base.galvanic_reload,
        mods: if keep_mods {
            mods.iter().map(|m| m.val().clone()).collect()
        } else {
            Vec::new()
        },
        elem_result,
        // NOTE: `sim.ts` `configure()` does not return a root `melee` property; `combat.ts`
        // reads `cfg.melee` (undefined/falsy) while the real flag lives in `cfg.dyn.melee`.
        // Keep this falsy to reproduce the reference event engine bit-for-bit.
        melee: false,
        dyn_cfg,
    }
}

/* ---------- rates ---------- */
pub fn rates_at(cfg: &Config, t: f64) -> [f64; 18] {
    if !cfg.has_extra_procs {
        if !cfg.tau_active {
            return cfg.lam_t;
        }
        let m = tau_mult_at(cfg, t);
        let mut out = [0.0_f64; 18];
        for i in 0..18 {
            out[i] = cfg.lam_extra[i] + cfg.lam_nat[i] * m;
        }
        return out;
    }
    let tau = if cfg.tau_active {
        tau_mult_at(cfg, t)
    } else {
        1.0
    };
    let p_max = cfg.p_max;
    let punc_idx = ti("Puncture");
    let punc_rate = cfg.lam_nat[punc_idx] * tau + cfg.base_extra[punc_idx];
    let e_pun = if punc_rate > 0.0 {
        exp_min(punc_rate * t.min(dur_of(cfg, "Puncture")), p_max, |n| {
            puncture_cc(n, p_max)
        })
    } else {
        0.0
    };
    let pc = p_crit_at(cfg, e_pun);
    let src_rate = cfg.proc_src_rate;
    let mut out = [0.0_f64; 18];
    for i in 0..18 {
        let a = forced_event_at(cfg, TYPES[i], pc);
        let b = conv_per_hit_get(cfg, TYPES[i]);
        out[i] = cfg.lam_nat[i] * tau + cfg.base_extra[i] + src_rate * (a + b - a * b);
    }
    out
}

pub fn weighted_crit_rates(cfg: &Config, t: f64, e_pun: f64, crit_e: f64) -> [f64; 18] {
    if !cfg.has_extra_procs {
        let l = rates_at(cfg, t);
        let mut out = [0.0_f64; 18];
        for i in 0..18 {
            out[i] = l[i] * crit_e;
        }
        return out;
    }
    let tau = if cfg.tau_active {
        tau_mult_at(cfg, t)
    } else {
        1.0
    };
    let pc = p_crit_at(cfg, e_pun);
    let m_cond = if pc > 1e-12 {
        1.0 + (crit_e - 1.0) / pc
    } else {
        1.0
    };
    let src_rate = cfg.proc_src_rate;
    let mut out = [0.0_f64; 18];
    for i in 0..18 {
        let other = cfg.lam_nat[i] * tau + cfg.base_extra[i];
        let a = forced_event_at(cfg, TYPES[i], pc);
        let b = conv_per_hit_get(cfg, TYPES[i]);
        let part_crit = a + pc * b - a * b;
        let part_non = (1.0 - pc) * b;
        out[i] = other * crit_e + src_rate * (part_crit * m_cond + part_non);
    }
    out
}

/* ---------- analytic engine ---------- */
#[derive(Debug, Clone, Copy, Default)]
pub struct AnalyticState {
    pub crit_e: f64,
    pub crit_direct: f64,
    pub viral_e: f64,
    pub arm_e: f64,
    pub u: f64,
    pub e_pun: f64,
    pub e_cold: f64,
    pub p_heat: f64,
    pub cold_stacks: f64,
    pub frozen_prob: f64,
    pub e_corr: f64,
    pub tau_mult: f64,
}

pub fn state_at_analytic(cfg: &Config, armor: f64, t: f64) -> AnalyticState {
    let l = rates_at(cfg, t);
    let p_max = cfg.p_max;
    let pun_idx = ti("Puncture");
    let mu_pun = l[pun_idx] * t.min(dur_of(cfg, "Puncture"));
    let mu_viral = l[ti("Viral")] * t.min(dur_of(cfg, "Viral"));
    let mu_corr = l[ti("Corrosive")] * t.min(dur_of(cfg, "Corrosive"));
    let p_heat = 1.0 - (-l[ti("Heat")] * t.min(dur_of(cfg, "Heat"))).exp();
    let e_pun = exp_min(mu_pun, p_max, |n| puncture_cc(n, p_max));
    let cold_win = t.min(dur_of(cfg, "Cold"));
    let e_cold;
    let cold_stacks;
    let frozen_prob;
    if let Some(cryo) = &cfg.arc_cryo {
        let cold_base_rate = (l[ti("Cold")] - cryo.extra_cold).max(0.0);
        let mu_cold = cold_base_rate * cold_win;
        let mu_puncture = l[pun_idx] * cold_win;
        e_cold = batch_stack_expectation(mu_cold, mu_puncture, cryo.stacks, 10.0, cold_bonus);
        cold_stacks = batch_stack_expectation(mu_cold, mu_puncture, cryo.stacks, 10.0, |n| n);
        frozen_prob = batch_stack_expectation(mu_cold, mu_puncture, cryo.stacks, 10.0, |n| {
            if n >= 10.0 { 1.0 } else { 0.0 }
        });
    } else {
        let mu_cold = l[ti("Cold")] * cold_win;
        e_cold = exp_min(mu_cold, 10.0, cold_bonus);
        cold_stacks = exp_min(mu_cold, 10.0, |n| n);
        frozen_prob = poisson_at_least(mu_cold, 10.0);
    }
    let wr = cfg.weak_rate;
    let vig = cfg.vig_p;
    let cc_body = cfg.cc + e_pun;
    let cc_wp = cfg.cc_wp + e_pun;
    let crit_body = 1.0
        + (cc_eff_opt(cfg.arc_crit.as_ref(), cc_body)
            + vig * hit_crit_prob(cc_body, cfg.arc_crit.as_ref()))
            * (cfg.cm - 1.0 + e_cold);
    let crit_wp = 1.0
        + (cc_eff_opt(cfg.arc_crit.as_ref(), cc_wp)
            + vig * hit_crit_prob(cc_wp, cfg.arc_crit.as_ref()))
            * (cfg.cm - 1.0 + e_cold);
    let crit_e = (1.0 - wr) * crit_body + wr * crit_wp;
    let crit_direct = (1.0 - wr) * crit_body + wr * cfg.wp_mult * crit_wp;
    let viral_e = exp_min(mu_viral, 10.0, viral_mult);
    let arm_e = armor_expect(armor, mu_corr, p_heat);
    let mut u = 0.0;
    if cfg.gs != 0.0 {
        for i in 0..18 {
            if l[i] > 0.0 {
                u += 1.0 - (-l[i] * t.min(dur_of(cfg, TYPES[i]))).exp();
            }
        }
    }
    if cfg.microwave && t > 0.0 {
        u += 1.0;
    }
    AnalyticState {
        crit_e,
        crit_direct,
        viral_e,
        arm_e,
        u,
        e_pun,
        e_cold,
        p_heat,
        cold_stacks,
        frozen_prob,
        e_corr: exp_min(mu_corr, 10.0, corr_strip),
        tau_mult: if cfg.tau_active {
            tau_mult_at(cfg, t)
        } else {
            1.0
        },
    }
}

#[derive(Debug, Clone)]
pub struct TypeDps {
    pub name: String,
    pub dps: f64,
    pub stacks: f64,
}

#[derive(Debug, Clone, Default)]
pub struct DpsOut {
    pub direct: f64,
    pub dot: f64,
    pub per_type: Vec<TypeDps>,
    pub state: AnalyticState,
}

pub fn dps_at(cfg: &Config, armor: f64, t: f64, want_detail: bool) -> DpsOut {
    let s = state_at_analytic(cfg, armor, t);
    let l = rates_at(cfg, t);
    let crit_rate = weighted_crit_rates(cfg, t, s.e_pun, s.crit_e);
    let avg_crit = |k: &str| -> f64 {
        let idx = ti(k);
        if l[idx] > 1e-12 {
            crit_rate[idx] / l[idx]
        } else {
            s.crit_e
        }
    };
    let out_mult = cfg.arc_output_mult
        * if let Some(fm) = cfg.arc_frozen_mult {
            1.0 + (fm - 1.0) * s.frozen_prob
        } else {
            1.0
        };
    let shiver_bonus = cfg
        .arc_shiver
        .as_ref()
        .map(|sh| sh.per * s.cold_stacks)
        .unwrap_or(0.0);
    let mult_shiver = match &cfg.arc_shiver {
        Some(sh) if sh.mult => shiver_bonus,
        _ => 0.0,
    };
    let additive = (match &cfg.arc_shiver {
        Some(sh) if !sh.mult => shiver_bonus,
        _ => 0.0,
    }) + if cfg.arc_flare.is_some() {
        cfg.arc_flare_pct
    } else {
        0.0
    } + cfg.arc_plated.as_ref().map(|p| p.avg).unwrap_or(0.0);
    let f_at = if cfg.sum_a > 0.0 {
        ((cfg.sum_a + cfg.b0 * (cfg.gs * s.u + additive)) / cfg.sum_a) * (1.0 + mult_shiver)
    } else {
        1.0
    };
    let surge_mult = cfg.arc_surge_mult;
    let arc_dot = if cfg.arc_shiver.as_ref().map(|sh| sh.mult).unwrap_or(false) {
        1.0 + shiver_bonus
    } else if additive > 0.0 {
        (1.0 + cfg.dmg_b + additive).max(0.0) / (1.0 + cfg.dmg_b).max(1e-9)
    } else {
        1.0
    };
    let proc_bonus = &cfg.proc_bonus;
    let dot_base = cfg.mod_base * cfg.dot_mult;
    let direct = cfg.h
        * cfg.sum_a
        * f_at
        * s.crit_direct
        * cfg.fm
        * s.arm_e
        * s.viral_e
        * surge_mult
        * out_mult;
    let mut dot = 0.0;
    let mut per_type: Vec<TypeDps> = Vec::new();
    for k in DOT_KEYS {
        let d = match dot_info(k) {
            Some(d) => d,
            None => continue,
        };
        let idx = ti(k);
        if !(l[idx] > 0.0) {
            continue;
        }
        let win = clamp(t - d.delay, 0.0, ticks_of(cfg, k));
        let stacks = if d.cap.is_infinite() {
            l[idx] * win
        } else {
            exp_min(l[idx] * win, d.cap, |n| n)
        };
        let v = d.k
            * dot_base
            * (1.0 + proc_bonus[idx])
            * avg_crit(k)
            * cfg.fm
            * cfg.fm
            * s.viral_e
            * if d.armor { s.arm_e } else { 1.0 }
            * stacks
            * surge_mult
            * arc_dot
            * out_mult;
        dot += v;
        if want_detail {
            per_type.push(TypeDps {
                name: k.to_string(),
                dps: v,
                stacks: if d.cap.is_infinite() {
                    l[idx] * t.min(dur_of(cfg, k))
                } else {
                    exp_min(l[idx] * t.min(dur_of(cfg, k)), d.cap, |n| n)
                },
            });
        }
    }
    if l[ti("Blast")] > 0.0 && t >= dur_of(cfg, "Blast") {
        let bv = l[ti("Blast")]
            * BLAST_K
            * dot_base
            * (1.0 + proc_bonus[ti("Blast")])
            * avg_crit("Blast")
            * cfg.fm
            * cfg.fm
            * s.arm_e
            * s.viral_e
            * surge_mult
            * arc_dot
            * out_mult;
        dot += bv;
        if want_detail {
            per_type.push(TypeDps {
                name: "Blast".to_string(),
                dps: bv,
                stacks: l[ti("Blast")] * base_duration("Blast"),
            });
        }
    }
    if cfg.sdmg != 0.0 {
        let mult = 1.0 + cfg.sdmg;
        dot *= mult;
        if want_detail {
            for p in &mut per_type {
                p.dps *= mult;
            }
        }
    }
    let arc_flat_dps = if cfg.arc_flat != 0.0 {
        cfg.arc_flat * cfg.lam * cfg.fm * cfg.arc_output_mult
    } else {
        0.0
    };
    DpsOut {
        direct: direct + arc_flat_dps,
        dot,
        per_type,
        state: s,
    }
}

#[derive(Debug, Clone, Default)]
pub struct EvalResult {
    pub direct: f64,
    pub dot: f64,
    pub dps: f64,
    pub procs: f64,
    pub crit_direct: f64,
    pub steady_direct: Option<f64>,
    pub steady_dot: Option<f64>,
    pub steady_dps: Option<f64>,
    pub steady_per_type: Vec<TypeDps>,
    pub steady_state: AnalyticState,
}

pub fn evaluate(cfg: &Config, env: &Value) -> EvalResult {
    let t_total = {
        let v = get_num(env, "T");
        if v != 0.0 { v } else { 60.0 }
    };
    let steps = {
        let v = get_num(env, "steps");
        if v != 0.0 { v } else { 24.0 }
    };
    let dt = t_total / steps;
    let n = steps as i64;
    let armor = get_num(env, "armor");
    let mut d = 0.0;
    let mut o = 0.0;
    for i in 0..n.max(0) {
        let t = ((i as f64) + 0.5) * dt;
        let v = dps_at(cfg, armor, t, false);
        d += v.direct;
        o += v.dot;
    }
    let nf = steps;
    let mut res = EvalResult {
        direct: d / nf,
        dot: o / nf,
        dps: (d + o) / nf,
        procs: cfg.lam,
        crit_direct: cfg.base_crit_eff,
        ..Default::default()
    };
    let detail = env.get("detail").and_then(Value::as_bool).unwrap_or(false);
    if detail {
        let sv = dps_at(cfg, armor, 1e6, true);
        res.steady_direct = Some(sv.direct);
        res.steady_dot = Some(sv.dot);
        res.steady_dps = Some(sv.direct + sv.dot);
        res.steady_per_type = sv.per_type;
        res.steady_state = sv.state;
    }
    res
}

pub fn profile(cfg: &Config, env: &Value, seconds: usize) -> Vec<f64> {
    let armor = get_num(env, "armor");
    let mut out = Vec::with_capacity(seconds);
    for i in 0..seconds {
        let v = dps_at(cfg, armor, (i as f64) + 0.5, false);
        out.push(v.direct + v.dot);
    }
    out
}

/* ---------- orderings ---------- */
fn has_phys_mod(m: &Value) -> bool {
    get_truthy_num(m, "impact").is_some()
        || get_truthy_num(m, "puncture").is_some()
        || get_truthy_num(m, "slash").is_some()
}

fn to_fixed4(x: f64) -> String {
    format!("{:.4}", x)
}

fn pick_tau_phys_idx<M: ModValue>(
    mods: &[M],
    idxs: &[usize],
    base: &PreparedBase,
) -> Option<&'static str> {
    for &i in idxs {
        let m = mods[i].val();
        for k in PHYS {
            let key = k.to_lowercase();
            let v = match m.get(&key) {
                Some(Value::Number(n)) => n.as_f64(),
                _ => None,
            };
            if let Some(v) = v {
                if v != 0.0 && base.share[ti(k)] > 0.0 {
                    return Some(k);
                }
            }
        }
    }
    None
}

/// Element-combination signature for an ordering of pair mods (by type index) plus the weapon's
/// native primary elements. Mirrors `format!("{}:{}", r.type_, to_fixed4(r.bonus))` after
/// `element_outcome` + sort, without allocating intermediate `ElementAmount`/`ElementResult`s.
fn ordering_sig(pair_els: &[(usize, f64)], nat_idx: &[usize]) -> String {
    let mut order: Vec<usize> = Vec::with_capacity(8);
    let mut bon = [0.0_f64; 18];
    for &(idx, bonus) in pair_els {
        if !order.contains(&idx) {
            order.push(idx);
        }
        bon[idx] += bonus;
    }
    for &idx in nat_idx {
        if !order.contains(&idx) {
            order.push(idx);
        }
    }
    let mut parts: Vec<(&'static str, String)> = Vec::with_capacity((order.len() + 1) / 2);
    let mut i = 0;
    while i < order.len() {
        if i + 1 < order.len() {
            let a = TYPES[order[i]];
            let c = TYPES[order[i + 1]];
            let ty = combo_static(a, c).unwrap_or(a);
            parts.push((ty, to_fixed4(bon[order[i]] + bon[order[i + 1]])));
        } else {
            let idx = order[i];
            parts.push((TYPES[idx], to_fixed4(bon[idx])));
        }
        i += 2;
    }
    parts.sort();
    let mut out = String::new();
    for (i, (ty, bonus)) in parts.iter().enumerate() {
        if i > 0 {
            out.push('|');
        }
        out.push_str(ty);
        out.push(':');
        out.push_str(bonus);
    }
    out
}

/// Orderings of `mods` as index permutations (same order and deduplication as [`orderings`]),
/// without cloning any `Value`.
pub(crate) fn ordering_indices<M: ModValue>(
    mods: &[M],
    base: Option<&PreparedBase>,
) -> Vec<Vec<usize>> {
    let n = mods.len();
    let mut pairs: Vec<usize> = Vec::new();
    let mut non_pairs: Vec<usize> = Vec::new();
    let mut p_mods: Vec<usize> = Vec::new();
    let mut has_tau = false;
    // Per-index pair data: (element type index, elem bonus).
    let mut pair_info: Vec<Option<(usize, f64)>> = vec![None; n];
    for (i, m) in mods.iter().enumerate() {
        let m = m.val();
        let elem = get_truthy_num(m, "elem");
        let el = get_str(m, "element");
        let is_pair = elem.is_some() && PRIMARY.contains(&el.unwrap_or("Heat"));
        if is_pair {
            pairs.push(i);
            let el_name = el.unwrap_or("Heat");
            pair_info[i] = Some((ti(el_name), elem.unwrap_or(0.0)));
        } else {
            non_pairs.push(i);
        }
        if elem.is_some() && el == Some("Tau") {
            has_tau = true;
        }
        if has_phys_mod(m) {
            p_mods.push(i);
        }
    }
    let k = pairs.len();
    let needs_tau = base.is_some() && has_tau && !p_mods.is_empty();
    if k < 2 && !needs_tau {
        return vec![(0..n).collect()];
    }
    let nat_idx: Vec<usize> = match base {
        Some(bs) => PRIMARY
            .iter()
            .filter(|x| bs.share[ti(x)] > 0.0)
            .map(|x| ti(x))
            .collect(),
        None => Vec::new(),
    };
    let mut seen: Vec<String> = Vec::new();
    let mut res: Vec<Vec<usize>> = Vec::new();
    let element_orders: Vec<Vec<usize>> = if k < 2 {
        vec![(0..n).collect()]
    } else {
        let mut out: Vec<Vec<usize>> = Vec::new();
        fn perm(
            arr: &mut Vec<usize>,
            rest: &mut Vec<usize>,
            non_pairs: &[usize],
            out: &mut Vec<Vec<usize>>,
        ) {
            if rest.is_empty() {
                let mut v = Vec::with_capacity(non_pairs.len() + arr.len());
                v.extend_from_slice(non_pairs);
                v.extend_from_slice(arr);
                out.push(v);
                return;
            }
            for i in 0..rest.len() {
                let item = rest.remove(i);
                arr.push(item);
                perm(arr, rest, non_pairs, out);
                arr.pop();
                rest.insert(i, item);
            }
        }
        let mut rest = pairs.clone();
        let mut arr = Vec::new();
        perm(&mut arr, &mut rest, &non_pairs, &mut out);
        out
    };

    let mut pair_els: Vec<(usize, f64)> = Vec::with_capacity(k);
    for ord in element_orders {
        pair_els.clear();
        for &i in &ord {
            if let Some(info) = pair_info[i] {
                pair_els.push(info);
            }
        }
        let elem_sig = ordering_sig(&pair_els, &nat_idx);
        if !needs_tau {
            if !seen.iter().any(|s| s == &elem_sig) {
                seen.push(elem_sig);
                res.push(ord);
            }
            continue;
        }
        let mut variants: Vec<Vec<usize>> = Vec::with_capacity(1 + p_mods.len());
        variants.push(ord);
        for pm in &p_mods {
            if !variants[0].contains(pm) {
                continue;
            }
            let mut rest: Vec<usize> = variants[0].iter().copied().filter(|i| i != pm).collect();
            let at = rest
                .iter()
                .position(|i| has_phys_mod(mods[*i].val()))
                .unwrap_or(rest.len());
            rest.insert(at, *pm);
            variants.push(rest);
        }
        for v in variants {
            let pair_type = match base {
                Some(bs) => pick_tau_phys_idx(mods, &v, bs).unwrap_or("none"),
                None => "none",
            };
            let sig = format!("{}|tau:{}", elem_sig, pair_type);
            if !seen.iter().any(|s| s == &sig) {
                seen.push(sig);
                res.push(v);
            }
        }
    }
    res
}

/// Public compatibility wrapper: element orderings as cloned mod vectors.
pub fn orderings(mods: &[Value], base: Option<&PreparedBase>) -> Vec<Vec<Value>> {
    ordering_indices(mods, base)
        .into_iter()
        .map(|ord| ord.into_iter().map(|i| mods[i].clone()).collect())
        .collect()
}

pub fn score_of(ev: &EvalResult) -> [f64; 1] {
    [ev.dps]
}

pub fn better(a: &[f64], b: &[f64]) -> bool {
    for i in 0..a.len() {
        let tol = 1e-9 * 1.0_f64.max(a[i].abs()).max(b[i].abs());
        if a[i] > b[i] + tol {
            return true;
        }
        if a[i] < b[i] - tol {
            return false;
        }
    }
    false
}

/// Builds a JSON opts object equivalent to the fixture defaults.
pub fn fixture_opts(arcane: &Value, extra: &Value) -> Value {
    let mut opts = json!({
        "reload": true,
        "weakRate": 0.0,
        "arcane": if arcane.is_null() { Value::Null } else { arcane.clone() }
    });
    if let (Some(dst), Some(src)) = (opts.as_object_mut(), extra.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    opts
}
