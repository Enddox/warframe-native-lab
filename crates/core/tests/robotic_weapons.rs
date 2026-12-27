use serde_json::json;
use warframe_core::riven_stats::RivenClass;
use warframe_core::web_engine::model::{
    self, BuildState, EnemyConfig, GOAL_DPS, evaluate_build, family_for,
};
use warframe_core::web_engine::sim::prepare;
use warframe_core::web_engine::{WebCatalog, calc_entry};

fn state(cat: &WebCatalog, slot: &str, name: &str) -> (BuildState, model::WebWeapon) {
    let w = cat.weapon(slot, name).expect("weapon");
    let mut st = BuildState::for_weapon(cat, slot, name, w.main_idx).expect("state");
    st.t = 60.0;
    st.cond = true;
    st.level = 60.0;
    st.custom = EnemyConfig {
        faction: "Grineer".into(),
        health: 100.0,
        shield: 0.0,
        armor: 100.0,
        cap: 0.0,
        base: 1.0,
    };
    (st, w)
}

fn mods_by_names(cat: &WebCatalog, fam: &str, names: &[&str]) -> Vec<serde_json::Value> {
    let mods = cat.family_mods(fam);
    names
        .iter()
        .map(|name| {
            mods.iter()
                .find(|m| m.get("name").and_then(|v| v.as_str()) == Some(*name))
                .unwrap_or_else(|| panic!("missing mod {name} in {fam}"))
                .clone()
        })
        .collect()
}

fn dps(cat: &WebCatalog, w: &model::WebWeapon, st: &BuildState, mods: &[serde_json::Value]) -> f64 {
    let ctx = model::context(cat, w, st.idx, st);
    let env = json!({ "T": 60.0, "shieldMech": false });
    let wb = evaluate_build(
        &ctx.base,
        mods,
        &ctx.enemy,
        &env,
        GOAL_DPS,
        &ctx.opts.to_json(),
    );
    wb.ev.rate
}

#[test]
fn robotic_catalog_and_legacy_slot_include_companion_weapons() {
    let cat = WebCatalog::load_embedded().expect("catalog");
    let names = cat.weapon_names("Robotic");
    assert_eq!(names.len(), 21, "robotic weapons from the wiki: {names:?}");
    assert_eq!(cat.weapon_rows("Robotic").expect("rows").len(), 30);
    assert!(names.iter().any(|n| n == "Verglas Prime"));
    assert!(names.iter().any(|n| n == "Sweeper Prime"));
    assert!(names.iter().any(|n| n == "Deconstructor Prime"));

    // Legacy catalog (`DataStore`) also exposes the fourth slot.
    let data = warframe_core::DataStore::load_embedded().expect("legacy store");
    assert_eq!(data.robotic.len(), 21);
    assert!(
        data.weapon(warframe_core::Slot::Robotic, "Verglas Prime")
            .is_some()
    );
    let verglas = data
        .weapon(warframe_core::Slot::Robotic, "Verglas Prime")
        .unwrap();
    assert_eq!(data.mod_family_key_for(verglas), "rifle");
}

#[test]
fn robotic_weapons_use_mod_family_of_their_class() {
    let cat = WebCatalog::load_embedded().expect("catalog");
    let cases = [
        ("Verglas Prime", "rifle", RivenClass::Rifle),
        ("Dread", "rifle", RivenClass::Rifle),
        ("Burst Laser", "pistol", RivenClass::Pistol),
        ("Sweeper Prime", "shotgun", RivenClass::Shotgun),
        ("Deconstructor", "melee", RivenClass::Melee),
    ];
    for (name, fam, class) in cases {
        let slot = if name == "Dread" {
            "Primary"
        } else {
            "Robotic"
        };
        let w = cat
            .weapon(slot, name)
            .unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(family_for(&w), fam, "family for {name}");
        assert_eq!(RivenClass::from_weapon(&w), class, "riven class for {name}");
    }
    // `find_weapon` without a slot also finds companion weapons (useful for links/deep links).
    let found = cat
        .find_weapon("Verglas Prime", None)
        .expect("found by name");
    assert_eq!(found.slot, "Robotic");
}

#[test]
fn verglas_prime_is_modeled_as_battery_rifle_and_optimizes_with_rifle_mods() {
    let cat = WebCatalog::load_embedded().expect("catalog");
    let (st, w) = state(&cat, "Robotic", "Verglas Prime");
    assert_eq!(w.slot, "Robotic");
    assert_eq!(w.cls, "Rifle");
    assert_eq!(w.main_idx, 0);

    let entry = w.main_entry();
    let m = calc_entry(entry, &w.slot);
    let base = prepare(entry, &m, &w.slot);
    assert!(
        base.battery,
        "AmmoType None is modeled as a battery magazine"
    );
    assert!(
        !base.primary,
        "sentinel weapons do not get primary-only bonuses"
    );
    assert!(!base.melee);
    assert!(
        base.beam.is_some(),
        "Held Hit-Scan (Verglas beam) gets a beam profile"
    );

    let none = dps(&cat, &w, &st, &[]);
    let serration = mods_by_names(&cat, "rifle", &["Serration"]);
    let buffed = dps(&cat, &w, &st, &serration);
    assert!(
        none > 0.0,
        "unmodded Verglas Prime kill rate must be positive"
    );
    assert!(
        buffed > none * 1.5,
        "Serration must increase Verglas Prime kill rate: {buffed} vs {none}"
    );

    // The optimizer runs on companion weapons through the normal Build path.
    let ctx = model::context(&cat, &w, st.idx, &st);
    let lib: Vec<serde_json::Value> = cat
        .family_mods("rifle")
        .iter()
        .filter(|m| m.get("modeled") != Some(&serde_json::Value::Bool(false)))
        .cloned()
        .collect();
    let mut env = json!({ "T": 60.0, "shieldMech": false });
    let chosen = model::optimize(&ctx, &lib, &mut env, false);
    assert!(
        !chosen.is_empty(),
        "optimizer should pick mods for Verglas Prime"
    );
}

#[test]
fn every_robotic_weapon_evaluates_without_panicking() {
    let cat = WebCatalog::load_embedded().expect("catalog");
    for name in cat.weapon_names("Robotic") {
        let w = cat.weapon("Robotic", &name).expect("weapon");
        let fam = family_for(&w);
        assert!(
            !cat.family_mods(&fam).is_empty(),
            "{name} mapped to empty family {fam}"
        );
        for idx in 0..w.entries.len() {
            let mut st = BuildState::for_weapon(&cat, "Robotic", &name, idx).expect("state");
            st.t = 60.0;
            let ctx = model::context(&cat, &w, idx, &st);
            let env = json!({ "T": 60.0, "shieldMech": false });
            let wb = evaluate_build(
                &ctx.base,
                &[],
                &ctx.enemy,
                &env,
                GOAL_DPS,
                &ctx.opts.to_json(),
            );
            assert!(
                wb.ev.rate.is_finite() && wb.ev.rate > 0.0,
                "{name} [{idx}] has non-positive rate {}",
                wb.ev.rate
            );
        }
    }
}
