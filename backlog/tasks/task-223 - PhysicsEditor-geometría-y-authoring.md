---
id: TASK-223
title: 'PhysicsEditor: geometría y authoring'
status: Done
assignee: []
created_date: '2026-12-23T20:44:51Z'
updated_date: '2026-12-25T09:19:04Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-209
  - TASK-207
  - TASK-190
priority: high
type: task
ordinal: 223000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auto trace alfa, simplificación, convex decomposition, shape editor, cápsulas, materiales, filtros, sensores, hitbox/hurtbox; elegir backend compatible sin duplicar física. [Propuesta C17 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Contornos válidos con huecos y degenerados; collider estable independiente de silueta; simulación real y edición gráfica; pruebas de contactos y filtros.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
