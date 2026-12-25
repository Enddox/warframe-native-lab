use serde_json::json;
use warframe_core::analytic::proc_rate_arrays;
use warframe_core::build::configure;
use warframe_core::combat::simulate;
use warframe_core::enemy::EnemyConfig;
use warframe_core::optimize::{OptimizeConfig, exhaustive_search, optimize};
use warframe_core::riven::RivenStats;
use warframe_core::types::{AttackCalc, DamageArray, WeaponEntry};
use warframe_core::{
    BuildOptions, DataStore, EnemyStats, Mod, Slot, Weapon, evaluate_analytic, score_analytic,
};

fn data() -> DataStore {
    DataStore::load_embedded().expect("embedded data must parse")
}

#[test]
fn data_counts_match_the_verified_web_dataset() {
    let d = data();
    assert_eq!(d.primary.len(), 202);
    assert_eq!(d.secondary.len(), 157);
    assert_eq!(d.melee.len(), 264);
    assert_eq!(d.mods.all.len(), 409);
    assert_eq!(d.arcanes.len(), 51);
    assert_eq!(d.enemies.len(), 17);
    assert_eq!(d.factions.len(), 14);
    assert_eq!(d.incarnon.len(), 4);
}

#[test]
fn strun_wraith_catalogue_values_are_parsed() {
    let d = data();
    let w = d.weapon(Slot::Primary, "Strun Wraith").expect("weapon");
    assert_eq!(w.entries.len(), 3);
    assert_eq!(w.class, "Shotgun");
    assert_eq!(w.main().total_damage, 400.0);
    assert_eq!(w.main().multishot, 10.0);
    assert!((w.calc.exp_dps - 486.4 * 2.5).abs() < 1e-6);
}

#[test]
fn analytic_and_event_engines_agree_on_order_of_magnitude_for_strun() {
    let d = data();
    let weapon = d.weapon(Slot::Primary, "Strun Wraith").expect("weapon");
    let enemy_cfg = EnemyConfig::default_enemy(&d);
    let faction = d.factions.iter().find(|f| f.name == enemy_cfg.faction);
    let enemy = EnemyStats::build(&enemy_cfg, faction);
    let entered = BuildOptions::default();
    let cfg = configure(&d, weapon, 0, &[], None, &entered);
    let an = evaluate_analytic(&cfg, &enemy);
    assert!(an.dps > 100.0, "dps = {}", an.dps);
    let det = simulate(&cfg, &enemy, false, 60.0, 1, 1, 5, 40);
    assert!(det.kills > 0.0, "deterministic sim should kill");
    let st = simulate(&cfg, &enemy, true, 60.0, 8, 1, 5, 40);
    assert!(st.steady_ttk.is_some());
    let det_ttk = det.steady_ttk.unwrap_or(f64::INFINITY);
    let st_ttk = st.steady_ttk.unwrap_or(f64::INFINITY);
    assert!(det_ttk > 0.0 && det_ttk < 60.0, "det ttk = {det_ttk}");
    assert!(st_ttk > 0.0 && st_ttk < 60.0, "st ttk = {st_ttk}");
}

#[test]
fn optimizer_returns_eight_slots_with_valid_mods() {
    let d = data();
    let weapon = d.weapon(Slot::Primary, "Strun Wraith").expect("weapon");
    let enemy_cfg = EnemyConfig::default_enemy(&d);
    let enemy = EnemyStats::build(
        &enemy_cfg,
        d.factions.iter().find(|f| f.name == enemy_cfg.faction),
    );
    let opts = BuildOptions::default();
    let cfg = OptimizeConfig {
        beam_width: 10,
        final_width: 8,
        polish_top: 2,
        polish_rounds: 1,
        mc_initial_runs: 8,
        mc_batch_runs: 8,
        mc_max_runs: 16,
        mc_candidates: 2,
        ..Default::default()
    };
    let res = optimize(&d, weapon, 0, &enemy, &opts, None, &[], &cfg);
    assert_eq!(res.mods.len(), 8);
    assert!(res.analytic.dps > 0.0);
    assert!(res.deterministic.kills > 0.0);
    assert!(!res.mods.iter().any(|m| m.name == "Riven"));
    let names: std::collections::HashSet<&str> = res.mods.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names.len(), 8);
}

#[test]
fn exhaustive_search_respects_budget_and_returns_full_build() {
    let d = data();
    let weapon = d.weapon(Slot::Primary, "Strun Wraith").expect("weapon");
    let enemy_cfg = EnemyConfig::default_enemy(&d);
    let enemy = EnemyStats::build(
        &enemy_cfg,
        d.factions.iter().find(|f| f.name == enemy_cfg.faction),
    );
    let res = exhaustive_search(
        &d,
        weapon,
        0,
        &enemy,
        &BuildOptions::default(),
        None,
        &[],
        400,
    );
    assert_eq!(res.mods.len(), 8);
    assert!(res.exhaustive);
    assert!(res.budget_hit, "the budget should stop enumeration");
    assert!(res.analytic.dps > 0.0);
}

#[test]
fn riven_mod_adds_stats_to_configured_build() {
    let d = data();
    let weapon = d.weapon(Slot::Primary, "Strun Wraith").expect("weapon");
    let riven = RivenStats {
        dmg: 200.0,
        cc: 100.0,
        cd: 100.0,
        sc: 100.0,
        ms: 100.0,
        ..Default::default()
    };
    let riven_mod = riven.to_mod(Slot::Primary);
    assert_eq!(riven_mod.name, "Custom Riven");
    let cfg = configure(&d, weapon, 0, &[riven_mod], None, &BuildOptions::default());
    let base = configure(&d, weapon, 0, &[], None, &BuildOptions::default());
    assert!(cfg.sc > base.sc);
    assert!(cfg.p > base.p);
    let enemy_cfg = EnemyConfig::default_enemy(&d);
    let enemy = EnemyStats::build(
        &enemy_cfg,
        d.factions.iter().find(|f| f.name == enemy_cfg.faction),
    );
    assert!(score_analytic(&cfg, &enemy) > score_analytic(&base, &enemy));
}

fn synthetic_weapon(cc: f64, cm: f64, sc: f64, rate: f64, multishot: f64) -> Weapon {
    let mut damage = DamageArray::default();
    damage.set("Impact", 100.0);
    let entry = WeaponEntry {
        name: "Synthetic".to_owned(),
        attack_name: "Normal Attack".to_owned(),
        trigger: "Semi-Auto".to_owned(),
        class: "Shotgun".to_owned(),
        slot: "Primary".to_owned(),
        damage,
        total_damage: 100.0 * multishot,
        crit_chance: cc,
        crit_multiplier: cm,
        status_chance: sc,
        multishot,
        fire_rate: rate,
        effective_fire_rate: rate,
        magazine: None,
        reload: None,
        ammo_cost: 1.0,
        ammo_max: None,
        avg_shot_dmg: Some(100.0 * multishot * (1.0 + cc * (cm - 1.0))),
        avg_proc_count: Some(sc * multishot),
        burst_dps: None,
        sustained_dps: None,
        lifetime_damage: None,
        shot_type: "Hit-Scan".to_owned(),
        is_bow: false,
        wiki: String::new(),
    };
    let calc = AttackCalc {
        total: 100.0,
        cc,
        cm,
        sc,
        ms: multishot,
        rate,
        crit_eff: 1.0 + cc * (cm - 1.0),
        exp_dmg: 100.0 * multishot * (1.0 + cc * (cm - 1.0)),
        ..Default::default()
    };
    Weapon {
        key: "Primary|Synthetic".to_owned(),
        name: "Synthetic".to_owned(),
        slot: Slot::Primary,
        entries: vec![entry],
        main_index: 0,
        class: "Shotgun".to_owned(),
        incarnon: false,
        calc,
        wiki: String::new(),
    }
}

fn mod_from(v: serde_json::Value) -> Mod {
    warframe_core::Mod::from_value("shotgun", &v).expect("valid synthetic mod")
}

#[test]
fn hunter_munitions_uses_conditional_crit_multiplier() {
    let d = DataStore::empty();
    let w = synthetic_weapon(0.5, 2.0, 0.0, 1.0, 1.0);
    let hm = mod_from(json!({
        "name": "Hunter Munitions",
        "forceProc": { "type": "Slash", "chance": 0.3, "on": "crit" }
    }));
    let cfg = configure(&d, &w, 0, &[hm], None, &BuildOptions::default());
    let e_pun = 0.0;
    let p_crit = cfg.p_crit(e_pun);
    let crit_e = cfg.crit_expectation(e_pun, 0);
    assert!((p_crit - 0.5).abs() < 1e-12);
    assert!((crit_e - 1.5).abs() < 1e-12);
    let (rates, weighted) = proc_rate_arrays(&cfg, p_crit, crit_e);
    assert!((rates[2] - 0.15).abs() < 1e-12);
    // Forced-on-crit Slash is weighted by the conditional multiplier 2.0, not the unconditional 1.5.
    assert!((weighted[2] - 0.30).abs() < 1e-12);
}

#[test]
fn hunter_munitions_and_internal_bleeding_deduplicate() {
    let d = DataStore::empty();
    let hm = mod_from(json!({
        "name": "Hunter Munitions",
        "forceProc": { "type": "Slash", "chance": 0.3, "on": "crit" }
    }));
    let ib = mod_from(json!({
        "name": "Internal Bleeding",
        "procConvert": { "from": "Impact", "to": "Slash", "chance": 0.35, "slowChance": 0.7, "slowBelow": 2.5 }
    }));
    // 100% crit, 100% Impact status, fast cadence -> 0.30 + 0.35 - 0.30*0.35 = 0.545.
    let fast = synthetic_weapon(1.0, 2.0, 1.0, 3.0, 1.0);
    let cfg = configure(
        &d,
        &fast,
        0,
        &[hm.clone(), ib.clone()],
        None,
        &BuildOptions::default(),
    );
    let (rates, weighted) = proc_rate_arrays(&cfg, 1.0, 2.0);
    assert!((rates[2] - 3.0 * 0.545).abs() < 1e-12);
    assert!((weighted[2] - 3.0 * 0.545 * 2.0).abs() < 1e-12);

    // Slow cadence -> conversion chance 0.70 -> 0.30 + 0.70 - 0.21 = 0.79.
    let slow = synthetic_weapon(1.0, 2.0, 1.0, 1.0, 1.0);
    let cfg_slow = configure(
        &d,
        &slow,
        0,
        &[hm.clone(), ib.clone()],
        None,
        &BuildOptions::default(),
    );
    let (rates_slow, _) = proc_rate_arrays(&cfg_slow, 1.0, 2.0);
    assert!((rates_slow[2] - 0.79).abs() < 1e-12);

    // 50% crit: union = 0.15 + 0.35 - 0.0525 = 0.4475 per hit; critical part 0.2725 at x2,
    // non-critical conversion 0.175 at x1 -> weighted 0.72 per hit (average crit 1.60894).
    let mixed = synthetic_weapon(0.5, 2.0, 1.0, 3.0, 1.0);
    let cfg_mix = configure(&d, &mixed, 0, &[hm, ib], None, &BuildOptions::default());
    let p_crit = cfg_mix.p_crit(0.0);
    let crit_e = cfg_mix.crit_expectation(0.0, 0);
    let (rates_mix, weighted_mix) = proc_rate_arrays(&cfg_mix, p_crit, crit_e);
    assert!((rates_mix[2] - 3.0 * 0.4475).abs() < 1e-12);
    assert!((weighted_mix[2] - 3.0 * 0.72).abs() < 1e-12);
    assert!((weighted_mix[2] / rates_mix[2] - 1.608_938_547_486_033_5).abs() < 1e-9);
}

#[test]
fn optimizer_keeps_a_fixed_riven_and_fills_seven_slots() {
    let d = data();
    let weapon = d.weapon(Slot::Primary, "Strun Wraith").expect("weapon");
    let enemy_cfg = EnemyConfig::default_enemy(&d);
    let enemy = EnemyStats::build(
        &enemy_cfg,
        d.factions.iter().find(|f| f.name == enemy_cfg.faction),
    );
    let riven = RivenStats {
        dmg: 200.0,
        cc: 100.0,
        ms: 80.0,
        ..Default::default()
    }
    .to_mod(Slot::Primary);
    let cfg = OptimizeConfig {
        beam_width: 8,
        final_width: 6,
        polish_top: 2,
        polish_rounds: 1,
        mc_initial_runs: 6,
        mc_batch_runs: 6,
        mc_max_runs: 12,
        mc_candidates: 2,
        ..Default::default()
    };
    let res = optimize(
        &d,
        weapon,
        0,
        &enemy,
        &BuildOptions::default(),
        None,
        &[riven],
        &cfg,
    );
    assert_eq!(res.mods.len(), 8);
    assert_eq!(
        res.mods.iter().filter(|m| m.name == "Custom Riven").count(),
        1
    );
    assert!(res.analytic.dps > 0.0);
}
