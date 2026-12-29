---
id: TASK-226
title: Audio Studio procedural
status: Done
assignee: []
created_date: '2026-12-23T20:45:16Z'
updated_date: '2026-12-25T09:19:04Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-215
priority: medium
type: task
ordinal: 226000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Síntesis Bfxr-like, envolventes, filtros, ruido, presets, loops, importación, normalización, preview y eventos; Bevy Audio. [Propuesta C20 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Generar efecto reproducible sin clipping; loop y evento sincronizados; GUI y SDK; formato exportado reproducible y consumible.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
