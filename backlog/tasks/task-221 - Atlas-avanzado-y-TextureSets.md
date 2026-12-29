---
id: TASK-221
title: Atlas avanzado y TextureSets
status: Done
assignee: []
created_date: '2026-12-23T20:44:35Z'
updated_date: '2026-12-25T09:19:04Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-220
priority: medium
type: task
ordinal: 221000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Polygon packing, variantes, nine-slice, splitter, compresión y formatos GPU compatibles; distribución común para mapas asociados. [Propuesta C15 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mapas color/normal/emissive alineados incluso con trim/rotación; variantes conservan pivote; roundtrip formatos seleccionados y límites de memoria.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
