//! Small benchmark/CLI used to validate the native engine outside the GUI.
//! Run with: cargo run --release -p warframe-core --example bench

use warframe_core::build::BuildOptions;
use warframe_core::enemy::EnemyConfig;
use warframe_core::optimize::{OptimizeConfig, optimize};
use warframe_core::{DataStore, EnemyStats, Slot};

fn main() -> Result<(), String> {
    let data = DataStore::load_embedded()?;
    let weapon = data
        .weapon(Slot::Primary, "Strun Wraith")
        .ok_or_else(|| "Strun Wraith not found".to_owned())?;
    let enemy_cfg = EnemyConfig::default_enemy(&data);
    let enemy = EnemyStats::from_config(&data, &enemy_cfg);
    let opts = BuildOptions {
        faction: Some(enemy.bonus_group.clone()),
        weak_mult: enemy.weak_mult,
        ..Default::default()
    };
    println!(
        "Weapon: {} | Enemy: {} lvl {} | pool {:.0}",
        weapon.name, enemy.name, enemy.level, enemy.pool
    );
    for fast in [true, false] {
        let cfg = if fast {
            OptimizeConfig {
                beam_width: 14,
                final_width: 18,
                polish_top: 3,
                polish_rounds: 1,
                mc_initial_runs: 12,
                mc_batch_runs: 12,
                mc_max_runs: 48,
                mc_candidates: 3,
                ..Default::default()
            }
        } else {
            OptimizeConfig::default()
        };
        let res = optimize(&data, weapon, 0, &enemy, &opts, None, &[], &cfg);
        println!(
            "\n{} mode: {:.1} ms, {} evals, analytic {:.0} dps, det ttk {:?}, mc ttk {:?}, race {}",
            if fast { "fast" } else { "precision" },
            res.elapsed_ms,
            res.candidates_evaluated,
            res.analytic.dps,
            res.deterministic.steady_ttk,
            res.monte_carlo.as_ref().and_then(|m| m.steady_ttk),
            res.race.len()
        );
        println!(
            "  cfg: base={:.1} sumA={:.1} P={:.2} rate={:.2} r={:.2} h={:.2} cc={:.2} cm={:.2} sc={:.3} fm={:.2} modBase={:.1} crit={:.2} gs={:.2}",
            res.cfg.b0,
            res.cfg.sum_a,
            res.cfg.p,
            res.cfg.fire_rate,
            res.cfg.sustained_rate,
            res.cfg.h,
            res.cfg.cc,
            res.cfg.cm,
            res.cfg.sc,
            res.cfg.fm,
            res.cfg.mod_base,
            res.analytic.crit_eff,
            res.cfg.gs
        );
        println!(
            "  direct={:.0} dot={:.0} dotMult={:.2} beam={} bonusE={:.2} b0={:.1} procs={:?}",
            res.analytic.direct,
            res.analytic.dot,
            res.cfg.dot_mult,
            res.cfg.beam.is_some(),
            res.cfg.proc_bonus[5],
            res.cfg.b0,
            res.cfg.w.map(|w| (w * 1000.0).round() / 1000.0)
        );
        for t in &res.analytic.per_type {
            println!("    {}: {:.0} dps stacks {:.1}", t.name, t.dps, t.stacks);
        }
        for (i, m) in res.mods.iter().enumerate() {
            println!("  {}. {}", i + 1, m.name);
        }
    }
    Ok(())
}
