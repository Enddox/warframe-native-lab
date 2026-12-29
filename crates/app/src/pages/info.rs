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
                RichText::new("Aplicación de escritorio 100% Rust. Motor exacto local, sin navegador, sin JavaScript y sin conexión.")
                    .color(MUTED),
            );
            ui.add_space(12.0);

            card(ui, |ui| {
                ui.label(RichText::new("Qué incluye").size(17.0).strong().color(GOLD));
                ui.add_space(4.0);
                for line in [
                    "Catálogo de 644 armas (202 primarias, 157 secundarias, 264 melee y 21 robóticas de centinela/compáñero, como Verglas Prime, Sweeper Prime, Cryotra o Deconstructor) con tabla de todas las columnas, estadísticas avanzadas, ordenación, filtros, rankings y detalle completo por modo de ataque.",
                    "409 mods primarios/secundarios/melee, con filtros de clase, arma, trigger, exclusiones, condicionales y mods forzados; las armas robóticas usan la familia de su clase (Rifle, Shotgun, Pistola o melee para Deconstructor) y se modelan con cargador de batería (sin reserva de munición).",
                    "51 arcanos de arma; se modelan los mismos que la webapp y los no modelados se muestran con su motivo en la Biblioteca.",
                    "Optimizador de precisión exacto: haz sobre el modelo analítico, cribado determinista de eventos, pulido por intercambios y carrera Monte Carlo adaptativa con fightSim; búsqueda exhaustiva por combinaciones con presupuesto Fast/Deep/Maximum/Complete, evaluada en lotes paralelos con Rayon en todos los hilos lógicos y asignador mimalloc (mismo resultado exacto que el escaneo secuencial). Objetivos elegibles: Fastest kill (TTK), Fastest kill · solo directo (sin DoT), Daño por disparo · stacks completos, Primer disparo en frío, Daño por perdigón · stacks completos y Daño por perdigón en frío.",
                    "Build y Comparador de Rivens usan el motor exacto en hilos nativos: DPS analítico/directo/DoT, TTK determinista, TTK Monte Carlo, reparto de daño, estados/procs, stock vs. construida, marginales emparejados % DPS ± IC 95 % por slot, arcano y Progenitor, y veredicto de Rivens con IC 95 %.",
                    "Formulario de Rivens con las 36 estadísticas admitidas (32 normales y las empalmadas/spliced, incluidos elementos combinados y facciones Orokin/Scaldra/Techrot), rangos mínimos/máximos por clase de arma (Rifle, Shotgun, Pistola, Archgun, Melee), aviso ámbar no bloqueante si un valor queda fuera de los rangos de la wiki (se aplica tal cual; solo bloquea la falta de selector o una stat no disponible) y aplicación al motor de Daño, crítico, estado, multishot, cadencia, cargador, recarga, duración, físicos, elemento, facción, Daño de estado y puntos débiles.",
                    "Ranking de stats Riven: elige modo (Con build optimizada o Solo Riven sin otros mods), objetivo (TTK, Daño por disparo · stacks completos o Primer disparo en frío), arma, modo de ataque, enemigo (preset o Personalizado con facción, salud, escudo, armadura, tope y nivel base como en Build) y escenario y obtén todas las stats positivas modeladas, todas las combinaciones legales (+2 -1 / +3 -1) del pool de mejores stats, los negativos modelados ordenados por menor pérdida en la métrica del objetivo (mejor y peor tirada re-optimizadas) y un Riven recomendado; motor exacto en hilos con progreso y cancelación.",
                    "Ranura de arcano con controles condicionales completos, Auto arcanos, Auto Progenitor, Exilus, mods no poseídos y simulación de pelea con stacks dinámicos observados, reparto de daño y gráfica DPS/s de la run #1.",
                    "Selector de enemigo, facción, nivel, Eximus, Steel Path, weak point hits, shield gate/recarga opcional y tope de armadura; stats restringidas por facción como en la web.",
                    "Incarnon Genesis para Strun, Mk1-Strun, Strun Wraith y Strun Prime (EVO2–EVO4), incluida Galvanic Reload (EVO3) en la forma normal: 40 % de restaurar 1 bala al golpear a un objetivo con Electricity activo (una vez por disparo; sin efecto en Incarnon Form).",
                    "Cálculo en hilos nativos: la interfaz nunca se bloquea durante optimizaciones o comparaciones; la búsqueda exhaustiva y la comparación de Rivens informan del progreso o del tiempo transcurrido.",
                    "Vista en vivo: mientras trabajan Optimizar, Búsqueda exhaustiva, Auto arcanes/Progenitor, Ranking Riven o Comparador de Rivens se muestra la mejor build/candidato encontrado hasta el momento (mods, métrica principal del objetivo, fase, candidato actual y progreso/tiempo, máx. ~5 actualizaciones/s). En exhaustivo el líder es provisional (scoring coarse); en Ranking se muestra la build base y un Top 5 provisional con % vs base y luego el mejor negativo; en Comparador, tarjetas A y B sin veredicto hasta el final. Al cancelar o fallar se conserva el último snapshot como «parcial» (sin veredicto final) y se limpia al lanzar una nueva ejecución.",
                ] {
                    ui.label(RichText::new(format!("• {line}")).color(TEXT));
                }
            });
            ui.add_space(8.0);

            card(ui, |ui| {
                ui.label(RichText::new("Motor de daño exacto").size(17.0).strong().color(GOLD));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Build y Comparador de Rivens ejecutan el port Rust exacto de los motores de la webapp: \
                         sim.ts (modelo analítico en estado estacionario), fight.ts (engage analítico), \
                         combat.ts (motor de eventos determinista y fightSim estocástico), precision.ts (carrera \
                         Monte Carlo), marginal.ts (estudios emparejados), buffReport.ts y model.ts/compare.ts \
                         (contexto, optimizador, búsqueda exhaustiva y comparación de Rivens).",
                    )
                    .color(TEXT),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "El modelo analítico calcula DPS esperado con Puncture, Viral, Corrosive, Cold, Heat, \
                         Tau, DoTs y armadura escalada. El motor de eventos ejecuta disparos, recargas, \
                         cargadores, procs, ticks de DoT, muertes y reapariciones con todos los stacks del \
                         jugador persistentes. La carrera Monte Carlo usa tiradas reales de crítico, multishot, \
                         estado y conversión, con semillas comunes entre candidatas.",
                    )
                    .color(TEXT),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Hunter Munitions: el Slash forzado usa el multiplicador crítico condicionado al crítico \
                         en los motores de expectativas y el tier real en el estocástico. La superposición con \
                         Hemorrhage / Internal Bleeding se cuenta como un solo Slash forzado (a + b − a·b).",
                    )
                    .color(CYAN),
                );
            });
            ui.add_space(8.0);

            card(ui, |ui| {
                ui.label(RichText::new("Límites reales y datos no modelados").size(17.0).strong().color(GOLD));
                ui.add_space(4.0);
                for line in [
                    "Armas: se modela daño a un objetivo; no hay daño en área a otros enemigos, encadenamiento de haces, habilidades enemigas, punch-through, recogida de munición ni la munición máxima como recurso.",
                    "Incarnon Genesis: solo las cuatro variantes Strun tienen datos EVO2–EVO4; no se modela la carga/transformación, el cargador separado de Incarnon ni EVO2 en la fila AoE. El resto de armas Incarnon no tiene evoluciones. Galvanic Reload (EVO3) sí se modela en la forma normal (40 % por disparo de restaurar 1 bala si el objetivo ya tiene Electricity; una vez por disparo; analítico y fightSim); no afecta a la forma Incarnon. Swift Deliverance y el punch through de Tenno Targeting no se modelan.",
                    "Mods y arcanos: los marcados modeled:false en los datos (Exilus/utilidad y algunos arcanos) se listan con su motivo pero no puntúan. Los mods condicionales se cuentan activos o a pilas completas con «Mods condicionales»; las pilas dinámicas de Galvanized y arcanos se simulan por disparo en fightSim y con su valor de equilibrio en el analítico.",
                    "Escudo enemigo: el shield gate y la regeneración son un interruptor opcional apagado por defecto; las constantes no publicadas por la wiki son aproximaciones documentadas (0,1 s / 5% de fuga para daño directo, retardo y tasa de regeneración; Toxin y weak points lo saltan y los DoTs lo ignoran).",
                    "Armadura: tope global 2700 (90% de reducción) más campo opcional de tope por unidad; el enemigo personalizado usa las fórmulas de escalado de la wiki, no las stats de una unidad concreta.",
                    "Rivens: los rangos de la wiki (revisión 19-dic-2026; disposición retirada, todos 1.20×) se normalizan a los valores que muestra el juego; el % de Facción se introduce como +36 a +74 / -45 a -24 (×1.36 a ×1.74 / ×0.55 a ×0.76). Los valores fuera de rango se marcan con un aviso ámbar pero no bloquean Build ni Comparador: se aplican tal cual, porque los rangos publicados pueden no cubrir todos los rolls reales. Solo bloquea la falta de selector o una stat no disponible para la clase. Los atributos no modelados por el motor de un objetivo (utilidad, Heavy Attack, combos, etc.) se guardan y validan en gris, pero no alteran el DPS. El comparador limpia Riven, mods forzados, auto arcano/elemento, bono Progenitor y exhaustivo del estado base para ambas builds, igual que la web, y solo declara ganador si el IC 95% de la diferencia emparejada excluye 0.",
                    "Ranking Riven: dos modos y cuatro objetivos. Con build optimizada, el Riven ocupa un slot fijo y el optimizador exacto elige los otros 7 mods (base = mejor build de 8 mods sin Riven según el objetivo); Solo Riven evalúa el Riven como único mod equipado sin optimizador (base = arma sin mods). Con TTK se puntúa por tasa/TTK analítica (sin fightSim/IC extra por candidato); con objetivos de disparo/perdigón se puntúa por daño directo efectivo del disparo o del perdigón. En ambos se evalúan por separado todas las stats positivas modeladas y todas las combinaciones legales de 2 y 3 positivos del pool de mejores stats (3 genéricas + 2 elementos + facción con build; 5 + 3 + facción en Solo Riven), sin agotar todas las combinaciones posibles. Los negativos modelados se calculan con la mejor y la peor tirada (re-optimizando los 7 mods en modo con build); un 0 % de pérdida puede deberse a que la stat no entre en la métrica (cadencia/recarga/cargador/estado con objetivos de disparo), a un mod con locks sobre esa stat (p. ej. Semi-Shotgun Cannonade bloquea cadencia en TTK), a que la stat no intervenga o a que la facción no afecte al objetivo, y la nota lo indica. Los negativos no modelados se listan aparte con impacto 0.",
                    "Objetivos: seis. «Fastest kill (TTK)» maximiza 1/TTK del modelo analítico (con cribado discreto y carrera Monte Carlo). «Fastest kill · solo directo (sin DoT)» maximiza 1/TTK contando solo el daño directo de los impactos: los DoTs (Slash, Heat, Toxin, Electricity, Gas, Blast) no cuentan para matar (sin carrera Monte Carlo, que mide TTK con DoTs). «Daño por disparo · stacks completos» maximiza el daño directo efectivo de un disparo contra la capa actual del objetivo (sobre-guardia > escudo + toxina > salud tras armadura), sin DoTs, cadencia, recarga ni munición, con mods condicionales/arcanos de stacks y estados del objetivo al máximo (estado estacionario). «Primer disparo en frío» mide el primer disparo desde cero: mods condicionales solo en su parte incondicional (Galvanized conserva su bono estático; Argon Scope, Blood Rush, Condition Overload, etc. a 0), sin Gladiator, sin arcanos de stacks y objetivo sin estados. «Daño por perdigón · stacks completos» y «Daño por perdigón en frío» miden un solo perdigón/proyectil con el perfil de stacks completos o en frío, sin multiplicar por perdigones base ni multishot y con la tasa de procs del objetivo calculada por perdigón (el multishot no cambia la puntuación). Los objetivos de disparo/perdigón usan puntuación exacta O(1) con haz más ancho y sin Monte Carlo. DPS/TTK, simulación de pelea y marginales % DPS siguen siendo TTK como referencia; el Comparador de Rivens usa TTK.",
                    "Armas robóticas: se incluyen las 21 armas con slot Robotic de la wiki (armas de centinela/compáñero); no se incluyen las melee de Hound (Akaten, Batoten, Lacerten), Arch-Gun/Archmelee, Amps ni Railjack porque la app no tiene sus familias de mods. No reciben arcanos de arma (la wiki no las lista con adaptador de arcano) y usan el modelo de un objetivo; el cargador se trata como batería (AmmoType None), igual que las armas de batería primarias.",
                    "El catálogo, los datos y las fórmulas provienen de la webapp verificada (las tablas de armas, incluidas las robóticas, se actualizan desde la wiki con scripts/update_weapons.py); esta app es una herramienta de estimación basada en la wiki, no un simulador frame-perfect del juego.",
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
                        ("Armas", format!("{}", data.primary.len() + data.secondary.len() + data.melee.len() + data.robotic.len())),
                        ("Primarias", format!("{}", data.primary.len())),
                        ("Secundarias", format!("{}", data.secondary.len())),
                        ("Melee", format!("{}", data.melee.len())),
                        ("Robóticas", format!("{}", data.robotic.len())),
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
                        "warframe-core: crate puro sin UI, datos embebidos, catálogo y motor exacto en \
                         web_engine (sim, fight, combat, precision, marginal, model, compare, buff_report); \
                         conserva además el motor nativo antiguo para compatibilidad y tests.\n\
                         warframe-native: frontend egui/eframe con navegación, catálogo, Build, Comparador de \
                         Rivens e Info. Build y Comparador de Rivens usan web_engine y el catálogo embebido; \
                         el cálculo se ejecuta en hilos nativos y la UI se repinta al recibir el resultado.",
                    )
                    .color(TEXT),
                );
            });
        });
}
