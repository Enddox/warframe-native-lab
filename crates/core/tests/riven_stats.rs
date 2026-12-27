use warframe_core::riven::RivenStats;
use warframe_core::riven_stats::{
    RIVEN_STATS, RivenClass, RivenStatRanges, format_ranges, riven_element_ranges,
    riven_faction_ranges, riven_field_ranges, riven_ranges, riven_stat_def, validate_riven_stats,
};
use warframe_core::web_engine::compare::riven_has_stats;
use warframe_core::web_engine::model::{BuildState, RivenState, riven_key, riven_mod};

fn stats_with(key: &str, value: f64) -> RivenStats {
    let mut r = RivenStats::default();
    r.set_stat(key, value);
    r
}

#[test]
fn every_stat_key_roundtrips_through_riven_stats() {
    assert_eq!(RIVEN_STATS.len(), 36);
    for def in RIVEN_STATS.iter() {
        assert_eq!(riven_stat_def(def.key).map(|d| d.key), Some(def.key));
        let mut r = RivenStats::default();
        r.set_stat(def.key, 123.5);
        assert_eq!(r.stat(def.key), 123.5, "stat {}", def.key);
        let mut r2 = RivenStats::default();
        r2.set_stat("not_a_stat", 10.0);
        assert_eq!(r2.stat("not_a_stat"), 0.0);
    }
}

#[test]
fn every_class_range_accepts_bounds_and_rejects_outside_values() {
    for class in RivenClass::ALL {
        for def in RIVEN_STATS.iter() {
            if def.selector {
                continue;
            }
            let Some(ranges) = riven_ranges(class, def.key) else {
                continue;
            };
            for interval in [ranges.bonus, ranges.malus].into_iter().flatten() {
                let (lo, hi) = if interval.0 <= interval.1 {
                    interval
                } else {
                    (interval.1, interval.0)
                };
                let ok_lo = validate_riven_stats(class, &stats_with(def.key, lo));
                let ok_hi = validate_riven_stats(class, &stats_with(def.key, hi));
                assert!(
                    ok_lo.is_empty(),
                    "{} {} min {} should be valid: {:?}",
                    class.label(),
                    def.key,
                    lo,
                    ok_lo
                );
                assert!(
                    ok_hi.is_empty(),
                    "{} {} max {} should be valid: {:?}",
                    class.label(),
                    def.key,
                    hi,
                    ok_hi
                );
                let bad_lo = validate_riven_stats(class, &stats_with(def.key, lo - 0.2));
                let bad_hi = validate_riven_stats(class, &stats_with(def.key, hi + 0.2));
                assert!(
                    !bad_lo.is_empty() || !bad_hi.is_empty(),
                    "{} {} outside {}..{hi} should report an issue",
                    class.label(),
                    def.key,
                    lo
                );
            }
        }
    }
}

#[test]
fn element_and_faction_validation_uses_class_ranges_and_selectors() {
    let mut heat_arch = stats_with("elv", 90.0);
    heat_arch.element = "Heat".into();
    let issues = validate_riven_stats(RivenClass::Archgun, &heat_arch);
    assert!(issues.iter().any(|i| i.message.contains("fuera de rango")));
    assert_eq!(
        riven_element_ranges(RivenClass::Archgun, "Heat")
            .unwrap()
            .bonus,
        Some((97.0, 195.5))
    );
    let mut ok_arch = heat_arch.clone();
    ok_arch.elem_pct = 150.0;
    assert!(validate_riven_stats(RivenClass::Archgun, &ok_arch).is_empty());

    // Combined elements are spliced (positive-only) and use 72.9..147 even on Archgun.
    let mut viral = stats_with("elv", 150.0);
    viral.element = "Viral".into();
    assert_eq!(
        riven_element_ranges(RivenClass::Archgun, "Viral")
            .unwrap()
            .bonus,
        Some((72.9, 147.0))
    );
    let issues = validate_riven_stats(RivenClass::Archgun, &viral);
    assert!(issues.iter().any(|i| i.message.contains("fuera de rango")));
    viral.elem_pct = 110.0;
    assert!(validate_riven_stats(RivenClass::Archgun, &viral).is_empty());

    // Missing selectors are rejected when a percentage is present.
    let issues = validate_riven_stats(RivenClass::Rifle, &stats_with("elv", 100.0));
    assert!(
        issues
            .iter()
            .any(|i| i.message.contains("elige un tipo de elemento"))
    );
    let issues = validate_riven_stats(RivenClass::Rifle, &stats_with("facv", 50.0));
    assert!(
        issues
            .iter()
            .any(|i| i.message.contains("elige una facción"))
    );

    // Faction percentages convert from the wiki's multiplier: x1.36..1.74 => +36..+74%;
    // x0.55..0.76 => -45..-24%.
    assert_eq!(riven_faction_ranges().bonus, Some((36.0, 74.0)));
    assert_eq!(riven_faction_ranges().malus, Some((-45.0, -24.0)));
    let mut orokin = stats_with("facv", -30.0);
    orokin.faction = "Orokin".into();
    assert!(validate_riven_stats(RivenClass::Melee, &orokin).is_empty());
    orokin.faction_pct = 30.0;
    assert!(!validate_riven_stats(RivenClass::Melee, &orokin).is_empty());
    orokin.faction_pct = 36.0;
    assert!(validate_riven_stats(RivenClass::Melee, &orokin).is_empty());
}

#[test]
fn unavailable_stats_are_rejected_for_the_class() {
    let issues = validate_riven_stats(RivenClass::Melee, &stats_with("ms", 50.0));
    assert!(
        issues
            .iter()
            .any(|i| i.message.contains("Multishot") && i.message.contains("no disponible"))
    );
    let issues = validate_riven_stats(RivenClass::Archgun, &stats_with("proj_speed", 100.0));
    assert!(issues.iter().any(|i| i.message.contains("no disponible")));
    let issues = validate_riven_stats(RivenClass::Rifle, &stats_with("parry_angle", 100.0));
    assert!(issues.iter().any(|i| i.message.contains("no disponible")));
    assert!(validate_riven_stats(RivenClass::Melee, &stats_with("parry_angle", 100.0)).is_empty());
}

#[test]
fn riven_hints_and_ranges_render_readable_values() {
    let dmg = RivenStatRanges {
        bonus: Some((133.6, 269.5)),
        malus: Some((-163.3, -88.2)),
    };
    assert_eq!(
        format_ranges(&dmg, "%", true),
        "+133.6 a +269.5 / -163.3 a -88.2 %"
    );
    let only_pos = RivenStatRanges {
        bonus: Some((72.9, 147.0)),
        malus: None,
    };
    assert_eq!(
        format_ranges(&only_pos, "%", false),
        "+72.9 a +147 (solo +)"
    );
    let def = riven_stat_def("recoil").unwrap();
    let hint = warframe_core::riven_stats::riven_stat_hint(RivenClass::Rifle, def, "", "", true);
    assert!(hint.contains("-147 a -72.9") && hint.contains("+48.1 a +89.1"));
    assert_eq!(
        riven_field_ranges(RivenClass::Rifle, def, "", "")
            .unwrap()
            .bonus,
        Some((-147.0, -72.9))
    );
}

#[test]
fn extended_stats_map_to_engine_fields_has_stats_and_cache_key() {
    assert!(RIVEN_STATS.iter().any(|d| d.key == "status_damage"));
    let mut rv = RivenState::default();
    rv.on = true;
    rv.el = "Viral".into();
    rv.fac = "Orokin".into();
    for (k, v) in [
        ("dmg", "200"),
        ("status_damage", "100"),
        ("weak_point_damage", "250"),
        ("weak_point_crit", "300"),
        ("elv", "90"),
        ("facv", "40"),
        ("ammo_max", "100"),
    ] {
        rv.stats.insert(k.to_owned(), v.to_owned());
    }
    let m = riven_mod(&rv).expect("riven mod");
    assert_eq!(m.get("dmg").and_then(|v| v.as_f64()), Some(2.0));
    assert_eq!(m.get("sdmg").and_then(|v| v.as_f64()), Some(1.0));
    assert_eq!(m.get("wpd").and_then(|v| v.as_f64()), Some(2.5));
    assert_eq!(m.get("wpcc").and_then(|v| v.as_f64()), Some(3.0));
    assert_eq!(m.get("elem").and_then(|v| v.as_f64()), Some(0.9));
    assert_eq!(m.get("element").and_then(|v| v.as_str()), Some("Viral"));
    assert_eq!(m.get("fdmg").and_then(|v| v.as_f64()), Some(0.4));
    assert_eq!(m.get("faction").and_then(|v| v.as_str()), Some("Orokin"));
    assert!(riven_has_stats(&rv));

    // A Riven with only a new stat counts as having stats.
    let mut only_new = RivenState::default();
    only_new.on = true;
    only_new
        .stats
        .insert("status_damage".to_owned(), "100".to_owned());
    assert!(riven_has_stats(&only_new));
    assert!(riven_mod(&only_new).unwrap().get("sdmg").is_some());

    // New stats participate in the cache key (rivenKey).
    let mut a = BuildState::default();
    a.rv = rv.clone();
    let ka = riven_key(&a);
    let mut b = a.clone();
    b.rv.stats
        .insert("status_damage".to_owned(), "120".to_owned());
    let kb = riven_key(&b);
    assert_ne!(ka, kb);
    assert!(ka.contains("status_damage"));

    // A legacy simple Riven still produces the same engine fields as before.
    let legacy = RivenStats {
        dmg: 200.0,
        cc: 100.0,
        ..Default::default()
    };
    let mut rv_legacy = RivenState::default();
    rv_legacy.on = true;
    for def in RIVEN_STATS.iter() {
        let v = legacy.stat(def.key);
        if v != 0.0 {
            rv_legacy.stats.insert(def.key.to_owned(), format!("{v}"));
        }
    }
    let lm = riven_mod(&rv_legacy).unwrap();
    assert_eq!(lm.get("dmg").and_then(|v| v.as_f64()), Some(2.0));
    assert_eq!(lm.get("cc").and_then(|v| v.as_f64()), Some(1.0));
    assert!(lm.get("sdmg").is_none());
}

#[test]
fn modeled_extended_stats_change_exact_engine_dps() {
    use serde_json::json;
    use std::collections::BTreeMap;
    use warframe_core::web_engine::catalog;
    use warframe_core::web_engine::sim::{configure, evaluate};

    let cat = catalog().expect("catalog");
    let base = cat
        .prepare_weapon("Primary", "Strun Wraith")
        .expect("prepared weapon");
    let env = json!({"T": 60, "shieldMech": false});
    let plain = evaluate(&configure(&base, &[], &json!({})), &env);

    let mut rv = RivenState {
        on: true,
        el: String::new(),
        fac: String::new(),
        stats: BTreeMap::new(),
    };
    rv.stats.insert("status_damage".into(), "110".into());
    let with_sd = evaluate(
        &configure(&base, &[riven_mod(&rv).unwrap()], &json!({})),
        &env,
    );
    assert!(
        with_sd.dot > plain.dot,
        "Status Damage should raise DoT DPS"
    );

    let mut rv_wp = RivenState {
        on: true,
        el: String::new(),
        fac: String::new(),
        stats: BTreeMap::new(),
    };
    rv_wp.stats.insert("weak_point_damage".into(), "250".into());
    rv_wp.stats.insert("weak_point_crit".into(), "300".into());
    let wp_opts = json!({"weakRate": 0.5});
    let plain_wp = evaluate(&configure(&base, &[], &wp_opts), &env);
    let with_wp = evaluate(
        &configure(&base, &[riven_mod(&rv_wp).unwrap()], &wp_opts),
        &env,
    );
    assert!(
        with_wp.dps > plain_wp.dps,
        "Weak Point Damage/Crit should raise weak-point DPS"
    );

    let mut rv_fac = RivenState {
        on: true,
        el: "Viral".into(),
        fac: "Orokin".into(),
        stats: BTreeMap::new(),
    };
    rv_fac.stats.insert("elv".into(), "90".into());
    rv_fac.stats.insert("facv".into(), "60".into());
    let with_combined = evaluate(
        &configure(&base, &[riven_mod(&rv_fac).unwrap()], &json!({})),
        &env,
    );
    assert!(
        with_combined.dps > plain.dps,
        "combined Viral elemental + faction should raise DPS"
    );
}

#[test]
fn negative_out_of_range_message_keeps_the_minus_sign_and_shows_ranges() {
    // Shotgun Fire Rate negative legal range is -89.1..-48.1 at max rank: -31.3 is too small.
    let issues = validate_riven_stats(RivenClass::Shotgun, &stats_with("fr", -31.3));
    let msg = issues
        .iter()
        .find(|i| i.field == "fr")
        .map(|i| i.message.clone())
        .expect("fr issue");
    assert!(
        msg.contains("-31.3 %"),
        "message lost the minus sign: {msg}"
    );
    assert!(
        !msg.contains(": 31.3 %"),
        "message lost the minus sign: {msg}"
    );
    assert!(
        msg.contains("-89.1 a -48.1"),
        "message should show malus range: {msg}"
    );
    assert!(
        msg.contains("+72.9 a +147"),
        "message should show bonus range: {msg}"
    );
    assert!(
        msg.contains("rango máximo (8)"),
        "message should mention max rank: {msg}"
    );
    assert!(
        issues.iter().all(|i| !i.blocking),
        "out-of-range values must be warnings, not blocking errors"
    );

    // Missing selectors remain blocking errors.
    let missing = validate_riven_stats(RivenClass::Shotgun, &stats_with("elv", 90.0));
    assert!(missing.iter().any(|i| i.blocking && i.field == "elv"));

    // Legal negatives are accepted, and -31.3 is valid for Melee attack speed.
    assert!(validate_riven_stats(RivenClass::Shotgun, &stats_with("fr", -55.0)).is_empty());
    assert!(validate_riven_stats(RivenClass::Melee, &stats_with("fr", -31.3)).is_empty());
}
