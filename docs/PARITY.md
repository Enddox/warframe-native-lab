# Camino a 1.0 — paridad con la webapp

La app nativa `warframe-autobuild-rs` usa el **motor exacto** portado de la webapp (fidelidad numérica verificada con los fixtures) y ofrece las mismas herramientas y flujos que `warframe-autobuild`. La versión **`1.0.0` (25-dic-2026)** queda certificada con todos los criterios de aceptación de este documento cumplidos (ver commits de la Fase 5 y la sección Estado). La versión **`1.1.0` (26-dic-2026)** añade el formulario de Rivens completo (36 estadísticas con rangos por clase y validación). La versión **`1.2.0` (27-dic-2026)** añade el **Ranking Riven** (con modos Con build / Solo Riven y ranking de positivas, combinaciones, negativas y Riven recomendado), los **objetivos de daño por disparo** (stacks completos y primer disparo en frío) en Build y Ranking, el **buscador en desplegables**, el **enemigo personalizable** en Ranking Riven y notas automáticas de bloqueo/métrica. La versión **`1.2.1` (27-dic-2026)** corrige Auto arcanos/Auto Progenitor y hace que los valores de Riven fuera de rango sean avisos no bloqueantes (se aplican tal cual) conservando el signo en el mensaje. La versión **`1.3.0` (27-dic-2026)** añade los objetivos **Daño por perdigón · stacks completos**, **Daño por perdigón en frío** y **Fastest kill · solo directo (sin DoT)** (seis objetivos en total en Build y Ranking Riven). La versión **`1.3.1` (27-dic-2026)** modela **Galvanic Reload** (EVO3 Incarnon de Strun) en la forma normal, tanto en el analítico como en `fightSim`. La versión **`1.3.2` (27-dic-2026)** añade el **slot Robotic** con 21 armas de centinela/compáñero descargadas de la wiki (Verglas Prime, Sweeper Prime, Cryotra, Deconstructor…), el script `scripts/update_weapons.py` (Primary/Secondary/Melee/Robotic) y actualiza las tablas de armas.

## Criterios de aceptación para 1.0

### Motor
- [x] `engineCases` del fixture web (5 casos, 40 comprobaciones): coinciden con `web_engine` (tolerancia 12/9 dígitos; commit `76967d1`).
- [x] `fightSim` con semilla fija: `mean`, `kills` y `procs` coinciden con el snapshot web (tolerancia 12 dígitos; commit `fc803ab`).
- [x] `sim.ts` portado completo en `web_engine/sim.rs`: mods modelados, sets, condicionales, Tau + IPS, elementos, arcanos del fixture, `dmgPerStatus`, `punctureStacks`, `forceProc`, `procConvert`, `orderings()` y helpers.
- [x] `fight.ts` portado en `web_engine/fight.rs`: `engageOnce`, `layerRateParts`, `engageKillStacks`, `engageWeakPointKills`, shield gate analítico y `engage` exactos frente al fixture.
- [x] `combat.ts` portado completo en `web_engine/combat.rs`: motor de eventos, estados, DoTs, capas, timers, Galvanized, arcanos, `runFightSim`, `fightSim`, `discreteOnce`/`discreteSustained` y traza. Verificado además en 24 escenarios adicionales contra el motor TS real.
- [x] `precision.ts`, `marginal.ts`, `model.ts`, `compare.ts` y `buffReport.ts` portados en `web_engine` (Fase 3, commit `eb38fc7`): optimizador, exhaustiva, `finish`, contribuciones, marginales emparejados, comparador de Rivens, `buffReport`, `arcaneInfo` y helpers de Exilus (Fase 5A, commit `9c0e48e`); tests nuevos incluidos.
- [x] Persistencia de escritorio equivalente a la URL de `state.ts`: la app de escritorio no comparte URL; usa su propia persistencia con eframe y la misma lógica de estado (`BuildForm`/`RivenForm` → `BuildState`), sin afectar a cálculos ni features.

### Interfaz y features
- [x] **Catálogo de Armas** exacto (commit `0689b88`): mismas columnas que la web (incluidas 11 avanzadas), ordenación por cualquier columna con nulos al final, búsqueda, clase, solo Incarnon, contadores, estado vacío con reset y detalle por arma con selector de ataque, tipos de daño con barras, disparo/munición o melee, rendimiento con ranking frente a todas las armas del slot, información general y enlaces wiki; acciones directas a Build y Comparador de Rivens.
- [x] **Armas robóticas (slot `Robotic`, ampliación nativa sobre la webapp)**: `scripts/update_weapons.py --slot Robotic` descarga las 21 armas de centinela/compáñero con `_csvGunComparisonTable('Robotic')` (partición `companion` de la wiki) y genera `assets/data/robotic_weapons.json` (30 filas de ataque, incluida Verglas Prime); `Slot::Robotic` en el catálogo legado y `WebCatalog.robotic` en el exacto; `family_for` y `RivenClass::from_weapon` eligen la familia/clase según la clase del arma (Rifle/Shotgun/Pistol/Melee); pestaña **Robotic** en Armas, selector de slot en Build/Comparador/Ranking, contadores en Inicio/Info; sin arcanos de arma y con cargador de batería. No se incluyen Hound melee (Akaten/Batoten/Lacerten), Arch-Gun/Archmelee, Amps ni Railjack (sin familia de mods).
- [x] **Biblioteca** de 409 mods y 51 arcanos con búsqueda, filtros, estado de modelado, notas y enlaces wiki (página propia de escritorio; la web reparte esta información entre el detalle de Build y `/info`).
- [x] **Build** con todos los controles y resultados de la web (Fases 4 y 5A, commits `90392ce`, `e6590d1`, `9c0e48e`):
  - Arma/slot/modo de ataque; enemigo completo (facción, salud, escudo, armadura, tope, nivel base, nivel, Eximus, Steel Path, shield gate/recarga); duración de combate 30 s/1/2/5 min; tiempo de recarga; mods condicionales; puntos débiles 0/25/50/100 %.
  - Exilus con descripción; arcano con selector (no modelados deshabilitados y con motivo), controles condicionales completos, `arcaneInfo`, wiki y Auto arcanos; Progenitor y Auto Progenitor; Incarnon EVO2–EVO4; hasta 8 mods forzados; Riven; mods no poseídos; búsqueda rápida o exhaustiva con presupuesto, progreso y cancelación.
  - Resultados: DPS analítico/directo/DoT, TTK determinista y Monte Carlo, 8 mods con marginal `% DPS ± IC 95 %` por slot, ranuras Exilus/Arcano, orden de elementos y elementos resultantes, sets, Stock vs. construida, estados/procs con efecto dinámico, panel de simulación de pelea (muertes, P10–P90, TTK simulado, primera muerte, daño efectivo, crítico, recargas, stacks dinámicos observados con `buffReport`, reparto de daño, gráfica DPS/s y «Ejecutar de nuevo»).
- [x] **Comparador de Rivens** (commits `90392ce`, `9c0e48e`): dos Rivens con todos sus campos, arma/ataque, Incarnon, `ArcaneSlot` con condiciones (sin Auto arcanos) y objetivo/condiciones; salida con veredicto e IC 95 %, ventaja `% DPS ± pp`, DPS efectivo simulado, TTK, kills/min, marginal propio, 8 mods, elementos y nota metodológica.
- [x] **Páginas equivalentes**: Inicio, Armas (catálogo + detalle), Build, Comparar Rivens, Biblioteca, Info/Modelo y Cambios.
- [x] **Persistencia** de escritorio equivalente (página, filtros de Armas, formularios de Build y Rivens con eframe); la URL compartible de la web no aplica en escritorio.
- [x] **Tests de UI automatizados** (`egui_kittest`) y **revisión visual** (commit `c652ccf`): 7 tests headless de navegación, Armas, Build, Rivens, Biblioteca, Info/Cambios y layout en 980×640, 1320×860 y zoom 150 % (incluido caso extremo 653×427 lógico); revisión con capturas reales y correcciones de header responsive, Inicio, Biblioteca (pestaña Arcanos), columnas apiladas a zoom alto, tarjetas de resultados y textos.

## Verificación de paridad

- `cargo test -p warframe-core`:
  - `web_engine_parity`: 1 test con 40 comprobaciones del fixture (tolerancia 12/9 dígitos).
  - `web_engine_combat_parity`: snapshot `fightSim` con semilla 12345 (tolerancia 12 dígitos).
  - `web_engine_optimizer_parity`: 25 tests (optimizador, `finish`, contribuciones, exhaustiva, marginales, precisión, Rivens, buff report y snapshot estricto de Skana + Pressure Point forzado).
  - `web_engine_arcane_info`: 6 tests de textos de arcanos y Exilus.
  - `engine`: 9 tests históricos del motor anterior.
- `cargo run --release -p warframe-core --example web_engine_audit`: `web_engine audit OK: 5 cases, 40 checks, all matching (beCloseTo 12/9 digits)`.
  - Caso 1 Strun Wraith: DPS 1701,782661 · directo 1126,252107 · DoT 575,530554 · tasa 4,75 · crítico 1,86184 · TTK 11,516902.
  - Caso 2 Strun Wraith + Hunter Munitions: DPS 1427,720594 · directo 285,853341 · DoT 1141,867253 · tasa 3,625 · crítico 1,2376 · TTK 15,654704.
  - Caso 3 Soma Prime: DPS 1525,218051 · directo 1123,972735 · DoT 401,245316 · tasa 24 · crítico 5,2 · TTK 13,864756.
  - Caso 4 Lex Prime: DPS 1783,912870 · directo 1319,823113 · DoT 464,089757 · tasa 2,08 · crítico 2,21 · TTK 12,794810.
  - Caso 5 Skana Prime: DPS 908,826048 · directo 198,835601 · DoT 709,990447 · tasa 1,3 · crítico 3,25368 · TTK 23,503456.
- `cargo test --workspace`: 66 tests de core (2 unitarios de `riven_stats` + 9 de `engine` + 3 de `riven_ranking` [+1 smoke de modo con build ignorado que se ejecuta en release] + 8 de `riven_stats` + 5 de `shot_goals` + 1 de `incarnon_galvanic` + 4 de `robotic_weapons` + 1 de `exhaustive_parallel` + 6 de `web_engine_arcane_info` + 1 de paridad analítica + 25 de optimizador/marginales + 1 snapshot `fightSim`), 1 doctest, 16 tests unitarios de app y 12 tests de UI `egui_kittest`; todos pasan. El smoke completo de ranking (modo con build y TTK) en release pasa en ~35–40 s.
- Verificación de la ampliación de Rivens: las 36 stats están en el formulario de Build y del comparador con rangos por clase, validación de límites (probada para los extremos de cada intervalo en las 5 clases), mapeo `status_damage`/`weak_point_damage`/`weak_point_crit` → `sdmg`/`wpd`/`wpcc` con efecto comprobado en el DPS exacto, y error de rango visible en `egui_kittest`.
- Verificación puntual en release de los flujos Auto: Skana + Auto arcanos elige `Melee Retaliation` (23,7 s para 13 candidatos, TTK 4,29 s); Kuva Nukor + Auto Progenitor elige `Cold` (15,5 s, TTK 0,37 s).

## Auditoría de features frente a la webapp

| Feature web | Estado en escritorio |
|---|---|
| Tabla de armas con todas las columnas y ranking | Portada (Fase 5B) |
| Armas robóticas (21, slot `Robotic`) | Ampliación nativa sobre la webapp (wiki + `update_weapons.py`) |
| Detalle de arma | Portado como panel de detalle |
| Selector de arma/ataque | Portado |
| Enemigo completo y stats por facción | Portado |
| Duración, recarga, condicionales, weak points | Portados |
| Exilus, arcano y condiciones del arcano | Portados |
| Auto arcanos / Auto Progenitor | Portados |
| Incarnon EVO2–EVO4 (4 Strun) | Portado |
| Mods forzados (hasta 8) | Portado |
| Riven en Build | Portado |
| Búsqueda exhaustiva con progreso/cancelación | Portada (hilo nativo; lotes paralelos con Rayon + mimalloc) |
| Marginal `% DPS` emparejado por slot/arcano/progenitor | Portado (en hilo nativo) |
| Carrera Monte Carlo y análisis | Portados |
| Simulación de pelea, stacks dinámicos y gráfica DPS/s | Portados (gráfica de línea; sin pestañas Statuses/Buffs separadas) |
| Mods no poseídos | Portado |
| Comparador de Rivens con IC y veredicto | Portado |
| Biblioteca de mods/arcanos | Portada (página propia) |
| Página de notas del modelo y changelog | Portadas |
| URL compartible | No aplica (escritorio); persistencia local |
| Tests E2E + axe de la web | Sustituidos por `egui_kittest` + revisión visual |

## Fases

1. **Paridad del motor analítico** — completada (`76967d1`).
2. **Paridad del motor de eventos** — completada (`fc803ab`).
3. **Optimizador, marginales, comparador y buff report** — completada (`eb38fc7`).
4. **UI conectada al motor exacto** — completada (`90392ce`, `e6590d1`).
5. **Paridad de UI/features** — completada: 5A arcanos/Auto/marginales/pelea (`9c0e48e`), 5B catálogo de Armas exacto (`0689b88`), 5C tests `egui_kittest` y revisión visual (`c652ccf`).
6. **Certificación 1.0** — completada el 25-dic-2026: versión `1.0.0`, changelog e Info actualizados, README/PARITY al día, release reconstruido y verificado.

## Estado

- **Versión `1.3.2`** en Cargo y en la app (release actual). Checklist de 1.0 completo; 1.1.0 (Rivens completos), 1.2.0 (Ranking Riven, objetivos de disparo, buscador), 1.2.1 (avisos de Riven no bloqueantes y fix de Auto arcanos/Progenitor), 1.3.0 (objetivos de perdigón y TTK solo directo), 1.3.1 (Galvanic Reload EVO3 modelada) y 1.3.2 (armas robóticas, script `update_weapons.py` y tablas de armas actualizadas) publicadas.
- Rama `main` publicada en [Enddox/warframe-native-lab](https://github.com/Enddox/warframe-native-lab) con releases públicos `v1.0.0`, `v1.1.0`, `v1.2.0`, `v1.2.1`, `v1.3.0`, `v1.3.1` y `v1.3.2` (Windows x64 + código fuente, licencia MIT).

## Ampliación posterior a 1.0 (publicada hasta 1.2.0)

- [x] **Formulario de Rivens completo**: las 36 estadísticas admitidas (32 normales y las empalmadas/spliced, con elemento básico/combinado y facción) en Build y Comparador de Rivens; rangos mínimos/máximos por clase de arma según la wiki (revisión 19-dic-2026; todos 1.20×); pista de rango por campo, aviso rojo fuera de rango/bloqueo del cálculo y limpieza al cambiar de clase. Los campos no modelados se muestran en gris (se validan y guardan, pero no alteran el DPS).
- [x] `riven_stats.rs` con metadatos, rangos y validación; `riven_mod` mapea además `status_damage`→`sdmg`, `weak_point_damage`→`wpd` y `weak_point_crit`→`wpcc`; `riven_has_stats`/`riven_key` cubren las 36 claves; `enemies.json` añade `bonus` a Scaldra/Techrot para el daño de facción empalmado.
- [x] **Publicada como versión `1.1.0`** (26-dic-2026): bump de versión, changelog, README/PARITY actualizados, binario Windows x64 + código fuente y release en GitHub.
- [x] **Objetivos del optimizador** (publicada en `1.2.0`):
  - `GoalKind` (`Ttk`, `ShotFull`, `ShotCold`) y claves `GOAL_DPS` (`dps`), `GOAL_SHOT` (`shot`), `GOAL_SHOT_COLD` (`shot_cold`) en `model.rs`; `goals()` ofrece los tres.
  - `fight.rs`: `ShotDamage`, `shot_damage_full` (estado estacionario a 3600 s, arcanos a máximo) y `shot_damage_cold` (estado frío, crítico estático, sin estados del objetivo); daño efectivo contra sobre-guardia → escudo (+Toxina) → salud tras armadura.
  - `model.rs`: `cold_mod`/`cold_opts` quitan partes condicionales y arcanos de stacks para el primer disparo en frío; `score_for_goal`/`score_ordering`/`evaluate_shot`; `evaluate_build` devuelve el score del objetivo; `Optimizer` y `optimize` usan el score del objetivo, con haz más ancho y sin carrera Monte Carlo para objetivos de disparo; `run_exhaustive_with` y Auto Progenitor/Auto arcanos comparan por score del objetivo; `BuildResult` expone `goal`, `shot_full`, `shot_cold`.
  - UI: selector **Objetivo del optimizador** en Build (3 opciones + descripción) y selector **Objetivo** en Ranking Riven; resultados de Build con tiles de daño por disparo y aviso de que DPS/TTK/simulación/marginales son referencia; tablas de Ranking con columnas «Daño/disparo» / «TTK (ref.)» y notas para stats sin efecto en la métrica de disparo (cadencia, recarga, cargador, duración de estado, prob. de estado, puntos débiles al 0 %).
  - Verificación: `crates/core/tests/shot_goals.rs` (3 tests), ranking de disparo en release (~10 s con build, 0,0 s solo Riven), UI `egui_kittest` con selector y reporte de disparo, pruebas manuales en la app real.
  - Límites: «stacks completos» usa el estado estacionario del modelo analítico (objetivo con todos los estados y arcanos de stacks al máximo); «primer disparo en frío» conserva los toggles explícitos del arcano (energía, buffs, etc.) y los bonos estáticos; no modela overkill multi-capa dentro de un mismo disparo; DPS/TTK, `fightSim`, marginales y Comparador de Rivens siguen siendo TTK.
- [x] **Ranking de stats Riven por arma** (publicada en `1.2.0`):
  - Página **Ranking Riven** (`pages/riven_ranking.rs`): selector de **modo** (Con build optimizada / Solo Riven sin otros mods), arma/ataque, objetivo con el mismo editor de enemigo que Build (preset o **Personalizado**: facción, salud, escudo, armadura, tope, nivel base) + nivel/Eximus/Steel Path/shield gate/weak point hits/condicionales/recarga, botón con hilo nativo, progreso por etapas, tiempo transcurrido, cancelación y persistencia del formulario.
  - Buscador en desplegables (`combo_search` en `widgets.rs`): los combos con ≥10 opciones (armas de Build/Comparar/Ranking, presets de enemigo, facción, mods forzados, Exilus) muestran «Escribe para buscar…» al abrirse, filtran al escribir sin distinguir mayúsculas/tildes; clic o Intro seleccionan, Escape/clic fuera cierran. `enemy_picker` compartido entre Build y Ranking; `EnemyConfig` deriva `PartialEq`.
  - `riven_shapes.rs` generado de la tabla de la wiki: intervalos exactos por forma (`+3 -1`, `+2 -1`, `+3 -0`, `+2 -0`) para las stats modeladas, con Faction Damage convertido a % aditivo.
  - `riven_ranking.rs`: dos modos (`WithBuild` con build base de 8 mods y 7 mods re-optimizados por candidato; `RivenOnly` con el Riven como único mod y base = arma sin mods); evaluación exacta de **todas** las positivas modeladas (sin cribado) y de **todas** las combinaciones legales `+2 -1`/`+3 -1` del pool de mejores stats (3 genéricas + 2 elementos + facción en `WithBuild`; 5 + 3 + facción en `RivenOnly`); negativos modelados (incluidos `status_damage`/`weak_point_*` con malus, físicos y facciones) frente a la mejor combinación con mejor y peor tirada re-optimizando los 7 mods en `WithBuild`, orden por pérdida con desempate por peor tirada; nota automática cuando la build usa un mod con `locks` sobre la stat (p. ej. Semi-Shotgun Cannonade bloquea cadencia) o cuando la facción no afecta al objetivo; negativos no modelados listados aparte; Riven recomendado. Paralelizado con `rayon`.
  - UI de resultados: resumen y mods de la build base (o aviso de base sin mods), tablas de positivas, combinaciones, negativas (penalización mejor/peor tirada, DPS/TTK, notas) y tarjeta del Riven recomendado; tablas con scroll horizontal; capturas revisadas a 1320×860.
  - Verificación: smoke completo de ranking en release (`cargo test --release -p warframe-core --test riven_ranking -- --ignored`, ~40 s), test rápido de modo Solo Riven y pruebas manuales de Skana Prime (Melee), Lex Prime (Pistola) y Strun Wraith (Shotgun).
  - Límites: tasa/TTK analítica de `engage` (sin `fightSim`/IC extra por candidato), combinaciones limitadas al pool de mejores stats, resultados dependientes del objetivo; no es una tasación de mercado.
- [x] **Corrección Auto arcanos / Auto Progenitor**: `score_better` trataba `-∞` como referencia inicial con tolerancia infinita (`NaN`) y nunca aceptaba al primer candidato, devolviendo «No hay candidatos para los arcanos automáticos»; ahora gestiona valores no finitos y los bucles aceptan el primer candidato (`best.is_none() || ...`). Test en `shot_goals.rs` y verificado en la app real (Strun Wraith + Auto arcanos elige Primary Overcharge).
- [x] **Publicada la versión `1.2.0`** (27-dic-2026): bump de versión, changelog/README/PARITY/Info actualizados, binario Windows x64 + ZIP con README y licencia, tag `v1.2.0` y release en GitHub.
- [x] **Objetivos Daño por perdigón (stacks y en frío) y TTK solo directo** (publicados en `1.3.0`): `GOAL_PELLET`/`GoalKind::PelletFull`, `GOAL_PELLET_COLD`/`GoalKind::PelletCold` y `GOAL_TTK_DIRECT`/`GoalKind::TtkDirect`; `fight::shot_damage_pellet`, `shot_damage_pellet_cold` y `engage_direct` (solo capas directas, sin ticks DoT); `BuildResult.shot_pellet`, `shot_pellet_cold` y `built.ev` directo para `ttk_direct`; selectores/etiquetas de Build y Ranking Riven para los seis objetivos; tests `pellet_goal_measures_one_pellet_and_ignores_multishot`, `direct_only_ttk_ignores_dot_ticks` y optimizador de seis objetivos.
- [x] **Objetivo Daño por perdigón · stacks completos** (publicado en `1.3.0`): `GOAL_PELLET` / `GoalKind::PelletFull`; `fight::shot_damage_pellet` mide un solo perdigón con el perfil de stacks completos, sin multiplicar por perdigones base ni multishot y con la tasa de procs escalada a un perdigón (el multishot no cambia la puntuación); `BuildResult.shot_pellet`; selectores y tablas de Build/Ranking Riven con etiqueta «Daño/perdigón»; test `pellet_goal_measures_one_pellet_and_ignores_multishot`.
- [x] **Publicada la versión `1.2.1`** (27-dic-2026): valores de Riven fuera de rango como avisos ámbar no bloqueantes (`RivenIssue.blocking = false`, se aplican tal cual), mensaje con signo correcto (`-31.3 %`), nota de rango máximo (8); fix de Auto arcanos/Auto Progenitor incluido en el binario; 58 tests de core + 1 doctest + 16 de app + 11 de UI; tag `v1.2.1` y release en GitHub.
- [x] **Galvanic Reload (EVO3 Incarnon de Strun) modelada** (publicada en `1.3.1`): datos `galvanicReload: 0.4` en `incarnon.json`; `apply_incarnon` la aplica solo a la forma normal; `sim::prepare` la lee (`PreparedBase.galvanic_reload` → `Config.galvanic_reload`); `configure` itera el ciclo de recarga con `restore = 0.4 × (1 − exp(−lam_electricity × duración))` y disparos/cargador `mv/(1 − restore)`; `combat.rs` restaura 1 bala con tirada RNG por disparo si Electricity estaba activo antes del impacto (una vez por disparo); test `incarnon_galvanic.rs` (sube la tasa con Electricity, no hace nada sin Electricity, no afecta a Incarnon Form).
- [x] **Publicada la versión `1.3.0`** (27-dic-2026): seis objetivos (añadidos Daño por perdigón · stacks completos, Daño por perdigón en frío y Fastest kill · solo directo sin DoT), bump de versión, changelog/README/PARITY/Info actualizados, binario Windows x64 + ZIP con README y licencia, tag `v1.3.0` y release en GitHub.
- [x] **Script `scripts/update_weapons.py` y tablas de armas actualizadas** (publicado en `1.3.2`): descarga Primary/Secondary/Melee/Robotic con `Module:Weapons/csv` vía Action API, normaliza `ForcedProcsPlainText` → `ForcedProcs` y deriva `Wiki`; `--slot`, `--dry-run`, `--check`; añadido `robotic_weapons.json` (21 armas) y soporte `Slot::Robotic` en core/app.
- [x] **Publicada la versión `1.3.1`** (27-dic-2026): Galvanic Reload (EVO3) modelada en forma normal (analítico con ciclo a punto fijo y `fightSim` con tirada RNG), sin efecto en Incarnon Form ni sin Electricity; bump de versión, changelog/README/PARITY/Info actualizados, binario Windows x64 + ZIP, tag `v1.3.1` y release en GitHub.
- [x] **Publicada la versión `1.3.2`** (27-dic-2026): slot Robotic con 21 armas de centinela/compáñero, script `update_weapons.py` (4 tablas), tablas de armas actualizadas desde la wiki (644 armas), pestaña Robotic y soporte en Build/Comparador/Ranking, bump de versión, changelog/README/PARITY/Info actualizados, binario Windows x64 + ZIP, tag `v1.3.2` y release en GitHub.
- [x] **Búsqueda exhaustiva paralela + mimalloc** (27-dic-2026, en `main` pendiente de publicar): `exhaustive_impl` puntúa cada combinación con `score_for_goal` (sin `Config`/`engage` final innecesario) y evalúa lotes con Rayon (`into_par_iter`), recolectando en orden para que `top 80`, empates y resultado sean idénticos al escaneo serie; el ranking del pool también usa `par_iter`; el binario de la app usa `mimalloc` como asignador global. En Ryzen 5 8600G (12 hilos), Fast 168.322 combinaciones: 16,72 s → 1,88 s (8,9×); heurística 3,44 s → 2,53 s. Test `tests/exhaustive_parallel.rs` (coincide con fuerza bruta secuencial en TTK y disparo, determinista y `tested` exacto).
