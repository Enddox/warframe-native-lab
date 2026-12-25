use eframe::egui::{self, RichText};

use crate::app::WarframeApp;
use crate::theme::{CYAN, GOLD, GREEN, MUTED, TEXT};
use crate::widgets::card;

pub fn show(app: &mut WarframeApp, ui: &mut egui::Ui) {
    let data = &app.data;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(6.0);
            ui.heading(RichText::new("Warframe Native Lab · modelo y límites").size(24.0).color(TEXT));
            ui.label(
                RichText::new("Aplicación de escritorio 100% Rust. Motor local, sin navegador, sin JavaScript y sin conexión.")
                    .color(MUTED),
            );
            ui.add_space(12.0);

            card(ui, |ui| {
                ui.label(RichText::new("Qué incluye").size(17.0).strong().color(GOLD));
                ui.add_space(4.0);
                for line in [
                    "Catálogo completo de 623 armas (202 primarias, 157 secundarias, 264 melee) con estadísticas y modos de ataque.",
                    "409 mods primarios/secundarios/melee, con filtros de clase, arma, trigger, exclusiones, condicionales y mods forzados.",
                    "51 arcanos de arma; los modelados se aplican con aproximaciones explícitas para sus mecánicas de stacks.",
                    "Optimizador de precisión: haz sobre el modelo analítico, cribado determinista de eventos, pulido por intercambios y carrera Monte Carlo adaptativa con el simulador estocástico.",
                    "Selector de enemigo, facción, nivel, Eximus, Steel Path, weak point hits, shield gate opcional y tope de armadura.",
                    "Incarnon Genesis para Strun, Mk1-Strun, Strun Wraith y Strun Prime (EVO2–EVO4).",
                    "Comparador de Rivens: cada Riven se optimiza rodeado de sus mejores 7 mods y ambos se simulan con el mismo objetivo.",
                    "Cálculo en hilos nativos con Rayon: la interfaz nunca se bloquea durante optimizaciones o comparaciones.",
                ] {
                    ui.label(RichText::new(format!("• {line}")).color(TEXT));
                }
            });
            ui.add_space(8.0);

            card(ui, |ui| {
                ui.label(RichText::new("Motor de daño").size(17.0).strong().color(GOLD));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "El modelo analítico calcula DPS esperado con pilas de Puncture, Viral, Corrosive, Cold y Heat, \
                         armadura escalada, resistencia de facción y DoTs de Slash, Heat, Toxin, Electricity, Gas y Blast. \
                         El motor de eventos ejecuta disparos, recargas, cargadores, procs, ticks de DoT, muertes y \
                         reapariciones con todos los stacks del jugador persistentes. La carrera Monte Carlo usa tiradas \
                         reales de crítico, multishot, estado y conversión, con semillas comunes entre candidatas.",
                    )
                    .color(TEXT),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Hunter Munitions: el Slash forzado usa el multiplicador crítico condicionado al crítico en los \
                         motores de expectativas y el tier real en el estocástico. La superposición con Hemorrhage / \
                         Internal Bleeding se cuenta como un solo Slash forzado (a + b − a·b).",
                    )
                    .color(CYAN),
                );
            });
            ui.add_space(8.0);

            card(ui, |ui| {
                ui.label(RichText::new("Límites y aproximaciones").size(17.0).strong().color(GOLD));
                ui.add_space(4.0);
                for line in [
                    "Los arcanos con stacks dinámicos (Merciless, Flare, Frostbite/Blight, Crux, Chipflip, Enervate, Plated Round, etc.) se aproximan en el modelo analítico con su uptime o valor medio; el simulador de eventos usa esos valores medios en lugar de temporizadores por arcano.",
                    "Los mods condicionales se cuentan activos o a pilas completas con la casilla «Mods condicionales»; no se simulan sus disparadores temporales. Las pilas de Galvanized por muerte se representan mediante el valor estático del mod.",
                    "El multiplicador crítico de Enervate se aproxima por su valor medio de ciclo; el simulador estocástico no lleva el reinicio de 6 críticos grandes de Enervate.",
                    "El modelo analítico usa una curva esperada de Puncture y estados; no simula la correlación exacta entre Puncture y el crítico dentro de un mismo golpe.",
                    "Blast se aproxima como una detonación única tras su mecha; no se modela el apilado de 10 cargas con daño en área.",
                    "No se modelan: daño de área a otros enemigos, encadenamiento de haces, habilidades enemigas, punch-through, munición máxima/recogidas, ni el resto de Incarnon Genesis fuera de las cuatro variantes Strun.",
                    "El escudo enemigo con shield gate es una aproximación simple (0,1 s / 5% de fuga para daño directo; los DoTs lo ignoran); no se modela la regeneración de escudo.",
                    "El catálogo, los datos y las fórmulas están inspirados en la web verificada; esta app es una estimación, no un simulador frame-perfect del juego.",
                ] {
                    ui.label(RichText::new(format!("• {line}")).color(TEXT));
                }
            });
            ui.add_space(8.0);

            card(ui, |ui| {
                ui.label(RichText::new("Datos integrados").size(17.0).strong().color(GOLD));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let stats = [
                        ("Armas", format!("{}", data.primary.len() + data.secondary.len() + data.melee.len())),
                        ("Primarias", format!("{}", data.primary.len())),
                        ("Secundarias", format!("{}", data.secondary.len())),
                        ("Melee", format!("{}", data.melee.len())),
                        ("Mods", format!("{}", data.mods.all.len())),
                        ("Arcanos", format!("{}", data.arcanes.len())),
                        ("Facciones", format!("{}", data.factions.len())),
                        ("Presets enemigos", format!("{}", data.enemies.len())),
                        ("Armas Incarnon", format!("{}", data.incarnon.len())),
                    ];
                    for (label, value) in stats {
                        ui.label(RichText::new(format!("{label}: ")).color(MUTED));
                        ui.label(RichText::new(value).strong().color(GREEN));
                        ui.separator();
                    }
                });
                if !data.wiki_home.is_empty() {
                    ui.hyperlink_to("WARFRAME Wiki ↗", &data.wiki_home);
                }
            });
            ui.add_space(8.0);

            card(ui, |ui| {
                ui.label(RichText::new("Arquitectura").size(17.0).strong().color(GOLD));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "warframe-core: crate puro sin UI, datos embebidos, catálogo, enemigos, configuración de builds, \
                         analítico, combate determinista/estocástico, optimizador y Rivens.\n\
                         warframe-native: frontend egui/eframe con navegación, catálogo, Build, Comparador de Rivens e Info. \
                         El motor se ejecuta en hilos nativos y la UI se repinta al recibir el resultado.",
                    )
                    .color(TEXT),
                );
            });
        });
}
