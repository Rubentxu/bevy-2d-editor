---
id: TASK-225
title: World Studio y biomas procedurales
status: Done
assignee: []
created_date: '2026-12-23T20:45:08Z'
updated_date: '2026-12-25T09:19:04Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-209
  - TASK-215
  - TASK-220
  - TASK-223
priority: medium
type: task
ordinal: 225000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Reutilizar LDtk/Tiled, AutoLayers, IntGrid, Wang tiles, portales y prefabs; noise, L-systems, Poisson, cuevas y splines como generadores. [Propuesta C19 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mismo seed y versión produce mundo equivalente; editar región y regenerar sin perder overrides; colisiones y transiciones reales; roundtrip importadores.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
