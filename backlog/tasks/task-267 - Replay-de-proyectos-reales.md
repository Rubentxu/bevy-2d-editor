---
id: TASK-267
title: Replay de proyectos reales
status: Done
assignee: []
created_date: '2026-12-24T13:55:13Z'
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
ordinal: 267000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La verificación/inspección de replay debe servir para proyectos creados por el usuario, no solo para el laboratorio de referencia: fingerprint del mundo derivada del proyecto verificado y mismo contrato por SDK/CLI/MCP. Anclas: crates/editor-application/src/playtest.rs (verify_replay / build_reference_lab_app), crates/gameplay-runtime/src/replay.rs. Sucesora: TASK-254 (Done, no reabrir). Reutilizar core, Bevy y servicios existentes; sin motores, registros ni SDK paralelos; PipelineK local, sin GitHub Actions. Livingstone aplazado. [Creada desde la auditoría técnica Creative Composition (2026-12-24, commit 5dfe6ee); reconciliada vía CLI oficial contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un replay grabado de un proyecto no-lab se verifica e inspecciona con el mismo contrato; el lab de referencia sigue verde.
- [x] #2 Un replay con fingerprint ajena al proyecto devuelve world_mismatch tipado, nunca un PASS vacío.
<!-- AC:END -->
