use serde_json::json;
use warframe_core::web_engine::catalog;
use warframe_core::web_engine::model::{self, BuildState, EnemyConfig, GOAL_DPS, evaluate_build};

fn state(
    cat: &warframe_core::web_engine::WebCatalog,
    evo3: i64,
    incarnon: bool,
) -> (BuildState, warframe_core::web_engine::WebWeapon) {
    let w = cat.weapon("Primary", "Strun Wraith").expect("weapon");
    let idx = if incarnon {
        w.entries
            .iter()
            .position(|e| {
                e.get("AttackName")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_lowercase().contains("incarnon"))
                    .unwrap_or(false)
            })
            .expect("incarnon attack")
    } else {
        w.main_idx
    };
    let mut st = BuildState::default();
    st.w = Some(w.clone());
    st.idx = idx;
    st.inc = [-1, evo3, -1];
    st.cond = true;
    st.t = 60.0;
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

fn charged_shell<'a>(
    cat: &'a warframe_core::web_engine::WebCatalog,
    w: &warframe_core::web_engine::WebWeapon,
) -> &'a serde_json::Value {
    cat.family_mods(&model::family_for(w))
        .iter()
        .find(|m| m.get("name").and_then(|v| v.as_str()) == Some("Charged Shell"))
        .expect("Charged Shell")
}

fn rate(
    cat: &warframe_core::web_engine::WebCatalog,
    st: &BuildState,
    w: &warframe_core::web_engine::WebWeapon,
    elec: bool,
) -> (f64, f64) {
    let ctx = model::context(cat, w, st.idx, st);
    let mods: Vec<serde_json::Value> = if elec {
        vec![charged_shell(cat, w).clone()]
    } else {
        Vec::new()
    };
    let opts = ctx.opts.to_json();
    let env = json!({"T": 60.0, "shieldMech": false});
    let wb = evaluate_build(&ctx.base, &mods, &ctx.enemy, &env, GOAL_DPS, &opts);
    (wb.ev.rate, wb.cfg.galvanic_reload)
}

#[test]
fn galvanic_reload_applies_to_normal_form_with_electricity_only() {
    let cat = catalog().expect("catalog");

    // Normal form + Electricity source: Galvanic Reload (EVO3 index 1) restores ammo and
    // increases the sustained kill rate (fewer reloads).
    let (st_none, w) = state(&cat, -1, false);
    let (st_galv, _) = state(&cat, 1, false);
    let (rate_none, galv_none) = rate(&cat, &st_none, &w, true);
    let (rate_galv, galv_flag) = rate(&cat, &st_galv, &w, true);
    assert_eq!(galv_none, 0.0);
    assert!((galv_flag - 0.4).abs() < 1e-12);
    assert!(
        rate_galv > rate_none * 1.05,
        "Galvanic Reload should raise sustained rate with Electricity: {rate_galv} vs {rate_none}"
    );

    // Without any Electricity source on the weapon, the target never has the status: no effect.
    let (rate_none_ne, _) = rate(&cat, &st_none, &w, false);
    let (rate_galv_ne, _) = rate(&cat, &st_galv, &w, false);
    assert!((rate_galv_ne - rate_none_ne).abs() < 1e-12);

    // Incarnon Form: Galvanic Reload does not affect it (flag not applied).
    let (st_inc_none, _) = state(&cat, -1, true);
    let (st_inc_galv, _) = state(&cat, 1, true);
    let (rate_inc_none, _) = rate(&cat, &st_inc_none, &w, true);
    let (rate_inc_galv, inc_flag) = rate(&cat, &st_inc_galv, &w, true);
    assert_eq!(inc_flag, 0.0);
    assert!((rate_inc_galv - rate_inc_none).abs() < 1e-12);

    // apply_incarnon only tags the Normal form entry.
    let data = cat.incarnon_weapons().expect("incarnon data");
    let normal_entry = &w.entries[w.main_idx];
    let (e_norm, _) = model::apply_incarnon(&cat, &w, normal_entry, [-1, 1, -1]);
    assert!(
        (e_norm
            .get("galvanicReload")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0)
            - 0.4)
            .abs()
            < 1e-12
    );
    let inc_entry = &w.entries[st_inc_none.idx];
    let (e_inc, _) = model::apply_incarnon(&cat, &w, inc_entry, [-1, 1, -1]);
    assert!(e_inc.get("galvanicReload").is_none());
    assert!(data.get("Strun Wraith").is_some());
}
