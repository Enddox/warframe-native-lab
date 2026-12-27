//! Parity tests for the Phase 3 port of the web optimizer/model layer:
//! precision ranking, marginal paired studies, verdict/compare helpers, Incarnon/arcane/forced mod
//! model helpers, dynamic buff report and the precision-first optimizer (Skana + Pressure Point).

use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use warframe_core::web_engine::WebCatalog;
use warframe_core::web_engine::buff_report::dynamic_buff_report;
use warframe_core::web_engine::combat::{fight_sim, run_fight_sim};
use warframe_core::web_engine::compare::{
    WinnerKind, empty_compare_riven, riven_has_stats, verdict_of,
};
use warframe_core::web_engine::marginal::{
    MarginalEstimate, MarginalProgress, MarginalRunOutput, MarginalStudyOptions, MarginalVariant,
    marginal_tolerance, paired_gain, run_marginal_study, run_marginal_study_with, steady_summary,
};
use warframe_core::web_engine::model::{
    Budget, BuildState, Enumerator, RivenState, analyze, apply_incarnon, binom, conflicts, context,
    current_arcane, elem_count, finish, forced_mod_options, fx_text, optimize, riven_mod,
    run_exhaustive,
};
use warframe_core::web_engine::precision::{
    McCandidate, McRaceOptions, horizon_for_rate, race_monte_carlo,
};
use warframe_core::web_engine::sim::{Config, PreparedBase, configure};

fn close_to(a: f64, b: f64, digits: i32) -> bool {
    if !a.is_finite() || !b.is_finite() {
        return a == b;
    }
    let tol = 0.5 * 10_f64.powi(-digits);
    (a - b).abs() < tol
}

fn synth_base(o: &[(&str, f64)], melee: bool, primary: bool) -> PreparedBase {
    let mut share = [0.0f64; 18];
    share[warframe_core::web_engine::sim::ti("Impact")] = 1.0;
    let mut b = PreparedBase {
        b0: 0.0,
        share,
        ms0: 1.0,
        cc0: 0.0,
        cm0: 1.0,
        sc0: 0.0,
        rate0: 1.0,
        mag0: None,
        reload0: None,
        melee,
        primary,
        is_bow: false,
        battery: false,
        beam: None,
        ammo_base: 1.0,
        no_mag_bonus: false,
        galvanic_reload: 0.0,
    };
    for (k, v) in o {
        match *k {
            "B0" => b.b0 = *v,
            "ms0" => b.ms0 = *v,
            "cc0" => b.cc0 = *v,
            "cm0" => b.cm0 = *v,
            "sc0" => b.sc0 = *v,
            "rate0" => b.rate0 = *v,
            "mag0" => b.mag0 = Some(*v),
            "reload0" => b.reload0 = Some(*v),
            _ => {}
        }
    }
    b
}

fn cfg_for(b0: f64) -> Config {
    let base = synth_base(&[("B0", b0)], true, false);
    configure(&base, &[], &json!({}))
}

fn enemy_health(health: f64) -> Value {
    json!({
        "overguard": 0, "shield": 0, "health": health, "armor": 0,
        "mods": {}, "bonusGroup": null, "weakMult": 3, "level": 1,
    })
}

/* ---------- precisionRanking.test.ts ---------- */

#[test]
fn precision_horizon_for_rate() {
    assert_eq!(horizon_for_rate(1.0), 60.0);
    assert_eq!(horizon_for_rate(0.5), 60.0);
    assert_eq!(horizon_for_rate(0.2), 180.0);
    assert_eq!(horizon_for_rate(0.11), 300.0);
    assert_eq!(horizon_for_rate(0.0), 300.0);
    assert_eq!(horizon_for_rate(f64::INFINITY), 300.0);
}

#[test]
fn precision_exposes_steady_state_samples_after_warmup_kills() {
    let cfg = cfg_for(100.0);
    let e = enemy_health(250.0);
    let sim = fight_sim(
        &cfg,
        &e,
        &json!({"T": 60, "warmupKills": 5, "trace": false}),
        4,
        7,
    );
    assert_eq!(sim.steady_samples.len(), 4);
    assert_eq!(sim.runs, 4);
    assert!(sim.trace.is_none());
    let st = sim.steady_ttk.expect("steady ttk");
    assert!(st > 2.9 && st < 3.1, "steady ttk = {st}");
    assert!(close_to(sim.steady_rate, 1.0 / st, 12));
    let plain = fight_sim(&cfg, &e, &json!({"T": 60, "trace": false}), 2, 7);
    assert!(plain.ttk.is_some());
    assert_eq!(plain.steady_samples.len(), 2);
    assert!(plain.steady_ttk.is_some());
}

#[test]
fn precision_races_faster_configs_first() {
    let e = enemy_health(150.0);
    let fast = cfg_for(100.0);
    let mid = cfg_for(60.0);
    let slow = cfg_for(20.0);
    let cands = vec![
        McCandidate {
            id: 0,
            cfg: slow,
            t: Some(60.0),
        },
        McCandidate {
            id: 1,
            cfg: fast,
            t: Some(60.0),
        },
        McCandidate {
            id: 2,
            cfg: mid,
            t: Some(60.0),
        },
    ];
    let opts = McRaceOptions {
        enemy: &e,
        env: None,
        initial_runs: Some(12),
        batch_runs: Some(12),
        max_runs: Some(48),
        warmup_kills: Some(5.0),
        z: None,
        seed: Some(3),
        t: None,
    };
    let race = race_monte_carlo(&cands, &opts);
    let ids: Vec<usize> = race.iter().map(|r| r.id).collect();
    assert_eq!(ids, vec![1, 2, 0]);
    // Exact web snapshot for this synthetic race (seed 3, initial/batch 12, max 48).
    assert_eq!(race[0].mean, 2.0);
    assert_eq!(race[0].sd, 0.0);
    assert_eq!(race[0].se, 0.0);
    assert_eq!(race[0].runs, 48);
    assert_eq!(race[1].mean, 3.0);
    assert_eq!(race[1].runs, 48);
    assert_eq!(race[2].mean, 8.0);
    assert_eq!(race[2].runs, 48);
    assert!(close_to(race[0].rate, 0.5, 12));
    assert!(close_to(race[1].rate, 1.0 / 3.0, 12));
    assert!(close_to(race[2].rate, 0.125, 12));
    assert!(race[0].mean < race[1].mean);
    assert!(race[1].mean < race[2].mean);
    for r in &race {
        assert!(r.runs <= 48 && r.runs >= 12, "runs = {}", r.runs);
        assert!(r.finite);
    }
}

#[test]
fn precision_stops_early_for_identical_candidates() {
    let e = enemy_health(150.0);
    let cfg = cfg_for(100.0);
    let cands = vec![
        McCandidate {
            id: 0,
            cfg: cfg.clone(),
            t: Some(60.0),
        },
        McCandidate {
            id: 1,
            cfg,
            t: Some(60.0),
        },
    ];
    let opts = McRaceOptions {
        enemy: &e,
        env: None,
        initial_runs: Some(24),
        batch_runs: Some(24),
        max_runs: Some(96),
        warmup_kills: Some(5.0),
        z: None,
        seed: Some(1),
        t: None,
    };
    let race = race_monte_carlo(&cands, &opts);
    assert_eq!(race.len(), 2);
    assert!(race.iter().all(|r| r.runs == 24));
    assert!(close_to(race[0].mean, 2.0, 12));
    assert!(close_to(race[1].mean, 2.0, 12));
    assert!(close_to(race[0].mean, race[1].mean, 12));
}

#[test]
fn precision_respects_run_cap_and_reports_finite_rates() {
    let e = enemy_health(150.0);
    let cands = vec![McCandidate {
        id: 0,
        cfg: cfg_for(100.0),
        t: Some(60.0),
    }];
    let opts = McRaceOptions {
        enemy: &e,
        env: None,
        initial_runs: Some(60),
        batch_runs: Some(24),
        max_runs: Some(72),
        warmup_kills: Some(5.0),
        z: None,
        seed: Some(2),
        t: None,
    };
    let race = race_monte_carlo(&cands, &opts);
    assert_eq!(race[0].runs, 60);
    assert_eq!(race[0].mean, 2.0);
    assert!(race[0].finite);
    assert!(close_to(race[0].rate, 1.0 / race[0].mean, 12));
}

/* ---------- marginal.test.ts ---------- */

fn est(
    gain: Option<f64>,
    ci: Option<f64>,
    extra: Option<(usize, usize, usize)>,
) -> MarginalEstimate {
    let (valid, missing_full, missing_variant) =
        extra.unwrap_or((if gain.is_none() { 0 } else { 48 }, 0, 0));
    MarginalEstimate {
        gain,
        ci,
        runs: 48,
        valid,
        missing_full,
        missing_variant,
        converged: true,
        at_max: false,
    }
}

#[test]
fn marginal_paired_gain_mean_ci_and_missing_runs() {
    let g = paired_gain(
        &[Some(2.0), Some(2.0), Some(2.0), Some(2.0)],
        &[Some(3.0), Some(4.0), Some(2.0), Some(3.0)],
    );
    assert_eq!(g.valid, 4);
    assert_eq!(g.runs, 4);
    assert!(close_to(g.gain.unwrap(), 50.0, 12));
    // ratios: 0.5, 1, 0, 0.5 -> sample sd 0.408248, se 0.204124, 95% half-width 40.0 pp
    assert!(close_to(g.ci.unwrap(), 40.0081, 3));
    assert!(paired_gain(&[Some(1.0)], &[Some(2.0)]).ci.is_none());
    let g2 = paired_gain(
        &[Some(1.0), Some(0.0), Some(1.0), Some(1.0)],
        &[Some(2.0), Some(2.0), None, Some(3.0)],
    );
    assert_eq!(
        (g2.runs, g2.valid, g2.missing_full, g2.missing_variant),
        (4, 2, 1, 1)
    );
    let none = paired_gain(&[None, Some(1.0)], &[Some(1.0), None]);
    assert_eq!(
        (
            none.gain,
            none.ci,
            none.valid,
            none.missing_full,
            none.missing_variant
        ),
        (None, None, 0, 1, 1)
    );
}

#[test]
fn marginal_tolerance_floor_and_relative() {
    assert!(close_to(marginal_tolerance(10.0, 0.5, 0.02), 0.5, 12));
    assert!(close_to(marginal_tolerance(100.0, 0.5, 0.02), 2.0, 12));
    assert!(close_to(marginal_tolerance(-200.0, 0.5, 0.02), 4.0, 12));
    assert!(close_to(marginal_tolerance(30.0, 1.0, 0.01), 1.0, 12));
}

fn marker_cfg(rate: f64) -> Config {
    let mut c = cfg_for(10.0);
    c.rate = rate;
    c
}

fn synthetic_output(values: Vec<f64>) -> MarginalRunOutput {
    MarginalRunOutput {
        per_run: Some(values.iter().map(|v| Some(*v)).collect()),
        samples: values,
    }
}

#[test]
fn marginal_stops_after_initial_batch_when_ci_meets_tolerance() {
    let full = marker_cfg(1.0);
    let without = marker_cfg(2.0);
    let calls: Rc<RefCell<Vec<(u8, usize, u32)>>> = Rc::new(RefCell::new(Vec::new()));
    let yields = Rc::new(RefCell::new(0usize));
    let progress: Rc<RefCell<Vec<MarginalProgress>>> = Rc::new(RefCell::new(Vec::new()));
    let opts = MarginalStudyOptions {
        full_cfg: &full,
        enemy: &enemy_health(100.0),
        env: None,
        variants: vec![MarginalVariant {
            key: "mod".into(),
            cfg: without,
        }],
        t: 60.0,
        warmup_kills: None,
        initial_runs: Some(4.0),
        batch_runs: Some(2.0),
        max_runs: Some(8.0),
        seed: Some(1),
        abs_tol: None,
        rel_tol: None,
    };
    let res = {
        let calls = calls.clone();
        let yields = yields.clone();
        let progress = progress.clone();
        run_marginal_study_with(
            &opts,
            move |cfg, _e, _env, runs, seed| {
                let id = if cfg.rate == 1.0 { 0 } else { 1 };
                calls.borrow_mut().push((id, runs, seed));
                let v = if id == 0 { 2.0 } else { 3.0 };
                synthetic_output(vec![v; runs])
            },
            move || *yields.borrow_mut() += 1,
            move |_e, p| progress.borrow_mut().push(p),
            |_s| {},
            || false,
        )
    }
    .expect("study");
    let m = res.get("mod").expect("mod estimate");
    assert!(close_to(m.gain.unwrap(), 50.0, 12));
    assert!(close_to(m.ci.unwrap(), 0.0, 12));
    assert!(m.converged);
    assert!(!m.at_max);
    assert_eq!(m.runs, 4);
    assert_eq!(&*calls.borrow(), &[(0, 4, 1), (1, 4, 1)]);
    assert!(*yields.borrow() > 0);
    assert_eq!(
        &*progress.borrow(),
        &[MarginalProgress {
            full_runs: 4,
            done: true
        }]
    );
}

#[test]
fn marginal_batches_with_shared_seed_offsets_until_max() {
    let full = marker_cfg(1.0);
    let without = marker_cfg(2.0);
    let logs: Rc<RefCell<Vec<(u8, usize, u32)>>> = Rc::new(RefCell::new(Vec::new()));
    let envs: Rc<RefCell<Vec<Value>>> = Rc::new(RefCell::new(Vec::new()));
    let progress: Rc<RefCell<Vec<MarginalProgress>>> = Rc::new(RefCell::new(Vec::new()));
    let opts = MarginalStudyOptions {
        full_cfg: &full,
        enemy: &enemy_health(100.0),
        env: None,
        variants: vec![MarginalVariant {
            key: "mod".into(),
            cfg: without,
        }],
        t: 90.0,
        warmup_kills: Some(3.0),
        initial_runs: Some(4.0),
        batch_runs: Some(2.0),
        max_runs: Some(8.0),
        seed: Some(1),
        abs_tol: Some(0.0),
        rel_tol: Some(0.0),
    };
    let res = {
        let logs = logs.clone();
        let envs = envs.clone();
        let progress = progress.clone();
        run_marginal_study_with(
            &opts,
            move |cfg, _e, env, runs, seed| {
                let id = if cfg.rate == 1.0 { 0 } else { 1 };
                logs.borrow_mut().push((id, runs, seed));
                envs.borrow_mut().push(env.clone());
                let start = (((seed.wrapping_sub(1)) as f64) / 7919.0).round() as usize;
                let mut values = Vec::with_capacity(runs);
                for j in 0..runs {
                    let i = start + j;
                    if id == 0 {
                        values.push(2.0);
                    } else {
                        values.push(2.0 * (1.0 + if i % 2 == 1 { 0.42 } else { 0.17 }));
                    }
                }
                synthetic_output(values)
            },
            || {},
            move |_e, p| progress.borrow_mut().push(p),
            |_s| {},
            || false,
        )
    }
    .expect("study");
    let m = res.get("mod").unwrap();
    assert!(m.at_max);
    assert!(!m.converged);
    assert_eq!(m.runs, 8);
    assert_eq!(m.valid, 8);
    let off4 = 1u64.wrapping_add(4 * 7919) as u32;
    let off6 = 1u64.wrapping_add(6 * 7919) as u32;
    assert_eq!(
        &*logs.borrow(),
        &[
            (0, 4, 1),
            (1, 4, 1),
            (0, 2, off4),
            (1, 2, off4),
            (0, 2, off6),
            (1, 2, off6),
        ]
    );
    for env in envs.borrow().iter() {
        assert_eq!(env.get("T").and_then(Value::as_f64), Some(90.0));
        assert_eq!(env.get("warmupKills").and_then(Value::as_f64), Some(3.0));
        assert_eq!(env.get("trace"), Some(&Value::Bool(false)));
        assert_eq!(env.get("shieldMech"), None);
    }
    let full_runs: Vec<usize> = progress.borrow().iter().map(|p| p.full_runs).collect();
    let done: Vec<bool> = progress.borrow().iter().map(|p| p.done).collect();
    assert_eq!(full_runs, vec![4, 6, 8]);
    assert_eq!(done, vec![false, false, true]);
}

#[test]
fn marginal_stops_variant_while_other_keeps_refining() {
    let full = marker_cfg(1.0);
    let steady = marker_cfg(2.0);
    let noisy = marker_cfg(3.0);
    let logs: Rc<RefCell<Vec<(u8, usize, u32)>>> = Rc::new(RefCell::new(Vec::new()));
    let progress: Rc<RefCell<Vec<BTreeMap<String, MarginalEstimate>>>> =
        Rc::new(RefCell::new(Vec::new()));
    let opts = MarginalStudyOptions {
        full_cfg: &full,
        enemy: &enemy_health(100.0),
        env: None,
        variants: vec![
            MarginalVariant {
                key: "steady".into(),
                cfg: steady,
            },
            MarginalVariant {
                key: "noisy".into(),
                cfg: noisy,
            },
        ],
        t: 60.0,
        warmup_kills: None,
        initial_runs: Some(4.0),
        batch_runs: Some(2.0),
        max_runs: Some(8.0),
        seed: Some(1),
        abs_tol: Some(0.0),
        rel_tol: Some(0.0),
    };
    let res = {
        let logs = logs.clone();
        let progress = progress.clone();
        run_marginal_study_with(
            &opts,
            move |cfg, _e, _env, runs, seed| {
                let id = if cfg.rate == 1.0 {
                    0
                } else if cfg.rate == 2.0 {
                    1
                } else {
                    2
                };
                logs.borrow_mut().push((id, runs, seed));
                let start = (((seed.wrapping_sub(1)) as f64) / 7919.0).round() as usize;
                let mut values = Vec::with_capacity(runs);
                for j in 0..runs {
                    let i = start + j;
                    if id == 0 {
                        values.push(2.0);
                    } else if id == 1 {
                        values.push(3.0);
                    } else {
                        values.push(2.0 * (1.0 + if i % 2 == 1 { 0.42 } else { 0.17 }));
                    }
                }
                synthetic_output(values)
            },
            || {},
            move |e, _p| progress.borrow_mut().push(e.clone()),
            |_s| {},
            || false,
        )
    }
    .expect("study");
    let s = res.get("steady").unwrap();
    let n = res.get("noisy").unwrap();
    assert!(s.converged && !s.at_max && s.runs == 4);
    assert!(!n.converged && n.at_max && n.runs == 8);
    let logs_ref = logs.borrow();
    assert_eq!(logs_ref.iter().filter(|l| l.0 == 1).count(), 1);
    assert_eq!(logs_ref.iter().filter(|l| l.0 == 2).count(), 3);
    assert_eq!(res.get("steady").unwrap().runs, 4);
    let last = progress.borrow().last().cloned().unwrap();
    assert_eq!(last.get("steady").unwrap().runs, 4);
}

#[test]
fn marginal_honours_cancellation() {
    let full = marker_cfg(1.0);
    let without = marker_cfg(2.0);
    let opts = MarginalStudyOptions {
        full_cfg: &full,
        enemy: &enemy_health(100.0),
        env: None,
        variants: vec![MarginalVariant {
            key: "mod".into(),
            cfg: without,
        }],
        t: 60.0,
        warmup_kills: None,
        initial_runs: Some(4.0),
        batch_runs: Some(2.0),
        max_runs: Some(4.0),
        seed: Some(1),
        abs_tol: None,
        rel_tol: None,
    };
    let called = Rc::new(RefCell::new(0usize));
    {
        let called = called.clone();
        let r = run_marginal_study_with(
            &opts,
            move |_c, _e, _env, runs, _seed| {
                *called.borrow_mut() += 1;
                synthetic_output(vec![2.0; runs])
            },
            || {},
            |_e, _p| {},
            |_s| {},
            || true,
        );
        assert!(r.is_none());
    }
    assert_eq!(*called.borrow(), 0);

    let called2 = Rc::new(RefCell::new(0usize));
    let c2 = called2.clone();
    let c2_check = called2.clone();
    let r2 = run_marginal_study_with(
        &opts,
        move |_c, _e, _env, runs, _seed| {
            *c2.borrow_mut() += 1;
            synthetic_output(vec![2.0; runs])
        },
        || {},
        |_e, _p| {},
        |_s| {},
        move || *c2_check.borrow() >= 1,
    );
    assert!(r2.is_none());
    assert_eq!(*called2.borrow(), 1);
}

#[test]
fn marginal_summarizes_dps_and_exposes_full_samples() {
    let sum = steady_summary(&[Some(2.0), Some(4.0), None, Some(3.0)], 90.0);
    assert_eq!(sum.valid, 3);
    assert_eq!(sum.runs, 4);
    assert!(close_to(sum.ttk.unwrap(), 3.0, 12));
    assert!(close_to(sum.dps.unwrap(), 30.0, 12));
    assert!(close_to(sum.kpm.unwrap(), 20.0, 12));
    let empty = steady_summary(&[None, None], 90.0);
    assert_eq!(
        (empty.valid, empty.ttk, empty.dps, empty.kpm),
        (0, None, None, None)
    );

    let full = marker_cfg(1.0);
    let variant = marker_cfg(2.0);
    let full_calls = Rc::new(RefCell::new(0usize));
    let captured = Rc::new(RefCell::new(Vec::<Option<f64>>::new()));
    let opts = MarginalStudyOptions {
        full_cfg: &full,
        enemy: &enemy_health(100.0),
        env: None,
        variants: vec![MarginalVariant {
            key: "mod".into(),
            cfg: variant,
        }],
        t: 60.0,
        warmup_kills: None,
        initial_runs: Some(4.0),
        batch_runs: Some(2.0),
        max_runs: Some(8.0),
        seed: Some(1),
        abs_tol: Some(0.0),
        rel_tol: Some(0.0),
    };
    let res = {
        let full_calls = full_calls.clone();
        let captured = captured.clone();
        run_marginal_study_with(
            &opts,
            move |cfg, _e, _env, runs, seed| {
                let id = if cfg.rate == 1.0 {
                    *full_calls.borrow_mut() += 1;
                    0
                } else {
                    1
                };
                let start = (((seed.wrapping_sub(1)) as f64) / 7919.0).round() as usize;
                let mut values = Vec::with_capacity(runs);
                for j in 0..runs {
                    let i = start + j;
                    if id == 0 {
                        values.push(2.0);
                    } else {
                        values.push(2.0 * (1.0 + if i % 2 == 1 { 0.42 } else { 0.17 }));
                    }
                }
                synthetic_output(values)
            },
            || {},
            |_e, _p| {},
            move |s| *captured.borrow_mut() = s.to_vec(),
            || false,
        )
    };
    assert!(res.is_some());
    assert_eq!(*full_calls.borrow(), 3);
    assert_eq!(&*captured.borrow(), &[Some(2.0); 8]);
}

#[test]
fn marginal_real_engine_positive_gain_for_damage_mod() {
    let b = synth_base(&[("B0", 10.0), ("rate0", 4.0)], false, true);
    let plain = configure(&b, &[], &json!({}));
    let boosted = configure(
        &b,
        &[json!({"name": "Damage test", "dmg": 1.0})],
        &json!({}),
    );
    let enemy = enemy_health(100.0);
    let sim = run_fight_sim(
        &boosted,
        &enemy,
        &json!({"T": 12, "warmupKills": 1, "trace": false}),
        4,
        3,
    );
    assert_eq!(sim.steady_per_run.len(), 4);
    assert!(
        sim.steady_per_run
            .iter()
            .all(|x| x.map(|v| v.is_finite()).unwrap_or(false))
    );
    let opts = MarginalStudyOptions {
        full_cfg: &boosted,
        enemy: &enemy,
        env: None,
        variants: vec![MarginalVariant {
            key: "damage".into(),
            cfg: plain,
        }],
        t: 12.0,
        warmup_kills: Some(1.0),
        initial_runs: Some(4.0),
        batch_runs: Some(4.0),
        max_runs: Some(8.0),
        seed: Some(3),
        abs_tol: None,
        rel_tol: None,
    };
    let res = run_marginal_study(&opts).expect("study");
    let d = res.get("damage").unwrap();
    assert!(d.gain.unwrap() > 40.0, "gain = {:?}", d.gain);
    assert_eq!(d.valid, d.runs);
    assert!(d.runs <= 8);
    assert!(d.ci.is_some());
    assert!(d.ci.unwrap() < 1e-6);
    assert!(d.converged);
}

/* ---------- compare.test.ts ---------- */

#[test]
fn compare_verdict_declares_a_winner_only_when_ci_excludes_zero() {
    let a = est(Some(12.5), Some(1.1), None);
    let b = est(Some(-11.2), Some(0.9), None);
    let v = verdict_of(Some(&a), Some(&b));
    assert_eq!(v.winner, WinnerKind::A);
    assert_eq!(v.advantage, Some(a.clone()));
    assert_eq!(v.signed, Some(a));

    let a2 = est(Some(-8.4), Some(1.2), None);
    let b2 = est(Some(9.2), Some(1.3), None);
    let v2 = verdict_of(Some(&a2), Some(&b2));
    assert_eq!(v2.winner, WinnerKind::B);
    assert_eq!(v2.advantage, Some(b2));
    assert_eq!(v2.signed, Some(a2));

    assert_eq!(
        verdict_of(
            Some(&est(Some(0.8), Some(1.5), None)),
            Some(&est(Some(-0.7), Some(1.4), None))
        )
        .winner,
        WinnerKind::Tie
    );
    assert_eq!(
        verdict_of(
            Some(&est(Some(0.0), Some(0.0), None)),
            Some(&est(Some(0.0), Some(0.0), None))
        )
        .winner,
        WinnerKind::Tie
    );
    assert_eq!(
        verdict_of(
            Some(&est(Some(-1.2), Some(1.6), None)),
            Some(&est(Some(1.1), Some(1.5), None))
        )
        .winner,
        WinnerKind::Tie
    );

    assert_eq!(
        verdict_of(None, Some(&est(Some(15.0), Some(1.0), None))).winner,
        WinnerKind::B
    );
    assert_eq!(
        verdict_of(Some(&est(None, None, Some((0, 0, 3)))), None).winner,
        WinnerKind::A
    );
    assert_eq!(
        verdict_of(None, Some(&est(None, None, Some((0, 0, 2))))).winner,
        WinnerKind::B
    );
    assert_eq!(verdict_of(None, None).winner, WinnerKind::None);
}

#[test]
fn compare_riven_has_stats_and_empty_compare_riven() {
    assert!(!riven_has_stats(&empty_compare_riven()));
    let mut rv = RivenState {
        on: true,
        el: String::new(),
        fac: String::new(),
        stats: BTreeMap::new(),
    };
    rv.stats.insert("dmg".into(), "".into());
    assert!(!riven_has_stats(&rv));
    rv.stats.insert("dmg".into(), "0".into());
    rv.stats.insert("sc".into(), "0.0".into());
    rv.stats.insert("ms".into(), "NaN".into());
    assert!(!riven_has_stats(&rv));
    rv.stats.insert("dmg".into(), "-20".into());
    assert!(riven_has_stats(&rv));
    rv.stats.clear();
    rv.stats.insert("elv".into(), "60".into());
    assert!(riven_has_stats(&rv));
}

/* ---------- model.test.ts (Incarnon, arcanes, forced mods) ---------- */

fn mod_by_name(cat: &WebCatalog, name: &str) -> Value {
    cat.mod_by_name(name)
        .unwrap_or_else(|| panic!("missing mod {name}"))
}

#[test]
fn incarnon_strun_wraith_evo2_multishot_and_evo3_4() {
    let cat = WebCatalog::load_embedded().unwrap();
    let w = cat.weapon("Primary", "Strun Wraith").expect("Strun Wraith");
    let base = w.entries[0].clone();
    let r = apply_incarnon(&cat, &w, &base, [0, -1, -1]);
    assert_eq!(r.0.get("BaseDamage").and_then(Value::as_str), Some("64"));
    assert_eq!(r.0.get("Multishot").and_then(Value::as_str), Some("10"));
    assert_eq!(r.0.get("TotalDamage").and_then(Value::as_str), Some("640"));
    assert_eq!(r.0.get("Impact").and_then(Value::as_str), Some("41.6"));
    assert_eq!(
        r.0.get("Puncture").and_then(Value::as_str),
        Some("9.600000000000001")
    );
    assert_eq!(r.0.get("Slash").and_then(Value::as_str), Some("12.8"));
    let sum: f64 = warframe_core::web_engine::sim::TYPES
        .iter()
        .map(|k| {
            r.0.get(*k)
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or(0.0)
        })
        .sum();
    assert!(close_to(sum, 64.0, 9));
    assert_eq!(
        r.0.get("AvgShotDmg").and_then(Value::as_str),
        Some("778.24")
    );

    let blazing = apply_incarnon(&cat, &w, &w.entries[0], [1, -1, -1]);
    assert_eq!(
        blazing.0.get("Multishot").and_then(Value::as_str),
        Some("10.25")
    );
    assert_eq!(
        blazing.0.get("TotalDamage").and_then(Value::as_str),
        Some("656")
    );
    let inc = apply_incarnon(&cat, &w, &w.entries[1], [1, -1, -1]);
    assert_eq!(inc.0.get("BaseDamage").and_then(Value::as_str), Some("124"));
    assert_eq!(inc.0.get("Multishot").and_then(Value::as_str), Some("1.25"));
    assert_eq!(
        inc.0.get("TotalDamage").and_then(Value::as_str),
        Some("155")
    );
    let aoe = apply_incarnon(&cat, &w, &w.entries[2], [1, -1, -1]);
    assert_eq!(aoe.0.get("BaseDamage").and_then(Value::as_str), Some("200"));
    assert_eq!(aoe.0.get("Multishot").and_then(Value::as_str), Some("1"));

    let rel = apply_incarnon(&cat, &w, &w.entries[0], [-1, 0, 1]);
    assert_eq!(rel.1, 0.6);
    let cc: f64 = rel
        .0
        .get("CritChance")
        .and_then(Value::as_str)
        .unwrap()
        .parse()
        .unwrap();
    assert!(close_to(cc, 0.30, 12));
    let inc_comm = apply_incarnon(&cat, &w, &w.entries[1], [-1, -1, 1]);
    let inc_cc: f64 = inc_comm
        .0
        .get("CritChance")
        .and_then(Value::as_str)
        .unwrap()
        .parse()
        .unwrap();
    assert!(close_to(inc_cc, 0.68, 12));
    let eb = apply_incarnon(&cat, &w, &w.entries[0], [-1, -1, 0]);
    let sc: f64 =
        eb.0.get("StatusChance")
            .and_then(Value::as_str)
            .unwrap()
            .parse()
            .unwrap();
    assert!(close_to(sc, 0.22, 12));
    let inc_eb = apply_incarnon(&cat, &w, &w.entries[1], [-1, -1, 0]);
    let inc_sc: f64 = inc_eb
        .0
        .get("StatusChance")
        .and_then(Value::as_str)
        .unwrap()
        .parse()
        .unwrap();
    assert!(close_to(inc_sc, 1.44, 12));
    let edge = apply_incarnon(&cat, &w, &w.entries[0], [-1, -1, 2]);
    let edge_cc: f64 = edge
        .0
        .get("CritChance")
        .and_then(Value::as_str)
        .unwrap()
        .parse()
        .unwrap();
    let edge_sc: f64 = edge
        .0
        .get("StatusChance")
        .and_then(Value::as_str)
        .unwrap()
        .parse()
        .unwrap();
    assert!(close_to(edge_cc, 0.22, 12));
    assert!(close_to(edge_sc, 0.168, 12));
    let inc_edge = apply_incarnon(&cat, &w, &w.entries[1], [-1, -1, 2]);
    let ie_cc: f64 = inc_edge
        .0
        .get("CritChance")
        .and_then(Value::as_str)
        .unwrap()
        .parse()
        .unwrap();
    let ie_sc: f64 = inc_edge
        .0
        .get("StatusChance")
        .and_then(Value::as_str)
        .unwrap()
        .parse()
        .unwrap();
    assert!(close_to(ie_cc, 0.60, 12));
    assert!(close_to(ie_sc, 0.92, 12));
    let aoe_edge = apply_incarnon(&cat, &w, &w.entries[2], [-1, -1, 2]);
    let ae_cc: f64 = aoe_edge
        .0
        .get("CritChance")
        .and_then(Value::as_str)
        .unwrap()
        .parse()
        .unwrap();
    let ae_sc: f64 = aoe_edge
        .0
        .get("StatusChance")
        .and_then(Value::as_str)
        .unwrap()
        .parse()
        .unwrap();
    assert!(close_to(ae_cc, 0.60, 12));
    assert!(close_to(ae_sc, 0.92, 12));
    assert_eq!(apply_incarnon(&cat, &w, &w.entries[1], [-1, 0, -1]).1, 0.0);
}

#[test]
fn current_arcane_maps_rank_fields() {
    let cat = WebCatalog::load_embedded().unwrap();
    let strun = cat.weapon("Primary", "Strun Wraith").unwrap();
    let lex = cat.weapon("Secondary", "Lex Prime").unwrap();
    let st = warframe_core::web_engine::model::default_arc_state();
    assert!(current_arcane(&cat, &strun, "Secondary Enervate", &st).is_none());
    let en = current_arcane(&cat, &lex, "Secondary Enervate", &st).unwrap();
    assert_eq!(en.get("kind").and_then(Value::as_str), Some("critStacks"));
    assert_eq!(en.get("bonus").and_then(Value::as_f64), Some(0.1));
    assert_eq!(en.get("reset").and_then(Value::as_f64), Some(6.0));
    let flare = current_arcane(&cat, &lex, "Cascadia Flare", &st).unwrap();
    assert_eq!(
        flare.get("kind").and_then(Value::as_str),
        Some("flareStacks")
    );
    assert_eq!(flare.get("per").and_then(Value::as_f64), Some(0.12));
    assert_eq!(flare.get("max").and_then(Value::as_f64), Some(40.0));
    assert_eq!(flare.get("dur").and_then(Value::as_f64), Some(10.0));
    let merc = current_arcane(&cat, &lex, "Secondary Merciless", &st).unwrap();
    assert_eq!(merc.get("kind").and_then(Value::as_str), Some("killStacks"));
    assert_eq!(merc.get("per").and_then(Value::as_f64), Some(0.3));
    assert_eq!(merc.get("max").and_then(Value::as_f64), Some(12.0));
    assert_eq!(merc.get("rl").and_then(Value::as_f64), Some(0.3));

    // Conditional arcane state switches change the mapped fields.
    let oc = current_arcane(&cat, &lex, "Cascadia Overcharge", &st).unwrap();
    assert_eq!(oc.get("bonus").and_then(Value::as_f64), Some(3.0));
    assert_eq!(oc.get("active").and_then(Value::as_bool), Some(true));
    let mut off = st.clone();
    off.overcharge = false;
    let oc_off = current_arcane(&cat, &lex, "Cascadia Overcharge", &off).unwrap();
    assert_eq!(oc_off.get("bonus").and_then(Value::as_f64), Some(0.0));
    assert_eq!(oc_off.get("active").and_then(Value::as_bool), Some(false));
    let mut kin = st.clone();
    kin.kinship_buffs = 5;
    let kin5 = current_arcane(&cat, &lex, "Secondary Kinship", &kin).unwrap();
    assert!(close_to(
        kin5.get("bonus").and_then(Value::as_f64).unwrap(),
        0.2004 * 5.0,
        12
    ));
    let auto = warframe_core::web_engine::model::auto_arc_condition_state(&kin);
    assert_eq!(auto.kinship_buffs, 3);
}

#[test]
fn enemy_defaults_and_vesper_passive_and_fx_text() {
    let cat = WebCatalog::load_embedded().unwrap();
    let state = BuildState::for_weapon(&cat, "Primary", "Strun Wraith", 0).unwrap();
    let enemy = warframe_core::web_engine::model::current_enemy(&cat, &state);
    assert_eq!(enemy.get("level").and_then(Value::as_f64), Some(60.0));
    assert_eq!(enemy.get("armor").and_then(Value::as_f64), Some(2700.0));
    assert!(close_to(
        enemy.get("dr").and_then(Value::as_f64).unwrap(),
        0.9,
        12
    ));

    let vesper = cat.weapon("Secondary", "Vesper 77").unwrap();
    let st = BuildState::for_weapon(&cat, "Secondary", "Vesper 77", 0).unwrap();
    let ctx = context(&cat, &vesper, st.idx, &st);
    assert_eq!(
        ctx.opts
            .passive
            .as_ref()
            .and_then(|p| p.get("cd"))
            .and_then(Value::as_f64),
        Some(0.4)
    );
    let tc = mod_by_name(&cat, "Target Cracker");
    let cfg = configure(&ctx.base, &[tc], &ctx.opts.to_json());
    assert!(close_to(cfg.cm, 2.6 * (1.0 + 0.4 + 0.6), 12));

    let hs = mod_by_name(&cat, "Kinbound Hornet Strike");
    let gs = mod_by_name(&cat, "Kinbound Gunslinger");
    assert_eq!(
        fx_text(&hs, false, false, false),
        "+220% base damage · ×1.33 damage to Sentient"
    );
    assert_eq!(
        fx_text(&gs, false, false, false),
        "+132% fire rate · ×1.33 damage to Sentient"
    );
    assert_eq!(
        fx_text(&hs, false, true, false),
        "+275% base damage · ×1.70 damage to Sentient"
    );
    assert_eq!(
        fx_text(&gs, false, true, false),
        "+165% fire rate · ×1.70 damage to Sentient"
    );

    let options = forced_mod_options(&cat, &vesper, &BuildState::default().disabled_mods);
    assert!(options.contains(&"Leaded Gas".to_string()));
    let lex = cat.weapon("Secondary", "Lex Prime").unwrap();
    let lex_options = forced_mod_options(&cat, &lex, &BuildState::default().disabled_mods);
    assert!(!lex_options.contains(&"Leaded Gas".to_string()));

    let set_mods = vec![
        mod_by_name(&cat, "Vigilante Armaments"),
        cat.mod_by_name("Vigilante Fervor")
            .expect("Vigilante Fervor"),
        mod_by_name(&cat, "Hunter Munitions"),
    ];
    let summary = warframe_core::web_engine::model::set_summary(&cat, &set_mods);
    let vig = summary.iter().find(|s| s.name == "Vigilante").unwrap();
    assert_eq!(vig.n, 2);
    assert_eq!(vig.of, 6.0);
    assert!(vig.affects);
    assert!(vig.text.contains("10% chance"));
}

#[test]
fn forced_mods_context_and_riven_helpers() {
    let cat = WebCatalog::load_embedded().unwrap();
    let vesper = cat.weapon("Secondary", "Vesper 77").unwrap();
    let mut st = BuildState::for_weapon(&cat, "Secondary", "Vesper 77", 0).unwrap();
    st.weak = 50.0;
    let ctx = context(&cat, &vesper, st.idx, &st);
    assert!(
        ctx.lib
            .iter()
            .any(|m| m.get("name").and_then(Value::as_str) == Some("Leaded Gas"))
    );

    st.forced_mods = vec!["Pistol Acuity".into()];
    let ctx = context(&cat, &vesper, st.idx, &st);
    assert_eq!(ctx.fixed.len(), 1);
    assert_eq!(
        ctx.fixed[0].get("name").and_then(Value::as_str),
        Some("Pistol Acuity")
    );
    assert!(
        !ctx.lib
            .iter()
            .any(|m| m.get("name").and_then(Value::as_str) == Some("Pistol Acuity"))
    );

    // Riven takes one slot and caps forced mods to 7.
    let full = [
        "Pistol Acuity",
        "Primed Target Cracker",
        "Galvanized Diffusion",
        "Galvanized Crosshairs",
        "Pistol Pestilence",
        "Crack Shot",
        "Primed Heated Charge",
        "Kinbound Gunslinger",
    ];
    st.rv = RivenState {
        on: true,
        el: String::new(),
        fac: String::new(),
        stats: BTreeMap::from([("dmg".to_string(), "100".to_string())]),
    };
    st.forced_mods = full.iter().map(|s| s.to_string()).collect();
    let ctx = context(&cat, &vesper, st.idx, &st);
    assert_eq!(ctx.fixed.len(), 8);
    assert_eq!(
        ctx.fixed[0].get("name").and_then(Value::as_str),
        Some("Your Riven")
    );
    let names: Vec<&str> = ctx.fixed[1..]
        .iter()
        .map(|m| m.get("name").and_then(Value::as_str).unwrap())
        .collect();
    assert_eq!(&names[..], &full[..7]);
    assert!(
        !ctx.lib
            .iter()
            .any(|m| full[..7].contains(&m.get("name").and_then(Value::as_str).unwrap()))
    );
    assert!(
        ctx.lib
            .iter()
            .any(|m| m.get("name").and_then(Value::as_str) == Some(full[7]))
    );

    let rv = riven_mod(&st.rv).unwrap();
    assert_eq!(rv.get("name").and_then(Value::as_str), Some("Your Riven"));
    assert_eq!(rv.get("dmg").and_then(Value::as_f64), Some(1.0));
}

/* ---------- buffReport / buffStats.test.ts (synthetic) ---------- */

#[test]
fn buff_report_galvanized_diffusion_exact_text() {
    let b = synth_base(&[("B0", 100.0), ("ms0", 4.0), ("rate0", 5.0)], false, true);
    let cfg = configure(
        &b,
        &[json!({"name": "Galvanized Diffusion", "ms": 2.3})],
        &json!({}),
    );
    let e = enemy_health(100.0);
    let sim = fight_sim(&cfg, &e, &json!({"T": 6}), 1, 1);
    let gd = sim.buff_stats.get("gdN").unwrap();
    assert_eq!((gd.min, gd.max), (0.0, 4.0));
    let rows = dynamic_buff_report(&cfg, Some(&sim.buff_stats));
    let row = rows.iter().find(|r| r.key == "gdN").unwrap();
    assert_eq!(row.name, "Galvanized Diffusion");
    assert_eq!(row.head, "0 – 4 / 4 stacks");
    assert_eq!(row.detail, "Multishot 8.4x – 13.2x");
    assert!(!row.detail.contains("18"));
    assert!(row.changed);
}

#[test]
fn buff_report_galvanized_shot_cap_and_names() {
    let b = synth_base(&[("B0", 100.0), ("rate0", 1.0)], false, true);
    let e = enemy_health(150.0);
    for (name, gs, y, cap, cap_pct) in [
        ("Galvanized Shot", 1.2, 3.5, 3.0, "+120%"),
        ("Galvanized Aptitude", 0.8, 2.5, 2.0, "+80%"),
        ("Galvanized Savvy", 0.8, 2.5, 2.0, "+80%"),
    ] {
        let cfg = configure(&b, &[json!({"name": name, "dmgPerStatus": gs})], &json!({}));
        let sim = fight_sim(&cfg, &e, &json!({"T": y}), 1, 2);
        let expected_max = if y > 3.0 { 2.0 } else { 1.0 };
        let gs_stat = sim.buff_stats.get("gsN").unwrap();
        assert_eq!((gs_stat.min, gs_stat.max), (0.0, expected_max), "{name}");
        let rows = dynamic_buff_report(&cfg, Some(&sim.buff_stats));
        let row = rows.iter().find(|r| r.key == "gsN").unwrap();
        assert_eq!(row.name, name);
        assert_eq!(row.cap, Some(cap));
        assert_eq!(
            row.head,
            format!("0 – {} / {} stacks", expected_max as i32, cap as i32)
        );
        assert_eq!(
            row.detail,
            format!(
                "Direct damage per unique status type +0% – +{}% (cap {}: Direct damage per unique status type {})",
                (expected_max * 40.0) as i32,
                cap as i32,
                cap_pct
            )
        );
        assert!(row.hint.contains("per unique status type"));
    }
}

#[test]
fn buff_report_inactive_buffs_and_enervate() {
    let b = synth_base(&[("B0", 100.0), ("rate0", 2.0)], false, true);
    let cfg = configure(
        &b,
        &[json!({"name": "Galvanized Diffusion", "ms": 2.3})],
        &json!({"arcane": {"name": "Secondary Deadhead", "kind": "killStacks", "per": 1.2, "max": 3, "dur": 24, "weakOnly": true}}),
    );
    let no_kills = fight_sim(&cfg, &enemy_health(1e9), &json!({"T": 2}), 1, 5);
    assert_eq!(
        no_kills.buff_stats.get("gdN").map(|b| (b.min, b.max)),
        Some((0.0, 0.0))
    );
    assert!(!no_kills.changed_stats.contains_key("gdN"));
    let rows = dynamic_buff_report(&cfg, Some(&no_kills.buff_stats));
    let gd = rows.iter().find(|r| r.key == "gdN").unwrap();
    assert!(!gd.active);
    assert_eq!(gd.detail, "Multishot 2.1x (cap 4: Multishot 3.3x)");
    let arc = rows.iter().find(|r| r.key == "arcN").unwrap();
    assert_eq!(arc.name, "Secondary Deadhead");
    assert_eq!(arc.head, "0 / 3 stacks");
    assert_eq!(arc.detail, "Base damage +0% (cap 3: Base damage +360%)");

    let en_base = synth_base(&[("B0", 1.0), ("rate0", 2.0)], false, true);
    let en = configure(
        &en_base,
        &[],
        &json!({"arcane": {"name": "Secondary Enervate", "kind": "critStacks", "bonus": 0.1, "reset": 6}}),
    );
    let sim_e = fight_sim(&en, &enemy_health(1e9), &json!({"T": 1.2}), 1, 4);
    assert!(sim_e.buff_stats.get("enS").unwrap().max > 0.0);
    let rows_e = dynamic_buff_report(&en, Some(&sim_e.buff_stats));
    let row_e = rows_e.iter().find(|r| r.key == "enS").unwrap();
    assert_eq!(row_e.name, "Secondary Enervate");
    assert_eq!(row_e.cap, None);
    assert!(row_e.head.starts_with("0 – "));
    assert!(row_e.head.ends_with(" stacks"));
    assert!(row_e.hint.contains("No fixed stack cap"));
}

#[test]
fn buff_report_chipflip_binary_and_plated() {
    let b = synth_base(
        &[
            ("B0", 10.0),
            ("ms0", 3.0),
            ("cc0", 0.2),
            ("cm0", 2.0),
            ("rate0", 2.0),
        ],
        false,
        true,
    );
    let arcane = json!({"name": "Shotgun Chipflip", "kind": "chipflip", "pellets": 3, "critChance": 1.5, "critDamage": 1.5, "dur": 5});
    let plain = configure(&b, &[], &json!({"weakRate": 0.5}));
    let chip = configure(&b, &[], &json!({"weakRate": 0.5, "arcane": arcane}));
    assert!(chip.arc_chip.as_ref().unwrap().up_head > 0.5);
    assert!(close_to(chip.dyn_cfg.cc_static, 0.2, 12));
    assert!(close_to(chip.dyn_cfg.cm_static, 2.0, 12));
    assert!(close_to(chip.dyn_cfg.cc_wp_static, 0.2, 12));
    let e = enemy_health(1e9);
    let sim = fight_sim(&chip, &e, &json!({"T": 20}), 2, 7);
    assert_eq!(sim.buff_stats.get("chipHeads").unwrap().max, 1.0);
    assert_eq!(sim.buff_stats.get("chipTails").unwrap().max, 1.0);
    let rows = dynamic_buff_report(&chip, Some(&sim.buff_stats));
    let heads = rows.iter().find(|r| r.key == "chipHeads").unwrap();
    let tails = rows.iter().find(|r| r.key == "chipTails").unwrap();
    assert_eq!(heads.name, "Shotgun Chipflip (Heads)");
    assert_eq!(heads.head, "inactive – active");
    assert_eq!(heads.detail, "Crit chance 20% – 50%");
    assert_eq!(tails.name, "Shotgun Chipflip (Tails)");
    assert_eq!(tails.detail, "Crit damage 2x – 5x");
    let _ = plain;

    let pb = synth_base(
        &[
            ("B0", 10.0),
            ("cc0", 0.2),
            ("cm0", 2.0),
            ("ms0", 1.0),
            ("rate0", 5.0),
            ("mag0", 5.0),
            ("reload0", 1.0),
        ],
        false,
        true,
    );
    let cfg = configure(
        &pb,
        &[],
        &json!({"arcane": {"name": "Primary Plated Round", "kind": "platedRound", "dur": 10}}),
    );
    let sim_p = fight_sim(&cfg, &enemy_health(1e9), &json!({"T": 3}), 1, 3);
    assert!(close_to(
        sim_p.buff_stats.get("plated").unwrap().max,
        cfg.dyn_cfg.arc_plated.as_ref().unwrap().full,
        9
    ));
    let rows_p = dynamic_buff_report(&cfg, Some(&sim_p.buff_stats));
    let plated = rows_p.iter().find(|r| r.key == "plated").unwrap();
    assert_eq!(plated.name, "Primary Plated Round");
    assert_eq!(plated.head, "inactive – active");
    assert!(plated.detail.starts_with("Base damage +0% – +"));
    assert!(plated.hint.contains("Full reload"));
}

/* ---------- optimizer.test.ts ---------- */

#[test]
fn optimizer_skana_pressure_point_forced_build() {
    let cat = WebCatalog::load_embedded().unwrap();
    let w = cat.weapon("Melee", "Skana").expect("Skana");
    let mut state = BuildState::for_weapon(&cat, "Melee", "Skana", w.main_idx).unwrap();
    state.forced_mods = vec!["Pressure Point".into()];
    let ctx = context(&cat, &w, state.idx, &state);
    let mut env = json!({});
    let chosen = optimize(&ctx, &ctx.lib, &mut env, false);
    let names: Vec<String> = chosen
        .iter()
        .map(|m| {
            m.get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        })
        .collect();
    assert_eq!(names.len(), 8, "names = {names:?}");
    let unique: std::collections::HashSet<&String> = names.iter().collect();
    assert_eq!(unique.len(), 8);
    assert!(names.contains(&"Pressure Point".to_string()));
    assert!(!names.contains(&"Primed Pressure Point".to_string()));
    assert!(!names.contains(&"Sacrificial Pressure".to_string()));
    for i in 0..chosen.len() {
        for j in (i + 1)..chosen.len() {
            assert!(
                !conflicts(&chosen[i], std::slice::from_ref(&chosen[j])),
                "{} / {}",
                names[i],
                names[j]
            );
        }
    }
    let expected_names = vec![
        "Pressure Point",
        "Weeping Wounds",
        "Primed Smite Grineer",
        "Galvanized Elementalist",
        "Berserker Fury",
        "Strain Infection",
        "Blood Rush",
        "Galvanized Steel",
    ];
    assert_eq!(names, expected_names, "web snapshot mod order");
    assert!(elem_count(&chosen) <= 4);
    let res = finish(&cat, &ctx, &chosen, None);
    assert!(res.built.ev.rate > res.stock.ev.rate);
    // Exact snapshot obtained from the webapp optimizer for the same case
    // (Skana, fx=Pressure Point, parseBuildState defaults, T=60, level 60 Grineer 300/0/500).
    assert!(close_to(res.built.ev.rate, 0.14969676779476446, 12));
    assert!(close_to(res.built.ev.ttk, 6.680170953129787, 9));
    assert!(close_to(res.stock.ev.rate, 0.001765511350322157, 12));
    assert!(close_to(res.stock.ev.ttk, 566.4081399519339, 9));
    let cfg = &res.built.cfg;
    assert!(close_to(cfg.rate, 1.4161, 12));
    assert!(close_to(cfg.p_pellets, 1.0, 12));
    assert!(close_to(cfg.p, 1.056, 12));
    assert!(close_to(cfg.sc, 1.056, 12));
    assert!(close_to(cfg.cc, 0.325, 12));
    assert!(close_to(cfg.cm, 5.7, 12));
    assert!(close_to(cfg.lam, 1.4954015999999999, 12));
    assert!(close_to(cfg.r, 1.4161, 12));
    assert!(close_to(cfg.h, 1.4161, 12));
    assert!(close_to(cfg.sum_a, 264.0, 12));
    assert!(close_to(cfg.b0, 120.00000000000001, 12));
    for (ty, exp) in [("Impact", 39.6), ("Puncture", 39.6), ("Slash", 184.8)] {
        let i = warframe_core::web_engine::sim::ti(ty);
        assert!(close_to(cfg.a[i], exp, 12), "A[{ty}] = {}", cfg.a[i]);
    }
    for (ty, exp) in [
        ("Impact", 0.22431023999999997),
        ("Puncture", 0.22431023999999997),
        ("Slash", 1.0467811200000001),
    ] {
        let i = warframe_core::web_engine::sim::ti(ty);
        assert!(
            close_to(cfg.lam_t[i], exp, 12),
            "lamT[{ty}] = {}",
            cfg.lam_t[i]
        );
        assert!(
            close_to(cfg.lam_nat[i], exp, 12),
            "lamNat[{ty}] = {}",
            cfg.lam_nat[i]
        );
        assert!(
            close_to(cfg.lam_extra[i], 0.0, 12),
            "lamExtra[{ty}] = {}",
            cfg.lam_extra[i]
        );
    }
    assert!(close_to(res.ev_none.rate, 0.00793187235235834, 12));
    assert!(close_to(
        res.contrib.get("Puncture").copied().unwrap_or(0.0),
        0.040202937579317366,
        9
    ));
    assert!(close_to(
        res.contrib.get("Slash").copied().unwrap_or(0.0),
        15.828061246190273,
        9
    ));
    assert!(res.built.cfg.elem_result.is_empty());
    let mut env2 = json!({});
    let again = optimize(&ctx, &ctx.lib, &mut env2, false);
    let mut names2: Vec<String> = again
        .iter()
        .map(|m| {
            m.get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        })
        .collect();
    let mut names_sorted = names.clone();
    names_sorted.sort();
    names2.sort();
    assert_eq!(names2, names_sorted, "optimizer must be deterministic");

    // The analysis helper exposes analytic, deterministic and Monte Carlo results.
    let an = analyze(&res, Some(2.0), Some(2), Some(7));
    assert!(an.analytic.dps > 0.0);
    assert!(an.deterministic.rate > 0.0);
    assert_eq!(an.monte_carlo.runs, 2);
}

#[test]
fn exhaustive_enumerator_and_search_api() {
    assert_eq!(binom(5, 2), 10.0);
    assert_eq!(binom(5, 0), 1.0);
    assert_eq!(binom(2, 3), 0.0);
    assert_eq!(binom(23, 7), 245157.0);

    let pool = vec![
        json!({"name": "A", "dmg": 1.0}),
        json!({"name": "B", "dmg": 1.0, "excludes": ["A"]}),
        json!({"name": "C", "dmg": 1.0}),
    ];
    let mut en = Enumerator::new(pool, 2, 4);
    let mut combos: Vec<Vec<String>> = Vec::new();
    while let Some(c) = en.next_combo() {
        combos.push(
            c.iter()
                .map(|m| m.get("name").and_then(Value::as_str).unwrap().to_string())
                .collect(),
        );
    }
    assert_eq!(
        combos,
        vec![
            vec!["A".to_string(), "C".to_string()],
            vec!["B".to_string(), "C".to_string()],
        ]
    );

    let cat = WebCatalog::load_embedded().unwrap();
    let w = cat.weapon("Melee", "Skana").unwrap();
    let mut state = BuildState::for_weapon(&cat, "Melee", "Skana", w.main_idx).unwrap();
    state.forced_mods = vec!["Pressure Point".into()];
    let mut ctx = context(&cat, &w, state.idx, &state);
    ctx.lib.truncate(4);
    let mut heur = ctx.fixed.clone();
    heur.extend(ctx.lib[..2].iter().cloned());
    let (mods, info) = run_exhaustive(&ctx, &heur, Budget::Fast);
    // Fixed Pressure Point + all 4 remaining lib mods (one combination of r = 4).
    assert_eq!(mods.len(), 5);
    assert_eq!(info.tested, 1);
    assert_eq!(info.pool, 4);
    assert_eq!(info.lib, 4);
    assert_eq!(info.r, 4);
    assert!(info.complete);
    assert!(!info.cancelled);
    assert!(info.improved);
}
