---
id: TASK-231
title: Replay y validación de niveles
status: Done
assignee: []
created_date: '2026-12-23T20:45:59Z'
updated_date: '2026-12-25T09:19:05Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-225
  - TASK-229
  - TASK-200
priority: medium
type: task
ordinal: 231000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Grabar inputs, replay con reloj controlado, reachability con controlador real, escenarios diferenciales y render selectivo. [Propuesta C25 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Reproducir partida técnica y detectar ruta imposible sin teletransporte; divergencia diagnosticada; conservar GUI crítica y medir ahorro.
- [ ] #2 Paridad funcional aplicable GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos, prueba focal nativa y smoke GUI proporcional; evidencia atribuida y NOT_RUN explícito.
<!-- AC:END -->
