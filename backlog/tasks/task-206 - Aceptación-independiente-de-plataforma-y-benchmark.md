---
id: TASK-206
title: Aceptación independiente de plataforma y benchmark
status: To Do
assignee: []
created_date: '2026-12-23T20:42:29Z'
updated_date: '2026-12-23T20:46:25Z'
labels: []
dependencies:
  - TASK-188
  - TASK-199
  - TASK-205
priority: high
ordinal: 206000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sustituir el videojuego completo por escenarios técnicos pequeños de producción; Livingstone queda aplazado. Verificar composición real, partida técnica reproducible, edición GUI y exportación. [Propuesta B16 del paquete bevy2d-composable-studio.zip, baseline 75cbc0e; reconciliada contra el backlog vigente. Sucesora de TASK-202: aceptación independiente de la plataforma componible (incluye la serie C), no solo del evolutivo R2.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde proyecto vacío, mediante SDK en OpenSandbox, construir un personaje y una escena técnica jugable, ejecutar entradas reales hasta objetivo, comprobar fallo deliberado, abrir en GUI y ejecutar exportación. Sin modificar el core durante la aceptación.
- [ ] #2 Evidencia primaria con revisión, comandos, resultados y límites; revisión independiente para B16. No declarar paridad por inventario.
<!-- AC:END -->
