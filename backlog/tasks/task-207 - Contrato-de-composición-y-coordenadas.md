---
id: TASK-207
title: Contrato de composición y coordenadas
status: Done
assignee: []
created_date: '2026-12-23T20:42:37Z'
updated_date: '2026-12-25T09:19:03Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-187
  - TASK-191
priority: high
type: task
ordinal: 207000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Identidades estables, espacios Image/Frame/Atlas/Local/Rig/World, unidades y tiempo; operaciones transaccionales y referencias tipadas. [Propuesta C01 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Roundtrip de coordenadas con trim, rotación y pivote; undo y conflicto de revisión conservan identidad; no duplicar tipos existentes.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
