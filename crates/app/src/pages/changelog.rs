use eframe::egui::{self, RichText};

use crate::app::WarframeApp;
use crate::theme::{CYAN, GOLD, MUTED, TEXT};
use crate::widgets::{badge, card};

struct Entry {
    version: &'static str,
    date: &'static str,
    title: &'static str,
    body: &'static [&'static str],
}

const ENTRIES: &[Entry] = &[
    Entry {
        version: "1.0.0",
        date: "25 dic 2026",
        title: "Versión 1.0 — paridad con la webapp",
        body: &[
            "Motor exacto: port completo y verificado de sim.ts, fight.ts, combat.ts, precision.ts, marginal.ts, model.ts, compare.ts y buffReport.ts; 40/40 comprobaciones del fixture analítico y snapshot fightSim de semilla fija.",
            "Build: Auto arcanos y Auto Progenitor, controles condicionales completos de arcanos, Exilus, Incarnon EVO2–EVO4, mods no poseídos, búsqueda exhaustiva con progreso, marginales % DPS ± IC 95 % por slot y panel de simulación de pelea con stacks dinámicos y gráfica DPS/s.",
            "Comparador de Rivens con veredicto e IC 95 %, ventaja % DPS ± pp, DPS efectivo simulado, marginal propio y configuración de arcanos/Incarnon; catálogo de Armas exacto con columnas avanzadas, ordenación, rankings y detalle completo.",
            "Biblioteca de 409 mods y 51 arcanos, Info/Modelo y Cambios; 42 tests de core + 13 unitarios + 7 de UI egui_kittest; revisión visual a 980×640, 1320×860 y zoom 150 %.",
        ],
    },
    Entry {
        version: "0.1.0",
        date: "25 dic 2026",
        title: "Primera app nativa Rust",
        body: &[
            "Catálogo de 623 armas, Build optimizer, Comparador de Rivens, Biblioteca de mods/arcanos e Info.",
            "Motor Rust nativo con analítico, eventos deterministas/estocásticos, optimizador por haz + Monte Carlo y búsqueda exhaustiva.",
            "Datos verificados del 21-dic-2026 embebidos; UI egui/eframe 0.36 con tema oscuro y persistencia.",
            "Tests del motor: 9. Verificación manual con capturas reales.",
        ],
    },
    Entry {
        version: "paridad",
        date: "25 dic 2026",
        title: "Camino a 1.0 · Fase 4",
        body: &[
            "Port exacto de sim.ts, fight.ts, combat.ts y fightSim en web_engine (40/40 comprobaciones y snapshot de semilla fija).",
            "Fase 3 completada: optimizador, estudios marginales, comparación de Rivens, búsqueda exhaustiva y buff report exactos con paridad contra la webapp.",
            "Fase 4: la UI nativa de Build y Comparador de Rivens usa el catálogo y el motor exactos en hilos nativos, con progreso en la búsqueda exhaustiva.",
            "Pendiente: checklist de docs/PARITY.md y features restantes. Los límites reales de modelado se listan en Info.",
        ],
    },
];

pub fn show(_app: &mut WarframeApp, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(6.0);
            ui.heading(
                RichText::new("Cambios de la app nativa")
                    .size(24.0)
                    .color(TEXT),
            );
            ui.label(
                RichText::new("Historial de versiones y estado del camino a 1.0").color(MUTED),
            );
            ui.add_space(10.0);
            for e in ENTRIES {
                card(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal(|ui| {
                        badge(ui, e.version, GOLD);
                        ui.label(RichText::new(e.title).size(17.0).strong().color(CYAN));
                        ui.label(RichText::new(e.date).size(11.5).color(MUTED));
                    });
                    ui.add_space(4.0);
                    for line in e.body {
                        ui.label(RichText::new(format!("• {line}")).color(TEXT));
                    }
                });
                ui.add_space(8.0);
            }
        });
}
