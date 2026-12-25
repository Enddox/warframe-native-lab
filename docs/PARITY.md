# Camino a 1.0 — paridad con la webapp

La versión `0.1.0` actual **no es 1.0**. Es una app nativa funcional, pero todavía no cumple paridad completa con `warframe-autobuild`. La versión 1.0 solo se etiquetará cuando se cumplan los criterios de aceptación de este documento.

## Criterios de aceptación para 1.0

### Motor
- [x] `engineCases` del fixture web (5 casos, 40 comprobaciones): coinciden exactamente con `web_engine` (tolerancia 12/9 d?gitos; commit `76967d1`).
- [x] `fightSim` con semilla fija: `mean`, `kills` y `procs` coinciden con el snapshot web (tolerancia 12 d?gitos; commit `fc803ab`).
- [x] `sim.ts` portado completo en `web_engine/sim.rs`: mods modelados, sets, condicionales, Tau + IPS, elementos, arcanos del fixture, `dmgPerStatus`, `punctureStacks`, `forceProc`, `procConvert`, `orderings()` y helpers.
- [x] `fight.ts` portado en `web_engine/fight.rs`: `engageOnce`, `layerRateParts`, `engageKillStacks`, `engageWeakPointKills`, shield gate anal?tico y `engage` exactos frente al fixture.
- [x] `combat.ts` portado completo en `web_engine/combat.rs`: motor de eventos, estados, DoTs, capas, timers, Galvanized, arcanos, `runFightSim`, `fightSim`, `discreteOnce`/`discreteSustained` y traza. Verificado adem?s en 24 escenarios adicionales contra el motor TS real.
- [x] `precision.ts`, `marginal.ts` y `model.ts` portados en `web_engine` (Fase 3, commit `eb38fc7`): optimizador, exhaustiva, `finish`, contribuciones, marginales emparejados, comparador de Rivens y `buffReport`; 25 tests nuevos incluidos.

### Interfaz y features
- [ ] Catálogo con todas las columnas, ordenación, rangos, filtros y detalle de arma de la web.
- [x] Biblioteca de mods y arcanos con búsqueda y enlaces wiki (faltan filtros avanzados y acciones de la web).
- [ ] Build con todos los controles de la web (la UI ya usa el motor exacto: armas/ataque, enemigo, arcanos, Exilus, Progenitor, Incarnon, forzados, Riven, exhaustiva, an?lisis, estados, contribuciones y buffs; faltan selecci?n manual de slots/Auto arcanes y controles condicionales avanzados de arcanos).
- [x] Comparador de Rivens con IC 95% pareado y veredicto de empate (flujo exacto `compare_rivens` conectado a la UI).
- [ ] Páginas equivalentes de Inicio, Armas, Detalle, Build, Riven, Info y Changelog.
- [x] Persistencia de escritorio equivalente (estado de Build/Riven/p?gina con eframe); no aplica URL web.
- [ ] Tests UI automatizados (`egui_kittest`) y revisión visual en tamaños mínimos y 150% zoom.

## Auditoría de paridad actual

`cargo run --release -p warframe-core --example parity_audit` compara el motor analítico actual contra `engineCases` (sin arcanos en los casos de auditoría; caso 2 con `evoRl`):

| Caso | Arma | DPS | Directo | DoT | Crítico | Cadencia |
|---|---|---:|---:|---:|---:|---:|
| 1 | Strun Wraith | +1,3% | +0,0% | +3,7% | 0,0% | 0,0% |
| 2 | Strun Wraith + HM | -0,1% | +0,0% | -0,1% | 0,0% | 0,0% |
| 3 | Soma Prime | +0,9% | +0,0% | +3,4% | 0,0% | 0,0% |
| 4 | Lex Prime | +0,0% | +0,1% | -0,1% | 0,0% | 0,0% |
| 5 | Skana Prime | -0,1% | +0,0% | -0,1% | 0,0% | 0,0% |

Lectura:
- Los casos simples de rifle/pistola/melee están muy cerca; el directo coincide casi exactamente.
- El DoT con Blast tiene una desviación de +3–4% (fórmula de Blast pendiente de portar exactamente).
- El caso 2 muestra `lam` menor porque la auditoría compara solo procs naturales; el DPS total coincide porque el motor ya suma HM/conversión en `proc_rate_arrays`.
- La auditoría actual no aplica el arcano Flare del caso 1; hay que incorporar la construcción de arcanos del fixture para que sea fiel.
- El motor de eventos, el optimizador y la UI todavía tienen divergencias funcionales grandes frente a la web; ver checklist.

## Fases propuestas

1. **Paridad del motor analítico**: portar `sim.ts` y `fight.ts` exactamente, ampliar `parity_audit` a los 5 casos con arcanos y dejar `engineCases` como test de regresión con tolerancia 1e-9.
2. **Paridad del motor de eventos**: portar `combat.ts` completo, incluyendo `fightSim` con semilla fija y el snapshot del fixture.
3. **Optimizador y marginales**: portar `precision.ts`, `marginal.ts`, `model.ts`, `compare.ts` y `buffReport.ts`.
4. **Paridad de UI/features**: completar biblioteca de mods, edición manual, gráfica de pelea, estados/buffs, `% DPS`, Riven compare con IC, Inicio/Detalle/Changelog.
5. **Certificación 1.0**: tests de motor + UI + E2E, revisión visual y auditoría de features; solo entonces actualizar `Cargo.toml`, `README`, changelog y etiquetar `1.0.0`.

## Estado

- **Fase 4 completada** (commit `90392ce`): Build y Comparador de Rivens de la UI ejecutan el motor exacto `web_engine`; la UI aproximada anterior ya no se usa en esas p?ginas.

- `0.1.0`: app nativa funcional; motor aproximado; UI principal (Armas, Build, Rivens, Info). **No es 1.0.**
- Rama `main`, repo local independiente; sin remoto.
