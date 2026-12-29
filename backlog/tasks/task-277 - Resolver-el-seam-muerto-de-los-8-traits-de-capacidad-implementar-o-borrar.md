---
id: TASK-277
title: 'Resolver el seam muerto de los 8 traits de capacidad: implementar o borrar'
status: Done
assignee: []
created_date: '2026-12-24T15:42:59Z'
updated_date: '2026-12-25T09:19:36Z'
labels:
  - audit-2026-12
  - architecture
  - area:architecture
  - clase:feature
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-architecture.md
priority: high
type: feature
ordinal: 277000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Alta 2: los 8 traits de capacidad de capabilities.rs:11-168 no tienen ninguna impl. de producción (solo stubs en editor-protocol/tests/capability_inventory.rs:29,58,84,131,161,176,185,208); lo real corre por funciones libres CLI/WASM y el inventario lo refleja con strings adapter (inventory.rs:10-13 lo admite). Dos contratos para la misma operación (connascence de significado). Decisión: implementar los traits en wasm/application delegando en el dispatch real, o borrarlos y dejar el inventario derivado del dispatch real como único contrato. Sin parsers ni registros nuevos.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Existe un único contrato por operación: o los traits tienen impl. de producción usadas por el dispatch, o desaparecen y el inventario/golden se derivan del dispatch real
- [x] #2 capability_inventory y capability_passport focales en verde tras el cambio
<!-- AC:END -->
