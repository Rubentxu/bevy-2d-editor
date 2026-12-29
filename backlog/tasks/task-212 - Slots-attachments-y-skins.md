---
id: TASK-212
title: Slots, attachments y skins
status: Done
assignee: []
created_date: '2026-12-23T20:43:19Z'
updated_date: '2026-12-25T09:19:03Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-210
  - TASK-209
priority: high
type: task
ordinal: 212000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Orden de dibujo, attachments region/point/path/bounding/clipping, skins, tint y accesorios. [Propuesta C06 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Intercambiar skin y herramienta conserva rig y animación; clipping y orden correctos en render real; referencias estables.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
