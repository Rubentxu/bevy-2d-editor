---
id: TASK-13
title: Mover estado de assets y undo sin desincronizar sesión
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:54Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-2
dependencies:
  - TASK-12
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H2.03
type: task
ordinal: 13000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Asset document, operation log y catálogo comparten un dueño explícito.

## Evidencia real requerida
Rust integration con dos assets, Playwright edit/undo/reload; comparación antes y después.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-bevy/src/asset_state.rs#asset

Clave de migración: H2.03 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un ciclo editar→undo→guardar→abrir otro asset mantiene historial y estado correcto. *(Verificado: `crates/editor-bevy/tests/asset_session_cycle.rs::edit_undo_save_open_other_close_reopen_keeps_saved_state_and_clean_log` verde — edita A por `dispatch_asset_command`, undo, guarda, abre B, cierra B sin residuo y reabre A con el estado guardado y log limpio.)*
- [x] #2 Los accessors migrados dejan de consultar thread_local global; otros sistemas existentes no cambian. *(Verificado: sin `thread_local!` en `asset_state.rs`/`asset_command.rs`/`asset_focus.rs`/`asset_operation_log.rs` — test `asset_modules_declare_no_thread_local_state` + `accessors_read_the_registered_session_owner`; suites `asset_command` 23 y `state_migration_pr2` 3 verdes.)*
- [x] #3 No aparecen pérdidas de dirty status o warnings al cerrar documento. *(Verificado en la ruta Rust: ciclo sin residuo dirty ni warnings de catálogo al cerrar; regresión `failed_dispatch_preserves_focused_doc_log_and_dirty` con falsación — reordenando el `outcome?` antes del write-back falla `left: None, right: Some(["Hero"])`. Playwright `project-asset-browser.spec.ts` (@domain) NOT_RUN: ningún job de PR lo ejecuta; queda como evidencia manual/cohorte domain.)*
<!-- AC:END -->

## Notas de implementación

- **Gap real encontrado (2026-12-12, TASK-13)**: la cabecera H2.4 de `asset_state.rs` era cierta en declaraciones (sin thread_local de assets; dueño = `EditorSession.active_asset` + `asset_states[path]`), pero `dispatch_asset_command_via_kernel` propagaba el error del kernel con `?` antes de devolver el `AssetFocus` a la sesión: todo comando de asset rechazado perdía silenciosamente documento abierto, historial undo/redo y dirty. La ruta de escenas ya tenía la guarda (TASK-3); la de assets no.
- **Fix**: capturar el outcome, escribir el foco de vuelta en ambos casos y propagar después; el inner devuelve `Result<String,String>` (espejo de escenas) para poder testearlo en nativo — `JsValue` panica fuera de wasm32. Caminos de éxito sin cambio.
- **Evidencia**: `bld rust cargo test -p editor-bevy --test asset_session_cycle --test asset_command --test state_migration_pr2` → 4+23+3 passed; `--lib transaction_bridge` 5 passed; rustfmt limpio en lo tocado. Playwright @domain NOT_RUN declarado (sin job de PR que lo ejecute).
- **Riesgo residual**: los edits sin guardar se siguen descartando en silencio al abrir/cerrar otro asset en Rust; la guarda dirty vive en el frontend (spec S12).
- **Merge**: PR #213 squash `581f781` en `origin/main`; CI 12/12 pass.
