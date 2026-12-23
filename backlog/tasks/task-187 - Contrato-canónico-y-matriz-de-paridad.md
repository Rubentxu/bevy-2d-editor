---
id: TASK-187
title: Contrato canónico y matriz de paridad
status: In Progress
assignee: []
created_date: '2026-12-23T17:09:55Z'
updated_date: '2026-12-23T17:32:19Z'
labels:
  - agent-first
  - r2
dependencies: []
priority: high
ordinal: 187000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivar inventario de operaciones reales, tipos, efectos, permisos y perfiles; separar capacidad declarada, implementada, autorizada y verificada.

Anclajes: crates/editor-protocol/src/capabilities.rs; capabilities.json; frontend/src/services/EditorGateway.ts.

Sucesora propuesta de TASK-171 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/editor-protocol/src/capabilities.rs; capabilities.json; frontend/src/services/EditorGateway.ts.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B01 de bevy2d-agent-first-r2.zip (proposals/B01.md, intake.json). La clave B01 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cada operación pública tiene identificador estable y prueba de contrato; el gate falla ante una operación sin adaptador aplicable o un esquema divergente; excepciones de contexto explícitas y justificadas.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
