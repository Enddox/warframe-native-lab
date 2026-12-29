# Warframe Native Lab

Aplicación de escritorio **100 % Rust** para consultar armas de Warframe, optimizar builds de mods y comparar Rivens. Es un proyecto independiente del repositorio web `warframe-autobuild`: no comparte código, build ni despliegue con la webapp, pero su motor es un port exacto de los motores TypeScript de la webapp, verificado contra los mismos fixtures.

> Interfaz nativa con **egui/eframe 0.36**; motor, datos, optimizador y simulación en Rust puro. Sin navegador, sin WebView, sin JavaScript y sin conexión.

## Descargar y usar

**[⬇ Descargar la última versión (Releases)](https://github.com/Enddox/warframe-native-lab/releases/latest)** · gratuita y de código abierto (licencia MIT).

1. Descarga `WarframeNativeLab-v1.3.4-windows-x64.zip` (o el `.exe` directo).
2. Descomprime la carpeta (o guarda el `.exe` donde quieras) y ejecuta **`warframe-native.exe`**.
3. No requiere instalación, cuenta ni conexión a internet. En Windows puede aparecer el aviso de SmartScreen por ser un ejecutable sin firma comercial: pulsa «Más información → Ejecutar de todas formas».
4. En otros sistemas (Linux/macOS) o si prefieres compilarlo tú mismo, sigue las instrucciones de [Ejecutar](#ejecutar): necesitas Rust 1.95 o superior.

![Build optimizer](docs/screenshots/build-result.png)

## Qué incluye

- **Inicio**: landing con estadísticas del dataset y accesos rápidos a las herramientas.
- **Armas**: catálogo de las 644 armas (202 primarias, 157 secundarias, 264 melee y 21 robóticas) con datos del `WebCatalog` embebido:
  - Segmentado por slot con contadores, búsqueda por nombre, filtro de clase, «Solo Incarnon» y «Estadísticas avanzadas»; el slot **Robotic** incluye las armas de centinela/compáñero de la wiki (Verglas Prime, Sweeper Prime, Cryotra, Artax, Deconstructor…), que usan la familia de mods de su clase y cargador de batería (sin reserva de munición).
  - Tabla con todas las columnas de la web (nombre, clase, trigger, daño, crítico, mult. crítico, estado, cadencia, recarga, maestría y 11 métricas avanzadas) ordenable pulsando cualquier cabecera.
  - Detalle por arma: selector de modo de ataque, daño y crítico, desglose de tipos de daño con barras, disparo y munición o melee, rendimiento con ranking frente al resto del slot, información general, enlaces a la wiki y acciones directas a Build y Comparador de Rivens.
- **Build optimizer** (motor exacto, en hilos nativos):
  - Selector de arma, modo de ataque, enemigo completo (facción, salud, escudo, armadura, tope de armadura, nivel base, nivel, Eximus, Steel Path, weak point hits, shield gate/recarga) y escenario (duración 30 s/1/2/5 min, tiempo de recarga, mods condicionales, puntos débiles 0/25/50/100 %).
  - Ranura de Exilus (con descripción) y ranura de arcano con selector, controles condicionales completos (sobreescudos, buff de rodadura, deslizamiento, sobre-guardia, combo, buffs de Warframe, armadura, energía, distancia de kill, lanzamiento de habilidad, acumulaciones, escudos/sobreescudos), descripción exacta, enlace wiki y **Auto arcanos**.
  - Bono **Progenitor** para armas Kuva/Coda/Tenet con opción **Auto Progenitor**; **Incarnon Genesis** EVO2–EVO4 para Strun, Mk1-Strun, Strun Wraith y Strun Prime.
  - Hasta 8 mods forzados, **Riven personalizado completo** (las 36 estadísticas admitidas: 32 normales y las empalmadas/spliced, con elemento y facción incluidos) y lista de mods no poseídos («No lo tengo» / «Lo tengo»).
  - Formulario de Riven con **rangos mínimos/máximos por clase de arma** (Rifle, Shotgun, Pistola, Archgun, Melee; todos los Rivens normalizados a 1.20× según la wiki del 19-dic-2026), pistas de rango por campo y **aviso no bloqueante** si un valor queda fuera de los rangos de la wiki (se marca en ámbar y se aplica tal cual al motor). Solo se bloquea el cálculo si falta el selector de elemento/facción o la stat no existe para esa clase; los campos en gris se validan y guardan pero el motor de daño de un objetivo no los aplica al DPS.
  - **Objetivo del optimizador** (selector en la tarjeta «Objetivo del optimizador»): **Fastest kill (TTK)** (maximiza muertes/s = 1/TTK, comportamiento clásico), **Fastest kill · solo directo (sin DoT)** (mismo TTK pero contando solo el daño directo de los impactos; los DoTs de Slash/Heat/Toxin/Electricity/Gas/Blast no cuentan para matar), **Daño por disparo · stacks completos** (daño directo efectivo de un disparo con mods condicionales, estados del objetivo y stacks de arcanos al máximo), **Primer disparo en frío** (el primer disparo desde cero), **Daño por perdigón · stacks completos** (daño directo efectivo de un solo perdigón/proyectil con stacks completos; ignora el número de perdigones y el multishot, tanto en el daño como en la tasa de procs del objetivo) y **Daño por perdigón en frío** (el primer perdigón desde cero, también sin multishot). Los objetivos de disparo/perdigón ignoran DoTs, cadencia, recarga y munición; el optimizador usa su puntuación exacta (sin carrera Monte Carlo) y el resultado muestra los daños por disparo, por perdigón y en frío además del DPS/TTK de referencia.
  - Búsqueda normal (haz analítico + cribado determinista + carrera Monte Carlo adaptativa) o **búsqueda exhaustiva** con presupuesto Fast/Deep/Maximum/Complete, progreso y cancelación. La exhaustiva evalúa lotes de combinaciones en paralelo con Rayon en todos los hilos lógicos, enumera por índices sin clonar mods y usa `mimalloc`; el haz, el pulido, el cribado discreto y `fightSim` también van en paralelo (en un Ryzen 5 8600G de 12 hilos, la pasada Fast baja de 16,7 s a ~0,4 s y el flujo exhaustivo completo de ~20 s a ~0,7 s).
  - **Vista en vivo** en Build (Optimizar y Exhaustiva), Auto arcanes, Auto Progenitor, Ranking Riven y Comparador de Rivens: mientras el trabajador calcula se muestra la mejor build/candidato encontrado hasta el momento con su métrica principal (TTK y tasa, o daño por disparo/perdigón), mods, fase, candidato actual y progreso/tiempo, con un máximo de ~5 actualizaciones/s. En exhaustivo el líder es provisional (scoring coarse; el resultado final sigue siendo el re-puntuado fino); en Ranking se muestra la build base y un Top 5 provisional con % vs base (mods del líder) y luego el mejor negativo; en Comparador, tarjetas A y B independientes sin veredicto hasta el final; en Auto, el mejor candidato externo y el que se está probando. Al cancelar o fallar se conserva el último snapshot como «parcial» (sin veredicto final) y se limpia al lanzar una nueva ejecución.
  - Resultados: DPS analítico/directo/DoT, TTK determinista y Monte Carlo, 8 mods elegidos con **marginal `% DPS ± IC 95 %` por slot** (estudio emparejado con `fightSim` y semillas comunes), ranuras Exilus/Arcano, orden de elementos y elementos resultantes, sets activos, «Stock vs. construida», estados y procs con efecto dinámico, y **Simulación de pelea** con muertes y rango P10–P90, TTK simulado, primera muerte, daño efectivo, crítico, recargas, stacks dinámicos observados, reparto de daño, gráfica DPS/s y botón «Ejecutar de nuevo».
- **Comparador de Rivens**: dos Rivens completos con el mismo formulario de 36 estadísticas y validación por clase, objetivo y condiciones propios, arma/ataque, Incarnon EVO2–EVO4 y ranura de arcano con sus controles condicionales. Cada Riven se optimiza con sus mejores 7 mods y ambos se comparan con estudios emparejados de semillas comunes; la UI muestra veredicto con IC 95 % (gana A, gana B o empate), ventaja `% DPS ± pp`, DPS efectivo simulado, TTK, kills/min, marginal propio de cada Riven, mods elegidos, elementos y nota metodológica.
- **Ranking de stats Riven (por arma)**: elige arma, modo de ataque, enemigo (preset o **Personalizado** con facción, salud, escudo, armadura, tope de armadura y nivel base, igual que en Build), escenario, **modo de ranking** y **objetivo** (los mismos cuatro: TTK, daño por disparo con stacks completos, primer disparo en frío o daño por perdigón con stacks completos):
  - **Con build optimizada**: optimiza una build base de 8 mods sin Riven; cada candidato ocupa 1 slot y el optimizador exacto elige los otros 7 mods.
  - **Solo Riven (sin otros mods)**: el Riven candidato es el único mod equipado; la base es el arma sin mods (cálculo casi instantáneo).

  En ambos modos puntúa:
  - **todas las stats positivas modeladas** (genéricas, físicas elegibles, elementos y facción del objetivo), cada una por separado con su valor máximo de `+2 -1`,
  - **todas las combinaciones legales** `+2 -1` / `+3 -1` del pool de mejores stats (3 genéricas + 2 elementos + facción en modo con build; 5 + 3 + facción en solo Riven), sin repetir elemento/facción y con máximo un atributo empalmado,
  - los **negativos modelados** ordenados por menor pérdida en la métrica del objetivo frente a la mejor combinación positiva, evaluando la mejor y la peor tirada (en modo con build se re-optimizan los otros 7 mods en ambas; las notas explican cuándo la stat no entra en la métrica —cadencia/recarga/cargador/estado con objetivos de disparo—, cuándo un mod bloquea la stat, p. ej. Semi-Shotgun Cannonade con la cadencia en TTK, o cuándo la facción no afecta al objetivo), y
  - un **Riven recomendado** (mejor combinación + mejor negativo). Los negativos no modelados se listan aparte con impacto 0. El cálculo corre en un hilo con progreso y cancelación; los objetivos de disparo son mucho más rápidos que TTK en modo con build.
- **Biblioteca**: 409 mods y 51 arcanos con búsqueda, filtros, estado de modelado y enlace wiki.
- **Info / Modelo** y **Cambios**: explicación del motor, límites reales y historial.
- **Persistencia**: formularios de Build, Rivens y Ranking Riven, página y filtros del catálogo se guardan con el almacenamiento de eframe.
- **Interfaz**: tema oscuro inspirado en Warframe; todos los cálculos pesados (optimización, exhaustiva, análisis, `fightSim`, marginales y comparaciones) corren en hilos con canal de resultados y `ctx.request_repaint()`, nunca en el hilo de UI. Los desplegables largos (armas en Build/Comparar/Ranking, enemigos predefinidos, mods forzados…) incluyen un campo **«Escribe para buscar…»** que filtra al escribir (sin distinguir mayúsculas ni tildes); Intro elige la primera coincidencia.

![Catálogo de armas](docs/screenshots/weapons.png)
![Comparador de Rivens](docs/screenshots/riven-compare.png)

## Ejecutar

Requisitos: Rust estable **1.95 o superior** (egui 0.36) y toolchain del sistema para compilar `eframe`/`wgpu`.

```bash
# App de escritorio en release
cargo run --release -p warframe-native

# Tests del workspace (motor + UI)
cargo test --workspace

# Auditoría de paridad del motor analítico (5 casos, 40 comprobaciones)
cargo run --release -p warframe-core --example web_engine_audit

# Benchmark histórico del motor antiguo
cargo run --release -p warframe-core --example bench

# Typecheck y linter
cargo check --workspace
cargo clippy --workspace --all-targets

# Binario release
cargo build --release -p warframe-native
# Windows: target/release/warframe-native.exe

# Actualizar las tablas de armas desde la WARFRAME Wiki (requiere: pip install requests)
python scripts/update_weapons.py
python scripts/update_weapons.py --slot Primary --dry-run
python scripts/update_weapons.py --slot Robotic --dry-run
```

## Arquitectura

```text
warframe-autobuild-rs/
├── assets/
│   ├── data/                  # JSON embebido (armas actualizadas desde la wiki; resto snapshot webapp 21-dic-2026)
│   └── fixtures/              # engine-parity.json de la webapp
├── scripts/
│   └── update_weapons.py      # descarga Primary/Secondary/Melee/Robotic de la wiki y actualiza assets/data/*_weapons.json
├── crates/
│   ├── core/                  # warframe-core: sin dependencias de UI
│   │   ├── src/web_engine/    # PORT EXACTO de los motores web
│   │   │   ├── sim.rs         # modelo analítico (sim.ts)
│   │   │   ├── fight.rs       # engage analítico y determinista (fight.ts)
│   │   │   ├── combat.rs      # motor de eventos y fightSim (combat.ts)
│   │   │   ├── precision.rs   # carrera Monte Carlo adaptativa (precision.ts)
│   │   │   ├── marginal.rs    # estudios emparejados e IC (marginal.ts)
│   │   │   ├── model.rs       # contexto, optimizador, exhaustiva, Riven, arcanos
│   │   │   ├── compare.rs     # comparador de Rivens y veredicto
│   │   │   ├── buff_report.rs # stacks dinámicos observados
│   │   │   ├── enemy.rs       # escalado de enemigos y facciones
│   │   │   └── mod.rs         # WebCatalog, calc_entry, evaluate_build
│   │   ├── src/{build,analytic,combat,optimize,catalog,enemy,beam,riven}.rs
│   │   │                      # motor antiguo 0.1.0: solo compatibilidad, tests y benchmark
│   │   ├── src/riven_stats.rs # 36 stats de Riven: metadatos, rangos por clase y validación
│   │   ├── src/riven_shapes.rs # rangos exactos por forma de tirada (+3-1/+2-1/+3-0/+2-0)
│   │   ├── src/riven_ranking.rs # ranking de stats Riven por arma (positivas, combos, negativas)
│   │   ├── tests/             # paridad analítica, snapshot fightSim, optimizador/marginales, arcanos, rivens, ranking
│   │   └── examples/          # web_engine_audit, bench
│   └── app/                   # warframe-native: frontend egui/eframe
│       ├── src/main.rs
│       ├── src/app.rs         # estado, workers, persistencia, navegación
│       ├── src/state.rs       # formularios, mapeo al BuildState exacto, helpers de workers
│       ├── src/theme.rs
│       ├── src/widgets.rs     # tarjetas, combo, riven_form, ranura de arcano…
│       ├── src/pages/         # home, weapons, build, riven, riven_ranking, library, info, changelog
│       └── tests/             # pruebas de UI con egui_kittest
├── docs/
│   ├── PARITY.md              # checklist y estado del camino a 1.0
│   ├── model.md               # descripción del motor y límites
│   └── screenshots/           # capturas reales de la app
└── Cargo.toml
```

### Motor de daño

El detalle completo está en [`docs/model.md`](docs/model.md). En resumen:

- **`web_engine`** es un port directo de `sim.ts`, `fight.ts`, `combat.ts`, `precision.ts`, `marginal.ts`, `model.ts`, `compare.ts`, `buffReport.ts` y del escalado de enemigos de la webapp. No es una reimplementación aproximada: usa las mismas fórmulas, el mismo orden de operaciones, las mismas hojas de datos y los mismos fixtures.
- **Optimizador**: haz analítico global con pulido por intercambios → cribado determinista con el motor de eventos → carrera Monte Carlo adaptativa con `fightSim` real (semillas comunes, lotes de 24 runs, hasta 192) que decide la build final. Todas las fases pesadas van en paralelo con Rayon (haz, pulido por finalista, cribado discreto, carrera Monte Carlo y cada `fightSim` por runs) y el binario usa `mimalloc`. La búsqueda exhaustiva opcional con presupuesto, progreso y cancelación enumera combinaciones por índices (sin clonar JSON en el hilo principal), evalúa lotes en paralelo y usa `score_for_goal` sin construir el `Config`/`engage` final innecesario; el resultado es idéntico al escaneo secuencial (mismo orden de enumeración, desempates y `top 80`).
- **Simulación**: `fightSim` ejecuta disparos, recargas, multishot, críticos, procs, estados con pilas y temporizadores reales, DoTs, Blast, escudos/sobre-guardia/salud, muerte y reaparición con stacks del jugador persistentes.
- **Marginales `% DPS`**: estudio emparejado con `fightSim` (misma semilla para la build completa y la variante sin el slot), IC 95 % y tolerancia `max(0,5 pp, 2 % |gain|)`.
- **Comparador de Rivens**: dos optimizaciones independientes + dos estudios emparejados con horizonte común; el veredicto solo declara ganador si el IC 95 % de la diferencia excluye 0.

### Verificación

- `crates/core/tests/web_engine_parity.rs`: 5 casos del fixture `engineCases`, 40 comprobaciones con tolerancia de 12/9 dígitos.
- `crates/core/tests/web_engine_combat_parity.rs`: snapshot de `fightSim` con semilla fija (Strun Wraith, semilla 12345, T = 12, 4 runs): `mean`, `kills` y `procs` con tolerancia de 12 dígitos.
- `crates/core/tests/web_engine_optimizer_parity.rs`: 25 pruebas de optimizador, `finish`, contribuciones, exhaustiva, marginales, precisión, comparador de Rivens y buff report; incluye un snapshot estricto de Skana + Pressure Point forzado contra la web.
- `crates/core/tests/web_engine_arcane_info.rs`: 6 pruebas que comparan los textos de arcanos con la lógica de la webapp.
- `crates/core/tests/riven_stats.rs`: 8 pruebas de las 36 estadísticas de Riven, límites por clase, conversión de Facción ×1.36–1.74 → +36–74 %, signo de Retroceso, selectores de elemento/facción, mapeo `status_damage`/`weak_point_*` al motor y efecto en DPS, y valores fuera de rango como avisos no bloqueantes (mensaje con signo correcto); más 2 tests unitarios en `riven_stats.rs`.
- `crates/core/tests/riven_ranking.rs`: pruebas de los rangos exactos por forma de tirada, cancelación, ranking en modo **Solo Riven** (rápido, se ejecuta siempre) y una prueba completa del modo **Con build** (ignorada por lenta; se ejecuta en release con `--ignored`, ~20 s) del ranking de Strun Wraith contra Lancer: orden de positivas, legalidad de combinaciones, orden de negativas y Riven recomendado.
- `crates/core/tests/shot_goals.rs`: 5 pruebas de los objetivos de disparo, perdigón y TTK directo: lista de objetivos y mapeo de claves; daño de un disparo con stacks completos frente a primer disparo en frío (Argon Scope ignorado en frío, Galvanized Chamber al +80 % estático en frío y +230 % con stacks, Critical Delay mejora el disparo pese a su −20 % cadencia); daño por perdigón (con y sin frío) independiente del multishot (Galvanized Hell no altera el perdigón pero sí el disparo); TTK solo directo frente a TTK con DoTs (Hunter Munitions en Soma Prime); optimizador con biblioteca reducida comprobando que cada uno de los seis objetivos elige una build al menos tan buena como las de los otros bajo su propia métrica, y equivalencia `score_for_goal` / `evaluate_build` / `evaluate_shot`.
- `crates/core/tests/incarnon_galvanic.rs`: prueba de Galvanic Reload (EVO3): con Electricity sube la tasa sostenida y activa `cfg.galvanic_reload = 0.4`, sin Electricity no cambia nada, en Incarnon Form no se aplica y `apply_incarnon` solo marca la entrada normal.
- `crates/core/tests/robotic_weapons.rs`: 4 pruebas de las armas Robotic (catálogo web y legado con 21 armas, familia de mods y clase de Riven por clase de arma, Verglas Prime como Rifle de batería con optimización real usando Serration, y evaluación sin pánico de las 21 armas y todos sus modos de ataque).
- `crates/core/tests/exhaustive_parallel.rs`: la exhaustiva paralela por lotes coincide con una fuerza bruta secuencial con `score_for_goal` (TTK y daño por disparo), visita cada combinación válida una vez y es determinista.
- `crates/core/tests/live_updates.rs`: 5 pruebas de la vista en vivo: `optimize_with_live` emite fases y el snapshot final coincide con `optimize` (TTK y disparo); la exhaustiva emite líderes provisionales monótonos sin cambiar el resultado; el ranking emite Top 5 ordenado y fase de negativos; el comparador emite ambas tarjetas y la fase de comparación sin veredicto prematuro; regresión de ordenación con casi empates (Daño por disparo + Primary Crux + Riven en Strun Wraith contra Neutralyst) sin panic.
- `crates/core/tests/engine.rs`: 9 pruebas históricas del motor antiguo (datos, catálogo, analítico, optimizador, Riven, exhaustiva).
- `crates/app`: 17 pruebas unitarias (mapeo de formularios incluido el objetivo, helpers de Auto arcanos/progenitor y marginales, catálogo de armas, estadísticas y validación de Rivens, formulario de ranking con enemigo personalizado, métrica en vivo y snapshots en vivo del Build) y 13 pruebas de UI con `egui_kittest` (navegación, Armas, Robotic/Verglas Prime, Build con selector de objetivo, Rivens, Ranking Riven con tablas de ejemplo y vista en vivo, objetivo de disparo y ejecución real en Solo Riven frío, buscador del desplegable de armas escribiendo y con Intro, Biblioteca, Info/Cambios y layout en 980×640, 1320×860 y zoom 150 %).
- Verificación real de los flujos Auto en release: Skana + Auto arcanos elige `Melee Retaliation`; Kuva Nukor + Auto Progenitor elige `Cold`.
- Rendimiento (release, Ryzen 5 8600G, 6 núcleos / 12 hilos, Strun Wraith vs Lancer 60, presupuesto Fast, 168.322 combinaciones): escaneo exhaustivo 16,72 s en serie → **~0,4 s** (~40×; ~400.000 combinaciones/s); haz heurístico previo 3,44 s → **~0,3 s**; flujo exhaustivo completo ~20,2 s → **~0,7 s**. Resultado idéntico (mismos mods, `gain` 6,668 %). Además `analyze` (120 runs de `fightSim` en paralelo) tarda ~0,14 s. El smoke completo de Ranking Riven en release baja a ~20 s.
- Auditoría real de la app en Windows (1320×860, 980×640 y zoom 150 %): catálogo, Build completa con marginales y simulación, Comparador de Rivens e Info.

## Límites reales

Son los mismos que los de la webapp (ver [`docs/model.md`](docs/model.md) para el detalle):

- Un solo objetivo: no se modela daño en área a otros enemigos, encadenamiento de haces, habilidades enemigas, punch-through ni recogida de munición.
- Incarnon Genesis EVO2–EVO4 solo para Strun, Mk1-Strun, Strun Wraith y Strun Prime; el resto de armas no tiene evoluciones modeladas. **Galvanic Reload (EVO3)** sí está modelada en la forma normal: 40 % de probabilidad por disparo de restaurar 1 bala en el cargador si el objetivo ya tiene Electricity (una vez por disparo, sin importar perdigones; analítico con punto fijo e implementado también en `fightSim`); no afecta a la forma Incarnon. Swift Deliverance y el +4 de punch through de Tenno Targeting siguen sin modelarse.
- Mods y arcanos `modeled:false` (utilidad/Exilus y cinco arcanos) se listan con su motivo pero no puntúan.
- Escudo enemigo opcional (shield gate + regeneración) con constantes aproximadas documentadas; tope de armadura global 2700 más tope opcional por unidad.
- **Objetivos** (`GOAL_DPS`, `GOAL_TTK_DIRECT`, `GOAL_SHOT`, `GOAL_SHOT_COLD`, `GOAL_PELLET`, `GOAL_PELLET_COLD`): TTK maximiza `1/TTK` del modelo analítico; **Fastest kill · solo directo (sin DoT)** hace lo mismo con `engage_direct`, que suma solo las capas directas de `layer_rate_parts` (sin ticks de Slash/Heat/Toxin/Electricity/Gas/Blast) y omite la carrera Monte Carlo (que mide TTK con DoTs). **Daño por disparo · stacks completos** maximiza el daño directo efectivo de un disparo con todos los stacks al máximo (valores de mods Galvanized a pilas completas, arcanos de stacks a máximo, y estado estacionario del objetivo: Viral 10, Corrosivo 10 + Calor, Frío 10, Punción máxima y tipos únicos para Galvanized Shot/Aptitude); **Primer disparo en frío** maximiza el del primer disparo desde cero (se quitan las partes condicionales de los mods —Galvanized conserva solo su bono estático, Argon Scope/Blood Rush/Condition Overload/etc. a 0—, sin Gladiator, sin arcanos de stacks y con el objetivo sin estados ni armadura reducida); **Daño por perdigón · stacks completos** mide un solo perdigón/proyectil con el perfil de stacks completos, sin multiplicar por perdigones base ni multishot y calculando la tasa de procs del objetivo por perdigón (el multishot no cambia la puntuación). Los objetivos de disparo/perdigón ignoran DoTs, cadencia, recarga y munición. El daño efectivo de un disparo se mide contra la capa actual del objetivo: sobre-guardia si existe; si no, escudo (+ Toxina que lo salta hacia salud); si no, salud tras armadura y modificadores de tipo. El optimizador usa beam search con más anchura y sin carrera Monte Carlo para estos objetivos; los porcentajes de ranking comparan contra la base sin Riven en la misma métrica.
- **Rivens**: los valores fuera de los rangos de la wiki se muestran como **aviso** (no bloquean Build ni Comparador; el valor se aplica tal cual, porque los rangos publicados pueden no cubrir todos los rolls reales). Solo bloquean la falta de selector de elemento/facción o una stat inexistente para la clase. Los atributos no modelados (utilidad, combo/Heavy Attack/Slam, etc.) se guardan y validan, pero no afectan al DPS; `status_damage`, `weak_point_damage` y `weak_point_crit` sí están conectados al motor exacto.
- **Ranking Riven**: con TTK puntúa con la tasa/TTK analítica del optimizador exacto (el propio optimizador elige los 8 mods con su cribado y carrera Monte Carlo interna), sin `fightSim`/IC extra por candidato; con objetivos de disparo puntúa con el daño directo efectivo del disparo (son casi instantáneos en Solo Riven y mucho más rápidos en con build). Evalúa por separado todas las stats positivas modeladas y las combinaciones legales de 2 y 3 positivos del pool de mejores stats (no todas las combinaciones de todas las stats); los negativos modelados se calculan con la mejor tirada y el peor roll (en modo con build se re-optimizan los otros 7 mods en ambas; en modo Solo Riven el Riven es el único mod); los no modelados se listan aparte con impacto 0. Un negativo con 0 % de pérdida puede deberse a que la stat no entre en la métrica (cadencia/recarga/cargador/estado con objetivos de disparo), a que la build óptima use un mod que bloquea esa stat (p. ej. Semi-Shotgun Cannonade bloquea cadencia en TTK), a que la stat no intervenga o a que no afecte al objetivo; las notas lo indican. Depende del arma, ataque, enemigo, escenario y objetivo elegidos y no es una tasación de mercado.
- **Objetivos de disparo**: miden daño directo de un disparo (sin DoT ni ticks de Blast, sin cadencia/recarga/munición). «Stacks completos» asume el estado estacionario del modelo analítico (todos los estados del objetivo y bonos condicionales al máximo, incluidos stacks máximos de arcanos de kills); «Primer disparo en frío» quita los bonos condicionales de mods y arcanos por stacks y asume objetivo sin estados. El DPS/TTK, la simulación de pelea y los marginales `% DPS` de la página Build siguen midiendo TTK aunque el objetivo del optimizador sea de disparo (se indican como referencia). El comparador de Rivens usa TTK.
- **Armas robóticas**: se incluyen las 21 armas con slot `Robotic` de la wiki (centinela/compáñero). No se incluyen las melee de Hound (Akaten, Batoten, Lacerten), Arch-Gun/Archmelee, Amps ni Railjack porque la app no tiene sus familias de mods. Usan la familia de su clase (Rifle, Shotgun, Pistola o melee para Deconstructor), cargador de batería (`AmmoType None`) y no reciben arcanos de arma.
- Las tablas de **armas** (`primary_weapons.json`, `secondary_weapons.json`, `melee_weapons.json`, `robotic_weapons.json`) se actualizan con `python scripts/update_weapons.py` (descarga el CSV de la wiki con `_csvGunComparisonTable` / `_csvMeleeComparisonTable`, normaliza el esquema y muestra el diff; `--dry-run` / `--check` disponibles). El resto de datos (mods, arcanos, enemigos, Incarnon, Rivens) es un snapshot del 21-dic-2026 copiado de la webapp verificada. Tras actualizar, recompila: los JSON van embebidos con `include_str!`.

La app es una herramienta de estimación basada en la wiki, no un simulador frame-perfect del juego.

## Créditos

Datos y fórmulas verificadas contra la [WARFRAME Wiki](https://wiki.warframe.com/). Proyecto independiente sin afiliación con Digital Extremes.

## Licencia

Publicado bajo licencia [MIT](LICENSE): puedes descargarlo, usarlo, modificarlo y compartirlo libremente, también comercialmente, conservando el aviso de copyright. El software se ofrece «tal cual», sin garantías.

Repositorio: [Enddox/warframe-native-lab](https://github.com/Enddox/warframe-native-lab) · App web original: [Enddox/warframe-autobuild](https://github.com/Enddox/warframe-autobuild) · Demo: [enddox.github.io](https://enddox.github.io/)
