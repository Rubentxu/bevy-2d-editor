---
id: TASK-230
title: Asset Doctor y Motion Doctor
status: Done
assignee: []
created_date: '2026-12-23T20:45:51Z'
updated_date: '2026-12-25T09:19:05Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-208
  - TASK-214
  - TASK-223
  - TASK-224
priority: high
type: task
ordinal: 230000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Validadores de referencias, licencias, geometría, pivotes, atlas, joints, contactos, sliding, penetración, loop y eventos; análisis de impacto. [Propuesta C24 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Defectos sintéticos detectados con evidencia y revisión; distinguir medición de juicio artístico; corrección autorizada y pruebas afectadas únicamente.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
