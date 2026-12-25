---
id: TASK-12
title: Unificar registro de store y session en AppContainer WASM
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:57Z'
labels:
  - area:rust
  - clase:enhancement
  - oleada:roadmap-v1
milestone: m-2
dependencies:
  - TASK-11
  - TASK-5
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H2.02
type: enhancement
ordinal: 12000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Solo un punto de composición decide cuándo existen capacidades editoriales.

## Evidencia real requerida
E2E Playwright de OPFS, doble montaje, recuperación de inicialización y test de concurrencia local.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-wasm/src/lib.rs#init_project_store

Clave de migración: H2.02 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 init_project_store devuelve estado Ready solo tras construir store/session/registries de forma completa. *(Verificado: publicación solo tras `compose_app_container` completa en `crates/editor-wasm/src/lib.rs`; test nativo de publicación idempotente verde.)*
- [x] #2 No hay doble referencia global mutable al mismo EditorSession en la ruta migrada. *(Verificado: único `AppContainer{session, opfs_store}` tras `OnceLock` first-wins; celdas `SESSION`/`OPFS_STORE` retiradas; inventario archcheck 29/29.)*
- [x] #3 Pruebas con init repetido; cierre y errores regresan al mismo comportamiento observable. *(Verificado: `frontend/tests/app-container-double-init.spec.ts` 1 passed en CI Playwright; doble init sin segunda sesión ni store.)*
<!-- AC:END -->

## Notas de implementación

- **Decision (2026-12-12, TASK-12)**: `AppContainer{session, opfs_store}` privado tras `static APP_CONTAINER: OnceLock<AppContainer>` en `crates/editor-wasm/src/lib.rs`, first-wins idempotente. Se publica solo tras composición completa; `register_editor_ports` espeja `SESSION`/`OPFS_STORE` una sola vez desde el contenedor; las celdas legacy se eliminan. Puente TS: `__initProjectStoreForTest`. Corrección goldfish: registrar en `OnceLock` no devuelve error (kind stateless).
- **Inventario (2026-12-12)**: `globals-inventory.yaml` 29/29: `SESSION`/`OPFS_STORE` → `retired:`, entrada nueva `APP_CONTAINER`; ratchet verde en CI.
- **Merge**: PR #212 squash `eabc939` en `origin/main`; CI 12/12 pass.
