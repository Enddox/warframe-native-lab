//! Parity audit against the webapp engine fixture. Prints gaps; does not gate yet.
//! Run: cargo run --release -p warframe-core --example parity_audit

use serde_json::Value;
use warframe_core::build::BuildOptions;
use warframe_core::build::configure;
use warframe_core::enemy::EnemyConfig;
use warframe_core::{DataStore, EnemyStats, Slot, evaluate_analytic};

fn main() -> Result<(), String> {
    let data = DataStore::load_embedded()?;
    let root: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fixtures/engine-parity.json"
    )))
    .map_err(|e| e.to_string())?;
    let enemy_v = root.get("enemy").cloned().unwrap_or(Value::Null);
    let enemy_cfg = EnemyConfig::default_enemy(&data);
    let mut enemy = EnemyStats::from_config(&data, &enemy_cfg);
    enemy.health = enemy_v
        .get("health")
        .and_then(Value::as_f64)
        .unwrap_or(enemy.health);
    enemy.shield = enemy_v.get("shield").and_then(Value::as_f64).unwrap_or(0.0);
    enemy.armor = enemy_v.get("armor").and_then(Value::as_f64).unwrap_or(0.0);
    enemy.overguard = enemy_v
        .get("overguard")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    enemy.level = enemy_v.get("level").and_then(Value::as_f64).unwrap_or(60.0) as u32;
    enemy.weak_mult = enemy_v
        .get("weakMult")
        .and_then(Value::as_f64)
        .unwrap_or(3.0);
    enemy.pool = enemy.health + enemy.shield + enemy.overguard;
    if let Some(mods) = enemy_v.get("mods").and_then(Value::as_object) {
        for (k, v) in mods {
            if let Some(i) = warframe_core::types::type_index(k) {
                enemy.mods.0[i] = v.as_f64().unwrap_or(1.0);
            }
        }
    }

    let cases = root
        .get("engineCases")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    println!("PARITY AUDIT vs web fixture (engineCases):");
    for (idx, c) in cases.iter().enumerate() {
        let name = c.get("name").and_then(Value::as_str).unwrap_or("");
        let Some((slot, weapon)) = Slot::all()
            .into_iter()
            .find_map(|s| data.weapon(s, name).map(|w| (s, w)))
        else {
            println!("case {} {}: weapon not found", idx + 1, name);
            continue;
        };
        let mod_names: Vec<String> = c
            .get("mods")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let mods: Vec<_> = mod_names
            .iter()
            .filter_map(|n| data.mods.all.iter().find(|m| &m.name == n).cloned())
            .collect();
        let opts_v = c.get("opts").cloned().unwrap_or(Value::Null);
        let mut opts = BuildOptions::default();
        if let Some(v) = opts_v.get("evoRl").and_then(Value::as_f64) {
            opts.evo_rl_override = v;
        }
        let cfg = configure(&data, weapon, 0, &mods, None, &opts);
        let an = evaluate_analytic(&cfg, &enemy);
        let exp = c.get("expected").cloned().unwrap_or(Value::Null);
        let exp_f = |k: &str| exp.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
        let rel = |a: f64, b: f64| {
            if b.is_finite() && b != 0.0 {
                (a / b - 1.0) * 100.0
            } else {
                f64::NAN
            }
        };
        println!(
            "{}. {} [{}] mods={}",
            idx + 1,
            name,
            slot.label(),
            mods.len()
        );
        println!(
            "   lam {:>9.4} vs {:>9.4} ({:+.1}%) | rate {:>7.3} vs {:>7.3} ({:+.1}%) | crit {:>6.3} vs {:>6.3} ({:+.1}%)",
            cfg.h * cfg.sc,
            exp_f("lam"),
            rel(cfg.h * cfg.sc, exp_f("lam")),
            cfg.fire_rate,
            exp_f("rate"),
            rel(cfg.fire_rate, exp_f("rate")),
            cfg.crit_expectation(0.0, 0),
            exp_f("baseCritEff"),
            rel(cfg.crit_expectation(0.0, 0), exp_f("baseCritEff")),
        );
        println!(
            "   dps {:>9.1} vs {:>9.1} ({:+.1}%) | direct {:>8.1} vs {:>8.1} ({:+.1}%) | dot {:>8.1} vs {:>8.1} ({:+.1}%)",
            an.dps,
            exp_f("dps"),
            rel(an.dps, exp_f("dps")),
            an.direct,
            exp_f("direct"),
            rel(an.direct, exp_f("direct")),
            an.dot,
            exp_f("dot"),
            rel(an.dot, exp_f("dot")),
        );
        let _ = opts_v;
    }
    Ok(())
}
