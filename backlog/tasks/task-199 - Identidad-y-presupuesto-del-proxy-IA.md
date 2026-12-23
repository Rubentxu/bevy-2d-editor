---
id: TASK-199
title: Identidad y presupuesto del proxy IA
status: In Progress
assignee: []
created_date: '2026-12-23T17:11:47Z'
updated_date: '2026-12-23T18:22:36Z'
labels:
  - agent-first
  - r2
dependencies: []
priority: medium
ordinal: 199000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Conservar hardening existente y validar identidad de sesión y consumo acumulado.

Anclajes: crates/ai-proxy/src/server.rs; handlers/propose.rs.

Sucesora propuesta de TASK-184 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/ai-proxy/src/server.rs; handlers/propose.rs.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B13 de bevy2d-agent-first-r2.zip (proposals/B13.md, intake.json). La clave B13 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Pruebas con proveedor falso demuestran autorización y límites; sin llamadas de pago; configuración restrictiva y errores estructurados.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
