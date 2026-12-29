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
        version: "1.3.4",
        date: "28 dic 2026",
        title: "Versión 1.3.4 — Vista en vivo de la mejor build y fix de ordenación con casi empates",
        body: &[
            "Vista en vivo en Build (Optimizar y Búsqueda exhaustiva), Auto arcanes, Auto Progenitor, Ranking Riven y Comparador de Rivens: mientras se calcula se muestra la mejor build/candidato encontrado hasta el momento con su métrica principal (TTK y muertes/s, o daño por disparo/perdigón), mods, fase, candidato actual y progreso/tiempo, con un máximo de ~5 actualizaciones/s. En exhaustivo el líder es provisional (scoring coarse; el resultado final sigue siendo el re-puntuado fino); en Ranking se muestra la build base y un Top 5 provisional con % vs base (mods del líder) y después el mejor negativo; en Comparador, tarjetas A y B sin ganador hasta el final; en Auto, el mejor candidato externo y el que se está probando. Al cancelar o fallar se conserva el último snapshot como «parcial» (sin veredicto final) y se limpia al lanzar una nueva ejecución.",
            "Fix del error «El cálculo falló inesperadamente» en Daño por disparo con Auto arcanos + Primary Crux + Riven: el optimizador ordenaba candidatos con un comparador difuso no transitivo (tolerancia 1e-9), lo que hacía fallar el sort de Rust cuando había muchos daños casi empatados («user-provided comparison function does not correctly implement a total order»). Ahora la ordenación usa un orden total estricto (valor exacto descendente, NaN al final); las comparaciones de mejora conservan su tolerancia.",
            "71 tests de core + 1 doctest + 17 unitarios de app + 13 de UI egui_kittest; binario Windows x64 y código fuente publicados en GitHub (MIT).",
        ],
    },
    Entry {
        version: "1.3.3",
        date: "27 dic 2026",
        title: "Versión 1.3.3 — Exhaustiva ~40× más rápida y optimizador en paralelo",
        body: &[
            "Búsqueda exhaustiva exprimida: las combinaciones se enumeran por índices (sin clonar mods JSON en el hilo principal), los orderings de elementos se calculan por índices con firmas compactas y el scoring usa configure_score/score_for_goal_refs sobre referencias, sin construir el Config/engage final que el escaneo descarta. Los lotes se evalúan en paralelo con Rayon en orden determinista (mismo top 80, empates y resultado que el escaneo secuencial). En un Ryzen 5 8600G (12 hilos), Fast con 168.322 combinaciones baja de 16,72 s a ~0,4 s (~40×) y el flujo exhaustivo completo de ~20,2 s a ~0,7 s.",
            "Optimizador general y fightSim en paralelo: haz, expand_beam, pulido por finalista, cribado discreto (engage_discrete) y carrera Monte Carlo (candidatos y runs con steady_samples_parallel). run_fight_sim/fight_sim ejecutan cada run como una Session independiente en paralelo y agregan en orden de run: analyze con 120 runs tarda ~0,14 s y el smoke completo de Ranking Riven baja a ~20 s.",
            "Asignador mimalloc como allocator global del binario para eliminar la contención del heap de Windows. La app usa por defecto todos los hilos lógicos del procesador (12 en un Ryzen 5 8600G); RAYON_NUM_THREADS permite limitarlos si se desea. El resultado es idéntico al anterior (paridad de motores y snapshot de fightSim verificados).",
            "66 tests de core + 1 doctest + 16 unitarios de app + 12 de UI egui_kittest; binario Windows x64 y código fuente publicados en GitHub (MIT).",
        ],
    },
    Entry {
        version: "1.3.2",
        date: "27 dic 2026",
        title: "Versión 1.3.2 — Armas robóticas y script de actualización desde la wiki",
        body: &[
            "Nuevo script scripts/update_weapons.py: descarga las tablas de armas (Primary, Secondary, Melee y Robotic) desde Module:Weapons/csv de la WARFRAME Wiki y actualiza assets/data/*_weapons.json. Normaliza el esquema nuevo de la wiki (ForcedProcsPlainText → ForcedProcs y URL Wiki derivada), muestra el diff por fila y admite --slot, --dry-run y --check.",
            "Nuevo slot Robotic con 21 armas de centinela/compáñero (30 modos de ataque): Verglas, Verglas Prime, Sweeper Prime, Cryotra, Artax, Helstrum, Deconstructor Prime, Deth Machine Rifle Prime, entre otras. Usan la familia de mods de su clase (Rifle, Shotgun, Pistola o melee para Deconstructor), cargador de batería (sin reserva de munición) y no reciben arcanos de arma. Disponibles en Armas (pestaña Robotic), Build, Comparador de Rivens y Ranking Riven, con Riven de la clase correspondiente.",
            "Tablas de armas actualizadas al 27-dic-2026: 644 armas en total (202 primarias, 157 secundarias, 264 melee y 21 robóticas), con los últimos cambios de la wiki en ForcedProcs, triggers, precisión, daño/rango de algunas melee y recarga/DPS de algunas secundarias.",
            "No se incluyen las melee de Hound (Akaten, Batoten, Lacerten), Arch-Gun/Archmelee, Amps ni Railjack porque la app no tiene sus familias de mods.",
            "65 tests de core + 1 doctest + 16 unitarios de app + 12 de UI egui_kittest; binario Windows x64 y código fuente publicados en GitHub (MIT).",
        ],
    },
    Entry {
        version: "1.3.1",
        date: "27 dic 2026",
        title: "Versión 1.3.1 — Galvanic Reload (EVO3 Incarnon) modelada",
        body: &[
            "Galvanic Reload, la mejora EVO3 de Incarnon Genesis de las cuatro variantes Strun, ya se modela en la forma Normal: 40 % de probabilidad por disparo de restaurar 1 bala en el cargador desde el pool si el objetivo ya está afectado por Electricity (una sola tirada por disparo, sin importar perdigones ni multishot).",
            "El motor analítico itera el ciclo de recarga a punto fijo (más balas → menos recargas → más cadencia → más procs de Electricity → más restauración) y fightSim realiza la tirada real con RNG; sin una fuente propia de Electricity no hace nada y no afecta a la forma Incarnon.",
            "61 tests de core + 1 doctest + 16 unitarios de app + 11 de UI egui_kittest; binario Windows x64 y código fuente publicados en GitHub (MIT).",
        ],
    },
    Entry {
        version: "1.3.0",
        date: "27 dic 2026",
        title: "Versión 1.3 — Seis objetivos: perdigón (stacks y frío) y TTK directo",
        body: &[
            "Nuevo objetivo «Daño por perdigón · stacks completos»: daño directo efectivo de un solo perdigón/proyectil con el perfil de stacks completos, sin multiplicar por perdigones base ni multishot y con la tasa de procs del objetivo calculada por perdigón (el multishot no cambia la puntuación).",
            "Nuevo objetivo «Daño por perdigón en frío»: el primer perdigón desde cero (sin estados en el objetivo ni bonos condicionales por stacks), también sin multishot ni perdigones base.",
            "Nuevo objetivo «Fastest kill · solo directo (sin DoT)»: minimiza el tiempo de muerte contando solo el daño directo de los impactos; los ticks de Slash, Heat, Toxin, Electricity, Gas y Blast no cuentan para matar al objetivo. Funciona con shield gate y arcanos de stacks; el optimizador omite la carrera Monte Carlo (que mide TTK con DoTs).",
            "Build y Ranking Riven admiten los seis objetivos (TTK, TTK solo directo, Daño por disparo · stacks, Primer disparo en frío, Daño por perdigón · stacks, Daño por perdigón en frío) con etiquetas, columnas y notas adaptadas (DPS directo / TTK directo / Daño/perdigón).",
            "Incluye las correcciones de 1.2.1: valores de Riven fuera de rango como avisos ámbar no bloqueantes (se aplican tal cual) y Auto arcanos/Auto Progenitor corregidos.",
            "60 tests de core + 1 doctest + 16 unitarios de app + 11 de UI egui_kittest; binario Windows x64 y código fuente publicados en GitHub (MIT).",
        ],
    },
    Entry {
        version: "1.2.1",
        date: "27 dic 2026",
        title: "Versión 1.2.1 — Rivens fuera de rango sin bloqueo",
        body: &[
            "Los valores de Riven fuera de los rangos publicados en la wiki ya no bloquean Build ni Comparador de Rivens: se muestran como aviso ámbar y se aplican tal cual al motor (los rangos de la wiki pueden no cubrir todos los rolls reales).",
            "Solo bloquean los errores reales: falta de selector de elemento o facción, valores no finitos o una estadística que no existe para la clase de arma.",
            "El aviso de rango conserva el signo del valor (p. ej. -31.3 % en vez de 31.3 %) y la nota del formulario indica que se esperan valores a rango máximo (8) y que los avisos no bloquean el cálculo.",
            "58 tests de core + 1 doctest + 16 unitarios de app + 11 de UI egui_kittest; binario Windows x64 y código fuente publicados en GitHub (MIT).",
        ],
    },
    Entry {
        version: "1.2.0",
        date: "27 dic 2026",
        title: "Versión 1.2 — Ranking Riven, daño por disparo y buscador",
        body: &[
            "Ranking Riven: nueva pestaña para elegir arma y modo de ataque, enemigo (preset o Personalizado con facción, salud, escudo, armadura, tope y nivel base, como en Build) y escenario, y rankear todas las stats positivas modeladas, todas las combinaciones legales +2 -1 / +3 -1 del pool de mejores stats, los negativos modelados (mejor y peor tirada) y un Riven recomendado. Modos Con build optimizada (7 mods re-optimizados por candidato) y Solo Riven (sin otros mods), con progreso por etapas y cancelación.",
            "Objetivos del optimizador en Build y Ranking Riven: Fastest kill (TTK), Daño por disparo · stacks completos y Primer disparo en frío. Los objetivos de disparo miden el daño directo efectivo de un disparo contra la capa actual del objetivo (sobre-guardia > escudo + toxina > salud tras armadura), sin DoTs, cadencia, recarga ni munición.",
            "Desplegables con buscador («Escribe para buscar…») en listas largas (armas de Build/Comparar/Ranking, enemigos, facción, mods forzados, Exilus): filtra al escribir sin distinguir mayúsculas ni tildes; clic o Intro seleccionan.",
            "Ranking más preciso y claro: todas las positivas y combinaciones legales del pool se evalúan exactamente; negativos con mejor y peor tirada re-optimizadas; notas automáticas cuando la stat no entra en la métrica (p. ej. cadencia, recarga o cargador con objetivos de disparo), cuando un mod bloquea la stat o cuando la facción no afecta al objetivo.",
            "Corrección: Auto arcanos y Auto Progenitor vuelven a seleccionar el mejor candidato (la comparación con el mejor inicial −∞ fallaba y mostraba «No hay candidatos»).",
            "57 tests de core + 1 doctest + 16 unitarios de app + 11 de UI egui_kittest; binario Windows x64 y código fuente publicados en GitHub (MIT).",
        ],
    },
    Entry {
        version: "1.1.0",
        date: "26 dic 2026",
        title: "Versión 1.1 — Rivens completos",
        body: &[
            "Formulario de Rivens ampliado a las 36 estadísticas admitidas (normales y empalmadas/spliced, con elemento básico/combinado y facción) en Build y Comparador de Rivens, con rangos mínimos/máximos por clase de arma (Rifle, Shotgun, Pistola, Archgun, Melee) según la wiki del 19-dic-2026 normalizados a 1.20×.",
            "Validación en tiempo real: pista de rango por campo, aviso rojo fuera de rango, bloqueo de cálculo/comparación con valores inválidos y limpieza automática al cambiar de clase; los atributos que el motor no modela se muestran en gris (se validan y guardan).",
            "Motor: status_damage → sdmg, weak_point_damage → wpd, weak_point_crit → wpcc; daño de facción empalmado contra Orokin/Scaldra/Techrot; 51 tests de core + 1 doctest + 14 de app + 7 de UI egui_kittest.",
            "Binario Windows x64 y código fuente publicados en GitHub (MIT).",
        ],
    },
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
            ui.label(RichText::new("Historial de versiones de Warframe Native Lab").color(MUTED));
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
