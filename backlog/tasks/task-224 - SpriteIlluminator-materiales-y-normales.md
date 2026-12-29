---
id: TASK-224
title: 'SpriteIlluminator: materiales y normales'
status: Done
assignee: []
created_date: '2026-12-23T20:45:00Z'
updated_date: '2026-12-25T09:19:04Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-209
  - TASK-221
priority: medium
type: task
ordinal: 224000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Bevel, emboss, tile mode, height/angle/structure/smooth brushes, máscaras, selecciones, normal/emissive maps, lighting preview, batch y export. [Propuesta C18 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Normales válidas y continuidad tile; atlas alineados; luz real Bevy offscreen; GUI pintura y undo, SDK batch; distinguir color y datos lineales.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
