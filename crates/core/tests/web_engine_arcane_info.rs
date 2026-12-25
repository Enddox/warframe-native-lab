//! Port of `arcaneInfo` (web `src/lib/build/model.ts`) against real catalog data.

use serde_json::Value;
use warframe_core::web_engine::WebCatalog;
use warframe_core::web_engine::model::{self, ArcaneState};

fn catalog() -> &'static WebCatalog {
    warframe_core::web_engine::catalog().expect("catalog")
}

fn info(slot: &str, weapon: &str, arc: &str, state: &ArcaneState) -> String {
    let cat = catalog();
    let w = cat.weapon(slot, weapon).expect("weapon");
    model::arcane_info(cat, &w, arc, state)
}

fn arcane_note(name: &str) -> String {
    catalog()
        .arcane_list()
        .iter()
        .find(|a| a.get("name").and_then(Value::as_str) == Some(name))
        .and_then(|a| a.get("note").and_then(Value::as_str))
        .unwrap_or("")
        .to_string()
}

#[test]
fn arcane_info_crit_stacks_weak_crit_and_kinship() {
    let st = ArcaneState::default();
    assert_eq!(
        info("Secondary", "Lex Prime", "Secondary Enervate", &st),
        "+10% absolute crit chance per hit; the stacks reset after 6 big critical hits (orange or red crits). Simulated multishot hits from the same shot count as one hit; at most 30 activations per second."
    );

    assert_eq!(
        info("Secondary", "Lex Prime", "Cascadia Accuracy", &st),
        "+300% critical chance on Weak Point hits for 4 s after rolling (rank 5). Additive with mods like Pistol Gambit and Pistol Acuity; only Weak Point hits are affected. Counted only when Roll buff active is on in the arcane slot (currently on)."
    );
    let off = ArcaneState {
        accuracy: false,
        ..st.clone()
    };
    assert_eq!(
        info("Secondary", "Lex Prime", "Cascadia Accuracy", &off),
        "+300% critical chance on Weak Point hits for 4 s after rolling (rank 5). Additive with mods like Pistol Gambit and Pistol Acuity; only Weak Point hits are affected. Counted only when Roll buff active is on in the arcane slot (currently off)."
    );

    assert_eq!(
        info("Secondary", "Lex Prime", "Secondary Kinship", &st),
        "+20.04% critical chance per active Warframe buff applied to allies (rank 5), additive with critical chance mods. Counted with 3 active buffs (+60.12%); set the number of Active Warframe buffs in the arcane slot. Starts at 3 buffs (the wiki example); Auto arcanes evaluates Secondary Kinship with 3 buffs, while selecting it manually lets you use any count up to 99."
    );
    let one = ArcaneState {
        kinship_buffs: 1,
        ..st.clone()
    };
    assert!(
        info("Secondary", "Lex Prime", "Secondary Kinship", &one)
            .contains("Counted with 1 active buff (+20.04%);")
    );
    let five = ArcaneState {
        kinship_buffs: 5,
        ..st.clone()
    };
    assert!(
        info("Secondary", "Lex Prime", "Secondary Kinship", &five)
            .contains("Counted with 5 active buffs (+100.20%);")
    );
}

#[test]
fn arcane_info_proc_stacks_plated_round_armor_and_energy() {
    let st = ArcaneState::default();
    assert_eq!(
        info("Primary", "Strun Wraith", "Primary Frostbite", &st),
        "On applying a Cold status effect: +3% Critical Damage and +2.25% Multishot per stack at rank 5, up to 40 stacks, for 12 s. All stacks share one timer and are lost together. Uses expected stacks from this primary's Cold procs (multishot feedback loop solved); external sources are not counted and the simulation uses those expected values."
    );
    assert_eq!(
        info("Primary", "Strun Wraith", "Primary Plated Round", &st),
        "On reloading a primary magazine: damage bonus = 15 x sqrt(5 x magazine size) x reloaded fraction for 10 s at rank 5, additive with Serration. Bows, battery magazines (AmmoType None) and melee cannot trigger it; partial reloads are not simulated. Modeled as the sustained average over the magazine firing time."
    );
    assert_eq!(
        info("Primary", "Strun Wraith", "Primary Overcharge", &st),
        "While Energy is above 90%: +350% Multishot at 1000 maximum Energy, scaling linearly with max Energy (rank 5), additive with multishot mods. Current Energy above 90%: on; Warframe max energy: 1000 → +350% Multishot."
    );
    let half = ArcaneState {
        primary_overcharge_energy: 500.0,
        ..st.clone()
    };
    assert_eq!(
        info("Primary", "Strun Wraith", "Primary Overcharge", &half),
        "While Energy is above 90%: +350% Multishot at 1000 maximum Energy, scaling linearly with max Energy (rank 5), additive with multishot mods. Current Energy above 90%: on; Warframe max energy: 500 → +175% Multishot."
    );
    let off = ArcaneState {
        primary_overcharge_active: false,
        ..st.clone()
    };
    assert!(
        info("Primary", "Strun Wraith", "Primary Overcharge", &off)
            .ends_with("Current Energy above 90%: off; Warframe max energy: 1000 → +0% Multishot.")
    );

    assert_eq!(
        info("Primary", "Strun Wraith", "Primary Bulwark", &st),
        "Damage bonus = min(500%, max(Warframe Armor - 1000, 0) x 1.0%) at rank 5, additive with Serration. Current Warframe armor: 1500 → +500% damage (0-1000 armor gives nothing; caps at 1500 armor)."
    );
    let low = ArcaneState {
        warframe_armor: 900.0,
        ..st.clone()
    };
    assert_eq!(
        info("Primary", "Strun Wraith", "Primary Bulwark", &low),
        "Damage bonus = min(500%, max(Warframe Armor - 1000, 0) x 1.0%) at rank 5, additive with Serration. Current Warframe armor: 900 → +0% damage (0-1000 armor gives nothing; caps at 1500 armor)."
    );
}

#[test]
fn arcane_info_reload_vendetta_fractal_and_sharspshot() {
    let st = ArcaneState::default();
    assert_eq!(
        info("Primary", "Strun Wraith", "Shotgun Vendetta", &st),
        "On killing an enemy within 5 m with a shotgun: +180% Multishot and +75% Reload Speed for 15 s at rank 5, additive with multishot and reload mods. Counted only when Kill within 5 m (sustained) is on (currently on); assumes the buff is kept refreshed."
    );
    assert_eq!(
        info("Primary", "Strun Wraith", "Fractalized Reset", &st),
        "On ability cast: +240% Reload Speed for 5 s at rank 5, additive with reload mods like Fast Hands. Counted only when Ability cast in last 5 s is on (currently on); ability cast uptime is not otherwise simulated."
    );
    assert_eq!(
        info("Primary", "Paris Prime", "Longbow Sharpshot", &st),
        "On Weak Point Hit: the next shot deals +300% damage at rank 5, multiplicative with mods like Serration. Bows only (not crossbows). Modeled as expected next-shot factor 1 + 300% x P(any weak-point pellet in the previous shot) from the Weak point hits setting; first-shot and same-shot multishot edge cases are simplified."
    );
}

#[test]
fn arcane_info_encumber_damage_and_utilities() {
    let st = ArcaneState::default();
    assert_eq!(
        info("Secondary", "Lex Prime", "Secondary Encumber", &st),
        "24% chance per status effect from this secondary to apply one extra random status effect (13 standard types, excluding Tau/Bind/Marrow/Rend), at most one per shot/instant. Exact chance per shot with floor(status chance) guaranteed procs plus the fractional proc per pellet, and fractional multishot handled as its own pellet roll. In the simulation, forced procs also count toward the trigger chance."
    );
    assert_eq!(
        info("Melee", "Skana", "Melee Retaliation", &st),
        "Melee damage bonus = 30% x floor(Current Shields / 200) + 15% x floor(Current Overshields / 200) at rank 5, additive with mods like Pressure Point. Current shields: 2800; overshields: 1600 → +540% damage."
    );
    let partial = ArcaneState {
        retaliation_shields: 650.0,
        retaliation_overshields: 250.0,
        ..st.clone()
    };
    assert_eq!(
        info("Melee", "Skana", "Melee Retaliation", &partial),
        "Melee damage bonus = 30% x floor(Current Shields / 200) + 15% x floor(Current Overshields / 200) at rank 5, additive with mods like Pressure Point. Current shields: 650; overshields: 250 → +105% damage."
    );

    let dexterity = arcane_note("Secondary Dexterity");
    assert_eq!(
        info("Secondary", "Lex Prime", "Secondary Dexterity", &st),
        dexterity
    );
    assert_eq!(
        info("Secondary", "Lex Prime", "Secondary Outburst", &st),
        format!("Not modeled: {}", arcane_note("Secondary Outburst"))
    );
    assert_eq!(info("Secondary", "Lex Prime", "", &st), "");
}

#[test]
fn arcane_info_more_kinds_and_states() {
    let st = ArcaneState::default();
    assert_eq!(
        info("Secondary", "Lex Prime", "Cascadia Overcharge", &st),
        "+300% critical chance while Overshields are active (rank 5). Additive with critical chance mods: base crit x (1 + crit mods + 3.0). Counted only when Overshields active is on in the arcane slot (currently on)."
    );
    let off = ArcaneState {
        overcharge: false,
        ..st.clone()
    };
    assert!(
        info("Secondary", "Lex Prime", "Cascadia Overcharge", &off).ends_with(
            "Counted only when Overshields active is on in the arcane slot (currently off)."
        )
    );

    assert_eq!(
        info("Melee", "Skana", "Melee Exposure", &st),
        "On ability cast: adds +60% Corrosive Damage per stack to melee strikes for 25 s at rank 5, up to 4 stacks (+240%), sharing one refreshed timer. Current stacks: 4 (+240% Corrosive damage as a direct element); ability casts are not otherwise simulated."
    );
    let two = ArcaneState {
        melee_exposure_stacks: 2.0,
        ..st.clone()
    };
    assert_eq!(
        info("Melee", "Skana", "Melee Exposure", &two),
        "On ability cast: adds +60% Corrosive Damage per stack to melee strikes for 25 s at rank 5, up to 4 stacks (+240%), sharing one refreshed timer. Current stacks: 2 (+120% Corrosive damage as a direct element); ability casts are not otherwise simulated."
    );
    assert_eq!(
        info("Secondary", "Lex Prime", "Conjunction Voltage", &st),
        "Each Electricity proc adds 1 stack for 12 s: +1.5% reload speed and +3.0% multishot per stack (rank 5), up to 40 stacks. All stacks share one timer and are lost together. Expected stacks use the exact capped Poisson shared-timer formula and solve the multishot/reload feedback loop."
    );
    assert!(info("Secondary", "Lex Prime", "Cascadia Flare", &st).starts_with(
        "Each Heat proc adds 1 stack of secondary damage for 10 s, up to 40 stacks (12% per stack, max 480% base damage)"
    ));
    assert_eq!(
        info("Melee", "Skana", "Melee Doughty", &st),
        "Adds +round(Puncture share x modded Status Chance in percent x 0.1 x 1.0, one decimal) Critical Multiplier, capped at +50x. Computed from the modded weapon's final Puncture share and total status chance (including mods and stacks), then added flat to the final Critical Multiplier."
    );
    assert_eq!(
        info("Melee", "Skana", "Melee Careen", &st),
        "Deals x2.5 damage to fully frozen enemies (10 Cold stacks) at rank 5. Rolling to apply Cold around the player is not simulated; the multiplier applies when the target reaches 10 Cold stacks from melee Cold procs (analytic uses the probability of 10 Cold stacks, simulation checks real stacks). Incoming critical damage from freezing is already part of the Cold status curve."
    );
    assert_eq!(
        info("Melee", "Skana", "Melee Duplicate", &st),
        "On Base (yellow, critical tier 1) Critical Hits: 100% chance at rank 5 for the attack to strike a second time, rerolling critical tier and status chance. Modeled as a direct-damage multiplier 1 + chance x P(tier 1) from the current modded crit chance; extra duplicate status rolls and forced-proc exceptions are not separately simulated."
    );
    assert_eq!(
        info("Secondary", "Lex Prime", "Secondary Deadhead", &st),
        "+120% damage per Weak Point kill stack (up to 3 stacks = +360%), 24 s and decay one at a time. Rank 5 passive: +30% headshot multiplier (additive with other headshot bonuses) and -50% recoil (recoil not modelled). Weak Point kills follow the Weak point hits setting."
    );
    assert_eq!(
        info("Secondary", "Lex Prime", "Secondary Merciless", &st),
        "+30% damage per kill stack (up to 12 stacks = +360%), 4 s timer and decay one at a time; passive +30% reload speed"
    );
    assert_eq!(
        info("Primary", "Strun Wraith", "Primary Crux", &st),
        "On Weak Point Hit: +30% Status Chance and +6% Ammo Efficiency per stack for 10 s at rank 5, up to 10 stacks. All stacks are lost when the timer expires; each weak-point pellet can add a stack. Uses Weak point hits setting; expected stacks solve the ammo-efficiency/sustained-rate loop and the simulation uses those expected values."
    );
}

#[test]
fn exilus_helpers_match_web() {
    let cat = catalog();
    let w = cat.weapon("Primary", "Strun Wraith").expect("weapon");
    let entry = w.main_entry();
    let opts = model::exilus_options(cat, &w, entry);
    assert!(!opts.is_empty());
    assert!(
        opts.iter()
            .all(|m| m.get("exilus") == Some(&Value::Bool(true)))
    );
    let first = &opts[0];
    assert_eq!(
        model::exilus_info(Some(first)),
        first.get("note").and_then(Value::as_str).unwrap_or("")
    );
    assert_eq!(model::exilus_info(None), "");
    let no_note = serde_json::json!({"name": "Test"});
    assert_eq!(model::exilus_info(Some(&no_note)), "Utility mod.");
}
