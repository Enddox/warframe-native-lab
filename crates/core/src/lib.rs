//! Pure-Rust Warframe build engine used by the native desktop frontend.
//!
//! This crate has no UI dependencies so it can be tested with `cargo test -p warframe-core`
//! or reused from a CLI/service later.

pub mod analytic;
pub mod beam;
pub mod build;
pub mod catalog;
pub mod combat;
pub mod data;
pub mod enemy;
pub mod optimize;
pub mod riven;
pub mod riven_ranking;
pub mod riven_shapes;
pub mod riven_stats;
pub mod types;
pub mod web_engine;

pub use analytic::{AnalyticResult, evaluate_analytic, score_analytic};
pub use build::{BuildOptions, ConfiguredBuild, configure};
pub use combat::{FightResult, simulate, steady_samples};
pub use riven::RivenStats;
pub use types::DataStore;
pub use types::{Arcane, EnemyStats, Mod, Slot, Weapon};
