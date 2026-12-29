//! Headless UI tests for the egui app using `egui_kittest` (no snapshots / no GPU).
//!
//! Every test builds a detached `WarframeApp` (`new_detached`), so no eframe storage or
//! `%APPDATA%` state is read or written. Heavy workers are never awaited: the only build job
//! started here fails validation immediately, and the Riven comparison (if still running when the
//! test finishes) is left to exit on its own.

use std::time::{Duration, Instant};

use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use warframe_core::Slot;
use warframe_core::riven::RivenStats;
use warframe_core::riven_ranking::{
    NegativeStatRank, PositiveComboEntry, PositiveComboRank, PositiveStatRank, RankingLive,
    RankingLiveEntry, RivenRankingReport, RivenRecommendation, UnmodeledNegative,
};
use warframe_core::riven_shapes::RivenShape;
use warframe_core::riven_stats::RivenClass;
use warframe_core::web_engine::catalog;
use warframe_core::web_engine::compare::{CompareLive, CompareSideLive};
use warframe_native::app::WarframeApp;
use warframe_native::state::{BuildLive, Page};
use warframe_native::theme;

fn harness(w: f32, h: f32, ppp: f32) -> Harness<'static, WarframeApp> {
    let mut harness = Harness::builder()
        .with_size([w, h])
        .with_pixels_per_point(ppp)
        .with_max_steps(60)
        .build_ui_state(
            |ui, app: &mut WarframeApp| app.draw(ui),
            WarframeApp::new_detached(),
        );
    theme::install(&harness.ctx);
    harness.run();
    harness
}

fn page_harness(page: Page) -> Harness<'static, WarframeApp> {
    let mut harness = harness(1320.0, 860.0, 1.0);
    harness.state_mut().page = page;
    harness.run();
    harness
}

fn has_label(harness: &Harness<'_, WarframeApp>, label: &str) -> bool {
    harness.query_all_by_label(label).next().is_some()
}

fn assert_label(harness: &Harness<'_, WarframeApp>, label: &str) {
    assert!(
        has_label(harness, label),
        "expected a node labelled {label:?}"
    );
}

fn has_role_label(harness: &Harness<'_, WarframeApp>, role: Role, label: &str) -> bool {
    harness
        .query_all_by_role_and_label(role, label)
        .next()
        .is_some()
}

fn assert_role_label(harness: &Harness<'_, WarframeApp>, role: Role, label: &str) {
    assert!(
        has_role_label(harness, role, label),
        "expected a {role:?} node labelled {label:?}"
    );
}

/// Clicks the first matching node via AccessKit (works even when clipped/scrolled).
fn click_role_label(harness: &mut Harness<'_, WarframeApp>, role: Role, label: &str) {
    harness
        .get_all_by_role_and_label(role, label)
        .next()
        .unwrap_or_else(|| panic!("no {role:?} labelled {label:?}"))
        .click_accesskit();
    harness.run();
}

fn click_button_nth(harness: &mut Harness<'_, WarframeApp>, label: &str, index: usize) {
    harness
        .get_all_by_role_and_label(Role::Button, label)
        .nth(index)
        .unwrap_or_else(|| panic!("no button #{index} labelled {label:?}"))
        .click_accesskit();
    harness.run();
}

/// Header tab button: header is always drawn before the page, so it is the first match.
fn click_tab(harness: &mut Harness<'_, WarframeApp>, label: &str) {
    click_button_nth(harness, label, 0);
}

fn click_checkbox(harness: &mut Harness<'_, WarframeApp>, label: &str) {
    click_role_label(harness, Role::CheckBox, label);
}

fn type_into_only_text_input(harness: &mut Harness<'_, WarframeApp>, text: &str) {
    harness
        .get_all_by_role(Role::TextInput)
        .next()
        .expect("text input")
        .focus();
    harness.run();
    harness
        .get_all_by_role(Role::TextInput)
        .next()
        .expect("text input")
        .type_text(text);
    harness.run();
}

fn click_combo_with_value(harness: &mut Harness<'_, WarframeApp>, value: &str) {
    // Scroll the combo into view first so the pointer click lands inside the scroll viewport.
    harness
        .get_all_by_role(Role::ComboBox)
        .find(|node| node.value().as_deref() == Some(value))
        .unwrap_or_else(|| panic!("no ComboBox with value {value:?}"))
        .scroll_to_me();
    harness.run();
    harness
        .get_all_by_role(Role::ComboBox)
        .find(|node| node.value().as_deref() == Some(value))
        .unwrap_or_else(|| panic!("no ComboBox with value {value:?} after scrolling"))
        .click();
    harness.run();
}

#[test]
fn navigation_tabs_and_about_modal() {
    let mut h = harness(1320.0, 860.0, 1.0);
    assert_eq!(h.state().page, Page::Weapons);

    // (tab label, expected page, a heading / phrase that identifies the page content)
    let pages = [
        ("Inicio", Page::Home, "Estado de paridad"),
        ("Armas", Page::Weapons, "Catálogo de armas"),
        ("Build", Page::Build, "Arma y ataque"),
        (
            "Comparar Rivens",
            Page::Riven,
            "Arma, enemigo y condiciones",
        ),
        (
            "Ranking Riven",
            Page::RivenRanking,
            "Ranking de stats Riven",
        ),
        ("Biblioteca", Page::Library, "Biblioteca de mods y arcanos"),
        ("Info / Modelo", Page::Info, "Arquitectura"),
        ("Cambios", Page::Changelog, "Cambios de la app nativa"),
    ];
    for (tab, page, marker) in pages {
        click_tab(&mut h, tab);
        assert_eq!(h.state().page, page, "tab {tab:?} should select {page:?}");
        assert_label(&h, marker);
    }

    // "Acerca de" opens the modal and its close button closes it.
    click_role_label(&mut h, Role::Button, "Acerca de");
    assert!(h.state().show_about);
    assert_label(&h, "Acerca de Warframe Native Lab");
    assert_label(
        &h,
        "Aplicación de escritorio 100% Rust (egui/eframe) para consultar armas, optimizar builds y comparar Rivens con un motor de daño local.",
    );
    assert_role_label(&h, Role::Button, "Close window");
    click_role_label(&mut h, Role::Button, "Close window");
    assert!(!h.state().show_about);
    assert!(!has_label(&h, "Acerca de Warframe Native Lab"));

    // The modal can also be reopened after closing.
    click_role_label(&mut h, Role::Button, "Acerca de");
    assert!(h.state().show_about);
}

#[test]
fn weapons_catalog_filter_detail_advanced_and_use_in_build() {
    let mut h = page_harness(Page::Weapons);

    assert_label(&h, "Catálogo de armas");
    assert_role_label(&h, Role::Button, "Primary  202");
    assert_role_label(&h, Role::Button, "Secondary  157");
    assert_role_label(&h, Role::Button, "Melee  264");
    assert_role_label(&h, Role::Button, "Robotic  21");
    assert_label(&h, "Mostrando 202 de 202 armas primarias.");

    // Search "Soma Prime" -> single row.
    type_into_only_text_input(&mut h, "Soma Prime");
    assert_label(&h, "Mostrando 1 de 202 armas primarias.");
    assert_role_label(&h, Role::Button, "Soma Prime");

    // Selecting the row shows the Soma Prime detail with its attack mode picker.
    click_role_label(&mut h, Role::Button, "Soma Prime");
    assert_eq!(
        h.state().weapons.selected,
        Some((Slot::Primary, "Soma Prime".to_owned()))
    );
    assert_label(&h, "Modo de ataque");
    assert_role_label(&h, Role::Button, "Build mods");
    // Header label of the detail card.
    assert!(
        h.query_all_by_role_and_label(Role::Label, "Soma Prime")
            .next()
            .is_some()
    );

    // Advanced stats toggle adds the "Eficacia crítica" column.
    assert!(!has_role_label(&h, Role::Button, "Eficacia crítica"));
    click_checkbox(&mut h, "Estadísticas avanzadas");
    assert!(h.state().weapons.advanced_stats);
    assert_role_label(&h, Role::Button, "Eficacia crítica");
    assert_role_label(&h, Role::Button, "Daño esperado");

    // Row "Build" button (the header tab "Build" is the first button with that label).
    click_button_nth(&mut h, "Build", 1);
    let app = h.state();
    assert_eq!(app.page, Page::Build);
    assert_eq!(app.build.form.weapon_name, "Soma Prime");
    assert_eq!(app.build.form.weapon_slot, Slot::Primary);
    let expected_idx = catalog()
        .expect("catalog")
        .weapon("Primary", "Soma Prime")
        .expect("Soma Prime in catalog")
        .main_idx;
    assert_eq!(app.build.form.attack_index, expected_idx);
}

#[test]
fn robotic_catalog_finds_verglas_prime_and_opens_build() {
    let mut h = page_harness(Page::Weapons);

    click_role_label(&mut h, Role::Button, "Robotic  21");
    assert_eq!(h.state().weapons.slot, Slot::Robotic);
    assert_label(&h, "Mostrando 21 de 21 armas robóticas.");

    type_into_only_text_input(&mut h, "Verglas Prime");
    assert_label(&h, "Mostrando 1 de 21 armas robóticas.");
    assert_role_label(&h, Role::Button, "Verglas Prime");

    click_role_label(&mut h, Role::Button, "Verglas Prime");
    assert_eq!(
        h.state().weapons.selected,
        Some((Slot::Robotic, "Verglas Prime".to_owned()))
    );
    assert!(has_role_label(&h, Role::Button, "Build mods"));
    assert!(has_role_label(&h, Role::Button, "Comparar Rivens"));

    // Row "Build" button (the header tab "Build" is the first button with that label).
    click_button_nth(&mut h, "Build", 1);
    let app = h.state();
    assert_eq!(app.page, Page::Build);
    assert_eq!(app.build.form.weapon_slot, Slot::Robotic);
    assert_eq!(app.build.form.weapon_name, "Verglas Prime");
}

#[test]
fn build_controls_toggle_and_start_loading_state() {
    let mut h = page_harness(Page::Build);

    // Key controls are rendered.
    assert_label(&h, "Build optimizer");
    assert_label(&h, "Arcano");
    assert_label(&h, "Exilus");
    assert_role_label(&h, Role::CheckBox, "Auto arcanos");
    assert_label(&h, "Duración del combate");
    assert_role_label(&h, Role::CheckBox, "Incluir tiempo de recarga");
    assert_label(&h, "Puntos débiles");
    assert_role_label(&h, Role::CheckBox, "Mods condicionales");
    assert_role_label(&h, Role::Button, "Optimizar y simular");
    assert_role_label(&h, Role::Button, "Búsqueda exhaustiva");
    assert_label(&h, "Objetivo del optimizador");
    assert_label(&h, "Fastest kill (TTK)");
    assert_label(&h, "Fastest kill · solo directo (sin DoT)");
    assert_label(&h, "Daño por disparo · stacks completos");
    assert_label(&h, "Primer disparo en frío");
    assert_label(&h, "Daño por perdigón · stacks completos");
    assert_label(&h, "Daño por perdigón en frío");
    assert_eq!(h.state().build.form.goal, "dps");

    // Toggle checkboxes and duration -> form state changes.
    assert!(!h.state().build.form.auto_arc);
    click_checkbox(&mut h, "Auto arcanos");
    assert!(h.state().build.form.auto_arc);

    assert!(h.state().build.form.reload);
    click_checkbox(&mut h, "Incluir tiempo de recarga");
    assert!(!h.state().build.form.reload);

    assert!(h.state().build.form.cond);
    click_checkbox(&mut h, "Mods condicionales");
    assert!(!h.state().build.form.cond);

    assert_eq!(h.state().build.form.t, 60.0);
    // "2 min" only exists in the Build duration selector.
    click_role_label(&mut h, Role::Button, "2 min");
    assert_eq!(h.state().build.form.t, 120.0);
    assert!(h.state().build.pending);

    // Switch to Secondary -> Lex Prime via the real slot button and weapon combo.
    click_role_label(&mut h, Role::Button, "Secondary");
    assert_eq!(h.state().build.form.weapon_slot, Slot::Secondary);
    let current = h.state().build.form.weapon_name.clone();
    click_combo_with_value(&mut h, &current);
    click_role_label(&mut h, Role::Button, "Lex Prime");
    assert_eq!(h.state().build.form.weapon_name, "Lex Prime");
    assert_eq!(h.state().build.form.weapon_slot, Slot::Secondary);

    // Pick a conditional arcane and check its conditional control appears.
    click_combo_with_value(&mut h, "(ninguno)");
    click_role_label(&mut h, Role::Button, "Cascadia Overcharge");
    assert_eq!(h.state().build.form.arcane_name, "Cascadia Overcharge");
    assert_role_label(&h, Role::CheckBox, "Escudos de sobrecarga activos");
    assert_label(&h, "Necesita un Adaptador de Arcano.");

    // Starting the optimizer sets loading and shows the loading state. Use a weapon name that
    // fails `to_web_state` so the worker exits immediately instead of running the Monte Carlo
    // race for the whole test session.
    h.state_mut().build.form.weapon_name = "Arma inexistente para test".to_owned();
    h.run();
    let start = h
        .get_all_by_role_and_label(Role::Button, "Optimizar y simular")
        .next()
        .expect("optimize button");
    start.click_accesskit();
    // Only a single frame: the spinner animates forever, so `run()` would exhaust max_steps.
    h.step();
    assert!(h.state().build.loading);
    // Detach the receiver for one frame so the loading state is actually painted even if the
    // (instant, validation-failing) worker has already answered.
    let rx = h
        .state_mut()
        .build
        .rx
        .take()
        .expect("build worker receiver");
    h.step();
    assert!(h.state().build.loading);
    assert_label(&h, "Optimizando build y ejecutando simulación exacta…");
    assert_label(&h, "Optimizando build y simulando…");
    h.state_mut().build.rx = Some(rx);

    // The worker returns a validation error on the next poll; wait boundedly for it to finish.
    let deadline = Instant::now() + Duration::from_secs(3);
    while h.state().build.loading && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
    assert!(!h.state().build.loading, "worker should finish quickly");
    assert!(
        h.state()
            .build
            .error
            .as_deref()
            .is_some_and(|e| e.contains("Selecciona un arma válida")),
        "unexpected build error: {:?}",
        h.state().build.error
    );
}

#[test]
fn riven_compare_validation_and_start() {
    let mut h = page_harness(Page::Riven);

    assert_label(&h, "Riven A");
    assert_label(&h, "Riven B");
    assert_label(&h, "Arcano");
    assert_label(&h, "Daño %");
    assert_label(&h, "Prob. crítico %");
    assert_label(&h, "Daño crítico %");
    assert_label(&h, "Facción %");
    for label in [
        "Prob. estado %",
        "Multishot %",
        "Duración estado %",
        "Elemento %",
        "Impacto %",
        "Perforación %",
        "Corte %",
        "Recarga %",
        "Cargador %",
        "Munición máxima %",
        "Velocidad proyectil %",
        "Punch Through (m)",
        "Zoom %",
        "Retroceso %",
        "Daño de estado %",
        "Daño puntos débiles %",
        "Prob. crít. puntos débiles %",
        "Ammo Efficiency %",
        "Recarga guardado %",
    ] {
        assert_label(&h, label);
    }
    assert_label(&h, "Aún no hay comparación");
    // Header tab + submit button (submit is the last one).
    assert!(
        h.get_all_by_role_and_label(Role::Button, "Comparar Rivens")
            .count()
            >= 2
    );

    // Empty Rivens -> validation error, no worker started.
    h.state_mut().riven.form.a = RivenStats::default();
    h.state_mut().riven.form.b = RivenStats::default();
    h.run();
    assert_label(
        &h,
        "Sin estadísticas (introduce al menos una distinta de cero)",
    );
    let submit_index = h
        .get_all_by_role_and_label(Role::Button, "Comparar Rivens")
        .count()
        - 1;
    click_button_nth(&mut h, "Comparar Rivens", submit_index);
    assert!(!h.state().riven.loading);
    assert_eq!(
        h.state().riven.error.as_deref(),
        Some("Cada Riven necesita al menos una estadística distinta de cero.")
    );
    assert_label(
        &h,
        "Cada Riven necesita al menos una estadística distinta de cero.",
    );

    // Out-of-range Riven -> non-blocking warning (the value is kept and applied).
    h.state_mut().riven.form.a = RivenStats {
        dmg: 200.0,
        cc: 100.0,
        ..Default::default()
    };
    h.state_mut().riven.form.b = RivenStats {
        ms: 120.0,
        cd: 80.0,
        dmg: 400.0,
        ..Default::default()
    };
    h.state_mut().riven.error = None;
    h.run();
    assert!(
        h.query_all_by_label_contains("Aviso: valores fuera de rango")
            .next()
            .is_some(),
        "out-of-range stats should display a warning"
    );
    assert!(h.state().riven.error.is_none());
    let (_, _, _, b_state) = h
        .state()
        .riven
        .form
        .to_web_compare(h.state().web.expect("catalog"))
        .expect("out-of-range Riven should not block the comparison");
    assert_eq!(b_state.stat("dmg"), "400");

    // Valid Rivens -> clicking starts the comparison (loading state) without panicking.
    h.state_mut().riven.form.a = RivenStats {
        dmg: 200.0,
        cc: 100.0,
        ..Default::default()
    };
    h.state_mut().riven.form.b = RivenStats {
        ms: 120.0,
        cd: 80.0,
        ..Default::default()
    };
    // Editing the Rivens in the UI clears the previous error; we changed the state directly.
    h.state_mut().riven.error = None;
    h.run();
    assert!(!has_label(
        &h,
        "Cada Riven necesita al menos una estadística distinta de cero."
    ));
    let submit_index = h
        .get_all_by_role_and_label(Role::Button, "Comparar Rivens")
        .count()
        - 1;
    h.get_all_by_role_and_label(Role::Button, "Comparar Rivens")
        .nth(submit_index)
        .expect("submit button")
        .click_accesskit();
    h.step();
    assert!(
        h.state().riven.loading
            || h.state().riven.result.is_some()
            || h.state().riven.error.is_some(),
        "clicking with valid Rivens should start the comparison"
    );
    if h.state().riven.loading {
        // Same one-frame trick as the Build test: the loading card is painted on the next frame,
        // and the worker's receiver is detached for that frame so the state cannot flip first.
        let rx = h
            .state_mut()
            .riven
            .rx
            .take()
            .expect("riven worker receiver");
        h.step();
        assert_label(&h, "Comparando Rivens…");
        assert_label(&h, "Optimizando ambas builds y simulando…");
        h.state_mut().riven.rx = Some(rx);
    }
    // Do not wait for the 192-run comparison. The worker owns its channels and exits on its own.
}

#[test]
fn ranking_page_controls_and_initial_state() {
    let mut h = page_harness(Page::RivenRanking);
    assert_label(&h, "Ranking de stats Riven");
    assert_label(&h, "Modo de ranking");
    assert_label(&h, "Con build optimizada");
    assert_label(&h, "Solo Riven (sin otros mods)");
    assert_label(&h, "Objetivo");
    assert_label(&h, "Fastest kill (TTK)");
    assert_label(&h, "Fastest kill · solo directo (sin DoT)");
    assert_label(&h, "Daño por disparo · stacks completos");
    assert_label(&h, "Primer disparo en frío");
    assert_label(&h, "Daño por perdigón · stacks completos");
    assert_label(&h, "Daño por perdigón en frío");
    assert_label(&h, "Arma y ataque");
    assert_label(&h, "Objetivo y escenario");
    assert_label(&h, "Enemigo");
    assert_label(&h, "Nivel");
    assert_label(&h, "Aún no hay ranking");
    assert_role_label(&h, Role::Button, "Rankear stats Riven");
    assert!(!has_label(&h, "Riven recomendado"));
    assert!(!h.state().ranking.loading);
    assert_eq!(h.state().ranking.form.weapon_name, "Strun Wraith");
    assert_eq!(h.state().ranking.form.enemy.name, "Lancer");
    assert!(h.state().ranking.form.enemy.preset.is_some());
    assert_eq!(h.state().ranking.form.goal, "dps");
    // The enemy panel allows full customisation like the Build page.
    assert_label(&h, "Facción");
    assert_label(&h, "Salud base");
    assert_label(&h, "Escudo base");
    assert_label(&h, "Armadura base");
    assert_label(&h, "Tope armadura");
    assert_label(&h, "Nivel base");
    assert_label(&h, "Steel Path (+100 niveles)");

    // The form can switch weapon/slot and the page still renders its controls.
    h.state_mut().ranking.form.weapon_slot = Slot::Melee;
    h.state_mut().ranking.form.weapon_name = "Skana Prime".to_owned();
    h.state_mut().ranking.form.attack_index = 0;
    h.state_mut().ranking.form.weak = 50.0;
    h.run();
    assert_label(&h, "Ranking de stats Riven");
    assert_eq!(h.state().ranking.form.weapon_name, "Skana Prime");
    assert_eq!(h.state().ranking.form.weak, 50.0);
}

#[test]
fn ranking_weapon_combo_filters_by_typing() {
    let mut h = page_harness(Page::RivenRanking);
    assert_eq!(h.state().ranking.form.weapon_name, "Strun Wraith");

    // Open the weapon dropdown (its selected text is exposed as the ComboBox value).
    h.get_by_value("Strun Wraith").click();
    h.run();
    let search = h.get_by_role(Role::TextInput);
    assert!(search.is_focused(), "the search field should be focused");
    search.type_text("soma prime");
    h.run();
    // Filtered list shows the match; clicking it selects the weapon and closes the popup.
    h.get_by_label("Soma Prime").click();
    h.run();
    assert_eq!(h.state().ranking.form.weapon_name, "Soma Prime");
    assert_eq!(
        h.get_by_value("Soma Prime").value().as_deref(),
        Some("Soma Prime")
    );

    // Enter selects the first match, and matching is case-insensitive.
    h.get_by_value("Soma Prime").click();
    h.run();
    h.get_by_role(Role::TextInput).type_text("ARGON");
    h.run();
    h.key_press(eframe::egui::Key::Enter);
    h.run();
    assert_eq!(h.state().ranking.form.weapon_name, "Argonak");
}

#[test]
fn ranking_button_runs_solo_cold_report() {
    use warframe_core::riven_ranking::RankingMode;
    let mut h = page_harness(Page::RivenRanking);
    h.state_mut().ranking.form.mode = RankingMode::RivenOnly;
    h.state_mut().ranking.form.goal = "shot_cold".into();
    h.run();
    click_role_label(&mut h, Role::Button, "Rankear stats Riven");
    for _ in 0..80 {
        h.run();
        if h.state().ranking.report.is_some() || h.state().ranking.error.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let report = h
        .state()
        .ranking
        .report
        .as_ref()
        .expect("solo Riven cold ranking should finish instantly");
    assert_eq!(report.goal, "shot_cold");
    assert!(report.baseline_shot > 0.0);
    assert!(!report.positives.is_empty());
    h.run();
    assert_label(&h, "Daño/disparo base");
}

#[test]
fn ranking_report_view_renders_tables() {
    fn sample_report() -> RivenRankingReport {
        let entries = vec![
            PositiveComboEntry {
                id: "dmg".into(),
                label: "Daño".into(),
                value: 203.8,
                unit: "%",
                spliced: false,
            },
            PositiveComboEntry {
                id: "cd".into(),
                label: "Daño crítico".into(),
                value: 111.4,
                unit: "%",
                spliced: false,
            },
            PositiveComboEntry {
                id: "ms".into(),
                label: "Multishot".into(),
                value: 148.1,
                unit: "%",
                spliced: false,
            },
        ];
        let neg = NegativeStatRank {
            id: "dur".into(),
            label: "Duración estado".into(),
            unit: "%",
            best_value: -81.0,
            worst_value: -99.0,
            penalty_best_pct: 0.0,
            penalty_worst_pct: -0.03,
            dps_best: 103687.0,
            ttk_best: 0.083,
            shot_best: 240082.0,
            note: String::new(),
        };
        RivenRankingReport {
            mode: warframe_core::riven_ranking::RankingMode::WithBuild,
            goal: "dps".into(),
            weapon_name: "Strun Wraith".into(),
            slot: "Primary".into(),
            attack_name: "Normal Attack".into(),
            class: RivenClass::Shotgun,
            enemy_name: "Lancer".into(),
            enemy_faction: "Grineer".into(),
            enemy_level: 60.0,
            baseline_dps: 42141.0,
            baseline_ttk: 0.204,
            baseline_shot: 59413.0,
            baseline_mods: vec!["Galvanized Hell".into(), "Galvanized Savvy".into()],
            positives: vec![
                PositiveStatRank {
                    id: "dmg".into(),
                    label: "Daño".into(),
                    value: 269.0,
                    unit: "%",
                    shape: RivenShape::TwoOne,
                    dps: 57248.0,
                    ttk: 0.151,
                    shot: 80000.0,
                    gain_pct: 35.85,
                    spliced: false,
                },
                PositiveStatRank {
                    id: "elv:Viral".into(),
                    label: "Elemento Viral (spliced)".into(),
                    value: 147.0,
                    unit: "%",
                    shape: RivenShape::TwoOne,
                    dps: 48840.0,
                    ttk: 0.176,
                    shot: 65000.0,
                    gain_pct: 15.9,
                    spliced: true,
                },
            ],
            combos: vec![PositiveComboRank {
                shape: RivenShape::ThreeOne,
                entries: entries.clone(),
                dps: 103687.0,
                ttk: 0.083,
                shot: 240082.0,
                gain_pct: 146.05,
            }],
            negatives: vec![neg.clone()],
            unmodeled_negatives: vec![UnmodeledNegative {
                label: "Munición máxima".into(),
                range: "-89.1 a -48.1 %".into(),
            }],
            recommendation: Some(RivenRecommendation {
                shape: RivenShape::ThreeOne,
                positives: entries,
                negative: Some(neg),
                negative_value: Some(-81.0),
                dps: 103687.0,
                ttk: 0.083,
                shot: 240082.0,
                gain_pct: 146.05,
                note: "Forma +3 -1: negativos al mejor roll (-81%).".into(),
            }),
        }
    }

    let mut h = page_harness(Page::RivenRanking);
    h.state_mut().ranking.report = Some(sample_report());
    h.run();
    assert_label(&h, "Build base sin Riven");
    assert_label(&h, "Mejores stats positivas");
    assert_label(&h, "Mejores combinaciones positivas");
    assert_label(&h, "Mejores stats negativas");
    assert_label(&h, "Riven recomendado");
    assert_label(&h, "Negativos sin efecto en el DPS modelado");
    assert_label(&h, "+146.05 %");
    assert!(
        h.query_all_by_label_contains("Daño crítico +111.4%")
            .next()
            .is_some()
    );
    assert_label(&h, "Munición máxima (-89.1 a -48.1 %)");

    // The report also renders at the minimum window size without panicking.
    let mut small = harness(980.0, 640.0, 1.0);
    small.state_mut().page = Page::RivenRanking;
    small.state_mut().ranking.report = Some(sample_report());
    small.run();
    assert_label(&small, "Mejores stats negativas");
    assert_label(&small, "Riven recomendado");

    // Riven-only report adapts its headings and hides the build mods line.
    let mut only = page_harness(Page::RivenRanking);
    let mut report = sample_report();
    report.mode = warframe_core::riven_ranking::RankingMode::RivenOnly;
    report.baseline_mods.clear();
    only.state_mut().ranking.report = Some(report);
    only.run();
    assert_label(&only, "Arma base sin mods");
    assert_label(&only, "Solo Riven (sin otros mods)");
    assert!(!has_label(&only, "Build base sin Riven"));

    // Shot-goal report shows shot-damage columns instead of DPS.
    let mut shot = page_harness(Page::RivenRanking);
    let mut report = sample_report();
    report.goal = "shot".into();
    shot.state_mut().ranking.report = Some(report.clone());
    shot.run();
    assert_label(&shot, "Daño/disparo base");
    assert_label(&shot, "Daño/disparo / TTK (mejor)");
    assert_label(&shot, "Daño por disparo · stacks completos");
    assert!(!has_label(&shot, "DPS efectivo base"));

    // Pellet-goal report labels the metric as damage per pellet.
    let mut pellet = page_harness(Page::RivenRanking);
    report.goal = "pellet".into();
    pellet.state_mut().ranking.report = Some(report.clone());
    pellet.run();
    assert_label(&pellet, "Daño/perdigón base");
    assert_label(&pellet, "Daño/perdigón / TTK (mejor)");
    assert_label(&pellet, "Daño por perdigón · stacks completos");
    assert!(!has_label(&pellet, "DPS efectivo base"));

    // Cold-pellet report keeps the pellet metric label.
    let mut pellet_cold = page_harness(Page::RivenRanking);
    report.goal = "pellet_cold".into();
    pellet_cold.state_mut().ranking.report = Some(report.clone());
    pellet_cold.run();
    assert_label(&pellet_cold, "Daño/perdigón base");
    assert_label(&pellet_cold, "Daño por perdigón en frío");

    // Direct-only TTK report labels the metric as direct DPS/TTK.
    let mut direct = page_harness(Page::RivenRanking);
    report.goal = "ttk_direct".into();
    direct.state_mut().ranking.report = Some(report);
    direct.run();
    assert_label(&direct, "DPS directo efectivo base");
    assert_label(&direct, "DPS directo / TTK directo (mejor)");
    assert_label(&direct, "Fastest kill · solo directo (sin DoT)");
}

#[test]
fn library_search_and_arcane_tab() {
    let mut h = page_harness(Page::Library);

    assert_label(&h, "Biblioteca de mods y arcanos");
    assert_label(&h, "409 mods visibles");
    assert_role_label(&h, Role::Button, "Mods (409)");
    assert_role_label(&h, Role::Button, "Arcanos (51)");

    type_into_only_text_input(&mut h, "Pressure Point");
    let visible = (0..409)
        .map(|n| format!("{n} mods visibles"))
        .find(|l| has_label(&h, l))
        .expect("visible mod counter");
    assert_ne!(visible, "409 mods visibles");
    assert!(h.query_all_by_label("Pressure Point").next().is_some());

    // Clear the query through the UI, then switch to the arcane tab.
    click_role_label(&mut h, Role::Button, "Limpiar");
    assert_label(&h, "409 mods visibles");
    click_role_label(&mut h, Role::Button, "Arcanos (51)");
    assert_label(&h, "51 arcanos visibles");
    assert_label(&h, "Secondary Enervate");

    // "Solo modelados" reduces the arcane list.
    click_checkbox(&mut h, "Solo modelados");
    assert!(!has_label(&h, "51 arcanos visibles"));
}

#[test]
fn info_and_changelog_render_sections() {
    let mut h = page_harness(Page::Info);
    for label in [
        "Warframe Native Lab · modelo y límites",
        "Qué incluye",
        "Motor de daño exacto",
        "Límites reales y datos no modelados",
        "Datos integrados",
        "Arquitectura",
    ] {
        assert_label(&h, label);
    }

    click_tab(&mut h, "Cambios");
    assert_eq!(h.state().page, Page::Changelog);
    assert_label(&h, "Cambios de la app nativa");
    assert_label(&h, "Versión 1.1 — Rivens completos");
    assert_label(&h, "Versión 1.0 — paridad con la webapp");
    assert_label(&h, "Primera app nativa Rust");
    assert_label(&h, "Camino a 1.0 · Fase 4");
    assert_label(
        &h,
        "• Datos verificados del 21-dic-2026 embebidos; UI egui/eframe 0.36 con tema oscuro y persistencia.",
    );
}

struct LayoutCase {
    name: &'static str,
    w: f32,
    h: f32,
    ppp: f32,
}

const LAYOUT_CASES: [LayoutCase; 6] = [
    // Minimum physical window, 100 % zoom.
    LayoutCase {
        name: "980x640 @100%",
        w: 980.0,
        h: 640.0,
        ppp: 1.0,
    },
    // Normal physical window, 100 % zoom.
    LayoutCase {
        name: "1320x860 @100%",
        w: 1320.0,
        h: 860.0,
        ppp: 1.0,
    },
    // Zoom 150 % (pixels_per_point = 1.5): 1320x860 physical -> 880x573.3 logical points.
    LayoutCase {
        name: "1320x860 @150% (logical 880x573)",
        w: 1320.0 / 1.5,
        h: 860.0 / 1.5,
        ppp: 1.5,
    },
    // 980x640 at 150 % zoom if the window keeps its logical size (physical 1470x960).
    LayoutCase {
        name: "980x640 @150% zoom (logical 980x640, ppp 1.5)",
        w: 980.0,
        h: 640.0,
        ppp: 1.5,
    },
    // Extreme: physical 980x640 window with 150 % zoom -> 653x427 logical points.
    LayoutCase {
        name: "980x640 @150% (logical 653x427)",
        w: 980.0 / 1.5,
        h: 640.0 / 1.5,
        ppp: 1.5,
    },
    // Also verify a slightly larger-than-minimum narrow window.
    LayoutCase {
        name: "1024x700 @100%",
        w: 1024.0,
        h: 700.0,
        ppp: 1.0,
    },
];

#[test]
fn layout_pages_across_sizes_and_zoom() {
    for case in &LAYOUT_CASES {
        let mut h = harness(case.w, case.h, case.ppp);
        let context = format!("{} ({})", case.name, case.w * case.ppp);

        // Inicio
        h.state_mut().page = Page::Home;
        h.run();
        assert_label(&h, "Herramientas");
        assert_label(&h, "Estado de paridad");

        // Armas without advanced stats, then with advanced stats and a selected detail.
        h.state_mut().page = Page::Weapons;
        h.run();
        assert_label(&h, "Catálogo de armas");
        assert_label(&h, "Mostrando 202 de 202 armas primarias.");
        assert!(!has_role_label(&h, Role::Button, "Eficacia crítica"));

        h.state_mut().weapons.advanced_stats = true;
        h.state_mut().weapons.query = "Soma Prime".to_owned();
        h.state_mut().weapons.selected = Some((Slot::Primary, "Soma Prime".to_owned()));
        h.run();
        assert_label(&h, "Mostrando 1 de 202 armas primarias.");
        assert_role_label(&h, Role::Button, "Eficacia crítica");
        assert_label(&h, "Modo de ataque");
        assert_role_label(&h, Role::Button, "Build mods");

        // Build
        h.state_mut().page = Page::Build;
        h.run();
        assert_label(&h, "Arma y ataque");
        assert_role_label(&h, Role::Button, "Optimizar y simular");
        assert_label(&h, "Aún no hay resultados");

        // Comparador de Rivens
        h.state_mut().page = Page::Riven;
        h.run();
        assert_label(&h, "Riven A");
        assert_label(&h, "Riven B");
        assert_label(&h, "Aún no hay comparación");

        // Ranking de stats Riven
        h.state_mut().page = Page::RivenRanking;
        h.run();
        assert_label(&h, "Ranking de stats Riven");
        assert_label(&h, "Aún no hay ranking");
        assert_label(&h, "Objetivo y escenario");
        assert_role_label(&h, Role::Button, "Rankear stats Riven");

        // Biblioteca
        h.state_mut().page = Page::Library;
        h.run();
        assert_label(&h, "Biblioteca de mods y arcanos");
        assert_label(&h, "409 mods visibles");

        // Info
        h.state_mut().page = Page::Info;
        h.run();
        assert_label(&h, "Arquitectura");
        assert_label(&h, "Qué incluye");

        // Cambios
        h.state_mut().page = Page::Changelog;
        h.run();
        assert_label(&h, "Cambios de la app nativa");
        assert_label(&h, "Primera app nativa Rust");

        // Header navigation must be fully inside the window at every size/zoom.
        let max_x = case.w;
        for tab in [
            "Inicio",
            "Armas",
            "Build",
            "Comparar Rivens",
            "Biblioteca",
            "Info / Modelo",
            "Cambios",
            "Acerca de",
        ] {
            let rect = h
                .get_all_by_role_and_label(Role::Button, tab)
                .next()
                .unwrap_or_else(|| panic!("missing header tab {tab:?} in {context}"))
                .rect();
            assert!(
                rect.min.x >= -0.5 && rect.max.x <= max_x + 0.5,
                "header button {tab:?} out of bounds in {context}: {rect:?} (width {max_x})"
            );
        }
        // About/version are inside the top panel; the top panel should not exceed ~110 pts.
        let header_h = h
            .get_all_by_role_and_label(Role::Button, "Inicio")
            .next()
            .unwrap()
            .rect()
            .max
            .y;
        assert!(
            header_h < 120.0,
            "header grew too tall in {context}: {header_h}"
        );
    }
}

#[test]
fn live_views_render_for_build_ranking_and_compare() {
    // Build: live provisional best build, then a partial build kept after an error.
    let mut h = page_harness(Page::Build);
    h.state_mut().build.result = None;
    h.state_mut().build.error = None;
    h.state_mut().build.loading = true;
    h.state_mut().build.live = Some(BuildLive {
        phase: "Exhaustiva".into(),
        mods: vec!["Galvanized Hell".into(), "Primed Point Blank".into()],
        score: 0.1088,
        goal: "dps".into(),
        provisional: true,
        current: Some("Probando arcanos…".into()),
        best_label: Some("Mejor arcano: Primary Frostbite".into()),
    });
    h.run_steps(2);
    assert_label(&h, "Mejor build en vivo");
    assert_label(&h, "Fase: Exhaustiva");
    assert_label(&h, "provisional");
    assert_label(&h, "TTK 9.19 s · 0.109 muertes/s");
    assert_label(&h, "Galvanized Hell");
    assert_label(&h, "Mejor arcano: Primary Frostbite");
    assert_label(&h, "Probando arcanos…");

    h.state_mut().build.loading = false;
    h.state_mut().build.partial = true;
    h.state_mut().build.error = Some("Fallo de prueba".into());
    h.run();
    assert_label(&h, "Mejor build encontrada (parcial)");
    assert_label(&h, "parcial");
    assert_label(&h, "Fallo de prueba");

    // Ranking: provisional top 5 with leader mods, then partial after cancel/error.
    let mut h = page_harness(Page::RivenRanking);
    h.state_mut().ranking.report = None;
    h.state_mut().ranking.error = None;
    h.state_mut().ranking.loading = true;
    h.state_mut().ranking.live = Some(RankingLive {
        phase: "Stats positivas y combinaciones",
        goal: "dps".into(),
        base: None,
        entries: vec![
            RankingLiveEntry {
                title: "Daño +150 % · Multishot +120 %".into(),
                detail: "Combinación +2 -1".into(),
                score: 0.2,
                gain_pct: 12.5,
                mods: vec!["Galvanized Hell".into()],
            },
            RankingLiveEntry {
                title: "Daño +150 %".into(),
                detail: "Stat positiva".into(),
                score: 0.18,
                gain_pct: 1.25,
                mods: vec!["Serration".into()],
            },
        ],
    });
    h.run_steps(2);
    assert_label(&h, "Ranking en vivo");
    assert_label(&h, "Fase: Stats positivas y combinaciones");
    assert_label(&h, "Top 5 provisional");
    assert_label(&h, "1. Daño +150 % · Multishot +120 %");
    assert_label(&h, "+12.50 % vs base");
    assert_label(&h, "Combinación +2 -1");
    assert_label(&h, "Mods del líder");
    assert_label(&h, "Galvanized Hell");

    h.state_mut().ranking.loading = false;
    h.state_mut().ranking.partial = true;
    h.run();
    assert_label(&h, "Ranking parcial (mejor encontrado)");

    // Compare: two side cards in live view; no verdict until the final result.
    let mut h = page_harness(Page::Riven);
    h.state_mut().riven.result = None;
    h.state_mut().riven.error = None;
    h.state_mut().riven.loading = true;
    h.state_mut().riven.live = Some(CompareLive {
        phase: "Optimizando Riven B",
        goal: "dps".into(),
        a: Some(CompareSideLive {
            phase: "Build A lista",
            mods: vec!["Serration".into()],
            score: 0.5,
            provisional: false,
        }),
        b: None,
    });
    h.run_steps(2);
    assert_label(&h, "Comparación en vivo");
    assert_label(&h, "Fase: Optimizando Riven B");
    assert_label(&h, "Riven A");
    assert_label(&h, "Riven B");
    assert_label(&h, "Fase: Build A lista");
    assert_label(&h, "TTK 2.00 s · 0.500 muertes/s");
    assert_label(&h, "Serration");
    assert_label(&h, "Pendiente de optimizar…");

    h.state_mut().riven.loading = false;
    h.state_mut().riven.partial = true;
    h.state_mut().riven.error = Some("Error de comparación".into());
    h.run();
    assert_label(&h, "Mejor build encontrada (parcial)");
    assert_label(&h, "Error de comparación");
}
