---
id: TASK-269
title: Playground GUI y WebMCP
status: In Progress
assignee: []
created_date: '2026-12-24T13:55:29Z'
updated_date: '2026-12-24T14:36:56Z'
labels:
  - agent-first
  - creative-composition
  - functional-consolidation
dependencies:
  - TASK-263
priority: high
ordinal: 269000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Conectar el workspace Playground existente (núcleo Rust compartido) con la GUI y con WebMCP sobre el mismo contrato: selección, descubrimiento, variantes, preview, aprobación y playtest operables desde el workspace gráfico sin lógica exclusiva de React. Anclas: crates/editor-application/src/playground.rs, frontend workspace. Sucesora: TASK-256 (Done, no reabrir). Reutilizar core, Bevy y servicios existentes; sin motores, registros ni SDK paralelos; PipelineK local, sin GitHub Actions. Livingstone aplazado. [Creada desde la auditoría técnica Creative Composition (2026-12-24, commit 5dfe6ee); reconciliada vía CLI oficial contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El flujo completo desde proyecto vacío se ejecuta desde la GUI con el mismo núcleo que SDK/CLI/MCP; smoke E2E real en verde.
- [ ] #2 WebMCP expone las operaciones del workspace sobre el dispatcher existente; sin handler GUI viable, NOT_RUN declarado.
<!-- AC:END -->
