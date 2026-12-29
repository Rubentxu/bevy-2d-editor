---
id: TASK-220
title: 'Atlas Studio: packing profesional'
status: Done
assignee: []
created_date: '2026-12-23T20:44:26Z'
updated_date: '2026-12-25T09:19:04Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-208
  - TASK-209
priority: high
type: task
ordinal: 220000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Port funcional TexturePacker: grid/basic/MaxRects, trim, dedup, rotación, padding/extrusión, POT, multipack, pivotes, preview y export. [Propuesta C14 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 No solapamiento, límites y reconstrucción exacta de frames; identidad estable al repack; CLI batch y GUI con undo; benchmark ocupación y tiempo.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
