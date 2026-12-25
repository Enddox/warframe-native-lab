//! Exact port of `warframe-autobuild/src/lib/build/buffReport.ts`.
//!
//! Human-readable report of every dynamic stack buff that the event engine can track. Values are
//! derived from the same `Config` fields (`dyn_cfg`, arcane structs) that the simulation uses, so
//! displayed stat ranges match what the simulation applies at those stack counts.

use crate::web_engine::combat::BuffExt;
use crate::web_engine::sim::{Config, get_str};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BuffObserved {
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BuffReportRow {
    pub key: String,
    pub name: String,
    /// Stack/state range: "0 – 4 / 4 stacks", "inactive – active", "inactive".
    pub head: String,
    /// Stat range at the observed min/max, plus the theoretical cap when it was not reached.
    pub detail: String,
    pub hint: String,
    pub observed: BuffObserved,
    pub cap: Option<f64>,
    pub binary: bool,
    /// Observed max is above zero.
    pub active: bool,
    /// Observed min and max differ.
    pub changed: bool,
}

const EPS: f64 = 1e-9;

fn obs_of(observed: Option<&HashMap<String, BuffExt>>, key: &str) -> BuffObserved {
    match observed.and_then(|m| m.get(key)) {
        Some(o) if o.min.is_finite() && o.max.is_finite() => BuffObserved {
            min: o.min.max(0.0),
            max: o.max.max(0.0),
        },
        _ => BuffObserved { min: 0.0, max: 0.0 },
    }
}

fn z(v: f64) -> f64 {
    if v.abs() < 1e-9 { 0.0 } else { v }
}

/// Format a number like JS `n.toLocaleString('en-US', { maximumFractionDigits: d })`.
/// `Intl.NumberFormat` rounds the shortest decimal representation (half away from zero) and
/// trims trailing zeros, adding thousands separators.
fn fmt_js(n: f64, d: usize) -> String {
    if !n.is_finite() {
        return "—".to_string();
    }
    let neg = n < 0.0;
    let abs = n.abs();
    // Shortest round-trip decimal (matches JS Number#toString for the magnitudes used here).
    let s = format!("{}", abs);
    let (mantissa, exp) = match s.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().unwrap_or(0)),
        None => (s.as_str(), 0),
    };
    let (int_raw, frac_raw) = match mantissa.split_once('.') {
        Some((a, b)) => (a, b),
        None => (mantissa, ""),
    };
    let mut digits: Vec<u8> = Vec::with_capacity(int_raw.len() + frac_raw.len());
    digits.extend(int_raw.bytes().map(|b| b - b'0'));
    digits.extend(frac_raw.bytes().map(|b| b - b'0'));
    // Position of the decimal point in `digits` (can be <= 0 or > digits.len()).
    let mut point: i32 = int_raw.len() as i32 + exp;
    if point < 0 {
        let lead = (-point) as usize;
        let mut nd = vec![0u8; lead];
        nd.extend(digits);
        digits = nd;
        point = 0;
    }
    // Keep `d` digits after the decimal point: total kept = point + d.
    let keep = (point + d as i32).max(0) as usize;
    if digits.len() < keep {
        digits.resize(keep, 0);
    }
    let round_up = digits.get(keep).copied().unwrap_or(0) >= 5;
    digits.truncate(keep);
    if round_up {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                point += 1;
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    // If point > digits.len() (e.g. 1200 with d=0 and rounding?), pad zeros before grouping.
    let int_len = point.max(0) as usize;
    let mut int_digits: Vec<u8> = Vec::new();
    for i in 0..int_len {
        int_digits.push(digits.get(i).copied().unwrap_or(0));
    }
    if int_digits.is_empty() {
        int_digits.push(0);
    }
    let frac_start = int_len;
    let mut frac_digits: Vec<u8> = Vec::new();
    if frac_start < digits.len() {
        frac_digits.extend_from_slice(&digits[frac_start..]);
    } else if point < 0 {
        // handled by leading zeros above
    }
    // Trim trailing zeros in fraction.
    while frac_digits.last() == Some(&0) {
        frac_digits.pop();
    }
    // Group integer digits.
    let mut int_str = String::new();
    let len = int_digits.len();
    for (idx, dig) in int_digits.iter().enumerate() {
        if idx > 0 && (len - idx) % 3 == 0 {
            int_str.push(',');
        }
        int_str.push((b'0' + *dig) as char);
    }
    let frac_str: String = frac_digits.iter().map(|d| (b'0' + *d) as char).collect();
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(&int_str);
    if !frac_str.is_empty() {
        out.push('.');
        out.push_str(&frac_str);
    }
    out
}

fn fmt_n(n: f64) -> String {
    if n.is_finite() && n.fract() == 0.0 {
        fmt_js(n, 0)
    } else {
        fmt_js(n, 2)
    }
}

fn pct(n: f64, d: usize) -> String {
    if !n.is_finite() {
        return "—".to_string();
    }
    format!("{}%", fmt_js(n * 100.0, d))
}

fn range<F: Fn(f64) -> String>(a: f64, b: f64, f: F) -> String {
    if (a - b).abs() <= EPS {
        f(a)
    } else {
        format!("{} – {}", f(a), f(b))
    }
}

fn describe(metrics: &[Metric], o: BuffObserved, cap: Option<f64>) -> String {
    let parts: Vec<String> = metrics
        .iter()
        .map(|m| format!("{} {}", m.label, range(o.min, o.max, &m.at)))
        .collect();
    let mut text = parts.join("; ");
    if let Some(c) = cap {
        if o.max < c - EPS {
            let cap_parts: Vec<String> = metrics
                .iter()
                .map(|m| format!("{} {}", m.label, (m.at)(c)))
                .collect();
            text.push_str(&format!(" (cap {}: {})", fmt_n(c), cap_parts.join("; ")));
        }
    }
    text
}

struct Metric {
    label: &'static str,
    at: Box<dyn Fn(f64) -> String>,
}

impl Metric {
    fn new<F: Fn(f64) -> String + 'static>(label: &'static str, at: F) -> Self {
        Self {
            label,
            at: Box::new(at),
        }
    }
}

fn binary_head(o: BuffObserved) -> &'static str {
    let lo = o.min > EPS;
    let hi = o.max > EPS;
    if lo && hi {
        "active"
    } else if hi {
        "inactive – active"
    } else {
        "inactive"
    }
}

fn observed_text(o: BuffObserved, cap: Option<f64>, unit: &str) -> String {
    let cap_txt = match cap {
        Some(c) => format!(" of {}", fmt_n(c)),
        None => String::new(),
    };
    format!("{}{} {}", range(o.min, o.max, fmt_n), cap_txt, unit)
}

fn push_stacks(
    rows: &mut Vec<BuffReportRow>,
    observed: Option<&HashMap<String, BuffExt>>,
    key: &str,
    name: String,
    cap: Option<f64>,
    metrics: Vec<Metric>,
    mechanics: String,
) {
    let o = obs_of(observed, key);
    let head = format!(
        "{}{} stacks",
        range(o.min, o.max, fmt_n),
        match cap {
            Some(c) => format!(" / {}", fmt_n(c)),
            None => String::new(),
        }
    );
    let detail = describe(&metrics, o, cap);
    let hint = format!(
        "{} Observed across all runs: {}.",
        mechanics,
        observed_text(o, cap, "stacks")
    );
    rows.push(BuffReportRow {
        key: key.to_string(),
        name,
        head,
        detail,
        hint,
        observed: o,
        cap,
        binary: false,
        active: o.max > EPS,
        changed: o.max > o.min + EPS,
    });
}

fn push_binary(
    rows: &mut Vec<BuffReportRow>,
    observed: Option<&HashMap<String, BuffExt>>,
    key: &str,
    name: String,
    metric: Metric,
    mechanics: String,
    cap: Option<f64>,
) {
    let raw = obs_of(observed, key);
    let o = BuffObserved {
        min: if raw.min > EPS { 1.0 } else { 0.0 },
        max: if raw.max > EPS { 1.0 } else { 0.0 },
    };
    let detail = if o.max > 0.0 {
        format!("{} {}", metric.label, range(o.min, o.max, &metric.at))
    } else {
        format!(
            "{} {} (active: {})",
            metric.label,
            (metric.at)(0.0),
            (metric.at)(1.0)
        )
    };
    let hint = format!(
        "{} Observed across all runs: {}.",
        mechanics,
        binary_head(o)
    );
    rows.push(BuffReportRow {
        key: key.to_string(),
        name,
        head: binary_head(o).to_string(),
        detail,
        hint,
        observed: raw,
        cap: Some(cap.unwrap_or(1.0)),
        binary: true,
        active: o.max > 0.0,
        changed: o.max > o.min,
    });
}

fn name_of(name: Option<&str>, fallback: &str) -> String {
    match name {
        Some(n) if !n.is_empty() => n.to_string(),
        _ => fallback.to_string(),
    }
}

fn galv_name(cfg: &Config, rules: &[&str]) -> Option<String> {
    for m in &cfg.mods {
        if let Some(n) = get_str(m, "name") {
            if rules.contains(&n) {
                return Some(n.to_string());
            }
        }
    }
    None
}

/// Mirrors `dynamicBuffReport(cfg, observed)`.
pub fn dynamic_buff_report(
    cfg: &Config,
    observed: Option<&HashMap<String, BuffExt>>,
) -> Vec<BuffReportRow> {
    let d = &cfg.dyn_cfg;
    let mut rows: Vec<BuffReportRow> = Vec::new();
    let ms_allowed = d.allow_ms && !cfg.melee;
    let p_base_d = d.p_base;
    let ms0_d = d.ms0;

    // --- Galvanized mods (kill stacks / weak-point kills) ---
    if let Some(g) = d.galv_ms {
        let name = name_of(
            galv_name(
                cfg,
                &[
                    "Galvanized Chamber",
                    "Galvanized Hell",
                    "Galvanized Diffusion",
                ],
            )
            .as_deref(),
            "Galvanized multishot",
        );
        let mechanics = if ms_allowed {
            format!(
                "On kill: +{} multishot per stack (additive with multishot mods), {} s, max {} stacks. Multishot shown includes static mods plus this buff's stacks only; other dynamic multishot buffs add on top.",
                pct(d.ms_per_galv, 0),
                fmt_n(g.dur),
                fmt_n(g.max)
            )
        } else {
            "Multishot is locked by another equipped mod, so these stacks add no multishot."
                .to_string()
        };
        let ms_per = d.ms_per_galv;
        push_stacks(
            &mut rows,
            observed,
            "gdN",
            name,
            Some(g.max),
            vec![Metric::new("Multishot", move |n| {
                ms_at_fmt(p_base_d, ms0_d, ms_allowed, n * ms_per)
            })],
            mechanics,
        );
    }
    if let Some(g) = d.galv_cc {
        let name = name_of(
            galv_name(cfg, &["Galvanized Crosshairs", "Galvanized Scope"]).as_deref(),
            "Galvanized critical chance",
        );
        let per = g.per;
        let cc_static = d.cc_static;
        let cc_per = d.cc_per_galv;
        let mechanics = format!(
            "Weak-point kills add +{} critical chance per stack ({} of base crit per stack, additive with crit mods), {} s each, max {} stacks. Body-shot crit chance is shown.",
            pct(per, 0),
            pct(per, 0),
            fmt_n(g.dur),
            fmt_n(g.max)
        );
        push_stacks(
            &mut rows,
            observed,
            "gcN",
            name,
            Some(g.max),
            vec![Metric::new("Crit chance", move |n| {
                pct(z(cc_static + n * cc_per), 1)
            })],
            mechanics,
        );
    }
    if let Some(g) = d.galv_cd {
        let name = name_of(
            galv_name(cfg, &["Galvanized Steel"]).as_deref(),
            "Galvanized critical damage",
        );
        let per = g.per;
        let cm_static = d.cm_static;
        let cm_per = d.cm_per_galv;
        let mechanics = format!(
            "On kill: +{} critical damage per stack (additive with crit damage mods), {} s, max {} stacks.",
            pct(per, 0),
            fmt_n(g.dur),
            fmt_n(g.max)
        );
        push_stacks(
            &mut rows,
            observed,
            "galvCdN",
            name,
            Some(g.max),
            vec![Metric::new("Crit damage", move |n| {
                format!("{}x", fmt_js(z(cm_static + n * cm_per), 2))
            })],
            mechanics,
        );
    }
    if let Some(g) = d.galv_sc {
        let name = name_of(
            galv_name(cfg, &["Galvanized Elementalist"]).as_deref(),
            "Galvanized status chance",
        );
        let per = g.per;
        let sc0 = d.sc0;
        let sc_static = d.sc_static_pct;
        let sc_per = d.sc_per_galv;
        let mechanics = format!(
            "On kill: +{} status chance per stack (additive with status mods), {} s, max {} stacks.",
            pct(per, 0),
            fmt_n(g.dur),
            fmt_n(g.max)
        );
        push_stacks(
            &mut rows,
            observed,
            "gsDurN",
            name,
            Some(g.max),
            vec![Metric::new("Status chance", move |n| {
                pct((sc0 * (1.0 + sc_static + n * sc_per)).max(0.0), 1)
            })],
            mechanics,
        );
    }
    if let Some(g) = d.galv_gs {
        let name = name_of(
            galv_name(
                cfg,
                &["Galvanized Shot", "Galvanized Aptitude", "Galvanized Savvy"],
            )
            .as_deref(),
            "Galvanized damage per status",
        );
        let per = g.per;
        let gs_static = d.gs_static;
        let gs_per = d.gs_per_galv;
        let mechanics = format!(
            "On kill: +{} direct damage per unique status type on the target per stack, {} s, max {} stacks. Multiplied by the number of unique status types (U) on the target; additive with base damage mods.",
            pct(per, 0),
            fmt_n(g.dur),
            fmt_n(g.max)
        );
        push_stacks(
            &mut rows,
            observed,
            "gsN",
            name,
            Some(g.max),
            vec![Metric::new(
                "Direct damage per unique status type",
                move |n| format!("+{}", pct(z(gs_static + n * gs_per), 0)),
            )],
            mechanics,
        );
    }

    // --- Kill-stack arcanes (Merciless / Deadhead) ---
    if let Some(a) = &cfg.arc {
        let name = name_of(a.name.as_deref(), "Kill-stack arcane");
        let per = a.per;
        let mechanics = format!(
            "On kill{}: +{} base damage per stack (additive with base damage mods), {} s, max {} stacks; stacks decay one at a time.",
            if a.weak_only {
                " (weak-point kills only)"
            } else {
                ""
            },
            pct(per, 0),
            fmt_n(a.dur),
            fmt_n(a.max)
        );
        push_stacks(
            &mut rows,
            observed,
            "arcN",
            name,
            Some(a.max),
            vec![Metric::new("Base damage", move |n| {
                format!("+{}", pct(z(n * per), 0))
            })],
            mechanics,
        );
    }
    if let Some(a) = &cfg.arc_flare {
        let name = name_of(a.name.as_deref(), "Cascadia Flare");
        let per = a.per;
        let mechanics = format!(
            "Each Heat proc adds 1 stack (at most one per shot/tick), shared {} s timer, max {} stacks; +{} base damage per stack (additive with base damage mods).",
            fmt_n(a.dur),
            fmt_n(a.max),
            pct(per, 0)
        );
        push_stacks(
            &mut rows,
            observed,
            "flareStacks",
            name,
            Some(a.max),
            vec![Metric::new("Base damage", move |n| {
                format!("+{}", pct(z(n * per), 0))
            })],
            mechanics,
        );
    }
    if let Some(a) = &cfg.arc_proc_set {
        let fallback = if a.trigger == "Toxin" {
            "Primary Blight"
        } else {
            "Primary Frostbite"
        };
        let name = name_of(a.name.as_deref(), fallback);
        let per_cd = a.per_cd;
        let per_ms = a.per_ms;
        let trigger = a.trigger.clone();
        let cm_static = d.cm_static;
        let cm0 = d.cm0;
        let mechanics = format!(
            "Each {} proc adds 1 stack, shared {} s timer, max {} stacks; +{} critical damage and +{} multishot per stack (additive with crit damage/multishot mods). Multishot shown includes static mods plus this buff's stacks only; other dynamic multishot buffs add on top.",
            trigger,
            fmt_n(a.dur),
            fmt_n(a.cap),
            pct(per_cd, 2),
            pct(per_ms, 2)
        );
        push_stacks(
            &mut rows,
            observed,
            "frostSet",
            name,
            Some(a.cap),
            vec![
                Metric::new("Crit damage", move |n| {
                    format!("{}x", fmt_js(z(cm_static + n * cm0 * per_cd), 2))
                }),
                Metric::new("Multishot", move |n| {
                    ms_at_fmt(p_base_d, ms0_d, ms_allowed, n * per_ms)
                }),
            ],
            mechanics,
        );
    }
    if let Some(a) = &cfg.arc_voltage {
        let name = name_of(a.name.as_deref(), "Conjunction Voltage");
        let per_rl = a.per_rl;
        let per_ms = a.per_ms;
        let mechanics = format!(
            "Each Electricity proc adds 1 stack, shared {} s timer, max {} stacks; +{} multishot and +{} reload speed per stack (additive with multishot/reload mods). Multishot shown includes static mods plus this buff's stacks only; other dynamic multishot buffs add on top.",
            fmt_n(a.dur),
            fmt_n(a.cap),
            pct(per_ms, 1),
            pct(per_rl, 1)
        );
        let mut metrics = vec![
            Metric::new("Multishot", move |n| {
                ms_at_fmt(p_base_d, ms0_d, ms_allowed, n * per_ms)
            }),
            Metric::new("Reload speed", move |n| {
                format!("+{}", pct(z(n * per_rl), 1))
            }),
        ];
        if d.reload_base > 0.0 {
            let rb = d.reload_base;
            let rden = d.reload_denom_base;
            metrics.push(Metric::new("Reload time", move |n| {
                format!("{} s", fmt_js(z(rb / (rden + n * per_rl).max(0.05)), 2))
            }));
        }
        push_stacks(
            &mut rows,
            observed,
            "voltage",
            name,
            Some(a.cap),
            metrics,
            mechanics,
        );
    }
    if let Some(a) = &cfg.arc_crux {
        let name = name_of(a.name.as_deref(), "Primary Crux");
        let per_sc = a.per_sc;
        let per_ammo = a.per_ammo;
        let sc0 = d.sc0;
        let sc_static = d.sc_static_pct;
        let ammo_static = d.ammo_eff_static;
        let mechanics = format!(
            "Each weak-point hit (pellet) adds 1 stack, shared {} s timer, max {} stacks; +{} status chance (additive with status mods) and +{} ammo efficiency per stack (simulator cap +75% ammo efficiency).",
            fmt_n(a.dur),
            fmt_n(a.cap),
            pct(per_sc, 0),
            pct(per_ammo, 0)
        );
        push_stacks(
            &mut rows,
            observed,
            "crux",
            name,
            Some(a.cap),
            vec![
                Metric::new("Status chance", move |n| {
                    pct((sc0 * (1.0 + sc_static + n * per_sc)).max(0.0), 1)
                }),
                Metric::new("Ammo efficiency", move |n| {
                    let v = z((ammo_static + n * per_ammo).min(0.75)).max(0.0);
                    format!("+{}", pct(v, 0))
                }),
            ],
            mechanics,
        );
    }

    // --- Primary Plated Round: tracked value is the additive damage bonus, not a stack count ---
    if let Some(a) = &cfg.arc_plated {
        let full = d
            .arc_plated
            .as_ref()
            .map(|p| p.full)
            .filter(|v| *v != 0.0)
            .unwrap_or(a.full);
        let dur = d
            .arc_plated
            .as_ref()
            .map(|p| p.dur)
            .filter(|v| *v != 0.0)
            .unwrap_or(a.dur);
        let name = name_of(a.name.as_deref(), "Primary Plated Round");
        let mechanics = if full > 0.0 {
            format!(
                "Full reload grants +{} base damage for {} s (additive with base damage mods); partial reloads are not simulated.",
                pct(full, 1),
                fmt_n(if dur > 0.0 { dur } else { 10.0 })
            )
        } else {
            "Requires a reloadable magazine (not bows or battery weapons).".to_string()
        };
        let raw = obs_of(observed, "plated");
        if full <= 0.0 {
            rows.push(BuffReportRow {
                key: "plated".to_string(),
                name,
                head: "inactive".to_string(),
                detail: "No effect on this weapon (needs a non-bow, non-battery magazine)"
                    .to_string(),
                hint: mechanics,
                observed: raw,
                cap: Some(0.0),
                binary: true,
                active: false,
                changed: false,
            });
        } else {
            let o = BuffObserved {
                min: if raw.min > EPS { 1.0 } else { 0.0 },
                max: if raw.max > EPS { 1.0 } else { 0.0 },
            };
            let active = o.max > 0.0;
            let detail = if active {
                format!(
                    "Base damage {}",
                    range(raw.min, raw.max.max(raw.min), |v| format!(
                        "+{}",
                        pct(z(v).max(0.0), 1)
                    ))
                )
            } else {
                format!("Base damage +0% (active: +{})", pct(full, 1))
            };
            let hint = format!(
                "{} Observed across all runs: {}.",
                mechanics,
                binary_head(o)
            );
            rows.push(BuffReportRow {
                key: "plated".to_string(),
                name,
                head: binary_head(o).to_string(),
                detail,
                hint,
                observed: raw,
                cap: Some(1.0),
                binary: true,
                active,
                changed: o.max > o.min,
            });
        }
    }

    // --- Shotgun Chipflip: two independent 5 s binary buffs ---
    if let Some(a) = &cfg.arc_chip {
        let base_name = name_of(a.name.as_deref(), "Shotgun Chipflip");
        let cc_per = a.cc_per;
        let cm_per = a.cm_per;
        let common = format!(
            "Weak Point hits with {}+ pellets in one shot activate Heads for {} s; non-Weak Point hits with {}+ pellets activate Tails for {} s. Both can be active together.",
            fmt_js(a.pellets, 0),
            fmt_n(a.dur),
            fmt_js(a.pellets, 0),
            fmt_n(a.dur)
        );
        let cc_static = d.cc_static;
        let cm_static = d.cm_static;
        push_binary(
            &mut rows,
            observed,
            "chipHeads",
            format!("{} (Heads)", base_name),
            Metric::new("Crit chance", move |on| pct(z(cc_static + on * cc_per), 1)),
            format!(
                "{} Heads: +{} critical chance (additive with critical chance mods).",
                common,
                pct(a.crit_chance, 0)
            ),
            None,
        );
        push_binary(
            &mut rows,
            observed,
            "chipTails",
            format!("{} (Tails)", base_name),
            Metric::new("Crit damage", move |on| {
                format!("{}x", fmt_js(z(cm_static + on * cm_per), 2))
            }),
            format!(
                "{} Tails: +{} critical damage (additive with critical damage mods).",
                common,
                pct(a.crit_damage, 0)
            ),
            None,
        );
    }

    // --- Secondary Enervate: uncapped flat crit stacks that reset after Big Critical Hits ---
    if let Some(a) = &cfg.arc_crit {
        let name = name_of(a.name.as_deref(), "Secondary Enervate");
        let o = obs_of(observed, "enS");
        let bonus = if a.bonus != 0.0 { a.bonus } else { 0.1 };
        let reset = if a.reset != 0 { a.reset } else { 6 };
        let cc_static = d.cc_static;
        let metrics = vec![Metric::new("Crit chance", move |n| {
            pct(z(cc_static + n * bonus), 1)
        })];
        let detail = describe(&metrics, o, None);
        let hint = format!(
            "Each shot that hits adds 1 stack (at most 30 activations/s): +{} flat critical chance per stack (additive with crit mods). No fixed stack cap; stacks reset after {} Big Critical Hits (orange or red crits). Observed across all runs: {}.",
            pct(bonus, 1),
            reset,
            observed_text(o, None, "stacks")
        );
        rows.push(BuffReportRow {
            key: "enS".to_string(),
            name,
            head: format!("{} stacks", range(o.min, o.max, fmt_n)),
            detail,
            hint,
            observed: o,
            cap: None,
            binary: false,
            active: o.max > EPS,
            changed: o.max > o.min + EPS,
        });
    }

    // Reached buffs first (stable order within each group), then configured buffs that never triggered.
    rows.sort_by(|a, b| (b.changed as i32).cmp(&(a.changed as i32)));
    rows
}

/// Shared metric helper mirroring the TS `msAt(extraPct)` closure.
fn ms_at_fmt(p_base: f64, ms0: f64, ms_allowed: bool, extra: f64) -> String {
    let v = z(p_base + if ms_allowed { ms0 * extra } else { 0.0 });
    format!("{}x", fmt_js(v, 2))
}
