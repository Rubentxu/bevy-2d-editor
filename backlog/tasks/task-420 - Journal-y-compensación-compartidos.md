---
id: TASK-420
title: Journal y compensación compartidos
status: In Progress
assignee: []
created_date: '2026-12-25T17:37:05Z'
updated_date: '2026-12-25T18:01:06Z'
labels:
  - deuda-tecnica
  - consolidacion-r6
  - area:history
  - clase:task
  - oleada:consolidacion-r6
dependencies: []
priority: high
type: task
ordinal: 420000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Dos ProvisionalGalleryJournal y materializadores equivalentes duplican reglas de efectos. Reutilizar un núcleo interno de journal y compensación; preservar adaptación de errores por consumidor.
Reconciliar por responsabilidad y AC con tablero/ramas activas; si equivalente ya verificado, omitir; si parcial, refinar por CLI sin reducir aceptación.
Reserva: Transacciones
Referencias: crates/editor-model/src/pending_change_set.rs, crates/editor-application/src/changeset_service.rs
Antecedentes: TASK-408, TASK-409, TASK-418
Verificación: Cohorte pura y contratos Gallery existentes
Sucesora residual de TASK-408, TASK-409, TASK-418 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
Verificado al integrar: existen dos ProvisionalGalleryJournal (changeset_service.rs y pending_change_set.rs) con materializadores equivalentes.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Apply, Undo y Redo comparten implementación de journal y compensación sin otro gestor transaccional.
- [ ] #2 Conservar índices, revisiones, orden, atomicidad y contratos públicos; pruebas de fallos controlados y recuperación.
- [ ] #3 Reutilizar fixtures y medir coste de pruebas puras frente a integración.
<!-- AC:END -->
