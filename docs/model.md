# Modelo de daño y límites — Warframe Native Lab

Este documento describe el motor Rust nativo. La app web `warframe-autobuild` es la referencia funcional, pero este proyecto vive en un repositorio aparte y tiene su propia implementación.

## 1. Datos y catálogo

Los JSON de `assets/data/` son el snapshot verificado del 21-dic-2026:

- 623 armas: 202 primarias, 157 secundarias y 264 melee.
- 409 mods: 109 rifle, 91 escopeta, 103 pistola y 106 melee.
- 51 arcanos de arma, 17 presets de enemigo y 14 facciones.
- Incarnon Genesis de Strun, Mk1-Strun, Strun Wraith y Strun Prime.

`catalog.rs` reproduce el cálculo de estadísticas del catálogo (daño, crítico esperado, estado, multishot, DPS de ráfaga/sostenido/estallido, tiempo de vida). `enemy.rs` reproduce las curvas de escalado de salud, escudo y armadura de la wiki, incluyendo Eximus, Steel Path, overguard, tope global de 2700 y tope opcional por unidad.

## 2. Configuración de build (`build.rs`)

1. Se clona el modo de ataque seleccionado.
2. Se aplica el bono Progenitor (60% del daño base) si el arma es Kuva/Tenet/Coda.
3. Se aplica Incarnon Genesis EVO2–EVO4 si el arma tiene datos: daño plano por perdigón, multishot de Blazing Barrel a 5 pilas, recarga de EVO3 en forma normal, crítico/estado base o Incarnon según la forma.
4. Se agregan los mods: daño, físicos, críticos, estado, multishot, cadencia (con `frBow` en arcos), cargador, recarga, duración, daño de estado, daño de facción, `dmgPerStatus`, `wpd`, `wpcc`, `punctureStacks`, `forceProc`, `procConvert`, exclusiones y bloqueos (`locks`).
5. Los sets Kinbound y Sacrificial escalan sus stats primarios ×1.25 con dos piezas; Vigilante aporta su probabilidad de subir un tier crítico en primarias.
6. Los mods elementales primarios se combinan por pares en orden (mods primero, luego elementos nativos ordenados Heat → Cold → Electricity → Toxin). Los elementales directos (Viral, Corrosivo, Gas, Magnético, Radiación, Blast, Void, Tau) se suman directamente. El orden es el de la lista de mods, no se exploran todas las permutaciones.
7. Se calculan multishot, cadencia, cargador redondeado, recarga, crítico, estado, multiplicador de facción, `procBonus` por tipo y perfil de arma continua (`beam.rs`).
8. Los arcanos modelados se aproximan estáticamente (ver límites).

### Arcanos implementados como aproximación estática

- `killStacks` (Merciless, Deadhead): daño aditivo con el 85% del valor máximo aproximado; recarga si aplica; Deadhead añade bonus de headshot.
- `critStacks` (Enervate): suma plana de probabilidad crítica equivalente a ~0.75 × reset de pilas por `critPerHit`.
- `flareStacks`: 70% del bonus máximo de daño.
- `conditionalCrit`, `weakCrit`, `buffCrit`: bonos aditivos de crítico según condiciones activas.
- `procStacks` (Frostbite/Blight): 50% del tope de pilas aplicado a daño crítico y multishot.
- `crux`, `platedRound`, `conjVoltage`, `shiver`, `baseDamage`, `conditionalReload`, `conditionalElement`, `conditionalMultishotEnergy`, `conditionalMultishotReload`, `nextShotWeak`, `doughty`, `duplicateCrit`, `shieldDamage`, `flatOnProc`: fórmulas simplificadas equivalentes a las de la web en el estado estacionario.
- `encumber`, `randomStatus`, `procStacks` de estados raros y utilidades: no alteran el daño directo modelado.

## 3. Modelo analítico (`analytic.rs`)

Para cada paso temporal:

- Pila esperada de Puncture → bonus de probabilidad crítica aditivo (0,05 por pila, tope `p_max`).
- Viral esperado (tope 10, 6 s) → multiplicador de daño hasta ×4.25.
- Corrosivo esperado (tope 10, 8 s) → strip de armadura; Heat activo reduce armadura a la mitad.
- Cold esperado → bonus de daño crítico.
- Armadura escalada del enemigo con `1 − 0.9·sqrt(min(armadura, 2700)/2700)`.
- Directo: `h × (ΣA + B0·gs·U) × critDirect × facción × armadura × viral × outputMult + arcFlat × tasaProcs × facción`.
- DoT por tipo: `k × modBase × (1 + procBonus) × critPonderado × facción² × armadura × viral × pilas × outputMult × (1 + sdmg)`.
- Se integran 24 pasos en 60 s para el resultado mostrado y se evalúa `t = 1e6` para el estado estacionario y el reparto por tipo.

### Hunter Munitions y procs forzados

- `pCrit` es la probabilidad de crítico del golpe (mezcla body/weak point + Puncture).
- `critE` es el multiplicador crítico esperado incondicional.
- Un Slash forzado en crítico se pondera con `M_cond = 1 + (critE − 1)/pCrit`; los procs normales y la conversión sola usan `critE`.
- HM y Internal Bleeding/Hemorrhage se combinan por tipo como `a + b − a·b`; la parte crítica es `pCrit·(h + b − h·b)` con `M_cond` y la conversión no crítica `(1 − pCrit)·b` con ×1.
- En continuas el proceso es una vez por tick fusionado.

## 4. Motor de eventos (`combat.rs`)

- Un `FightState` por run: capas Overguard/Shield/Health, pila de estados con expiración, DoTs programados, cargador/recarga, próxima cadencia, tiempo de aparición para la rampa de armas continuas.
- Disparo no continuo determinista: daño directo esperado por disparo y procs esperados por tipo (incluyendo HM/conversión ponderados).
- Disparo no continuo estocástico: pellets reales (parte entera + Bernoulli de la fracción), tier crítico real por perdigón, procs de estado reales, conversión por proc y HM una vez por tipo y golpe.
- Arma continua: un tick por `1/cadencia`; un solo crítico por tick; el multishot multiplica daño y probabilidad de estado; HM/conversión se aplican una vez por tick; los DoTs usan el daño fusionado.
- Los DoTs se programan a `t + delay + i` con `ticks = floor(6 × durMult)` (Slash/Heat/Toxin/Electricity/Gas) y Blast tras su mecha.
- Al morir un enemigo se registra el instante, se reinician estados/DoTs del objetivo y aparece otro idéntico; los stats del jugador son estáticos por build.
- El resultado por run calcula el intervalo medio entre muertes descartando las primeras 5 muertes cuando hay suficientes. La carrera Monte Carlo usa semillas comunes por índice de run entre candidatas.

## 5. Optimizador (`optimize.rs`)

1. **Haz**: todos los mods elegibles por compatibilidad; se conservan 20 estados por paso (configurable). Puntuación = `score_analytic` (media de 10 pasos en 30 s + 25% del estacionario).
2. **Pulido**: las 5 mejores pasan por intercambios de un mod (2 rondas) con el modelo analítico.
3. **Evaluación final**: 28 finalistas se evalúan con el analítico detallado; se calcula el horizonte de simulación (`60–240 s` para ~25 muertes esperadas).
4. **Cribado determinista**: cada finalista corre el motor de eventos determinista en su horizonte.
5. **Carrera Monte Carlo**: las 4 mejores pasan a runs estocásticos con semillas comunes; 24 runs iniciales, tandas de 24 para la líder y rivales dentro de `2,5 × SE combinado`, máximo 96 runs. Gana el menor TTK estable medio.
6. **Exhaustiva opcional**: enumera combinaciones compatibles con presupuesto de evaluaciones; conserva las 28 mejores analíticas y aplica el mismo cribado/carrera.

## 6. Límites conocidos

- No es una réplica bit-a-bit del motor web; los arcanos dinámicos, Enervate, Galvanized por muerte y mods condicionales usan valores medios/estáticos.
- No se modelan áreas, encadenamiento, habilidades enemigas, punch-through, munición recogida, regeneración de escudo enemiga ni el resto de Incarnon Genesis.
- El shield gate enemigo es una aproximación simple; el strip de Heat es binario.
- Gas en el motor de eventos no comparte el tope de 10 nubes del analítico; Blast no acumula 10 cargas ni hace daño de área.
- El haz no reordena elementos; la búsqueda exhaustiva puede agotar presupuesto antes de cubrir todas las combinaciones.
- El comparador de Rivens no calcula intervalo de confianza ni prueba estadística de empate.
- El catálogo y los datos no se actualizan desde red; son el snapshot verificado del 21-dic-2026.
