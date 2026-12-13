---
id: TASK-79
title: >-
  Overrides de instancia sin recorrido GUI: hijos invisibles y editar no crea
  override
status: In Progress
assignee: []
created_date: '2026-12-13T17:17:38Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 79000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13: PlaceInstance no materializa entidades hijas en doc.entities (processor.rs:602-621); jerarquia/inspector solo ven scene.entities, la prop instances solo alimenta badges. Editar un campo de hijo despacha SetComponentField sobre doc.entities y nunca crea UpsertOverride ni llama upsert_override_wasm (servicio sin caller); revertir si existe. try_rebind_wasm tampoco tiene boton. El tour promete overrides por instancia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Colocar una instancia por GUI y ver sus hijos seleccionables en jerarquia e inspector
- [ ] #2 Editar un campo del hijo crea el override visible (indicador) y persiste tras guardar/recargar sin siembra manual
- [ ] #3 Revertir el override y rehacerlo desde la GUI; boton Rebind donde la UI muestra huerfanos/stale
<!-- AC:END -->
