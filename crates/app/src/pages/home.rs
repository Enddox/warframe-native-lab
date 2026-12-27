use eframe::egui::{self, RichText};

use crate::app::WarframeApp;
use crate::state::Page;
use crate::theme::{ACCENT, CYAN, GOLD, GREEN, MUTED, TEXT};
use crate::widgets::{badge, card, primary_button, stat_tile};

pub fn show(app: &mut WarframeApp, ui: &mut egui::Ui) {
    let data = app.data.clone();
    let mut go: Option<Page> = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(18.0);
            ui.label(
                RichText::new("WARFRAME NATIVE LAB")
                    .size(34.0)
                    .strong()
                    .color(ACCENT),
            );
            ui.label(
                RichText::new(
                    "Optimizador de builds y comparador de Rivens 100% Rust, nativo y local. \
                     Motor de daño, datos verificados y simulación Monte Carlo sin navegador.",
                )
                .size(15.0)
                .color(MUTED),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                badge(ui, "egui / eframe 0.36", CYAN);
                badge(ui, "Rust nativo", GREEN);
                badge(ui, "Rayon", GOLD);
                badge(ui, "Datos armas 27-dic-2026", MUTED);
                badge(ui, "v1.3.2 · Armas robóticas + script wiki", GREEN);
            });
            ui.add_space(14.0);

            // Lay the tiles out in rows that fit the available width (a wrapped row of `Frame`s
            // is clipped instead of wrapped by egui when the window is narrow).
            let tiles: [(&str, String, egui::Color32); 9] = [
                ("Armas", format!("{}", data.primary.len() + data.secondary.len() + data.melee.len() + data.robotic.len()), GOLD),
                ("Primarias", format!("{}", data.primary.len()), CYAN),
                ("Secundarias", format!("{}", data.secondary.len()), CYAN),
                ("Melee", format!("{}", data.melee.len()), CYAN),
                ("Robóticas", format!("{}", data.robotic.len()), CYAN),
                ("Mods", format!("{}", data.mods.all.len()), GREEN),
                ("Arcanos", format!("{}", data.arcanes.len()), GREEN),
                ("Facciones", format!("{}", data.factions.len()), GOLD),
                ("Incarnon", format!("{}", data.incarnon.len()), GOLD),
            ];
            let spacing = ui.spacing().item_spacing.x;
            let tile_w = 148.0;
            let per_row = (((ui.available_width() + spacing) / (tile_w + spacing)).floor() as usize)
                .max(1);
            for row in tiles.chunks(per_row) {
                ui.horizontal(|ui| {
                    for (label, value, color) in row {
                        stat_tile(ui, label, value, *color);
                    }
                });
            }
            ui.add_space(16.0);

            ui.label(RichText::new("Herramientas").size(19.0).strong().color(TEXT));
            ui.add_space(6.0);
            ui.columns(2, |cols| {
                card(&mut cols[0], |ui| {
                    ui.label(RichText::new("Catálogo de armas").size(17.0).strong().color(CYAN));
                    ui.label(
                        RichText::new(
                            "644 armas (incluidas las 21 robóticas de centinela/compáñero) con estadísticas, \
                             modos de ataque, ordenación, filtros, enlaces wiki y acceso directo a Build o \
                             Riven compare.",
                        )
                        .color(MUTED),
                    );
                    ui.add_space(6.0);
                    if primary_button(ui, "Explorar armas").clicked() {
                        go = Some(Page::Weapons);
                    }
                });
                card(&mut cols[1], |ui| {
                    ui.label(RichText::new("Build optimizer").size(17.0).strong().color(ACCENT));
                    ui.label(
                        RichText::new(
                            "Elige arma, objetivo, arcano, Exilus, Incarnon, mods forzados y Riven. \
                             El motor exacto: analítico busca, determinista criba y Monte Carlo decide.",
                        )
                        .color(MUTED),
                    );
                    ui.add_space(6.0);
                    if primary_button(ui, "Optimizar build").clicked() {
                        go = Some(Page::Build);
                    }
                });
            });
            ui.add_space(8.0);
            ui.columns(2, |cols| {
                card(&mut cols[0], |ui| {
                    ui.label(RichText::new("Comparador de Rivens").size(17.0).strong().color(GOLD));
                    ui.label(
                        RichText::new(
                            "Dos Rivens completos, cada uno rodeado de sus mejores 7 mods, \
                             comparados contra el mismo objetivo con semillas comunes.",
                        )
                        .color(MUTED),
                    );
                    ui.add_space(6.0);
                    if primary_button(ui, "Comparar Rivens").clicked() {
                        go = Some(Page::Riven);
                    }
                });
                card(&mut cols[1], |ui| {
                    ui.label(RichText::new("Biblioteca").size(17.0).strong().color(GREEN));
                    ui.label(
                        RichText::new(
                            "409 mods y 51 arcanos con búsqueda, estado de modelado, \
                             resumen de efectos y enlace a la WARFRAME Wiki.",
                        )
                        .color(MUTED),
                    );
                    ui.add_space(6.0);
                    if primary_button(ui, "Abrir biblioteca").clicked() {
                        go = Some(Page::Library);
                    }
                });
            });
            ui.add_space(8.0);
            card(ui, |ui| {
                ui.label(
                    RichText::new("Ranking de stats Riven")
                        .size(17.0)
                        .strong()
                        .color(CYAN),
                );
                ui.label(
                    RichText::new(
                        "Elige arma, ataque, enemigo y escenario: puntúa todas las stats positivas, \
                         sus mejores combinaciones y los negativos modelados con el motor exacto, \
                         y propone un Riven recomendado.",
                    )
                    .color(MUTED),
                );
                ui.add_space(6.0);
                if primary_button(ui, "Rankear Riven").clicked() {
                    go = Some(Page::RivenRanking);
                }
                ui.label(
                    RichText::new(
                        "El cálculo corre en hilos nativos con progreso y cancelación; tarda unos \
                         segundos según el arma y el equipo.",
                    )
                    .size(11.0)
                    .color(MUTED),
                );
            });
            ui.add_space(10.0);
            card(ui, |ui| {
                ui.label(RichText::new("Estado de paridad").size(17.0).strong().color(GOLD));
                ui.label(
                    RichText::new(
                        "Versión 1.1: la 1.0 alcanzó paridad exacta con la webapp (motor portado de \
                         sim.ts, fight.ts, combat.ts, precision.ts, marginal.ts, model.ts, compare.ts \
                         y buffReport.ts verificado contra los fixtures, catálogo de Armas, Build con \
                         Auto arcanos/Progenitor, Exilus, arcanos condicionales, marginales \
                         % DPS ± IC 95 % por slot, simulación de pelea con stacks y gráfica, Biblioteca \
                         y Comparador de Rivens con IC 95 %). La 1.1 amplía el formulario de Rivens a \
                         las 36 estadísticas admitidas (normales y empalmadas) con rangos por clase de \
                         arma y validación. Checklist y límites en docs/PARITY.md e Info.",
                    )
                    .size(12.5)
                    .color(TEXT),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("Ver Info / Modelo").clicked() {
                        go = Some(Page::Info);
                    }
                    if ui.button("Ver cambios").clicked() {
                        go = Some(Page::Changelog);
                    }
                });
            });
        });
    if let Some(p) = go {
        app.page = p;
    }
}
