---
id: TASK-171
title: Inventario ejecutable y contrato de capacidades
status: In Progress
assignee: []
created_date: '2026-12-23T14:39:06Z'
updated_date: '2026-12-23T14:42:51Z'
labels:
  - agent-first
  - delivery:core
dependencies: []
priority: high
ordinal: 171000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Enumerar capacidades funcionales y sus adaptadores; distinguir UI-only, disponible y no implementada. Derivar esquemas y versiones de una fuente canónica.
Anclajes: editor-protocol; editor-application; frontend/src/commands/catalog.ts.
Reconciliar antes de crear: TASK-15..19, TASK-45. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A01 de bevy2d-agent-first-backlog.zip (proposals/A01.md, intake.json). La clave A01 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Inventario generado cubre cada operación pública observada; una capacidad ausente falla explícitamente; contrato de escena probado sin navegador.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
