---
id: TASK-624
title: Generar LUMI y los ejemplos desde Rust
status: To Do
assignee: []
created_date: '2026-12-27T20:17:25Z'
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
