---
id: TASK-210
title: Skeleton y rig de producción
status: Done
assignee: []
created_date: '2026-12-23T20:43:02Z'
updated_date: '2026-12-25T09:19:03Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-207
  - TASK-190
priority: high
type: task
ordinal: 210000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Jerarquías, rest pose, FK, poses, articulaciones y transformaciones; integrar ECS y propagación Bevy, no segundo motor. [Propuesta C04 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Rig editable y serializable, ciclos rechazados, pose mundial correcta, misma evaluación en headless y preview.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
