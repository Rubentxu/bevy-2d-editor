---
id: TASK-184
title: Endurecer proxy IA local
status: In Progress
assignee: []
created_date: '2026-12-23T14:41:16Z'
updated_date: '2026-12-23T15:18:39Z'
labels:
  - agent-first
  - delivery:core
dependencies: []
priority: high
ordinal: 184000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Validar configuración restrictiva, identidad local, límites de consumo y concurrencia; conservar loopback y secretos en servidor.
Anclajes: crates/ai-proxy/src/server.rs; config.rs; main.rs.
Reconciliar antes de crear: TASK-55. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A14 de bevy2d-agent-first-backlog.zip (proposals/A14.md, intake.json). La clave A14 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Pruebas locales con proveedor falso demuestran configuración inválida rechazada y límites efectivos; ninguna llamada de pago.
- [ ] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->
