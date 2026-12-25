//! Weapon catalogue calculations, search and ranking helpers.

use crate::types::{AttackCalc, Slot, Weapon, WeaponEntry};

pub fn calc(e: &WeaponEntry, slot: Slot) -> AttackCalc {
    let melee = slot == Slot::Melee;
    let cc = e.crit_chance;
    let cm = e.crit_multiplier;
    let crit_eff = 1.0 + cc * (cm - 1.0);
    let total = e.total_damage;
    let ms = if melee { 1.0 } else { e.multishot };
    let sc = e.status_chance;
    let exp_dmg = e.avg_shot_dmg.unwrap_or(total * ms * crit_eff);
    let rate = e.rate(slot);
    let base_shot = if crit_eff > 0.0 {
        exp_dmg / crit_eff
    } else {
        exp_dmg
    };
    let exp_dps = exp_dmg * rate;
    let base_dps = base_shot * rate;
    let procs_shot = e.avg_proc_count.unwrap_or(sc.min(1.0) * ms);
    let mag = if melee { None } else { e.magazine };
    let reload = if melee { None } else { e.reload };
    let ammo_max = if melee { None } else { e.ammo_max };
    let ammo_cost = if e.ammo_cost > 0.0 { e.ammo_cost } else { 1.0 };
    let burst = if melee {
        None
    } else {
        Some(e.burst_dps.unwrap_or(exp_dps))
    };
    let sustained = if melee {
        None
    } else {
        e.sustained_dps.or_else(|| {
            mag.filter(|m| *m > 0.0)
                .map(|m| exp_dmg * m / (m / rate.max(1e-9) + reload.unwrap_or(0.0)))
        })
    };
    let lifetime = if melee {
        None
    } else {
        e.lifetime_damage.or_else(|| {
            ammo_max
                .zip(mag)
                .map(|(ammo, m)| exp_dmg * (ammo + m) / ammo_cost)
        })
    };
    AttackCalc {
        total,
        cc,
        cm,
        sc,
        ms,
        rate,
        reload,
        mag,
        crit_eff,
        exp_dmg,
        base_shot,
        base_dps,
        exp_dps,
        crit_bonus: exp_dps - base_dps,
        procs: procs_shot * rate,
        procs_shot,
        crits: cc.min(1.0) * ms * rate,
        burst,
        sustained,
        mag_dmg: mag.map(|m| exp_dmg * m),
        lifetime,
    }
}

pub fn search<'a>(weapons: &'a [Weapon], query: &str, limit: usize) -> Vec<&'a Weapon> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return weapons.iter().take(limit).collect();
    }
    let mut scored: Vec<(u8, &Weapon)> = Vec::new();
    for w in weapons {
        let n = w.name.to_lowercase();
        let score = if n == q {
            0
        } else if n.starts_with(&q) {
            1
        } else if n.contains(&format!(" {q}")) {
            2
        } else if n.contains(&q) {
            3
        } else {
            continue;
        };
        scored.push((score, w));
    }
    scored.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()))
    });
    scored.into_iter().take(limit).map(|(_, w)| w).collect()
}

pub fn faction_weakness_text(value: f64) -> String {
    format!("{value:+.0}%")
}
