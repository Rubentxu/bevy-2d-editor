---
id: TASK-196
title: WebMCP y sesión gráfica real
status: In Progress
assignee: []
created_date: '2026-12-23T17:11:21Z'
updated_date: '2026-12-23T19:31:38Z'
labels:
  - agent-first
  - r2
dependencies:
  - TASK-187
  - TASK-192
  - TASK-193
  - TASK-194
priority: high
ordinal: 196000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivar contratos comunes y usar dispatcher real; gestionar contexto, permisos y ciclo de registro.

Anclajes: frontend/src/services/webmcp-adapter.ts.

Sucesora propuesta de TASK-180 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: frontend/src/services/webmcp-adapter.ts.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B10 de bevy2d-agent-first-r2.zip (proposals/B10.md, intake.json). La clave B10 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Navegador compatible real descubre e invoca operaciones; cambios visibles y undo coherente; fallback GUI en navegador incompatible; no aprobar con fake exclusivamente.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
