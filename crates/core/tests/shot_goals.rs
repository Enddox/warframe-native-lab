use serde_json::json;
use warframe_core::web_engine::catalog;
use warframe_core::web_engine::model::{
    self, BuildState, EnemyConfig, GOAL_DPS, GOAL_PELLET, GOAL_PELLET_COLD, GOAL_SHOT,
    GOAL_SHOT_COLD, GOAL_TTK_DIRECT, GoalKind, evaluate_build, evaluate_shot, goal_kind, goals,
    score_for_goal,
};

fn lancer() -> EnemyConfig {
    EnemyConfig {
        faction: "Grineer".into(),
        health: 100.0,
        shield: 0.0,
        armor: 100.0,
        cap: 0.0,
        base: 1.0,
    }
}

fn state_for(
    cat: &warframe_core::web_engine::WebCatalog,
    slot: &str,
    name: &str,
) -> (BuildState, warframe_core::web_engine::WebWeapon) {
    let w = cat.weapon(slot, name).expect("weapon");
    let mut st = BuildState::default();
    st.w = Some(w.clone());
    st.idx = w.main_idx;
    st.custom = lancer();
    st.level = 60.0;
    st.t = 60.0;
    st.cond = true;
    (st, w)
}

fn mod_named<'a>(
    cat: &'a warframe_core::web_engine::WebCatalog,
    w: &warframe_core::web_engine::WebWeapon,
    name: &str,
) -> &'a serde_json::Value {
    cat.family_mods(&model::family_for(w))
        .iter()
        .find(|m| m.get("name").and_then(|v| v.as_str()) == Some(name))
        .unwrap_or_else(|| panic!("mod {name} not in family"))
}

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * 1.0_f64.max(a.abs()).max(b.abs())
}

#[test]
fn goals_expose_ttk_and_two_single_shot_objectives() {
    let g = goals();
    let keys: Vec<&str> = g.iter().map(|(k, _, _)| *k).collect();
    assert_eq!(
        keys,
        vec![
            GOAL_DPS,
            GOAL_TTK_DIRECT,
            GOAL_SHOT,
            GOAL_SHOT_COLD,
            GOAL_PELLET,
            GOAL_PELLET_COLD
        ]
    );
    assert_eq!(goal_kind(GOAL_DPS), GoalKind::Ttk);
    assert_eq!(goal_kind(GOAL_TTK_DIRECT), GoalKind::TtkDirect);
    assert_eq!(goal_kind(GOAL_SHOT), GoalKind::ShotFull);
    assert_eq!(goal_kind(GOAL_SHOT_COLD), GoalKind::ShotCold);
    assert_eq!(goal_kind(GOAL_PELLET), GoalKind::PelletFull);
    assert_eq!(goal_kind(GOAL_PELLET_COLD), GoalKind::PelletCold);
    assert_eq!(goal_kind("unknown"), GoalKind::Ttk);
    // Selection helpers must accept the first finite score against an initial -inf best.
    assert!(model::score_better(4.9, f64::NEG_INFINITY));
    assert!(model::score_better(0.0, f64::NEG_INFINITY));
    assert!(!model::score_better(f64::NAN, f64::NEG_INFINITY));
    assert!(!model::score_better(f64::NEG_INFINITY, f64::NEG_INFINITY));
    assert!(!model::score_better(4.0, 4.0));
    assert!(model::score_better(4.0, 3.0));
}

#[test]
fn cold_first_shot_strips_conditional_mods_but_full_stacks_keeps_them() {
    let cat = catalog().expect("catalog");
    let (st, w) = state_for(&cat, "Primary", "Soma Prime");
    let ctx = model::context(&cat, &w, st.idx, &st);
    let opts = ctx.opts.to_json();
    let enemy = &ctx.enemy;

    let base_cold = evaluate_shot(&ctx.base, &[], enemy, GOAL_SHOT_COLD, &opts);
    let base_full = evaluate_shot(&ctx.base, &[], enemy, GOAL_SHOT, &opts);
    assert!(base_cold.effective(enemy) > 0.0);
    // Full stacks add target debuffs (Viral, Corrosive strip, ...) even with no mods.
    assert!(base_full.effective(enemy) > base_cold.effective(enemy));

    // Argon Scope is fully conditional (aiming after a weak point hit): cold ignores it.
    let argon = mod_named(&cat, &w, "Argon Scope");
    let cold_argon = evaluate_shot(&ctx.base, &[argon.clone()], enemy, GOAL_SHOT_COLD, &opts);
    let full_argon = evaluate_shot(&ctx.base, &[argon.clone()], enemy, GOAL_SHOT, &opts);
    assert!(close(
        cold_argon.health_total(),
        base_cold.health_total(),
        1e-9
    ));
    assert!(close(cold_argon.raw, base_cold.raw, 1e-9));
    assert!(full_argon.health_total() > base_full.health_total() * 1.05);

    // Galvanized Chamber: full +230% multishot, cold only its always-active +80%.
    let gc = mod_named(&cat, &w, "Galvanized Chamber");
    let cold_gc = evaluate_shot(&ctx.base, &[gc.clone()], enemy, GOAL_SHOT_COLD, &opts);
    let full_gc = evaluate_shot(&ctx.base, &[gc.clone()], enemy, GOAL_SHOT, &opts);
    assert!(close(cold_gc.raw, base_cold.raw * 1.8, 1e-9));
    // Full stacks: +230% multishot (×3.3 pellets) plus extra Puncture crit-chance stacks, so
    // the ratio is at least the pellet ratio.
    assert!(full_gc.raw >= base_full.raw * 3.3 - 1e-9);
    assert!(full_gc.effective(enemy) >= base_full.effective(enemy) * 3.3 - 1e-9);

    // Critical Delay (+200% crit chance, -20% fire rate): the fire-rate penalty is irrelevant
    // for a shot objective and the expected crit damage raises the shot.
    let crit_delay = mod_named(&cat, &w, "Critical Delay");
    let cold_cd = evaluate_shot(
        &ctx.base,
        &[crit_delay.clone()],
        enemy,
        GOAL_SHOT_COLD,
        &opts,
    );
    assert!(cold_cd.effective(enemy) > base_cold.effective(enemy));
    assert!(cold_cd.health_total() > base_cold.health_total());
    assert!(cold_cd.raw > base_cold.raw); // expected crit damage is part of the shot
}

#[test]
fn pellet_goal_measures_one_pellet_and_ignores_multishot() {
    let cat = catalog().expect("catalog");
    let (st, w) = state_for(&cat, "Primary", "Strun Wraith");
    let ctx = model::context(&cat, &w, st.idx, &st);
    let opts = ctx.opts.to_json();
    let enemy = &ctx.enemy;

    let base_pellet = evaluate_shot(&ctx.base, &[], enemy, GOAL_PELLET, &opts);
    let base_shot = evaluate_shot(&ctx.base, &[], enemy, GOAL_SHOT, &opts);
    assert!(base_pellet.effective(enemy) > 0.0);
    assert!(ctx.base.ms0 > 1.0, "Strun Wraith should be multi-pellet");
    // One pellet is a fraction of the whole trigger pull.
    assert!(base_shot.effective(enemy) > base_pellet.effective(enemy));
    assert!(base_shot.raw > base_pellet.raw);

    // Multishot mods raise damage per shot but must not change damage per pellet (neither the
    // pellet itself nor its per-pellet target-state proc rates).
    let sc = mod_named(&cat, &w, "Galvanized Hell");
    let pellet_sc = evaluate_shot(&ctx.base, &[sc.clone()], enemy, GOAL_PELLET, &opts);
    let shot_sc = evaluate_shot(&ctx.base, &[sc.clone()], enemy, GOAL_SHOT, &opts);
    assert!(close(pellet_sc.raw, base_pellet.raw, 1e-9));
    assert!(close(
        pellet_sc.effective(enemy),
        base_pellet.effective(enemy),
        1e-9
    ));
    assert!(shot_sc.raw > base_shot.raw * 2.0);

    // Cold first pellet: linear with the base pellet count (cold state has no target stacks)
    // and also independent of multishot mods.
    let base_cold = evaluate_shot(&ctx.base, &[], enemy, GOAL_SHOT_COLD, &opts);
    let base_pellet_cold = evaluate_shot(&ctx.base, &[], enemy, GOAL_PELLET_COLD, &opts);
    assert!(base_pellet_cold.effective(enemy) > 0.0);
    assert!(close(
        base_cold.raw,
        base_pellet_cold.raw * ctx.base.ms0,
        1e-9
    ));
    let pellet_cold_sc = evaluate_shot(&ctx.base, &[sc.clone()], enemy, GOAL_PELLET_COLD, &opts);
    let shot_cold_sc = evaluate_shot(&ctx.base, &[sc.clone()], enemy, GOAL_SHOT_COLD, &opts);
    assert!(close(pellet_cold_sc.raw, base_pellet_cold.raw, 1e-9));
    assert!(shot_cold_sc.raw > base_cold.raw * 1.5);

    // The optimizer honours the pellet objective like the other shot goals.
    let mut pellet_state = st.clone();
    pellet_state.goal = GOAL_PELLET.to_owned();
    let pctx = model::context(&cat, &w, pellet_state.idx, &pellet_state);
    let mut env = json!({});
    let chosen = model::optimize(&pctx, &pctx.lib, &mut env, false);
    let res = model::finish(&cat, &pctx, &chosen, None);
    assert_eq!(res.goal, GOAL_PELLET);
    assert!(close(
        res.built.score,
        res.shot_pellet.effective(&res.enemy),
        1e-9
    ));
    assert!(res.shot_pellet.effective(&res.enemy) > base_pellet.effective(enemy));
}

#[test]
fn direct_only_ttk_ignores_dot_ticks() {
    let cat = catalog().expect("catalog");
    let (st, w) = state_for(&cat, "Primary", "Soma Prime");
    let ctx = model::context(&cat, &w, st.idx, &st);
    let opts = ctx.opts.to_json();
    let enemy = &ctx.enemy;
    let env = json!({"T": 60.0, "shieldMech": false});

    // Hunter Munitions adds heavy Slash DoTs on crits: full TTK counts them, direct TTK does not.
    let hm = mod_named(&cat, &w, "Hunter Munitions");
    let full = evaluate_build(&ctx.base, &[hm.clone()], enemy, &env, GOAL_DPS, &opts);
    let direct = evaluate_build(
        &ctx.base,
        &[hm.clone()],
        enemy,
        &env,
        GOAL_TTK_DIRECT,
        &opts,
    );
    assert!(full.ev.ttk > 0.0 && direct.ev.ttk > 0.0);
    assert!(
        direct.ev.ttk > full.ev.ttk,
        "direct-only TTK ({}) should be slower than full TTK ({}) with DoTs",
        direct.ev.ttk,
        full.ev.ttk
    );
    assert!(full.score > direct.score);
    assert!(close(
        score_for_goal(
            &ctx.base,
            &[hm.clone()],
            enemy,
            &env,
            GOAL_TTK_DIRECT,
            &opts
        ),
        direct.score,
        1e-9
    ));
    // Without extra DoT sources the direct-only kill time can never be faster than the full one.
    let full0 = evaluate_build(&ctx.base, &[], enemy, &env, GOAL_DPS, &opts);
    let direct0 = evaluate_build(&ctx.base, &[], enemy, &env, GOAL_TTK_DIRECT, &opts);
    assert!(direct0.ev.ttk >= full0.ev.ttk - 1e-9);
}

#[test]
fn optimizer_goals_change_the_build_for_the_same_library() {
    let cat = catalog().expect("catalog");
    let (st, w) = state_for(&cat, "Primary", "Soma Prime");
    let keep = [
        "Serration",
        "Split Chamber",
        "Point Strike",
        "Vital Sense",
        "Speed Trigger",
        "Critical Delay",
        "Galvanized Chamber",
        "Vigilante Armaments",
    ];
    let run = |goal: &str| -> (warframe_core::web_engine::model::BuildResult, Vec<String>) {
        let mut s = st.clone();
        s.goal = goal.to_owned();
        let mut ctx = model::context(&cat, &w, s.idx, &s);
        ctx.lib.retain(|m| {
            m.get("name")
                .and_then(|v| v.as_str())
                .map(|n| keep.contains(&n))
                .unwrap_or(false)
        });
        let mut env = json!({});
        let chosen = model::optimize(&ctx, &ctx.lib, &mut env, false);
        let res = model::finish(&cat, &ctx, &chosen, None);
        let names = res
            .chosen
            .iter()
            .map(|m| {
                m.get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("?")
                    .to_string()
            })
            .collect();
        (res, names)
    };
    let (ttk_res, ttk_mods) = run(GOAL_DPS);
    let (direct_res, _direct_mods) = run(GOAL_TTK_DIRECT);
    let (full_res, full_mods) = run(GOAL_SHOT);
    let (cold_res, cold_mods) = run(GOAL_SHOT_COLD);
    let (pellet_res, _pellet_mods) = run(GOAL_PELLET);
    let (pellet_cold_res, _pellet_cold_mods) = run(GOAL_PELLET_COLD);
    assert_eq!(ttk_res.goal, GOAL_DPS);
    assert_eq!(direct_res.goal, GOAL_TTK_DIRECT);
    assert_eq!(cold_res.goal, GOAL_SHOT_COLD);
    assert!(!ttk_mods.is_empty() && !full_mods.is_empty() && !cold_mods.is_empty());

    let opts = model::context(&cat, &w, st.idx, &st).opts.to_json();
    let score_of = |res: &warframe_core::web_engine::model::BuildResult, goal: &str| -> f64 {
        model::evaluate_build(&res.base, &res.chosen, &res.enemy, &json!({}), goal, &opts).score
    };
    // Each goal's chosen build must be at least as good as the other goals' builds under it.
    let all = [
        &ttk_res,
        &direct_res,
        &full_res,
        &cold_res,
        &pellet_res,
        &pellet_cold_res,
    ];
    for (winner, goal) in [
        (&ttk_res, GOAL_DPS),
        (&direct_res, GOAL_TTK_DIRECT),
        (&full_res, GOAL_SHOT),
        (&cold_res, GOAL_SHOT_COLD),
        (&pellet_res, GOAL_PELLET),
        (&pellet_cold_res, GOAL_PELLET_COLD),
    ] {
        let own = score_of(winner, goal);
        assert!(close(own, winner.built.score, 1e-9));
        for other in all {
            let sc = score_of(other, goal);
            assert!(own + 1e-9 >= sc, "goal {goal}: winner {own} < other {sc}");
        }
    }
    // `score_for_goal` and `evaluate_build` agree, and shot/pellet goals match `evaluate_shot`.
    let base_opts = ctx_opts(&cat, &w, &st);
    for goal in [
        GOAL_DPS,
        GOAL_TTK_DIRECT,
        GOAL_SHOT,
        GOAL_SHOT_COLD,
        GOAL_PELLET,
        GOAL_PELLET_COLD,
    ] {
        let env = json!({"T": 60.0, "shieldMech": false});
        let sc = score_for_goal(
            &full_res.base,
            &full_res.chosen,
            &full_res.enemy,
            &env,
            goal,
            &base_opts,
        );
        let wb = evaluate_build(
            &full_res.base,
            &full_res.chosen,
            &full_res.enemy,
            &env,
            goal,
            &base_opts,
        );
        assert!(close(sc, wb.score, 1e-9));
        if matches!(
            goal_kind(goal),
            GoalKind::ShotFull | GoalKind::ShotCold | GoalKind::PelletFull | GoalKind::PelletCold
        ) {
            let shot = evaluate_shot(
                &full_res.base,
                &full_res.chosen,
                &full_res.enemy,
                goal,
                &base_opts,
            );
            assert!(close(wb.score, shot.effective(&full_res.enemy), 1e-9));
        }
    }
    // Full-stack and cold shot values are exposed on the result.
    assert!(full_res.shot_full.effective(&full_res.enemy) > 0.0);
    assert!(cold_res.shot_cold.effective(&cold_res.enemy) > 0.0);
    assert!(
        cold_res.shot_full.effective(&cold_res.enemy)
            > cold_res.shot_cold.effective(&cold_res.enemy)
    );
}

fn ctx_opts(
    cat: &warframe_core::web_engine::WebCatalog,
    w: &warframe_core::web_engine::WebWeapon,
    st: &BuildState,
) -> serde_json::Value {
    model::context(cat, w, st.idx, st).opts.to_json()
}
