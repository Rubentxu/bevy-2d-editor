---
id: TASK-682
title: Implementación común de ProjectStore para nativo y memoria WASM
status: To Do
assignee: []
created_date: '2026-12-28T12:41:32Z'
labels:
  - project-store
  - r25
  - r25-12
dependencies: []
priority: medium
ordinal: 682000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-12 · crates/editor-application/src/adapters/in_memory.rs:15 y crates/editor-storage-web/src/memory_bridge.rs:16 comparten 96 líneas normalizadas. Una implementación común de ProjectStore accesible a ambos destinos.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una implementación común de ProjectStore accesible a nativo y memoria WASM, reexportada con las firmas actuales y sin arrastrar dependencias nativas a WASM.
- [ ] #2 Dos escrituras con revisión idéntica admiten un único ganador y dos almacenes siguen aislados.
<!-- AC:END -->
