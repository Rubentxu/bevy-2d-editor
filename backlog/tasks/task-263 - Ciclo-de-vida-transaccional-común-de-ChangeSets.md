---
id: TASK-263
title: Ciclo de vida transaccional común de ChangeSets
status: Done
assignee: []
created_date: '2026-12-24T13:54:41Z'
updated_date: '2026-12-25T09:19:28Z'
labels:
  - agent-first
  - creative-composition
  - functional-consolidation
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 263000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Unificar el ciclo de vida de propuestas entre el camino con sesión (libro pendiente + OperationLog), el puerto GUI/WASM y el apply nativo sobre store, que hoy difieren: que apply registre el historial de la propuesta en los tres caminos y que preview/reject/apply tengan semántica y errores equivalentes. Anclas: crates/editor-application/src/changeset_service.rs (apply_change_set_at). Sucesora: TASK-248 (Done, no reabrir). Reutilizar core, Bevy y servicios existentes; sin motores, registros ni SDK paralelos; PipelineK local, sin GitHub Actions. Livingstone aplazado. [Creada desde la auditoría técnica Creative Composition (2026-12-24, commit 5dfe6ee); reconciliada vía CLI oficial contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mismo escenario propose-preview-apply-reject por sesión, puerto y store produce estado e historial equivalentes; sin éxito parcial silencioso.
- [x] #2 Historial de la propuesta registrado tras apply en los tres caminos; preview y reject nunca escriben el documento.
<!-- AC:END -->
