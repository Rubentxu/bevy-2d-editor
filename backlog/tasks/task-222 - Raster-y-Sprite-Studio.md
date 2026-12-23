---
id: TASK-222
title: Raster y Sprite Studio
status: In Progress
assignee: []
created_date: '2026-12-23T20:44:43Z'
updated_date: '2026-12-23T23:28:13Z'
labels: []
dependencies:
  - TASK-209
  - TASK-208
priority: medium
ordinal: 222000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Port funcional Aseprite/LibreSprite/Pixelorama: capas, pinceles, selecciones, máscaras, paletas, simetría, transformaciones, frames y onion skin; importación existente. [Propuesta C16 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Editar y reproducir sprite desde GUI y SDK, exportar/importar sin perder metadatos; operaciones por lotes y undo; fixtures de clips existentes.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
