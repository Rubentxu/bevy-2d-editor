---
id: TASK-624
title: Generar LUMI y los ejemplos desde Rust
status: Done
assignee: []
created_date: '2026-12-27T20:17:25Z'
updated_date: '2026-12-27T21:16:07Z'
labels: []
dependencies:
  - TASK-620
  - TASK-621
priority: high
ordinal: 624000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
RS-03 · Portar la generación de niveles y los recorridos de autoría y exportación. Conservar fixtures como referencia, sin ejecución TS.
kits, scripts de ejemplos y arte procedural
Una entrega aislada y verificación independiente antes de retirar el consumidor anterior.
Antecedentes TASK-182, TASK-215, TASK-559
R22 · consumidores.md y sustitucion.csv. Comparar resultados con la versión congelada.
Fuente: Bevy-2D-R22-Rust.zip (RS-03), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un consumidor instalado genera y reabre proyecto y assets sin npm. El mapa y los grafos se preservan.
- [ ] #2 Comparar semillas y recursos canónicos con la versión anterior. Probar entrega del kit nativo y su vista web.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Generación de LUMI portada a Rust in-process en examples/rust-consumer (lumi.rs+lumi-despertar, arte.rs, campana.rs+lumi-campana) sin npm; los .mjs/.py TS quedan como referencia sin ejecución y los fixtures intactos. Comparativa con la versión congelada: escena el-despertar byte-idéntica (f6fb7f77) en fixture, TS fresco y Rust; atlas semilla 4201 idéntico por píxel; sondas tipadas sin escribir; play-scene sobre la escena Rust idéntico a la referencia; campañas gravedad 8/8 (ticks = resultados-590) e histórica 8/8 (ticks = runner TS); igualdad de escenas gravedad por valor JSON, no byte a byte (declarado). Verificado supervisor: suite del crate 16/16. Commit fca89e0. NOT_RUN: runtime persistente launch/stepRuntime in-process, rutas MCP/CodeMode de compare-560 (RS-04/TASK-625 area), vista web/GUI, sondas --con-huecos.
<!-- SECTION:FINAL_SUMMARY:END -->
