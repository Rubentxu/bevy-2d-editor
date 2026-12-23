---
id: TASK-188
title: Invalidación fiable de WASM y gates PipelineK
status: In Progress
assignee: []
created_date: '2026-12-23T17:10:11Z'
updated_date: '2026-12-23T17:54:15Z'
labels:
  - agent-first
  - r2
dependencies: []
priority: high
ordinal: 188000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Eliminar clave manual incompleta; aprovechar fingerprints Cargo y entorno real del worker; reutilizar instalaciones y artefactos sin falsear evidencia.

Anclajes: pipelines/gates/contracts.pipeline.kts; pipelines/ci/full.pipeline.kts.

Sucesora propuesta de TASK-183 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: pipelines/gates/contracts.pipeline.kts; pipelines/ci/full.pipeline.kts.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B02 de bevy2d-agent-first-r2.zip (proposals/B02.md, intake.json). La clave B02 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cambios en editor-bevy, protocol, storage y configuración relevante invalidan el artefacto; comparar frío/caliente y detectar regresión deliberada; conservar cobertura GUI y no usar GitHub Actions.
- [ ] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->
