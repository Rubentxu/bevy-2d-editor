---
id: TASK-84
title: >-
  Errores residuales solo-consola, workbench a ciegas y ValidationCenter sin
  diagnosticos sprite
status: In Progress
assignee: []
created_date: '2026-12-13T17:18:06Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 84000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13, patron TASK-70 residual: catches solo-consola en TilesetPanel (cargar/crear/pintar/borrar), InspectorPanel (quitar instancia, reemplazar asset, revert/undo-revert override), LogicBindingSection instancias (bind/unbind/field-override), AddComponentButton (lista de schemas vacia sin explicacion; editor que abre schema fabricado vacio tras fallar load_schema y podria pisar el real al guardar), JsonEditor (JSON invalido al perder foco se ignora), SearchTab (cambiar escena/abrir asset/grafo solo warn). ChangeWorkbench aprueba ops Op 1...N sin cargarlas pese a existir get_pending_change_set_ops. ValidationCenter no incluye diagnosticos sprite/material/textura que ProblemsTab si muestra: contadores contradicen.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ninguna accion listada falla en silencio: toast/status visible con causa reutilizando patrones existentes
- [ ] #2 El workbench muestra etiquetas reales de las operaciones al expandir (get_pending_change_set_ops) antes de aprobar
- [ ] #3 ValidationCenter incluye los tres diagnosticos de sprite/material/textura y su contador coincide con ProblemsTab
- [ ] #4 Un load_schema fallido no abre un editor con schema vacio inventado ni puede pisar el schema real
<!-- AC:END -->
