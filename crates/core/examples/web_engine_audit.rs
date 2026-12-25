//! Audits the new `warframe_core::web_engine` port against the 5 webapp `engineCases`.
//! Run: cargo run --release -p warframe-core --example web_engine_audit

use serde_json::Value;
use warframe_core::web_engine::{WebCatalog, configure, engage, evaluate, prepare};

fn close_to(actual: f64, expected: f64, digits: i32) -> bool {
    if !actual.is_finite() || !expected.is_finite() {
        return actual == expected;
    }
    let tol = 0.5 * 10_f64.powi(-digits);
    (actual - expected).abs() < tol
}

fn merge_fixture_opts(arcane: &Value, extra: &Value) -> Value {
    let mut opts = serde_json::json!({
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

fn main() -> Result<(), String> {
    let root: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fixtures/engine-parity.json"
    )))
    .map_err(|e| e.to_string())?;
    let cat = WebCatalog::load_embedded()?;
    let enemy = root.get("enemy").cloned().ok_or("missing enemy")?;
    let enemy_armor = enemy.get("armor").and_then(Value::as_f64).unwrap_or(0.0);
    let cases = root
        .get("engineCases")
        .and_then(Value::as_array)
        .cloned()
        .ok_or("missing engineCases")?;

    // Also verify calc() parity with the fixture's four representative weapons.
    if let Some(weapons) = root.get("weapons").and_then(Value::as_array) {
        for w in weapons {
            let name = w.get("name").and_then(Value::as_str).unwrap_or("");
            let key = w.get("key").and_then(Value::as_str).unwrap_or("");
            let slot = key.split('|').next().unwrap_or("");
            let calc = cat
                .calculate(slot, name)
                .ok_or_else(|| format!("weapon not found for calc: {slot}|{name}"))?;
            let expected = w.get("m").cloned().unwrap_or(Value::Null);
            if let (Some(a), Some(b)) = (calc.as_object(), expected.as_object()) {
                for (k, ev) in b {
                    let av = a.get(k).and_then(Value::as_f64);
                    let evf = ev.as_f64();
                    let ok = match (av, evf) {
                        (None, None) => true,
                        (Some(x), Some(y)) => close_to(x, y, 12),
                        _ => false,
                    };
                    if !ok {
                        return Err(format!(
                            "calc mismatch {slot}|{name} {k}: {av:?} vs {evf:?}"
                        ));
                    }
                }
            }
        }
    }

    let mut failures = 0usize;
    let mut rows: Vec<(String, String, f64, f64, i32)> = Vec::new();
    for (idx, c) in cases.iter().enumerate() {
        let name = c.get("name").and_then(Value::as_str).unwrap_or("");
        let slot = ["Primary", "Secondary", "Melee"]
            .into_iter()
            .find(|s| cat.weapon_entry(s, name).is_some())
            .ok_or_else(|| format!("weapon not found: {name}"))?;
        let entry = cat.weapon_entry(slot, name).ok_or("entry")?;
        let m = cat.calculate(slot, name).ok_or("calc")?;
        let base = prepare(&entry, &m, slot);
        let mod_names: Vec<String> = c
            .get("mods")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let mods = cat.mods_by_names(&mod_names)?;
        let arcane = c.get("arcane").cloned().unwrap_or(Value::Null);
        let extra = c
            .get("opts")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let opts = merge_fixture_opts(&arcane, &extra);
        let cfg = configure(&base, &mods, &opts);
        let ev = engage(&cfg, &enemy, &serde_json::json!({ "T": 60.0 }));
        let an = evaluate(
            &cfg,
            &serde_json::json!({ "armor": enemy_armor, "T": 60.0, "steps": 48.0, "detail": true }),
        );
        let exp = c.get("expected").cloned().unwrap_or(Value::Null);
        let exp_f = |k: &str| exp.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
        let mut check = |label: &str, actual: f64, expected: f64, digits: i32| {
            let ok = close_to(actual, expected, digits);
            if !ok {
                failures += 1;
            }
            rows.push((
                format!("case {} {}", idx + 1, name),
                label.to_string(),
                actual,
                expected,
                digits,
            ));
            if !ok {
                println!(
                    "FAIL case {} {} {label}: actual={actual:.15} expected={expected:.15} diff={:.3e}",
                    idx + 1,
                    name,
                    actual - expected
                );
            }
        };
        check("lam", cfg.lam, exp_f("lam"), 12);
        check("rate", cfg.rate, exp_f("rate"), 12);
        check("baseCritEff", cfg.base_crit_eff, exp_f("baseCritEff"), 12);
        check("ttk", ev.ttk, exp_f("ttk"), 9);
        check("engageRate", ev.rate, exp_f("engageRate"), 12);
        check("dps", an.dps, exp_f("dps"), 9);
        check("direct", an.direct, exp_f("direct"), 9);
        check("dot", an.dot, exp_f("dot"), 9);
        println!(
            "case {} {}: lam={:.12} rate={:.12} crit={:.12} ttk={:.12} engageRate={:.12} dps={:.12} direct={:.12} dot={:.12}",
            idx + 1,
            name,
            cfg.lam,
            cfg.rate,
            cfg.base_crit_eff,
            ev.ttk,
            ev.rate,
            an.dps,
            an.direct,
            an.dot
        );
    }
    if failures > 0 {
        return Err(format!("{failures} parity checks failed"));
    }
    println!(
        "web_engine audit OK: {} cases, {} checks, all matching (beCloseTo 12/9 digits)",
        cases.len(),
        rows.len()
    );
    Ok(())
}
