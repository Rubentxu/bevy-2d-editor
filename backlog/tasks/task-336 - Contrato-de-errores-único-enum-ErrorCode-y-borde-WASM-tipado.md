---
id: TASK-336
title: 'Contrato de errores único: enum ErrorCode y borde WASM tipado'
status: In Progress
assignee: []
created_date: '2026-12-24T19:29:35Z'
updated_date: '2026-12-25T03:25:18Z'
labels:
  - audit-2026-12-r2
  - architecture
milestone: m-12
dependencies:
  - TASK-331
references:
  - crates/editor-protocol/src/dispatch_error.rs
priority: medium
type: enhancement
ordinal: 336000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Los códigos de error viven en 15 funciones code(&self) -> &str repartidas en 11 ficheros: 87 códigos distintos y 26 repetidos en más de un fichero (invalid_input aparece en 7). En el borde WASM, 45 exports devuelven Result<_, JsValue> con strings ad hoc o JSON (crates/editor-wasm/src/lib.rs:461) y el frontend distingue fallos parseando texto; frontend/src/sdk/errors.ts copia los kinds como literales. Un cambio de mensaje rompe la UI en silencio (connascencia de valor y de algoritmo entre Rust y TypeScript).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 #1 Un único ErrorCode en editor-protocol con as_str() y serde; ningún servicio devuelve códigos como literal suelto (test de unicidad)
- [ ] #2 #2 Los exports de escritura del borde WASM devuelven un error con code estable y el frontend ramifica por code, no por texto
- [ ] #3 #3 Los códigos que consume TypeScript se comprueban contra el golden de la tarea del contrato TypeScript↔Rust
<!-- AC:END -->
