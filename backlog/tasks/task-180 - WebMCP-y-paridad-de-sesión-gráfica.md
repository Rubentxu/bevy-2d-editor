---
id: TASK-180
title: WebMCP y paridad de sesión gráfica
status: In Progress
assignee: []
created_date: '2026-12-23T14:40:38Z'
updated_date: '2026-12-23T15:48:31Z'
labels:
  - agent-first
  - delivery:core
dependencies:
  - TASK-176
priority: medium
ordinal: 180000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Adaptador con detección de soporte; contexto de documento y selección; misma autorización y dispatcher; fallback SDK.
Anclajes: frontend/src/services/EditorGateway.ts; engine-bridge.ts.
Reconciliar antes de crear: TASK-19, TASK-45, TASK-157. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A10 de bevy2d-agent-first-backlog.zip (proposals/A10.md, intake.json). La clave A10 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cliente compatible descubre y modifica documento abierto; cambio visible y undo coherente; navegador incompatible conserva GUI.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
