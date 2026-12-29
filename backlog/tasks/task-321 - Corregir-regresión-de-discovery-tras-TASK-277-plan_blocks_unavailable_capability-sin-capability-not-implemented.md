---
id: TASK-321
title: >-
  Corregir regresión de discovery tras TASK-277:
  plan_blocks_unavailable_capability sin capability not-implemented
status: Done
assignee: []
created_date: '2026-12-24T16:21:02Z'
updated_date: '2026-12-25T09:19:41Z'
labels:
  - audit-2026-12
  - architecture
  - area:architecture
  - clase:bug
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-architecture.md
priority: high
type: bug
ordinal: 321000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Detectada en la verificación de TASK-278: el unit test discovery::tests::plan_blocks_unavailable_capability_by_name (crates/editor-application/src/discovery.rs) falla porque editor_protocol::passports() ya no declara ninguna capability not-implemented tras el commit de TASK-277 (1ba9540, borrado de los 8 traits de capacidad). Antes, los stubs de test de los traits ejercitaban el bloqueo por capability no disponible; sin traits, la derivación de pasaportes perdió los estados not-implemented o el test quedó sin escenario. Diagnosticar la causa raíz en la derivación actual de pasaportes/inventario y restaurar el contrato: o la derivación vuelve a declarar estados no disponibles para lo no implementado, o el test se reescribe contra el mecanismo real equivalente (p. ej. capability sin handler en la superficie consultada). Sin debilitar la garantía: una capability no disponible debe seguir siendo bloqueable por nombre en discovery.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El test --lib plan_blocks_unavailable_capability_by_name pasa sin convertirse en tautología (el bloqueo por nombre se ejercita contra el mecanismo real)
- [x] #2 discovery --lib y --test discovery en verde; capability_inventory/passport focales sin regresión
<!-- AC:END -->
