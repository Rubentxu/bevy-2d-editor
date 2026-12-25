---
id: TASK-78
title: >-
  AddComponent no materializa defaults: la tarjeta nueva no tiene campos
  editables
status: Done
assignee: []
created_date: '2026-12-13T17:17:35Z'
updated_date: '2026-12-25T09:19:13Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 78000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido+inventario 2026-12-13: entidad nueva nace con components [] y al anadir editor.Sprite2D por GUI no aparece ningun campo editable (ni asset ni color ni anchor): la ruta PNG de TASK-65 solo funciona sobre entidades sembradas en JSON. Backend: schemas builtin declaran defaults (editor-bevy/src/schema.rs:140-163) pero AddComponent guarda values tal cual (processor.rs:413-430; asset_operation_log.rs:506-520) y SetComponentField exige claves preexistentes (FieldNotFound). Frontend: AddComponentButton despacha {} y su DEFAULT_VALUES esta muerto; ComponentCard renderiza solo Object.entries(values). Preferible materializar en backend desde FieldDef.default ya validado.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear entidad por GUI, anadir Sprite2D, aparece el picker de imagen y asignar un PNG importado funciona de punta a punta
- [x] #2 Un componente custom anadido por GUI muestra sus campos con los defaults del schema y acepta edicion/guardado
- [x] #3 El mismo alta por GUI funciona en asset-authoring (no solo en escena)
- [x] #4 Sprite sin imagen muestra estado legible (placeholder nombrado en lienzo o diagnostico en tarjeta sobre el pliegue)
<!-- AC:END -->


## Notas de implementacion

- **Decision (2026-12-13, TASK-78)**: la raiz era unica en ambas superficies (AddComponent guardaba values={} y SetComponentField exige claves preexistentes). Se materializan los defaults del schema ya validado en backend: helper `materialize_schema_defaults` en processor.rs (escena: AddComponent y CreateEntity) y espejo en asset_operation_log.rs (AddComponent y AddEntity, mas `ensure_sprite_material_fields` en esa via). Solo se insertan claves ausentes con `FieldDef.default` no-null; null significa "sin default declarado" y no se inventa ningun valor.
- **AC4**: sprite sin imagen muestra diagnostico legible en tarjeta (`sprite-no-image`). El placeholder en lienzo quedo fuera por alcance (exige textura en preview_runtime).
- **Desviacion minima necesaria para AC3**: en asset-authoring la seleccion de entidad estaba cableada a null/no-op (useAppModeController) y el dispatch enviaba la envoltura {command, metadata} de escena que el binding de assets rechaza (useSceneAssets). Ambos fixes minimos, comentados como TASK-78.
- **Evidencia**: 5 tests unitarios nuevos (modulos processor:: y asset_operation_log:: verdes); spec task78 (2 passed) con recorrido completo sin sembrar componentes; regresion task65 verde. CI 13/13 en PR #277.
- **Merge**: PR #277 squash (`f157e7d`) en `origin/main`.
