# Modelo de daño y límites — Warframe Native Lab

Este documento describe el motor de la app nativa Rust. La webapp `warframe-autobuild` es la referencia funcional; el motor exacto de `crates/core/src/web_engine/` es un port directo de sus motores TypeScript y se verifica con los mismos fixtures y tolerancias.

## 1. Datos y catálogo

Los JSON de `assets/data/` se embeben en el binario (armas actualizadas desde la wiki el 27-dic-2026 con `scripts/update_weapons.py`; resto snapshot verificado del 21-dic-2026):

- 644 armas: 202 primarias, 157 secundarias, 264 melee y 21 robóticas de centinela/compáñero (slot `Robotic`).
- 409 mods: 109 rifle, 91 escopeta, 103 pistola y 106 melee.
- 51 arcanos de arma, 17 presets de enemigo y 14 facciones.
- Incarnon Genesis EVO2–EVO4 de Strun, Mk1-Strun, Strun Wraith y Strun Prime.

`web_engine::WebCatalog` agrupa las filas de ataque por arma exactamente como `src/lib/catalog.ts` (ataque principal = «Normal Attack», clase limpia, flags Incarnon, wiki). `web_engine::calc_entry` reproduce `calc()`: daño total, crítico esperado, estado, multishot, procs/disparo, DPS de ráfaga/sostenido/estallido, DPS esperado, bono crítico, daño de cargador y de por vida. La tabla y el detalle de Armas de la app nativa consumen estos datos exactos.

Las **armas robóticas** (`robotic_weapons.json`, slot `Robotic`) son una ampliación nativa sobre la webapp: la wiki las sirve en la partición `companion` con `_csvGunComparisonTable('Robotic')`. Se modelan como armas a distancia con la familia de mods de su clase (`family_for`: Rifle/Sniper → rifle, Shotgun → shotgun, Pistol → pistol, Glaive → melee para Deconstructor), `AmmoType None` → cargador de batería sin reserva de munición, sin bono `primary` de Vigilante y sin arcanos de arma; `RivenClass::from_weapon` las asigna a Rifle/Shotgun/Pistol/Melee según su clase. El catálogo legado (`DataStore`) expone además `Slot::Robotic` y `DataStore::robotic`.

`web_engine::enemy` reproduce el escalado de salud, escudo, armadura y Overguard de la wiki (Eximus, Steel Path, tope global de armadura 2700, tope opcional por unidad, shield gate/regeneración opcional).

## 2. Motor exacto (`crates/core/src/web_engine/`)

| Módulo | Origen web | Contenido |
|---|---|---|
| `sim.rs` | `sim.ts` | `prepare`, `configure`, `evaluate`, `dpsAt`, `stateAt`, `ratesAt`, `orderings`, elementos/Tau/IPS, sets, condicionales, modificadores de facción, armas continuas (rampa, decaimiento, munición), Puncture, Viral, Corrosive, Cold, Heat, DoTs, Hunter Munitions y criticidad condicional. |
| `fight.rs` | `fight.ts` | `engage`, `engageOnce`, `engageKillStacks`, `engageWeakPointKills`, `layerRateParts`, shield gate analítico y `engageDiscrete`. |
| `combat.rs` | `combat.ts` | Motor de eventos compartido: disparos y recargas reales, procs por perdigón, estados con pilas y temporizadores reales, DoTs, Blast, arcanos dinámicos (Enervate, Chipflip, Flare, Frostbite/Blight, Crux, Plated Round, Galvanized, etc.), `discreteSustained`, `fightSim` estocástico con semillas, traza y `buffStats`. |
| `precision.rs` | `precision.ts` | `horizonForRate` y `raceMonteCarlo` adaptativo (lotes de 24 runs, líder y rivales dentro de z = 2,5 SE, hasta 192 runs). |
| `marginal.rs` | `marginal.ts` | `pairedGain`, `marginalTolerance`, `steadySummary` y `runMarginalStudy` emparejado con semillas comunes, IC 95 % y cancelación/progreso. |
| `model.rs` | `model.ts` | `context`, `optimize` (haz global, pulido con swaps, cribado determinista, carrera Monte Carlo), búsqueda exhaustiva con presupuesto, `finish`, `analyze`, `currentArcane`/`arcaneInfo`, Exilus, mods forzados, sets, Riven, Incarnon, enemigo actual y `fxText`. |
| `compare.rs` | `compare.ts` | `compareRivens`, `verdictOf`, `emptyCompareRiven`, `rivenHasStats`: dos Rivens optimizados por separado y comparados con estudios emparejados, IC 95 % y veredicto de empate. |
| `buff_report.rs` | `buffReport.ts` | `dynamicBuffReport`: rangos observados de stacks y stats durante `fightSim`. |

### Optimizador

1. **Haz analítico**: evalúa todos los mods y pares compatibles, conserva 20 parciales por slot (48 en modo `thorough`), re-puntúa 32 finalistas con el modelo analítico y pule los 16 mejores (24 en `thorough`) con intercambios y refills de dos slots.
2. **Cribado determinista**: las pulidas más 8 finalistas finas pasan por `engageDiscrete` (10 muertes, 5 de rampa, todas las ordenaciones elementales, reaparición inmediata con estados del objetivo reiniciados y stacks del jugador persistentes).
3. **Carrera Monte Carlo**: las 8 mejores (12 en `thorough`) entran en `raceMonteCarlo` con `fightSim` real, semillas comunes, horizonte adaptativo 60–300 s para ~30 muertes, 5 muertes de rampa y muestras estables por run. Es el árbitro final; el determinista solo criba.
4. **Exhaustiva opcional**: enumera combinaciones compatibles con el presupuesto elegido (`Fast`, `Deep`, `Maximum`, `Complete`), informando progreso y conservando la mejor encontrada.

### Objetivos del optimizador (`GoalKind` / `goal_kind`)

`evaluate_build`, `score_for_goal`, `optimize`, la búsqueda exhaustiva y el ranking Riven aceptan un objetivo (`BuildState.goal`):

- **`dps` — Fastest kill (TTK)**: maximiza `rate = 1 / TTK` del modelo analítico `engage` (comportamiento clásico; el optimizador mantiene el cribado discreto y la carrera Monte Carlo final).
- **`shot` — Daño por disparo · stacks completos**: maximiza el daño directo esperado de **un disparo** con todos los stacks al máximo: mods Galvanized con sus valores de pilas completas (los datos ya los guardan así), Gladiator con `cond`, arcanos de stacks a máximo (`cfg.arc.max`), y estado estacionario del objetivo vía `state_at(cfg, enemy, 3600 s)` (Viral 10, Corrosivo 10 + Calor, Frío 10, Punción máxima y tipos únicos para Galvanized Shot/Aptitude). Se calcula con `shot_damage_full` (pellets × daño por tipo × `f` × crítico esperado × punto débil × facción, con las capas de enemigo de `layer_rate_parts`), sin DoT, cadencia, recarga ni munición.
- **`shot_cold` — Primer disparo en frío**: maximiza el daño directo del primer disparo desde cero. Antes de `configure` se transforman los mods (`cold_mod`): los Galvanized conservan solo su parte incondicional (Chamber +80 % ms, Hell/Diffusion +110 %, Scope/Crosshairs +120 % cc, Steel solo +110 % cc, Elementalist +80 % sc, Shot/Aptitude/Savvy sin `dmgPerStatus`) y cualquier otro mod `conditional` pierde sus estadísticas (Argon Scope, Blood Rush, Condition Overload, etc.); `cold_opts` pone `cond=false` (sin Gladiator) y retira arcanos de stacks/estado (killStacks, critStacks, flareStacks, procStacks, crux, chipflip, etc.). El estado del objetivo es frío: sin estados, sin reducción de armadura y con crítico a partir de los valores estáticos (`shot_damage_cold`).
- **`pellet` — Daño por perdigón · stacks completos**: mismo perfil de stacks completos que `shot`, pero para **un solo perdigón/proyectil** (`shot_damage_pellet`): no multiplica por el número de perdigones base ni por multishot, y además escala las tasas de procs (`h`, `lam*`, `proc_src_rate`) a un perdigón antes de `state_at`, de modo que el multishot no altera ni el daño ni el estado estacionario del objetivo. En armas de un solo proyectil coincide con el perfil de un disparo sin multishot.
- **`pellet_cold` — Daño por perdigón en frío**: perfil frío (`configure_cold`, sin estados del objetivo ni bonos condicionales de stacks) para un solo perdigón (`shot_damage_pellet_cold`), sin factor de perdigones ni multishot.
- **`ttk_direct` — Fastest kill · solo directo (sin DoT)**: maximiza `1/TTK` con `engage_direct`, variante de `engage` que suma solo las capas directas de `layer_rate_parts` (los ticks de Slash/Heat/Toxin/Electricity/Gas/Blast no reducen salud). Funciona también con shield gate y arcanos de stacks (`engage_once_mode`, `engage_kill_stacks`, `engage_weak_point_kills`). El optimizador omite la carrera Monte Carlo (que mide TTK con DoTs) y `BuildResult.built.ev` guarda el TTK directo.

En ambos objetivos de disparo el «daño efectivo» de un disparo se mide contra la capa actual del objetivo: sobre-guardia si > 0; si no, escudo (+ Toxina que lo salta hacia salud); si no, salud tras armadura y modificadores de tipo (`ShotDamage::effective`, `fight.rs`). Como la puntuación es O(1), el optimizador usa un haz más ancho (`beam_width` 32/64, `final_width` 48/96, 24/32 finalistas pulidos) y no ejecuta la carrera Monte Carlo. El resultado (`BuildResult`) expone `goal`, `shot_full` y `shot_cold` del build elegido; DPS/TTK, `fightSim` y los marginales siguen calculándose con el motor de siempre como referencia.

### Ranking de stats Riven por arma (`riven_ranking.rs`)

`rank_riven_stats` puntúa las estadísticas de Riven para un arma, ataque y objetivo concretos con el optimizador exacto, en dos modos (`RankingMode`). El enemigo usa el mismo editor que Build: preset de `enemies.json` o «Personalizado» con facción, salud/escudo/armadura/tope/nivel base propios (el formulario guarda un `EnemyConfig` completo).

- **`WithBuild` (con build optimizada)**: cada candidato se evalúa con `optimize` + `finish` (el Riven ocupa un slot fijo y el optimizador elige los otros 7 mods). La base es la mejor build de 8 mods sin Riven.
- **`RivenOnly` (solo Riven)**: el candidato es el único mod equipado y se evalúa directamente con `evaluate_build` (sin optimizador). La base es el arma sin mods. Es casi instantáneo.

Pasos en ambos modos:

1. Calcula la base sin Riven y guarda DPS efectivo (`pool × muertes/s`), TTK y, en modo con build, los 8 mods.
2. Evalúa **todas** las stats positivas modeladas por separado (genéricas, elementos básicos/combinados y la facción del objetivo; los físicos solo si el arma tiene ≥25 % de ese tipo), cada una con su valor máximo de `+2 -1`; no hay cribado analítico que pueda descartar una stat.
3. Evalúa **todas** las combinaciones legales de 2 y 3 positivos del pool de mejores stats (3 genéricas + 2 elementos + facción en `WithBuild`; 5 + 3 + facción en `RivenOnly`): sin repetir elemento/facción, máximo un atributo empalmado, con los valores exactos por forma `+2 -1` / `+3 -1` de `riven_shapes.rs` (generado de la tabla de la wiki).
4. Sobre la mejor combinación positiva, evalúa cada negativo modelado (genéricos con malus — incluidos `status_damage`/`weak_point_*` si tienen rango —, físicos elegibles y facciones Grineer/Corpus/Infested) con su mejor y su peor tirada, re-optimizando los otros 7 mods en `WithBuild`. Se ordenan por menor pérdida de DPS (mejor tirada, desempate por peor tirada y nombre; pueden salir negativos beneficiosos o indiferentes). Las notas indican si la build óptima usa un mod con `locks` sobre esa stat (p. ej. Semi-Shotgun Cannonade → `locks: ["fr"]` bloquea cadencia y el negativo no afecta), o si una facción no afecta al objetivo.
5. Lista los negativos no modelados con su rango de la wiki, sin efecto en el DPS, y propone un Riven recomendado (mejor combinación + mejor negativo modelado al mejor roll).

El ranking usa el objetivo elegido: `dps` puntúa con la tasa/TTK analítica de `engage` del optimizador (con su cribado determinista y carrera Monte Carlo); `shot` / `shot_cold` puntúan con el daño efectivo de un disparo (mucho más rápido y sin Monte Carlo). No hace `fightSim`/IC adicional por candidato; los porcentajes son siempre frente a la base sin Riven del modo elegido en la misma métrica. Cada fila expone además DPS efectivo y TTK de referencia, y `shot` (el daño por disparo del objetivo o, con TTK, el de stacks completos). En `WithBuild` con TTK el cálculo completo tarda decenas de segundos en release (~40 s para Strun Wraith); con objetivos de disparo ronda los 10 s en modo con build y es casi instantáneo en Solo Riven.

### Búsqueda exhaustiva

`run_exhaustive_with` porta `startExhaustive`: parte de la heurística, enumera combinaciones válidas de slots libres (sin duplicados, conflictos ni más de 4 elementales), reporta `tested`, `fraction`, `elapsed`, `eta`, `pool`, `r`, `upper` y se puede cancelar. `ExhaustiveInfo` (`complete`, `cancelled`, `improved`, `gain`, `seconds`, `tested`, `pool`, `fullSpace`, etc.) se adjunta al resultado.

**Rendimiento (ampliación nativa sobre la webapp):**
- **Puntuación exacta sin trabajo extra:** cada combinación se puntúa con `score_for_goal_refs` (mismo valor que `evaluate_build(...).score`, sin construir el `Config`/`engage` final que el escaneo descarta) usando referencias `&Value` (`ModValue`) en lugar de clonar mods; `configure_score` omite además la copia de la lista de mods en `Config.mods`, que solo necesitan las rutas de presentación/buff report.
- **Orderings por índices:** `ordering_indices` devuelve permutaciones de índices con la misma deduplicación por firma de elementos que `orderings` (que se conserva como wrapper público), sin clonar ningún JSON; la firma se calcula con índices de tipo y `combo_static`, sin `ElementAmount`/`ElementResult` intermedios.
- **Enumeración por índices y lotes paralelos:** `Enumerator::next_indices` genera combinaciones como índices del pool (el hilo principal no clona mods; `next_combo` queda como API pública), se agrupan en lotes (`threads × 16`, 64–512), se puntúan con Rayon (`into_par_iter`) y se recogen en el orden de enumeración para alimentar `consider_idx` secuencialmente: `top 80`, desempates, `tested`, `gain` y build final son idénticos al escaneo serie. El ranking del pool de candidatos también usa `par_iter`.
- **Optimizador general en paralelo:** haz y `expand_beam` puntúan candidatos con `score_direct` en paralelo, el pulido por finalista va en paralelo, el cribado discreto (`engage_discrete`) se reparte con `flat_map_iter` y `race_monte_carlo` paraleliza candidatos y runs (`steady_samples_parallel`). `run_fight_sim` (y `fight_sim`) ejecuta cada run como una `Session` independiente en paralelo y agrega los resultados en orden de run, por lo que `analyze`, marginales, comparador y el panel de pelea también escalan con los núcleos.
- **Asignador:** el binario de la app usa **`mimalloc`** como asignador global para eliminar la contención del heap de Windows.

Medido en un Ryzen 5 8600G (6 núcleos / 12 hilos lógicos, release, Strun Wraith vs Lancer 60, presupuesto Fast, 168.322 combinaciones, 239k orderings): escaneo exhaustivo 16,72 s en serie → **~0,4 s** (~40×, ~400.000 combinaciones/s; ~7× de escalado respecto a 1 hilo); haz heurístico previo 3,44 s → **~0,3 s**; flujo exhaustivo completo ~20,2 s → **~0,7 s**; `analyze` (120 runs de `fightSim`) ~0,14 s. El `RAYON_NUM_THREADS` del entorno limita los hilos si se desea; la cancelación se comprueba entre lotes y el progreso se emite como máximo cada 150 ms.

### Actualizaciones en vivo (`LiveBuild`, `RankingLive`, `CompareLive`)

- `optimize_with_live` emite `LiveBuild { phase, mods, score, goal, provisional }` en hitos (Haz analítico, Re-score fino, Pulido, Cribado discreto, Carrera Monte Carlo/Final); `run_exhaustive_live` emite el líder provisional del scoring coarse cuando mejora (misma cadencia de 200 ms que el progreso, sin alterar el resultado fino). `run_build_job` (app) envuelve Auto arcanes/Progenitor mostrando el mejor candidato externo y el actual sin exponer el interior de cada `optimize`.
- `rank_riven_stats_live` emite `RankingLive`: build base (mientras se optimiza o ya calculada), Top 5 provisional ordenado por score con título, detalle, score, % vs base y mods del líder (tanto en `WithBuild` como en `RivenOnly`) y una fase de negativos con el mejor negativo por candidato. `LiveBoard` usa `Mutex` y limita las emisiones a ~5/s.
- `compare_rivens_with_live` emite `CompareLive` con `CompareSideLive` por lado (A y B): fases de optimización (vía `optimize_with_live`) y fase «Comparando rendimiento»; nunca declara ganador ni diferencia en vivo.
- La UI (Build, Ranking Riven y Comparador de Rivens) muestra estos snapshots con métrica formateada (`format_live_metric`: TTK y muertes/s en objetivos TTK; daño directo en disparo/perdigón), fase, progreso/tiempo y mods; oculta el resultado anterior al arrancar, sustituye el panel en vivo por el resultado completo al terminar y conserva el último snapshot etiquetado «parcial» al cancelar o fallar (se limpia al lanzar una nueva ejecución). El throttle del worker de Build es de 200 ms (los snapshots finales no provisionales siempre pasan); el Comparador fuerza los cambios de fase.

### Comparador de Rivens

`compare_rivens` siguie el flujo de `src/pages/RivenComparePage.tsx`: optimiza cada Riven con sus 7 mejores mods, ejecuta dos estudios emparejados (`A completa vs B` y `A sin Riven`; `B completa vs A` y `B sin Riven`) con horizonte común `horizonForRate(min(rateA, rateB), 30, 300)`, 5 muertes de rampa, semillas comunes, 48 runs iniciales y tandas de 24 hasta 192 con tolerancia `max(0,5 pp, 2 % |gain|)`. `verdict_of` solo declara ganador cuando el IC 95 % de A−B excluye 0; si no, empate. La UI muestra veredicto, ventaja `% DPS ±IC`, DPS efectivo simulado, TTK/kills por minuto, margen propio de cada Riven, 8 mods elegidos, elementos y nota metodológica.

### Buffs dinámicos

`buff_report::dynamic_buff_report` agrega `buffStats` de todas las runs de `fightSim`: nombre real del buff, rango observado mín–máx, tope, texto de stat exacta y tooltip con regla, duración y tope; incluye buffs nunca activados con 0 stacks.

## 3. Verificación de paridad

- `tests/web_engine_parity.rs`: fixture `engineCases` con 5 casos y 40 comprobaciones (DPS, directo, DoT, crítico y cadencia) con tolerancia de 12/9 dígitos.
- `tests/web_engine_combat_parity.rs`: snapshot de `fightSim` con semilla fija (Strun Wraith, semilla 12345, T = 12, 4 runs): `mean`, `kills` y `procs` con tolerancia de 12 dígitos.
- `tests/web_engine_optimizer_parity.rs`: 25 pruebas de optimizador, `finish`, contribuciones, búsqueda exhaustiva, marginales, precisión, comparador de Rivens y buff report; incluye snapshot estricto de Skana + Pressure Point forzado contra la web.
- `tests/riven_stats.rs`: 8 pruebas de las 36 estadísticas de Riven, rangos por clase, límites, signo de Retroceso, porcentaje de Facción, selectores, mapeo al motor y avisos no bloqueantes para valores fuera de rango; más 2 tests unitarios en `riven_stats.rs`.
- `tests/riven_ranking.rs`: pruebas de rangos por forma, cancelación, ranking completo en modo Solo Riven y smoke completo en modo Con build (ignorado por lento, se ejecuta en release) del ranking de Strun Wraith.
- `tests/shot_goals.rs`: 5 pruebas de los objetivos de disparo, perdigón y TTK directo (claves/etiquetas, stacks completos vs primer disparo en frío en Argon Scope/Galvanized Chamber/Critical Delay, daño por perdigón con y sin frío independiente del multishot, TTK directo sin DoTs con Hunter Munitions, y optimizador por objetivo con biblioteca reducida + consistencia `score_for_goal`/`evaluate_build`/`evaluate_shot`).
- `tests/robotic_weapons.rs`: 4 pruebas de las armas Robotic (21 armas, familia de mods y clase de Riven por clase, Verglas Prime como Rifle de batería con optimizador, y evaluación de todas las armas y modos de ataque).
- `tests/exhaustive_parallel.rs`: la exhaustiva paralela coincide con la fuerza bruta secuencial con `score_for_goal` (TTK y disparo), visita cada combinación válida una vez y es determinista.
- `tests/live_updates.rs`: 5 pruebas de snapshots en vivo (fases de `optimize_with_live` + coincidencia con `optimize`; líderes provisionales de la exhaustiva; Top 5 y negativos del ranking; ambas tarjetas y fases del comparador sin veredicto prematuro; regresión de sort con casi empates Daño por disparo + Primary Crux + Riven sin panic).
- **Ordenación de candidatos**: las ordenaciones de `State`/`DiscEntry`/ranking del pool usan `cmp_rate` como orden total estricto (puntuaciones finitas por valor exacto descendente con `total_cmp`, NaN al final), no el comparador difuso `better_rate` (no transitivo: dos puntuaciones dentro de la tolerancia 1e-9 son «iguales» aunque otra las separe, lo que hacía entrar en pánico al `sort` de Rust con muchos casi empates, p. ej. Daño por disparo + Primary Crux). Las comparaciones de mejora y desempates siguen usando `better_rate`.
- `examples/web_engine_audit.rs`: auditoría de los 5 casos del fixture con el motor exacto.
- Pruebas adicionales compararon 24 escenarios extra contra el motor TypeScript real (arcanos, Galvanized, Chipflip, melee, escudos, haces) sin divergencias.

## 4. Límites reales (los mismos que la webapp)

- **Un objetivo**: no se modela daño en área a otros enemigos, encadenamiento de haces, habilidades enemigas, punch-through, recogida de munición ni la munición máxima como recurso.
- **Armas robóticas**: solo las 21 armas con slot `Robotic` de la wiki; no se incluyen las melee de Hound (Akaten, Batoten, Lacerten), Arch-Gun/Archmelee, Amps ni Railjack (sin familia de mods en la app). El cargador se trata como batería y no reciben arcanos de arma.
- **Armas continuas**: se modelan rampa, decaimiento, munición por tick, Multishot fusionado, Microwave de Nukor/Kuva Nukor y perfiles por arma; no el encadenamiento ni el comportamiento especial de carga de Onos Incarnon.
- **Incarnon Genesis**: solo las cuatro variantes Strun tienen datos EVO2–EVO4; no se modela la carga/transformación, el cargador separado de Incarnon ni EVO2 en la fila AoE. El resto de armas Incarnon no tiene evoluciones. **Galvanic Reload (EVO3)** se modela en la forma normal: cada disparo tiene `0.4 × P(Electricity activo en el objetivo)` de restaurar 1 bala en el cargador (una sola tirada por disparo; el analítico itera el ciclo de recarga a punto fijo y `fightSim` hace la tirada real con RNG). Sin fuente de Electricity propia no hace nada y no afecta a la forma Incarnon. Swift Deliverance y el punch through de Tenno Targeting no se modelan.
- **Mods y arcanos**: los marcados `modeled:false` en los datos (Exilus/utilidad y cinco arcanos: Primary Debilitate, Primary Compression, Primary Darkshot, Secondary Outburst y Secondary Surge) se listan con su motivo pero no puntúan. Los condicionales se cuentan activos o a pilas completas con «Contar mods condicionales». Los condicionales de arcanos tienen controles propios en la ranura del arcano.
- **Escudo enemigo**: el shield gate y la regeneración son un interruptor opcional apagado por defecto; las constantes no publicadas por la wiki son aproximaciones documentadas (0,1 s / 5 % de fuga para daño directo, retardo y tasa de regeneración; Toxin y weak points lo saltan y los DoTs lo ignoran).
- **Armadura**: tope global 2700 (90 % de reducción) más campo opcional de tope por unidad; las stats base son las que introduce el usuario, no las de una unidad concreta.
- **Rivens**: el formulario de Build y del comparador admite las 36 estadísticas de Riven (32 normales y las empalmadas, con elemento básico/combinado y facción). `riven_stats.rs` guarda los metadatos y rangos por clase de arma de la wiki (revisión 19-dic-2026; todos los Rivens a 1.20×) y marca los límites absolutos de cada stat (signos y disponibilidad por clase). Los valores fuera de rango son **avisos no bloqueantes** (`RivenIssue.blocking = false`): se muestran en ámbar y se aplican tal cual al motor, ya que los rangos de la wiki pueden no cubrir todos los rolls reales; solo bloquean la falta de selector de elemento/facción, los valores no finitos o una stat no disponible para la clase. Se conectan al motor Daño, crítico, estado, multishot, cadencia, cargador, recarga, duración de estado, daño físico, elemento (básico o combinado), facción (`fac`, `fdmg`), Daño de estado (`sdmg`), Daño a puntos débiles (`wpd`) y Prob. crítica en puntos débiles (`wpcc`). El resto de atributos (munición máxima, velocidad de proyectil, punch through, zoom, retroceso, recarga guardado, ammo efficiency y los de melee de Heavy Attack/Slide/Slam/combo) se guardan y validan pero no intervienen en el DPS de un objetivo; la UI los marca en gris. No se valida la forma exacta de tirada (+3-1/+2-1/+3-0/+2-0) ni el máximo de un atributo empalmado. El comparador no expone bono Progenitor, mods forzados, Auto arcanos ni Exilus, igual que la web.
- **Objetivo único**: «Fastest kill» (menor tiempo de muerte contando todos los estados); no hay objetivos separados de crítico o estado.
- **Datos**: las tablas de armas (`primary`, `secondary`, `melee` y `robotic`) se actualizan desde la wiki con `scripts/update_weapons.py` (CSV de `Module:Weapons/csv` vía Action API; `_csvGunComparisonTable('Robotic')` lee la partición `companion`; normaliza `ForcedProcsPlainText` → `ForcedProcs` y deriva `Wiki`); el resto de datos es un snapshot del 21-dic-2026 copiado de la webapp verificada.

## 5. Motor antiguo

`crates/core/src/{build,analytic,combat,optimize,catalog,enemy,beam,riven}.rs` forman el motor nativo aproximado de las primeras versiones (`0.1.0`). Se conserva para compatibilidad y para las pruebas y el benchmark históricos (`examples/bench.rs`, `tests/engine.rs`); la UI de Build, Comparador de Rivens y Armas usa `web_engine`. No se debe usar el motor antiguo para resultados nuevos.
