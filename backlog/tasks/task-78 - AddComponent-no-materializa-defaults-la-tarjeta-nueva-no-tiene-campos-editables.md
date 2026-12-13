---
id: TASK-78
title: >-
  AddComponent no materializa defaults: la tarjeta nueva no tiene campos
  editables
status: In Progress
assignee: []
created_date: '2026-12-13T17:17:35Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 78000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido+inventario 2026-12-13: entidad nueva nace con components [] y al anadir editor.Sprite2D por GUI no aparece ningun campo editable (ni asset ni color ni anchor): la ruta PNG de TASK-65 solo funciona sobre entidades sembradas en JSON. Backend: schemas builtin declaran defaults (editor-bevy/src/schema.rs:140-163) pero AddComponent guarda values tal cual (processor.rs:413-430; asset_operation_log.rs:506-520) y SetComponentField exige claves preexistentes (FieldNotFound). Frontend: AddComponentButton despacha {} y su DEFAULT_VALUES esta muerto; ComponentCard renderiza solo Object.entries(values). Preferible materializar en backend desde FieldDef.default ya validado.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Crear entidad por GUI, anadir Sprite2D, aparece el picker de imagen y asignar un PNG importado funciona de punta a punta
- [ ] #2 Un componente custom anadido por GUI muestra sus campos con los defaults del schema y acepta edicion/guardado
- [ ] #3 El mismo alta por GUI funciona en asset-authoring (no solo en escena)
- [ ] #4 Sprite sin imagen muestra estado legible (placeholder nombrado en lienzo o diagnostico en tarjeta sobre el pliegue)
<!-- AC:END -->
