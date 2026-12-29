---
id: TASK-219
title: Character Blueprint procedural
status: Done
assignee: []
created_date: '2026-12-23T20:44:18Z'
updated_date: '2026-12-25T09:19:04Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-209
  - TASK-212
  - TASK-213
  - TASK-217
priority: high
type: task
ordinal: 219000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Componer apariencia vectorial/raster, ropa, paletas, rig, skins, motions y attachments; placeholders con contrato estable. [Propuesta C13 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Generar personaje y variante desde seed; sustituir apariencia sin romper rig; humano edita resultado; personaje ejecutado en Bevy.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
