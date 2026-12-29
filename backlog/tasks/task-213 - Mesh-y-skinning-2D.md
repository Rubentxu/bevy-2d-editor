---
id: TASK-213
title: Mesh y skinning 2D
status: Done
assignee: []
created_date: '2026-12-23T20:43:28Z'
updated_date: '2026-12-25T09:19:03Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-211
  - TASK-212
priority: high
type: task
ordinal: 213000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Triangulación, pesos normalizados, edición de mesh, deformación, auto-weight inicial, validación y preview. [Propuesta C07 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mesh deformado con pesos válidos; comparación CPU/GPU cuando aplique; edición de pesos y undo; sin NaN ni índices inválidos.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
