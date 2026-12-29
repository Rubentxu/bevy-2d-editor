---
id: TASK-214
title: Clips, curvas y mezcla
status: Done
assignee: []
created_date: '2026-12-23T20:43:36Z'
updated_date: '2026-12-25T09:19:03Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-210
  - TASK-211
priority: high
type: task
ordinal: 214000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Extender clips existentes con tracks tipados, easing, keyframes, eventos, markers, blending, layers, masks, retargeting compatible y baking. [Propuesta C08 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Muestreo determinista, loop y transición correctos; eventos sin duplicación; clips raster existentes no regresan; bake editable.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
