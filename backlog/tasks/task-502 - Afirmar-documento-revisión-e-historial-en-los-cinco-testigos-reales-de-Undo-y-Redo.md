---
id: TASK-502
title: >-
  Afirmar documento, revisión e historial en los cinco testigos reales de Undo y
  Redo
status: In Progress
assignee: []
created_date: '2026-12-26T14:06:00Z'
updated_date: '2026-12-26T15:19:53Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:testing
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: high
type: task
ordinal: 502000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R11-CI-03/N4: task484-undo-redo-real.spec.ts:97,121–136,192–217,229–323. Ya hay testigos reales pero algunas lecturas son logs sin aserción y el vacío admite casi cualquier error. Reusar los casos, sin añadir E2E por cada permutación. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-M y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Historial vacío exige resultado o causa contractual vigente, documento/revisión/log/foco sin cambio tras Undo y Redo; fallo de lectura falla el caso.
- [ ] #2 Los cuatro positivos verifican snapshot/valores, cursor, tamaño del historial, invariantes de revisión y foco en ambos sentidos; quitar una actualización hace fallar prueba.
- [ ] #3 Sustituir sleep fijo por poscondición; ejecutar los cinco casos sobre artefacto WASM identificado y medir duración, conservar pruebas rápidas.
<!-- AC:END -->
