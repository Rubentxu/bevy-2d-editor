---
id: TASK-308
title: 'Reconciliación de rig sin O(n²): índices por id y caché por definición'
status: In Progress
assignee: []
created_date: '2026-12-24T15:47:47Z'
updated_date: '2026-12-24T17:58:17Z'
labels:
  - audit-2026-12
  - performance
dependencies:
  - TASK-307
references:
  - docs/audit-2026-12-security-perf.md
priority: medium
ordinal: 308000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Media: la reconciliación de rig es O(n²) en instancias (find/any anidados, crates/editor-bevy/src/rig_runtime.rs:668), compara la definición completa por instancia aunque compartan definición (:585) y paga deform_mesh/evaluate_slots dos veces (preflight + apply, :309 vs :421). Índices id→instancia/definición, caché de comparación por definición y reutilizar el resultado del preflight en apply. Depende de perf-b (mismo fichero, secuencial).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La reconciliación usa índices por id y caché por definición (sin escaneos anidados por instancia)
- [ ] #2 deform/evaluate se pagan una vez por frame afectado; tests focales rig_runtime en verde
<!-- AC:END -->
