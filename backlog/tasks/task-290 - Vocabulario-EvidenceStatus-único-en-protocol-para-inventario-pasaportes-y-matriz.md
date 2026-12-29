---
id: TASK-290
title: >-
  Vocabulario EvidenceStatus único en protocol para inventario, pasaportes y
  matriz
status: Done
assignee: []
created_date: '2026-12-24T15:44:47Z'
updated_date: '2026-12-25T09:19:35Z'
labels:
  - audit-2026-12
  - architecture
  - area:architecture
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies:
  - TASK-287
references:
  - docs/audit-2026-12-architecture.md
priority: low
type: task
ordinal: 290000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Baja 16: vocabularios de estado paralelos sin enum común — inventario (available/ui-only/not-implemented, inventory.rs:34,1234), pasaporte (4 booleanos), NOT_RUN en texto libre por módulo (playground.rs:110, discovery.rs:70) y PASS/NOT_RUN/wired en prosa de la matriz (docs/agentic-parity-matrix.md:183-199). Connascence de nombre/significado/valor. Un enum EvidenceStatus en editor-protocol del que deriven inventario, pasaportes y las notas NOT_RUN de la matriz.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 EvidenceStatus es la única fuente del vocabulario en protocol y las notas NOT_RUN de la matriz se generan desde los pasaportes
- [x] #2 capability_inventory/passport y la regeneración de la matriz (md5 estable) pasan
<!-- AC:END -->
