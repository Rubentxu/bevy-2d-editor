---
id: TASK-205
title: Demostrador técnico componible de plataforma
status: Done
assignee: []
created_date: '2026-12-23T20:42:08Z'
updated_date: '2026-12-25T09:19:02Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-195
  - TASK-196
  - TASK-197
  - TASK-198
  - TASK-200
priority: high
type: task
ordinal: 205000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sustituir el videojuego completo por escenarios técnicos pequeños de producción; Livingstone queda aplazado. Verificar composición real, partida técnica reproducible, edición GUI y exportación. [Propuesta B15 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente. Sucesora de TASK-201 (Forest Adventure): el zip sustituye el videojuego completo por escenarios técnicos componibles pequeños; Livingstone aplazado. Relacionada con TASK-203 (runtime standalone).]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde proyecto vacío, mediante SDK en OpenSandbox, construir un personaje y una escena técnica jugable, ejecutar entradas reales hasta objetivo, comprobar fallo deliberado, abrir en GUI y ejecutar exportación. Sin modificar el core durante la aceptación.
- [ ] #2 Evidencia primaria con revisión, comandos, resultados y límites; revisión independiente para B16. No declarar paridad por inventario.
<!-- AC:END -->
