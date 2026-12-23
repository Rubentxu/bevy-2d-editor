---
id: TASK-182
title: Kit Platformer instalable y DSL extensible
status: In Progress
assignee: []
created_date: '2026-12-23T14:40:57Z'
updated_date: '2026-12-23T15:56:12Z'
labels:
  - agent-first
  - delivery:core
dependencies:
  - TASK-175
  - TASK-181
priority: medium
ordinal: 182000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Reusar registro de extensiones y recetas; manifest versionado, dependencias, permisos, funciones TS y assets; GUI opcional.
Anclajes: editor-application/src/extension.rs; extension/builtins.
Reconciliar antes de crear: TASK-55, TASK-149, TASK-159. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A12 de bevy2d-agent-first-backlog.zip (proposals/A12.md, intake.json). La clave A12 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Instalar kit local autorizado, crear demo con DSL especializado, desinstalar sin corromper proyecto; incompatibilidad rechazada.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
