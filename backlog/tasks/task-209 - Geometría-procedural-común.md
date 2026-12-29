---
id: TASK-209
title: Geometría procedural común
status: Done
assignee: []
created_date: '2026-12-23T20:42:54Z'
updated_date: '2026-12-25T09:19:03Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-207
priority: high
type: task
ordinal: 209000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Primitivas, paths Bézier, splines, booleanas, triangulación, stroke, fill, gradientes y rasterización; evaluar lyon, kurbo, tiny-skia, geo. [Propuesta C03 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Fixtures de formas degeneradas, winding y transformaciones; misma geometría usable por sprite, mesh y collider; preview Bevy y ejecución nativa/WASM aplicable.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
