use serde_json::{Value, json};
use warframe_core::web_engine::catalog;
use warframe_core::web_engine::model::{
    self, Budget, BuildState, EnemyConfig, Enumerator, GOAL_DPS, GOAL_SHOT, score_for_goal,
};

fn names(mods: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = mods
        .iter()
        .filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_string))
        .collect();
    out.sort();
    out
}

/// The parallel batched exhaustive scan must visit every valid combination once and return the
/// same build (and the true optimum for a small library, where all candidates fit in `top`) as a
/// serial brute-force pass with `score_for_goal`, for both TTK and shot goals.
#[test]
fn exhaustive_parallel_matches_bruteforce_and_is_deterministic() {
    let cat = catalog().expect("catalog");
    for goal in [GOAL_DPS, GOAL_SHOT] {
        let w = cat.weapon("Primary", "Strun Wraith").expect("weapon");
        let mut st =
            BuildState::for_weapon(&cat, "Primary", "Strun Wraith", w.main_idx).expect("state");
        st.goal = goal.to_string();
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
        let mut ctx = model::context(&cat, &w, st.idx, &st);
        ctx.lib.truncate(10);
        let lib = ctx.lib.clone();
        // Any valid 8-mod starting point works as the heuristic seed; the exhaustive scan still
        // covers every combination of the 10-mod library.
        let mut seed = Enumerator::new(lib.clone(), 8, 4);
        let heur = seed.next_combo().expect("seed combination");

        let (mods, info) = model::run_exhaustive(&ctx, &heur, Budget::Fast);
        let (mods2, info2) = model::run_exhaustive(&ctx, &heur, Budget::Fast);

        assert!(info.complete, "goal {goal}: expected complete scan");
        assert!(!info.cancelled, "goal {goal}: unexpected cancellation");
        assert_eq!(info.pool, 10, "goal {goal}: pool");
        assert_eq!(info.r, 8, "goal {goal}: r");
        assert_eq!(
            names(&mods),
            names(&mods2),
            "goal {goal}: not deterministic"
        );
        assert_eq!(info.tested, info2.tested, "goal {goal}: tested differs");

        // Serial brute-force reference over all valid combinations of the same library.
        let opts = ctx.opts.to_json();
        let fine_env = json!({});
        let mut en = Enumerator::new(lib.clone(), 8, 4);
        let mut best = f64::NEG_INFINITY;
        let mut count = 0usize;
        while let Some(combo) = en.next_combo() {
            count += 1;
            let mut all = ctx.fixed.clone();
            all.extend(combo);
            let sc = score_for_goal(&ctx.base, &all, &ctx.enemy, &fine_env, goal, &opts);
            if sc > best {
                best = sc;
            }
        }
        assert_eq!(info.tested, count, "goal {goal}: tested vs valid combos");

        let mut all = ctx.fixed.clone();
        all.extend(mods.clone());
        let got = score_for_goal(&ctx.base, &all, &ctx.enemy, &fine_env, goal, &opts);
        assert!(
            (got - best).abs() <= 1e-9 * best.abs().max(1.0),
            "goal {goal}: exhaustive score {got} != brute-force best {best}"
        );
    }
}
