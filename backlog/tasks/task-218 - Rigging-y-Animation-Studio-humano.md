---
id: TASK-218
title: Rigging y Animation Studio humano
status: Done
assignee: []
created_date: '2026-12-23T20:44:09Z'
updated_date: '2026-12-25T09:19:04Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-213
  - TASK-214
  - TASK-217
priority: high
type: task
ordinal: 218000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Setup/animate, árbol, gizmos, selección, snapping, dopesheet, graph, timeline, ghosting, playback, weights, skins, métricas y eventos. [Propuesta C12 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Playwright sobre GUI real: crear rig, editar IK/pesos, generar movimiento, editar curva, undo/redo y guardar; mismo documento abierto por SDK; sin lógica exclusiva React.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
