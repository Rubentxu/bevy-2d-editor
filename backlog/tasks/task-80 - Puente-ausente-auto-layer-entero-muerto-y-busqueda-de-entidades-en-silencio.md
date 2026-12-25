---
id: TASK-80
title: 'Puente ausente: auto-layer entero muerto y busqueda de entidades en silencio'
status: Done
assignee: []
created_date: '2026-12-13T17:17:41Z'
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
ordinal: 80000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13: seis funciones llamadas por la GUI nunca se asignan a window en engine-bridge.ts (cinco de auto-layer en wasm_auto_layer.rs:23,65,126,164,205 y list_scene_entities en lib.rs:2147; tipos ya declarados en EditorGateway.ts:454-480). Sintomas: AutoLayerPanel todo falla con export not available y el banner stale nunca sale; SearchTab/useGlobalSearch traga el throw y devuelve silencio. El spec de auto-layer solo comprueba render.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Las seis funciones quedan asignadas a window siguiendo el patron existente del puente
- [x] #2 E2E ejerce una operacion real de auto-layer (p. ej. add-rule/regenerate) y la busqueda de entidades por nombre devuelve resultados por UI
<!-- AC:END -->


## Notas de implementacion

- **Merge**: PR #276 squash (`a408528`) en `origin/main`. CI 13/13 tras rebase sobre el arreglo de foco de TASK-90 (#283). Spec dedicado task80 (3 passed: operacion real de auto-layer por puente y por UI, busqueda de entidades). Hallazgo: list_scene_entities devuelve Maps de serde_wasm_bindgen; el puente los convierte a objetos planos.
