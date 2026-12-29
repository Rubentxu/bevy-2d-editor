---
id: TASK-291
title: >-
  Ejecutar en contracts los 18 tests #[ignore] de sandbox (skip visible sin
  entorno)
status: Done
assignee: []
created_date: '2026-12-24T15:45:29Z'
updated_date: '2026-12-25T09:19:33Z'
labels:
  - audit-2026-12
  - testing
  - area:testing
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-testing.md
priority: high
type: task
ordinal: 291000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo ALTA H2 de la auditoría de tests: 18 tests sandbox #[ignore] (12 en crates/editor-application/tests/code_mode.rs, 6 en generators.rs) no corren en NINGÚN gate — el único --ignored en pipelines es el harness (full:102). El inventario los declara cubiertos por target y el contrato OpenSandbox real solo se ejercitó a mano (TASK-274). Añadir un stage en contracts gated por env (TASK189_TEST_OPENSANDBOX_URL) con skip VISIBLE si falta entorno (nunca verde silencioso), o continuación -- --ignored acotada a esos dos targets; el inventario debe contar los tests ignored sin wiring --ignored.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Los 18 tests corren en contracts con entorno OpenSandbox presente, o el stage reporta skip visible (nunca OK silencioso) sin entorno
- [x] #2 El inventario deja de declarar cubiertos los tests #[ignore] sin wiring --ignored asociado
<!-- AC:END -->
