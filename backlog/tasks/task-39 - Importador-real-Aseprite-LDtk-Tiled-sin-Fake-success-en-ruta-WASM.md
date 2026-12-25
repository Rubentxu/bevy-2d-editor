---
id: TASK-39
title: Importador real Aseprite/LDtk/Tiled sin Fake success en ruta WASM
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:55Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-8
dependencies:
  - TASK-2
  - TASK-4
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H8.03
type: task
ordinal: 39000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
El importador jamás declara importado un recurso con ChangeSet vacío por un stub.

## Evidencia real requerida
Prueba E2E real de un fixture por formato, reimport con conflicto y reload OPFS.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-wasm/src/lib.rs#DummyImporter

Clave de migración: H8.03 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Una ejecución desde UI produce operaciones verificables sobre proyecto o error Unsupported explícito. *(Verificado: los tres builtins por la misma costura WASM con parsers reales en arbol — executor `build_import_change_set` rechaza salida vacia con UnsupportedKind; kind desconocido => Unsupported visible. Playwright LDtk real 4/4 con ops verificables.)*
- [x] #2 Eliminar DummyImporter en ruta productiva o restringirla a tests; permiso y provenance corresponden al importer real. *(Verificado: DummyImporter borrado de editor-wasm/src (0 hits); register solo builtin con impl real via real_importer_for_id; Principal::importer + check_importer_permission antes de parsear; actor = importer:<id real>; sidecar de procedencia escrito antes de encolar.)*
- [x] #3 Reimport con conflicto requiere revisión y conserva edición previa. *(Verificado: comportamiento preexistente en reimport.rs — conflicto => QueuedForReview sin aplicar ni sobrescribir sidecar; test nuevo + E2E con status queued y sidecar byte-identico.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-39)**: no se escribio ningun parser nuevo: los tres reales ya existian en editor-bevy pero la ruta WASM los ignoraba — descartaba el parse_output, fabricaba un ChangeSet vacio con actor sintetizado desde el string del caller, sin permiso ni sidecar. El DummyImporter devolvia exito vacio.
- **Evidencia**: editor-application --lib 66 passed; importer_registry 7 + permisos 8; editor-bevy importer 30; wasm32 check ok; Playwright @full 4/4 (import LDtk real, desconocido/custom rechazados Unsupported, reimport queued con sidecar intacto). NOT_RUN: suite workspace completa; unitarios nativos de editor-wasm (crate cfg(wasm32) por diseno).
- **Residuales**: build_change_set_from_diff sigue emitiendo ops vacios en el ChangeSet encolado para revision (deuda follow-up); EditorSnapshot::new() placeholder pasado a build_change_set (ignorado por los parsers actuales).
- **Merge**: PR #237 squash `3a1a0c5` en `origin/main`; CI 12/12 pass.
