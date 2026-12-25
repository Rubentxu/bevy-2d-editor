---
id: TASK-351
title: El usuario no puede colocar instancias de rig desde la GUI
status: Done
assignee: []
created_date: '2026-12-24T19:33:06Z'
updated_date: '2026-12-25T09:19:50Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 351000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
rig.add_instance, rig.select_instance y rig.set_instance_bone_rotation no tienen superficie Gui declarada (inventory.rs:933, hueco reconocido en :820) y RigStudioPanel solo llama a rig_studio de huesos/clips (RigStudioPanel.tsx:115), nunca a instancias: el usuario no puede poner un rig en la escena desde la interfaz aunque el backend lo soporta. Verificar primero si existe puente WASM para instancias; si existe, añadir la superficie mínima (añadir instancia desde el estudio, seleccionarla, rotar hueso) con el patrón de selección existente; si no existe, registrar el hueco de puente como parte del entregable con su evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Desde la GUI se puede añadir una instancia de rig a la escena y verla en jerarquía y lienzo
- [x] #2 Seleccionar la instancia y rotar un hueso desde la GUI surte efecto visible en la preview
- [ ] #3 Si el puente WASM no existe, queda registrado el hueco exacto (función ausente) y la UI lo declara en vez de omitirlo
<!-- AC:END -->
