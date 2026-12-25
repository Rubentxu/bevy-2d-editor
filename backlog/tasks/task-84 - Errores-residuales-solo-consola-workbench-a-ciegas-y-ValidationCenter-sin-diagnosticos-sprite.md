---
id: TASK-84
title: >-
  Errores residuales solo-consola, workbench a ciegas y ValidationCenter sin
  diagnosticos sprite
status: Done
assignee: []
created_date: '2026-12-13T17:18:06Z'
updated_date: '2026-12-25T09:19:13Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 84000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13, patron TASK-70 residual: catches solo-consola en TilesetPanel (cargar/crear/pintar/borrar), InspectorPanel (quitar instancia, reemplazar asset, revert/undo-revert override), LogicBindingSection instancias (bind/unbind/field-override), AddComponentButton (lista de schemas vacia sin explicacion; editor que abre schema fabricado vacio tras fallar load_schema y podria pisar el real al guardar), JsonEditor (JSON invalido al perder foco se ignora), SearchTab (cambiar escena/abrir asset/grafo solo warn). ChangeWorkbench aprueba ops Op 1...N sin cargarlas pese a existir get_pending_change_set_ops. ValidationCenter no incluye diagnosticos sprite/material/textura que ProblemsTab si muestra: contadores contradicen.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ninguna accion listada falla en silencio: toast/status visible con causa reutilizando patrones existentes
- [x] #2 El workbench muestra etiquetas reales de las operaciones al expandir (get_pending_change_set_ops) antes de aprobar
- [x] #3 ValidationCenter incluye los tres diagnosticos de sprite/material/textura y su contador coincide con ProblemsTab
- [x] #4 Un load_schema fallido no abre un editor con schema vacio inventado ni puede pisar el schema real
<!-- AC:END -->


## Notas de implementacion

- **Cierre (2026-12-14, TASK-84)**: errores visibles con el patron TASK-70 (useToasts + toast-error) en los catches inventariados: TilesetPanel (load/create/paint/delete), InspectorPanel (remove/replace/revert/undo-revert; en undo-revert fallido ya no se limpia lastReverted), LogicBindingSection en instancias (bind/unbind/field-override; el mapa del padre solo cambia tras exito), SearchTab (escena/asset/grafo), JsonEditor (alerta inline, sin commitear el borrador). AddComponentButton: error visible de carga de schemas en el dropdown; un load_schema fallido ya no abre editor con schema vacio inventado (el editor nunca se abre: nada que guardar puede pisar el real). Workbench: etiquetas reales desde get_pending_change_set_ops al expandir (loading/error visibles). ValidationCenter: getSpriteIssues con el mismo mapeo que ProblemsTab, contadores coincidentes (4=4 E2E). Sin E2E propio en tileset create/paint/delete, inspector remove/replace/revert, logic-binding ni search scene-switch/logic-graph (mismo patron probado por las familias ejercitadas; declarado en la spec).
- **Regresiones reales detectadas en CI y corregidas en la rama**: (1) allowlist de window-surface-fitness sin la entrada components/ChangeWorkbenchPanel.tsx (anadida; el bridge-call es el patron sancionado); (2) useToasts() lanzando sin ToastProvider en montajes standalone rompia el harness de TASK-32 via InspectorPanel/AddComponentButton/LogicBindingSection/TilesetPanel/SearchTab -> nueva variante useToastsOptional null-safe en frontend/src/hooks/useToasts.tsx, usada por esos cinco componentes (comportamiento identico bajo provider). Verificado en local: task32, fitness y task84 en verde, tsc/eslint limpios.
- **Merge**: PR #285 squash (`0bdd621`) en `origin/main`, CI 13/13 (incluye reruns por flakes TASK-42 clase F3/F7 ajenos y un fallo de infraestructura apt 403 en el reinstall de dependencias).
