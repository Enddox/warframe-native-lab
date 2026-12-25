# Warframe Native Lab

Aplicación de escritorio **100% Rust** para consultar armas de Warframe, optimizar builds con un motor de daño local y comparar Rivens. Es un proyecto independiente del repositorio web `warframe-autobuild`: no comparte código, build ni despliegue con la webapp.

> Interfaz nativa con **egui/eframe 0.36**; motor, datos, optimizador y simulación en Rust puro. Sin navegador, sin WebView y sin JavaScript.

![Catálogo de armas](docs/screenshots/weapons.png)

## Qué incluye

- **Inicio**: landing con estadísticas del dataset y accesos rápidos a las herramientas.
- **Catálogo completo**: 623 armas (202 primarias, 157 secundarias, 264 melee), búsqueda, filtros por slot, tabla de estadísticas, modos de ataque, enlaces a wiki y lanzamiento directo a Build o Comparador de Rivens.
- **Build optimizer**:
  - Selector de arma, slot y modo de ataque.
  - Objetivo configurable: facción, salud, escudo, armadura, tope de armadura, nivel base, nivel, Eximus, Steel Path, weak point hits, mods condicionales y shield gate enemigo.
  - Arcano modelado por arma, bono Progenitor (armas Kuva/Tenet/Coda) e Incarnon Genesis EVO2–EVO4 para Strun, Mk1-Strun, Strun Wraith y Strun Prime.
  - Hasta 8 mods forzados y Riven personalizado opcional.
  - Optimización por haz analítico + pulido por intercambios + cribado determinista de eventos + carrera Monte Carlo adaptativa con hilos nativos (`rayon`).
  - Búsqueda exhaustiva opcional con presupuesto de evaluaciones.
  - Resultados: DPS analítico/directo/DoT, TTK determinista y Monte Carlo, 8 mods elegidos, estadísticas de build, reparto de daño y tabla de la carrera Monte Carlo.
- **Comparador de Rivens**: dos Rivens completos, objetivo y condiciones propias; cada Riven se optimiza con sus mejores 7 mods y ambos resultados se comparan con el mismo motor y objetivo.
- **Biblioteca**: todos los mods (409) y arcanos (51) con b?squeda, filtros, estado de modelado, resumen y enlace a la wiki.
- **Cambios**: historial de versiones y estado del camino a 1.0.
- **Info / Modelo**: explicación del motor, límites y datos integrados.
- **Persistencia**: selección de arma, objetivo, Riven, mods forzados y página se guardan con el almacenamiento de eframe.
- **Interfaz**: tema oscuro inspirado en Warframe, widgets etiquetados y navegación por teclado estándar de egui. El cálculo pesado corre en hilos con canal de resultados y `ctx.request_repaint()`, nunca en el hilo de UI.

![Build optimizer](docs/screenshots/build-result.png)
![Comparador de Rivens](docs/screenshots/riven-compare.png)

## Ejecutar

Requisitos: Rust estable **1.95 o superior** (egui 0.36; probado con Rust 1.100) y toolchain del sistema para compilar `eframe`/`wgpu`.

```bash
# App de escritorio en release
cargo run --release -p warframe-native

# Tests del motor
cargo test --workspace

# Benchmark/CLI del motor
cargo run --release -p warframe-core --example bench

# Typecheck y linter
cargo check --workspace
cargo clippy --workspace --all-targets

# Binario release
cargo build --release -p warframe-native
# Windows: target/release/warframe-native.exe
```

En el benchmark incluido (Strun Wraith contra Lancer nivel 30, 8 slots, carrera Monte Carlo), el optimizador tarda **~0,25–0,38 s** en release en el equipo de desarrollo, frente a los segundos que tarda la versión web en el navegador.

## Arquitectura

```text
warframe-autobuild-rs/
├── assets/data/                 # JSON verificado copiado de la webapp (21-dic-2026)
├── crates/
│   ├── core/                    # warframe-core: sin dependencias de UI
│   │   ├── src/types.rs         # datos, tipos de daño, estados, tablas wiki
│   │   ├── src/data.rs          # carga embebida con include_str! + serde_json
│   │   ├── src/catalog.rs       # cálculo de estadísticas de ataque y búsqueda
│   │   ├── src/enemy.rs         # escalado de enemigos y facciones
│   │   ├── src/beam.rs          # perfiles de armas continuas
│   │   ├── src/build.rs         # mods, elementos, arcanos, Incarnon, Riven
│   │   ├── src/analytic.rs      # DPS analítico esperado
│   │   ├── src/combat.rs        # simulación de eventos determinista y estocástica
│   │   ├── src/optimize.rs      # haz + pulido + cribado + carrera Monte Carlo + exhaustiva
│   │   ├── src/riven.rs         # RivenStats -> Mod
│   │   └── examples/bench.rs    # benchmark/CLI
│   └── app/                     # warframe-native: frontend egui/eframe
│       ├── src/main.rs          # NativeOptions + run_native
│       ├── src/app.rs           # estado, hilos, persistencia, navegación
│       ├── src/theme.rs         # tema oscuro
│       ├── src/widgets.rs       # tarjetas, barras, combo, formulario Riven
│       └── src/pages/           # weapons, build, riven, library, info
├── docs/screenshots/            # capturas reales de la app
└── Cargo.toml                   # workspace
```

### Motor de daño

- **Modelo analítico** (`analytic.rs`): calcula DPS directo y DoT con pilas esperadas de Puncture/Viral/Corrosive/Cold, armadura escalada, resistencia de facción, Heat como reducción binaria de armadura mientras está activo, y DoTs de Slash/Heat/Toxin/Electricity/Gas/Blast. Integra 24 pasos en 60 s y calcula el estado estacionario para el reparto por tipo.
- **Motor de eventos** (`combat.rs`): disparos y recargas reales, cargador, procs por disparo/perdigón, láser de un solo crítico por tick, ticks de DoT, capas Overguard/Shield/Health, armadura y strip por Corrosive/Heat, pilas Viral/Puncture/Cold/Corrosive, muerte y reaparición inmediata. Todos los stacks del jugador son estáticos por build (los arcanos de stacks se aproximan en la configuración).
  - **Determinista**: daño directo esperado y procs esperados por tipo, con Slash forzado ponderado por `M_cond = 1 + (critE − 1)/pCrit`.
  - **Estocástico**: tiradas reales de tier crítico, pellets de multishot, estado, conversión y HM; deduplicación de HM + conversión por tipo y golpe/tick.
  - `fightSim` es el árbitro final mediante la carrera Monte Carlo (`optimize.rs`) con semillas comunes entre candidatas.
- **Optimizador** (`optimize.rs`): haz sobre el modelo analítico (20 candidatas por paso, 28 finalistas finas), pulido de las 5 mejores con intercambios de un mod, cribado determinista de las finalistas, carrera Monte Carlo adaptativa (24 runs iniciales + tandas de 24 hasta 96, `z = 2.5` SE combinados) y búsqueda exhaustiva opcional con presupuesto.
- **Hunter Munitions**: el Slash forzado usa el multiplicador crítico condicional en los motores de expectativas y el tier real en el estocástico. HM + Internal Bleeding/Hemorrhage se combinan como `a + b − a·b` (54,5% con 35%, 79% con 70% a cadencia baja) en lugar de sumarse. Tests específicos en `crates/core/tests/engine.rs`.

## Límites y aproximaciones (intencionados y documentados)

Esta app es una **reimplementación nativa completa a nivel de producto**, pero el motor no es bit-a-bit idéntico al de la webapp. Las diferencias conocidas:

- **Arcanos con stacks/temporizadores**: Merciless, Deadhead, Flare, Frostbite/Blight, Crux, Chipflip, Enervate y Plated Round se aproximan en `build.rs` con su valor medio/máximo (uptime o pilas esperadas). El simulador de eventos usa esa misma aproximación estática; no lleva temporizadores por arcano. Arcanos de utilidad sin daño a un objetivo único no alteran el resultado.
- **Enervate**: el multiplicador crítico se aproxima con una probabilidad crítica media; no se simula el reinicio tras 6 críticos grandes.
- **Mods condicionales**: con «Mods condicionales» activo se cuentan activos o a pilas completas; no se simulan sus disparadores temporales. Las pilas de Galvanized se incorporan con el valor del mod al máximo definido en los datos.
- **Enemigos**: no se modela la regeneración de escudo enemiga; el shield gate es una aproximación simple (0,1 s / 5% de fuga para daño directo, DoTs lo ignoran). La reducción de armadura por Heat se aproxima como 50% mientras hay un proc activo. No se modelan habilidades enemigas, daño de área, encadenamiento de haces, punch-through ni munición recogida.
- **DoTs**: Gas se aproxima con instancias independientes en el motor de eventos (el analítico usa el tope de 10); Blast se aproxima como una detonación tras la mecha, sin acumulación de 10 cargas ni daño en área.
- **Optimizador**: el haz no permuta todas las ordenaciones elementales; usa el orden de la lista de mods elegida. La búsqueda exhaustiva está limitada por presupuesto y puede agotarlo antes de cubrir todas las combinaciones.
- **Comparador de Rivens**: cada Riven se optimiza por separado y el veredicto usa el TTK Monte Carlo (o determinista si falta); no muestra intervalo de confianza ni prueba de empate estadístico como la webapp.
- **Contenido**: Incarnon Genesis solo está modelado para las cuatro variantes Strun; el resto de armas usan sus formas base. No hay editor manual de los 8 slots ni selector Exilus/Auto arcanes; se usan mods forzados, Riven y el autobuild.
- **Datos**: snapshot del 21-dic-2026 copiado de la webapp verificada; no se actualiza desde red.

Los detalles completos están también en [`docs/model.md`](docs/model.md) y en la pestaña **Info / Modelo** de la app.

## Tests y verificación

- `crates/core/tests/engine.rs`: **9 tests** de datos, catálogo, analítico vs eventos, optimizador, Riven fijo, búsqueda exhaustiva con presupuesto y precisión de Hunter Munitions.
- `cargo check --workspace` y `cargo build --release -p warframe-native` correctos.
- Verificación manual de la app real en Windows: catálogo, cambio a Build, optimización completa, persistencia visual de resultados, pantalla de Rivens e Info; capturas en `docs/screenshots/`.
- No hay todavía una suite E2E automatizada de UI (egui_kittest); el motor sí está cubierto por tests.

## Créditos

Datos y fórmulas verificadas contra la [WARFRAME Wiki](https://wiki.warframe.com/). Proyecto independiente sin afiliación con Digital Extremes.
