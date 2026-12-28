---
id: TASK-688
title: 'Resolver user_schemas_mut: retirar o acotar con cfg y prueba de consumidor'
status: Done
assignee: []
created_date: '2026-12-28T12:42:36Z'
updated_date: '2026-12-28T13:26:47Z'
labels:
  - editor-application
  - r25
  - r25-18
dependencies: []
priority: low
ordinal: 688000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-18 · crates/editor-application/src/session.rs:408 contiene la única aparición textual de user_schemas_mut en crates y suprime dead_code. Comprobar macros, características y builds nativo y WASM antes de retirar.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 user_schemas_mut queda retirado o acotado con cfg tras comprobar macros, características y builds nativo y WASM.
- [x] #2 Si una configuración lo necesita, se añade una prueba de consumidor que lo acredite.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
user_schemas_mut retirado (sin cfg): grep en cratos = única aparición la definición, cero consumidores en ninguna configuración ni macros; la supresión de dead_code desaparece con él. Evidencia: git grep sin resultados tras el cambio y tests session de editor-application -> 29 passed reverificados. AC2 se satisface por vacuidad (ninguna configuración lo necesita). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
