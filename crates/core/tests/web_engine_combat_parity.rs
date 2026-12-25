//! Regression test: the `web_engine::combat` event engine port must match the web fixture
//! `fightSim` snapshot (Strun Wraith, deterministic seed 12345, T=12, 4 runs).

use serde_json::Value;
use warframe_core::web_engine::{WebCatalog, configure, fight_sim};

fn close_to(actual: f64, expected: f64, digits: i32) -> bool {
    if !actual.is_finite() || !expected.is_finite() {
        return actual == expected;
    }
    let tol = 0.5 * 10_f64.powi(-digits);
    (actual - expected).abs() < tol
}

fn fixture() -> Value {
    serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fixtures/engine-parity.json"
    )))
    .expect("fixture json")
}

#[test]
fn web_engine_fight_sim_matches_fixture() {
    let root = fixture();
    let cat = WebCatalog::load_embedded().expect("catalog");
    let enemy = root.get("enemy").cloned().expect("enemy");
    let case = root.get("fightSim").cloned().expect("fightSim");
    let name = case.get("name").and_then(Value::as_str).expect("name");
    let mod_names: Vec<String> = case
        .get("mods")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let mods = cat.mods_by_names(&mod_names).expect("mods");
    let base = cat.prepare_weapon("Primary", name).expect("prepare_weapon");
    let opts = case
        .get("opts")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let cfg = configure(&base, &mods, &opts);

    let t = case.get("T").and_then(Value::as_f64).expect("T");
    let runs = case.get("runs").and_then(Value::as_u64).expect("runs") as usize;
    let seed = case.get("seed").and_then(Value::as_u64).expect("seed") as u32;
    let env = serde_json::json!({ "T": t });

    let res = fight_sim(&cfg, &enemy, &env, runs, seed);
    let exp = case.get("expected").expect("expected");

    let exp_mean = exp.get("mean").and_then(Value::as_array).expect("mean");
    assert_eq!(
        res.mean.len(),
        exp_mean.len(),
        "mean length: actual={:?} expected={:?}",
        res.mean,
        exp_mean
    );
    for (i, ev) in exp_mean.iter().enumerate() {
        let expected = ev.as_f64().expect("mean value");
        assert!(
            close_to(res.mean[i], expected, 12),
            "mean[{i}]: actual={} expected={} diff={:.3e}",
            res.mean[i],
            expected,
            res.mean[i] - expected
        );
    }

    let exp_kills = exp.get("kills").and_then(Value::as_f64).expect("kills");
    assert!(
        close_to(res.kills, exp_kills, 12),
        "kills: actual={} expected={}",
        res.kills,
        exp_kills
    );

    let exp_procs = exp.get("procs").and_then(Value::as_object).expect("procs");
    assert_eq!(
        res.procs.len(),
        exp_procs.len(),
        "proc keys: actual={:?} expected={:?}",
        res.procs,
        exp_procs
    );
    for (k, ev) in exp_procs {
        let expected = ev.as_f64().expect("proc value");
        let actual = *res.procs.get(k).unwrap_or_else(|| {
            panic!(
                "missing proc {k}: actual={:?} expected={:?}",
                res.procs, exp_procs
            )
        });
        assert!(
            close_to(actual, expected, 12),
            "proc {k}: actual={} expected={} diff={:.3e}",
            actual,
            expected,
            actual - expected
        );
    }
}
