---
id: TASK-189
title: Code Mode con OpenSandbox efectivo
status: In Progress
assignee: []
created_date: '2026-12-23T17:10:20Z'
updated_date: '2026-12-23T18:12:45Z'
labels:
  - agent-first
  - r2
dependencies: []
priority: high
ordinal: 189000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Integrar proveedor OpenSandbox mediante API/SDK oficial, conservar presupuestos y autorización del dominio; eliminar ejecución no confiable directa en host.

Anclajes: crates/editor-application/src/bin/editor-code-mode.rs.

Sucesora propuesta de TASK-177 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/editor-application/src/bin/editor-code-mode.rs.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B03 de bevy2d-agent-first-r2.zip (proposals/B03.md, intake.json). La clave B03 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Proveedor real probado con límites de recursos, aislamiento de datos y red, cancelación y limpieza; ausencia del proveedor rechaza ejecución; credenciales de control fuera del sandbox; pruebas defensivas con recursos sintéticos y sin servicios externos.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
