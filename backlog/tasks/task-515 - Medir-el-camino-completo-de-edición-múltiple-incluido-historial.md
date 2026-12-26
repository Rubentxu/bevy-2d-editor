---
id: TASK-515
title: Medir el camino completo de edición múltiple, incluido historial
status: In Progress
assignee: []
created_date: '2026-12-26T18:07:01Z'
updated_date: '2026-12-26T19:22:27Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:rust
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: medium
type: task
ordinal: 515000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Benchmark TASK-497 mide processor::validate/apply, pero despacho kernel tiene simulación/preflight y nuevo Undo de múltiples targets usa Batch lineal. Antes de optimizar de nuevo medir round-trip real y costo de preview separado; no prometer ahorro sin medir. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-L y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mismo fixture 1/100/1000 destinos sobre 10k entidades: medir dispatch, Undo/Redo por separado, mediana y p95, contar clones si observable y documentar build.
- [ ] #2 Si cuello material, reducir pasadas/búsquedas reutilizando índices/plan ya existente sin duplicar autoridades ni comprometer rollback. Si no, conservar implementación.
- [ ] #3 Mantener pruebas de lote sin escrituras externas, inversa exacta y causas/orden, sin GPU salvo validación visual necesaria.
<!-- AC:END -->
