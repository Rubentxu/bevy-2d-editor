---
id: TASK-80
title: 'Puente ausente: auto-layer entero muerto y busqueda de entidades en silencio'
status: In Progress
assignee: []
created_date: '2026-12-13T17:17:41Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 80000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13: seis funciones llamadas por la GUI nunca se asignan a window en engine-bridge.ts (cinco de auto-layer en wasm_auto_layer.rs:23,65,126,164,205 y list_scene_entities en lib.rs:2147; tipos ya declarados en EditorGateway.ts:454-480). Sintomas: AutoLayerPanel todo falla con export not available y el banner stale nunca sale; SearchTab/useGlobalSearch traga el throw y devuelve silencio. El spec de auto-layer solo comprueba render.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Las seis funciones quedan asignadas a window siguiendo el patron existente del puente
- [ ] #2 E2E ejerce una operacion real de auto-layer (p. ej. add-rule/regenerate) y la busqueda de entidades por nombre devuelve resultados por UI
<!-- AC:END -->
