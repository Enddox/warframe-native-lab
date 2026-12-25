//! Regression test: the new `web_engine` analytical port must match the 5 web fixture cases.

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

fn fixture() -> Value {
    serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fixtures/engine-parity.json"
    )))
    .expect("fixture json")
}

#[test]
fn web_engine_matches_the_five_engine_cases() {
    let root = fixture();
    let cat = WebCatalog::load_embedded().expect("catalog");
    let enemy = root.get("enemy").cloned().expect("enemy");
    let enemy_armor = enemy.get("armor").and_then(Value::as_f64).unwrap_or(0.0);
    let cases = root
        .get("engineCases")
        .and_then(Value::as_array)
        .expect("engineCases");
    assert_eq!(cases.len(), 5);

    for (idx, c) in cases.iter().enumerate() {
        let name = c.get("name").and_then(Value::as_str).unwrap_or("");
        let slot = ["Primary", "Secondary", "Melee"]
            .into_iter()
            .find(|s| cat.weapon_entry(s, name).is_some())
            .unwrap_or_else(|| panic!("weapon not found: {name}"));
        let entry = cat.weapon_entry(slot, name).unwrap();
        let m = cat.calculate(slot, name).unwrap();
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
        let mods = cat.mods_by_names(&mod_names).expect("mods");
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
        let exp = c.get("expected").cloned().expect("expected");
        let exp_f = |k: &str| exp.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);

        let checks: [(&str, f64, f64, i32); 8] = [
            ("lam", cfg.lam, exp_f("lam"), 12),
            ("rate", cfg.rate, exp_f("rate"), 12),
            ("baseCritEff", cfg.base_crit_eff, exp_f("baseCritEff"), 12),
            ("ttk", ev.ttk, exp_f("ttk"), 9),
            ("engageRate", ev.rate, exp_f("engageRate"), 12),
            ("dps", an.dps, exp_f("dps"), 9),
            ("direct", an.direct, exp_f("direct"), 9),
            ("dot", an.dot, exp_f("dot"), 9),
        ];
        for (label, actual, expected, digits) in checks {
            assert!(
                close_to(actual, expected, digits),
                "case {} ({name}) {label}: actual={actual:.15} expected={expected:.15} diff={:.3e}",
                idx + 1,
                actual - expected
            );
        }
    }
}
