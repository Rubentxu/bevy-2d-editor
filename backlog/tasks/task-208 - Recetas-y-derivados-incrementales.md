---
id: TASK-208
title: Recetas y derivados incrementales
status: Done
assignee: []
created_date: '2026-12-23T20:42:46Z'
updated_date: '2026-12-25T09:19:03Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-207
  - TASK-191
priority: high
type: task
ordinal: 208000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Reutilizar registro de assets, ChangeSets y extensiones; recetas tipadas, dependencias, fingerprints, candidatos, overrides y publicación atómica. [Propuesta C02 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cambiar una textura regenera solo derivados afectados; cambio de versión del algoritmo invalida caché; fallo conserva revisión publicada; edición humana no pierde procedencia.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
