---
id: TASK-86
title: 'Apply-Back muerto en tres capas: cablearlo de verdad o retirar la superficie'
status: In Progress
assignee: []
created_date: '2026-12-13T17:18:23Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 86000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13: ApplyBackPanel no esta montado en ningun sitio; sus tres puentes (get_runtime_deltas_wasm, create_apply_back_change_set_wasm, scene_submit_change_set) no existen en engine-bridge.ts; y el contrato esta roto: el panel pasa ids como JSON pero el backend firma rationale:&str y usa todo el buffer, con ops en forma legacy UpdateComponent en vez de SetComponentField. El flujo disenado (ADR-0050/0042) es tocar valores en Play y aplicarlos al salir.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Opcion cableada: Play, tocar un valor, Apply-Back genera ChangeSet visible en Workbench y al aprobar cambia el documento (E2E), con seleccion honesta (sin aplicar todo el buffer por sorpresa)
- [ ] #2 Opcion retirada: panel, tipos gateway y referencias eliminados sin dejar superficies muertas, con el repo en verde
- [ ] #3 La opcion elegida queda documentada en la tarea con la evidencia que la justifica
<!-- AC:END -->
