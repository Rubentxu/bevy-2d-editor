---
id: TASK-320
title: >-
  Diagnosticar y corregir el test --lib paginated_query de discovery (rojo
  preexistente)
status: Done
assignee: []
created_date: '2026-12-24T15:59:43Z'
updated_date: '2026-12-25T09:19:41Z'
labels:
  - audit-2026-12
  - testing
  - area:testing
  - clase:bug
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-architecture.md
priority: medium
type: bug
ordinal: 320000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Al verificar TASK-299 se observó un fallo preexistente ajeno a esa tarea: el unit test paginated_query_returns_resolvable_refs_and_available_capabilities (crates/editor-application/src/discovery.rs:1262) falla en HEAD 9a216a2 (verificado por el supervisor y por el worker de TASK-299 con su cambio retirado; discovery.rs no referencia el store). La suite de integración tests/discovery.rs pasó 5/5 en TASK-271, así que la divergencia está entre el unit test --lib y el contrato actual del catálogo/pasaportes. Diagnosticar la causa raíz (test desactualizado vs regresión real de paginación/resolución de refs) y corregir en el sentido que dicte el código, sin debilitar el assert.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El test --lib paginated_query pasa en HEAD sin reducir su aserción a un tautología
- [x] #2 La suite focal discovery (--lib + --test discovery) queda en verde y se registra la causa raíz
<!-- AC:END -->
