use warframe_core::riven_ranking::{RankingMode, rank_riven_stats};
use warframe_core::riven_shapes::{
    RivenShape, shape_bonus_value, shape_malus_values, shape_ranges,
};
use warframe_core::riven_stats::{RIVEN_ELEMENTS, RivenClass, riven_element_ranges, riven_ranges};
use warframe_core::web_engine::catalog;
use warframe_core::web_engine::model::{BuildState, EnemyConfig};

#[test]
fn shape_tables_match_wiki_ranges_and_absolute_bounds() {
    assert_eq!(
        shape_bonus_value(RivenClass::Shotgun, "dmg", RivenShape::ThreeOne),
        Some(203.8)
    );
    assert_eq!(
        shape_bonus_value(RivenClass::Shotgun, "dmg", RivenShape::TwoOne),
        Some(269.0)
    );
    assert_eq!(
        shape_bonus_value(RivenClass::Shotgun, "dmg", RivenShape::ThreeZero),
        Some(163.1)
    );
    assert_eq!(
        shape_bonus_value(RivenClass::Shotgun, "dmg", RivenShape::TwoZero),
        Some(215.2)
    );
    // Melee Damage cannot be a negative trait.
    assert_eq!(
        shape_malus_values(RivenClass::Melee, "dmg", RivenShape::ThreeOne),
        None
    );
    assert_eq!(
        shape_malus_values(RivenClass::Shotgun, "dmg", RivenShape::ThreeOne),
        Some((-133.4, -163.1))
    );
    assert_eq!(
        shape_malus_values(RivenClass::Shotgun, "dmg", RivenShape::TwoOne),
        Some((-88.0, -107.6))
    );
    // Faction Damage is converted from the wiki multiplier to the additive percent typed in the form.
    assert_eq!(
        shape_bonus_value(RivenClass::Shotgun, "facv", RivenShape::TwoOne),
        Some(74.0)
    );
    assert_eq!(
        shape_malus_values(RivenClass::Shotgun, "facv", RivenShape::ThreeOne),
        Some((-36.0, -45.0))
    );
    // Combined elements are spliced positive-only; Archgun basic elements have their own range.
    assert_eq!(
        shape_bonus_value(RivenClass::Archgun, "elv_basic", RivenShape::TwoOne),
        Some(195.5)
    );
    assert_eq!(
        shape_bonus_value(RivenClass::Archgun, "elv_combined", RivenShape::TwoOne),
        Some(147.0)
    );
    assert_eq!(
        shape_malus_values(RivenClass::Rifle, "elv_combined", RivenShape::ThreeOne),
        None
    );

    // Every shape interval must stay inside the absolute per-class range used by the form validator.
    let generic = [
        "dmg",
        "cc",
        "cd",
        "sc",
        "ms",
        "fr",
        "rl",
        "mag",
        "dur",
        "status_damage",
        "weak_point_damage",
        "weak_point_crit",
    ];
    for class in RivenClass::ALL {
        for key in generic {
            let Some(sr) = shape_ranges(class, key) else {
                continue;
            };
            let abs = riven_ranges(class, key).expect("absolute range");
            for shape in [
                RivenShape::ThreeOne,
                RivenShape::TwoOne,
                RivenShape::ThreeZero,
                RivenShape::TwoZero,
            ] {
                if let Some((lo, hi)) = sr.bonus[shape.bonus_index()] {
                    let (alo, ahi) = abs.bonus.expect("absolute bonus");
                    assert!(
                        lo >= alo - 1e-6 && hi <= ahi + 1e-6,
                        "{class:?} {key} {shape:?} bonus {lo}..{hi} outside {alo}..{ahi}"
                    );
                }
                if let Some(ab_m) = abs.malus {
                    if let Some(mi) = shape.malus_index() {
                        if let Some((lo, hi)) = sr.malus[mi] {
                            assert!(
                                lo >= ab_m.0 - 1e-6 && hi <= ab_m.1 + 1e-6,
                                "{class:?} {key} {shape:?} malus {lo}..{hi} outside {ab_m:?}"
                            );
                        }
                    }
                }
            }
        }
        if let Some(sr) = shape_ranges(class, "physical") {
            let abs = riven_ranges(class, "impact").expect("physical absolute range");
            for shape in [RivenShape::ThreeOne, RivenShape::TwoOne] {
                if let (Some((lo, hi)), Some(ab)) = (sr.bonus[shape.bonus_index()], abs.bonus) {
                    assert!(lo >= ab.0 - 1e-6 && hi <= ab.1 + 1e-6);
                }
            }
        }
        if let Some(sr) = shape_ranges(class, "facv") {
            let abs = riven_ranges(class, "facv").expect("faction absolute range");
            for shape in [
                RivenShape::ThreeOne,
                RivenShape::TwoOne,
                RivenShape::ThreeZero,
                RivenShape::TwoZero,
            ] {
                if let (Some((lo, hi)), Some(ab)) = (sr.bonus[shape.bonus_index()], abs.bonus) {
                    assert!(lo >= ab.0 - 1e-6 && hi <= ab.1 + 1e-6);
                }
            }
            for shape in [RivenShape::ThreeOne, RivenShape::TwoOne] {
                if let (Some((lo, hi)), Some(ab)) =
                    (sr.malus[shape.malus_index().unwrap()], abs.malus)
                {
                    assert!(lo >= ab.0 - 1e-6 && hi <= ab.1 + 1e-6);
                }
            }
        }
        for el in RIVEN_ELEMENTS {
            let key = if warframe_core::riven_stats::is_combined_element(el) {
                "elv_combined"
            } else {
                "elv_basic"
            };
            if let Some(sr) = shape_ranges(class, key) {
                let abs = riven_element_ranges(class, el).expect("element absolute range");
                for shape in [
                    RivenShape::ThreeOne,
                    RivenShape::TwoOne,
                    RivenShape::ThreeZero,
                    RivenShape::TwoZero,
                ] {
                    if let (Some((lo, hi)), Some(ab)) = (sr.bonus[shape.bonus_index()], abs.bonus) {
                        assert!(lo >= ab.0 - 1e-6 && hi <= ab.1 + 1e-6);
                    }
                }
            }
        }
    }
}

#[test]
fn ranking_returns_none_when_cancelled_before_work() {
    let cat = catalog().expect("catalog");
    let w = cat.weapon("Primary", "Strun Wraith").expect("weapon");
    let mut state = BuildState::default();
    state.w = Some(w.clone());
    state.idx = w.main_idx;
    let progress = |_p| {};
    let cancelled = || true;
    let out = rank_riven_stats(cat, &state, RankingMode::WithBuild, &progress, &cancelled).unwrap();
    assert!(out.is_none());
}

#[test]
fn rank_riven_only_evaluates_just_the_riven() {
    let cat = catalog().expect("catalog");
    let w = cat.weapon("Primary", "Strun Wraith").expect("weapon");
    let mut state = BuildState::default();
    state.w = Some(w.clone());
    state.idx = w.main_idx;
    state.custom = EnemyConfig {
        faction: "Grineer".into(),
        health: 100.0,
        shield: 0.0,
        armor: 100.0,
        cap: 0.0,
        base: 1.0,
    };
    state.level = 60.0;
    state.t = 60.0;
    state.reload = true;
    state.cond = true;
    let report = rank_riven_stats(cat, &state, RankingMode::RivenOnly, &|_p| {}, &|| false)
        .expect("ranking ok")
        .expect("ranking not cancelled");
    assert_eq!(report.mode, RankingMode::RivenOnly);
    assert!(report.baseline_mods.is_empty());
    assert!(report.baseline_dps > 0.0 && report.baseline_ttk > 0.0);
    assert!(!report.positives.is_empty());
    assert!(
        report
            .positives
            .windows(2)
            .all(|w| w[0].gain_pct >= w[1].gain_pct)
    );
    assert!(!report.combos.is_empty());
    assert!(report.combos.windows(2).all(|w| w[0].dps >= w[1].dps));
    for c in &report.combos {
        assert!(matches!(c.shape, RivenShape::TwoOne | RivenShape::ThreeOne));
        assert_eq!(c.entries.len(), c.shape.positives());
        assert!(c.entries.iter().filter(|e| e.spliced).count() <= 1);
    }
    assert!(!report.negatives.is_empty());
    assert!(
        report
            .negatives
            .windows(2)
            .all(|w| w[0].penalty_best_pct >= w[1].penalty_best_pct)
    );
    for n in &report.negatives {
        assert!(n.dps_best > 0.0 && n.ttk_best > 0.0);
        assert!(n.penalty_worst_pct <= n.penalty_best_pct + 1e-6);
    }
    let rec = report.recommendation.as_ref().expect("recommendation");
    assert!(rec.dps > 0.0 && rec.ttk > 0.0);
    assert!(rec.gain_pct > 0.0);
    assert_eq!(rec.positives, report.combos[0].entries);
    assert!(rec.note.contains("solo Riven"));
}

#[test]
#[ignore = "slow: runs the full exact optimizer ranking (~15 s in release)"]
fn rank_strun_wraith_full_smoke() {
    let cat = catalog().expect("catalog");
    let w = cat.weapon("Primary", "Strun Wraith").expect("weapon");
    let mut state = BuildState::default();
    state.w = Some(w.clone());
    state.idx = w.main_idx;
    state.custom = EnemyConfig {
        faction: "Grineer".into(),
        health: 100.0,
        shield: 0.0,
        armor: 100.0,
        cap: 0.0,
        base: 1.0,
    };
    state.level = 60.0;
    state.t = 60.0;
    state.reload = true;
    state.cond = true;
    let progress = |_p| {};
    let report = rank_riven_stats(cat, &state, RankingMode::WithBuild, &progress, &|| false)
        .expect("ranking ok")
        .expect("ranking not cancelled");
    assert_eq!(report.weapon_name, "Strun Wraith");
    assert_eq!(report.class, RivenClass::Shotgun);
    assert!(report.baseline_dps > 0.0 && report.baseline_ttk > 0.0);
    assert!(!report.baseline_mods.is_empty());
    assert!(!report.positives.is_empty());
    assert!(
        report
            .positives
            .windows(2)
            .all(|w| w[0].gain_pct >= w[1].gain_pct)
    );
    assert!(report.positives.iter().all(|p| p.dps > 0.0 && p.ttk > 0.0));
    assert!(
        report
            .positives
            .iter()
            .any(|p| p.label.contains("Elemento"))
    );
    assert!(
        report
            .positives
            .iter()
            .any(|p| p.label.contains("Daño vs Grineer"))
    );
    assert!(!report.combos.is_empty());
    assert!(report.combos.windows(2).all(|w| w[0].dps >= w[1].dps));
    for c in &report.combos {
        assert!(matches!(c.shape, RivenShape::TwoOne | RivenShape::ThreeOne));
        assert_eq!(c.entries.len(), c.shape.positives());
        assert!(c.entries.iter().filter(|e| e.spliced).count() <= 1);
    }
    assert!(!report.negatives.is_empty());
    assert!(
        report
            .negatives
            .windows(2)
            .all(|w| w[0].penalty_best_pct >= w[1].penalty_best_pct)
    );
    let first_best = &report.negatives[0].label;
    assert!(!first_best.is_empty());
    for n in &report.negatives {
        assert!(n.dps_best > 0.0 && n.ttk_best > 0.0);
        assert!(n.penalty_worst_pct <= n.penalty_best_pct + 1e-6);
    }
    assert!(!report.unmodeled_negatives.is_empty());
    assert!(
        report
            .unmodeled_negatives
            .iter()
            .any(|n| n.label.contains("Munición máxima"))
    );
    let rec = report.recommendation.as_ref().expect("recommendation");
    assert!(rec.dps > 0.0 && rec.ttk > 0.0);
    assert!(rec.gain_pct > 0.0);
    assert_eq!(rec.positives, report.combos[0].entries);
    assert!(rec.negative.is_some());
}
