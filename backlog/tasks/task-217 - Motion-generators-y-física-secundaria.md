---
id: TASK-217
title: Motion generators y física secundaria
status: In Progress
assignee: []
created_date: '2026-12-23T20:44:01Z'
updated_date: '2026-12-23T22:10:25Z'
labels: []
dependencies:
  - TASK-214
  - TASK-216
priority: high
ordinal: 217000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Idle, walk, run, jump, land, crouch, reach, throw, climb, swim, fly, slither, look-at, vault y secondary motion; contacto y constraints dinámicos. [Propuesta C11 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ciclos reproducibles, contactos y límites; caminar sobre terreno, lanzar y saltar con inputs reales; baking y runtime procedural equivalentes según tolerancia.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
