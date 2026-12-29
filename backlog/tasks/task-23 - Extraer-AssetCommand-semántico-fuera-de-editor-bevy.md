---
id: TASK-23
title: Extraer AssetCommand semántico fuera de editor-bevy
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:54Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-5
dependencies:
  - TASK-9
  - TASK-13
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H5.01
type: task
ordinal: 23000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Mutaciones asset/undo compilan y se prueban sin enlace a Bevy.

## Evidencia real requerida
Tests del processor/undo en native, wasm32 compile y Playwright asset authoring.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-bevy/src/asset_command.rs#apply

Clave de migración: H5.01 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Command enum; inverses y validation viven en application/model según dependencias observadas. *(Verificado: `apply`/`set_field_path_vec`/`find_entity_mut`/`AssetProcessorApply` movidos a `editor_model::asset_operation_log` (todas las dependencias ya eran puras ahi); shim de re-export en editor-bevy sin tocar transaction_bridge; prueba de trasplante por tokens 2959 identicos; 18 tests nuevos en el crate receptor.)*
- [x] #2 No se fusionan LocalId y StableId ni logs Scene/Asset. *(Verificado: intactos — structs de id distintos en ids.rs y tipos de log separados; el diff no los toca.)*
- [x] #3 Cargo metadata refleja dependencias puras y snapshot JSON permanece estable. *(Verificado: sin cambio de Cargo.toml; editor-model sigue sin dependencia de Bevy (rand/serde/serde_json/thiserror) y sus 360 tests corren sin enlazar editor-bevy; goldens capturados pre-movimiento: AddEntity, AssetLogEntry y SetComponentValue byte-identicos.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-23)**: espejo de TASK-14. El enum/log ya vivian en editor-model (H2.4); se movio la logica de aplicacion (apply + helpers + callback) al mismo modulo, dejando un shim de 15 lineas. Hay un solo tipo SceneAssetDocument (el de editor-bevy era re-export del modelo).
- **Evidencia**: editor-model 360 passed (22 en asset_operation_log con falsacion por mutacion de inverso); suites bevy verdes via shim (23+4+9+11); wasm32 ok; Playwright task18-asset-logic-api 4 passed (fallo en frio por carrera full-reload de TASK-47, no por este cambio).
- **Residual declarado (preexistente, movido fielmente)**: el inverso de SetIntGridCell repinta el valor forward en vez de restaurar el previo (previo en old_value). Tarea propia si se espera restauracion en undo.
- **Merge**: PR #223 squash `7c302fd` en `origin/main`; CI 12/12 pass.
