use std::collections::BTreeMap;
use std::sync::Mutex;

use serde_json::json;
use warframe_core::riven_ranking::{RankingLive, RivenRankingReport, rank_riven_stats_live};
use warframe_core::web_engine::catalog;
use warframe_core::web_engine::compare::{CompareLive, compare_rivens_with_live};
use warframe_core::web_engine::model::{
    self, Budget, BuildState, EnemyConfig, ExhaustiveProgress, GOAL_DPS, GOAL_SHOT, LiveBuild,
    RivenState,
};

fn base_state(cat: &warframe_core::web_engine::WebCatalog, goal: &str) -> BuildState {
    let w = cat.weapon("Primary", "Strun Wraith").expect("weapon");
    let mut st = BuildState::for_weapon(cat, "Primary", "Strun Wraith", w.main_idx).expect("state");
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
    st
}

fn names_of(mods: &[serde_json::Value]) -> Vec<String> {
    mods.iter()
        .filter_map(|m| m.get("name").and_then(|v| v.as_str()).map(str::to_string))
        .collect()
}

fn riven(pairs: &[(&str, &str)], fac: &str) -> RivenState {
    let mut stats = BTreeMap::new();
    for (k, v) in pairs {
        stats.insert((*k).to_string(), (*v).to_string());
    }
    RivenState {
        on: true,
        el: String::new(),
        fac: fac.to_string(),
        stats,
    }
}

#[test]
fn optimize_live_emits_milestones_and_final_matches_optimize() {
    let cat = catalog().expect("catalog");
    for goal in [GOAL_DPS, GOAL_SHOT] {
        let st = base_state(&cat, goal);
        let w = st.w.clone().unwrap();
        let mut ctx = model::context(&cat, &w, st.idx, &st);
        ctx.lib.truncate(12);
        let mut env_ref = json!({});
        let expected = model::optimize(&ctx, &ctx.lib, &mut env_ref, false);

        let mut live: Vec<LiveBuild> = Vec::new();
        let mut env = json!({});
        let got = model::optimize_with_live(&ctx, &ctx.lib, &mut env, false, &mut |lb| {
            live.push(lb);
        });
        assert_eq!(names_of(&got), names_of(&expected), "goal {goal}");
        assert!(!live.is_empty(), "goal {goal}: no live snapshots");
        assert!(
            live.iter().any(|l| l.phase == "Haz analítico"),
            "goal {goal}: missing analytic beam snapshot"
        );
        assert!(
            live.iter().any(|l| l.phase == "Pulido"),
            "goal {goal}: missing polish snapshot"
        );
        assert_eq!(
            live.last().unwrap().phase,
            if goal == GOAL_DPS {
                "Carrera Monte Carlo"
            } else {
                "Final"
            },
            "goal {goal}: final phase"
        );
        for l in &live {
            assert_eq!(l.goal, goal);
            assert!(l.score.is_finite() && l.score > 0.0, "goal {goal}: score");
            assert!(!l.mods.is_empty(), "goal {goal}: mods");
        }
        let last = live.last().unwrap();
        assert!(!last.provisional);
        assert_eq!(last.mods, names_of(&expected));
        assert!(
            live.iter().any(|l| l.provisional),
            "goal {goal}: intermediate snapshots must be provisional"
        );
    }
}

#[test]
fn exhaustive_live_emits_provisional_leaders_without_changing_result() {
    let cat = catalog().expect("catalog");
    let st = base_state(&cat, GOAL_DPS);
    let w = st.w.clone().unwrap();
    let mut ctx = model::context(&cat, &w, st.idx, &st);
    ctx.lib.truncate(10);
    let mut en = model::Enumerator::new(ctx.lib.clone(), 8, 4);
    let heur = en.next_combo().expect("seed");
    let expected = model::run_exhaustive(&ctx, &heur, Budget::Fast);

    let mut live: Vec<LiveBuild> = Vec::new();
    let mut progress: Vec<ExhaustiveProgress> = Vec::new();
    let (mods, info) = model::run_exhaustive_live(
        &ctx,
        &heur,
        Budget::Fast,
        &mut |p| progress.push(p),
        &mut |l| live.push(l),
        &|| false,
    );
    assert_eq!(names_of(&mods), names_of(&expected.0));
    assert_eq!(info.tested, expected.1.tested);
    assert!(!progress.is_empty());
    assert!(!live.is_empty(), "exhaustive live never emitted");
    let last = live.last().unwrap();
    for l in &live {
        assert_eq!(l.phase, "Exhaustiva");
        assert!(l.provisional, "scan leaders are provisional (coarse score)");
        assert_eq!(l.goal, GOAL_DPS);
        assert_eq!(l.mods.len(), 8);
        assert!(l.score.is_finite() && l.score > 0.0);
    }
    assert!(
        live.iter().all(|l| l.score <= last.score + 1e-9),
        "leaders must not regress"
    );
}

#[test]
fn ranking_live_emits_top5_and_negative_phase() {
    let cat = catalog().expect("catalog");
    let st = base_state(&cat, GOAL_DPS);
    let live: Mutex<Vec<RankingLive>> = Mutex::new(Vec::new());
    let report: Mutex<Option<Option<RivenRankingReport>>> = Mutex::new(None);
    let on_progress = |_p: warframe_core::riven_ranking::RankingProgress| {};
    let on_live = |l: RankingLive| {
        live.lock().unwrap().push(l);
    };
    let res = rank_riven_stats_live(
        &cat,
        &st,
        warframe_core::riven_ranking::RankingMode::RivenOnly,
        &on_progress,
        &on_live,
        &|| false,
    )
    .expect("ranking");
    *report.lock().unwrap() = Some(res);
    let snapshots = live.lock().unwrap().clone();
    assert!(!snapshots.is_empty(), "ranking live never emitted");
    let pos: Vec<&RankingLive> = snapshots
        .iter()
        .filter(|s| s.phase == "Stats positivas y combinaciones")
        .collect();
    assert!(pos.iter().any(|s| !s.entries.is_empty()));
    for s in &pos {
        assert!(s.entries.len() <= 5, "top 5 cap");
        assert!(
            s.entries.windows(2).all(|w| w[0].score >= w[1].score),
            "entries sorted descending"
        );
        for e in &s.entries {
            assert!(!e.title.is_empty());
            assert!(e.score.is_finite());
            assert!(e.gain_pct.is_finite());
        }
    }
    let neg: Vec<&RankingLive> = snapshots
        .iter()
        .filter(|s| s.phase == "Stats negativas")
        .collect();
    assert!(!neg.is_empty(), "negative phase live snapshot missing");
    assert!(
        neg.iter().any(|s| !s.entries.is_empty()),
        "negative phase should publish at least one provisional negative"
    );
    assert!(report.lock().unwrap().as_ref().unwrap().is_some());
}

#[test]
fn shot_goal_near_tied_candidates_sort_without_panic() {
    // Regression: Daño por disparo + Auto arcanos + Primary Crux + Riven on Strun Wraith against
    // a custom Neutralyst (shield + armor + weak points). Shot-damage candidates include many
    // near-tied scores; the fuzzy `better_rate` comparator is not transitive and used to make
    // Rust's sort panic ("comparison function does not correctly implement a total order").
    let cat = catalog().expect("catalog");
    let w = cat.weapon("Primary", "Strun Wraith").expect("weapon");
    let mut st =
        BuildState::for_weapon(&cat, "Primary", "Strun Wraith", w.main_idx).expect("state");
    st.goal = GOAL_SHOT.to_string();
    st.t = 60.0;
    st.cond = true;
    st.weak = 25.0;
    st.reload = true;
    st.level = 100.0;
    st.eximus = true;
    st.sp = true;
    st.shield_mech = true;
    st.custom = EnemyConfig {
        faction: "Neutralyst".into(),
        health: 300.0,
        shield: 500.0,
        armor: 500.0,
        cap: 0.0,
        base: 1.0,
    };
    st.inc = [1, 1, 1];
    st.arc = "Primary Crux".to_string();
    st.arc_state = model::auto_arc_condition_state(&model::ArcaneState::default());
    st.rv = riven(&[("cd", "145.7"), ("ms", "191"), ("rl", "-31.3")], "");
    let ctx = model::context(&cat, &w, st.idx, &st);
    let mut env = json!({});
    let mut live = Vec::new();
    let chosen =
        model::optimize_with_live(&ctx, &ctx.lib, &mut env, false, &mut |lb| live.push(lb));
    assert_eq!(chosen.len(), 8, "expected a full 8-mod build");
    let score = model::score_for_goal(
        &ctx.base,
        &chosen,
        &ctx.enemy,
        &env,
        GOAL_SHOT,
        &ctx.opts.to_json(),
    );
    assert!(
        score.is_finite() && score > 0.0,
        "finite shot score: {score}"
    );
    assert!(
        live.last()
            .is_some_and(|l| l.phase == "Final" && !l.provisional)
    );
}

#[test]
fn compare_live_emits_both_sides_and_comparing_phase() {
    let cat = catalog().expect("catalog");
    let w = cat.weapon("Primary", "Strun Wraith").expect("weapon");
    let st = base_state(&cat, GOAL_DPS);
    let base = st.clone();
    let a = riven(&[("dmg", "200"), ("cc", "100")], "");
    let b = riven(&[("ms", "120"), ("cd", "80")], "");
    let live: Mutex<Vec<CompareLive>> = Mutex::new(Vec::new());
    let on_live = |l: CompareLive| {
        live.lock().unwrap().push(l);
    };
    let res = compare_rivens_with_live(&cat, &w, &base, &a, &b, &on_live);
    assert!(res.is_ok(), "compare failed: {:?}", res.err());
    let snapshots = live.lock().unwrap().clone();
    assert!(!snapshots.is_empty(), "compare live never emitted");
    assert!(
        snapshots.iter().any(|s| s.phase == "Optimizando Riven A"),
        "missing A phase"
    );
    assert!(
        snapshots.iter().any(|s| s.phase == "Optimizando Riven B"),
        "missing B phase"
    );
    assert!(
        snapshots
            .iter()
            .any(|s| s.phase == "Comparando rendimiento"),
        "missing comparing phase"
    );
    let last = snapshots.last().unwrap();
    assert_eq!(last.phase, "Comparando rendimiento");
    assert!(last.a.is_some() && last.b.is_some());
    for side in [last.a.as_ref().unwrap(), last.b.as_ref().unwrap()] {
        assert!(!side.mods.is_empty());
        assert!(side.score.is_finite() && side.score > 0.0);
        assert!(!side.provisional);
    }
}
