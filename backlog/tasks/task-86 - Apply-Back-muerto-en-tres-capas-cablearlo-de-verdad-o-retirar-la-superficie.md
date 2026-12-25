---
id: TASK-86
title: 'Apply-Back muerto en tres capas: cablearlo de verdad o retirar la superficie'
status: Done
assignee: []
created_date: '2026-12-13T17:18:23Z'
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
ordinal: 86000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13: ApplyBackPanel no esta montado en ningun sitio; sus tres puentes (get_runtime_deltas_wasm, create_apply_back_change_set_wasm, scene_submit_change_set) no existen en engine-bridge.ts; y el contrato esta roto: el panel pasa ids como JSON pero el backend firma rationale:&str y usa todo el buffer, con ops en forma legacy UpdateComponent en vez de SetComponentField. El flujo disenado (ADR-0050/0042) es tocar valores en Play y aplicarlos al salir.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Opcion cableada: Play, tocar un valor, Apply-Back genera ChangeSet visible en Workbench y al aprobar cambia el documento (E2E), con seleccion honesta (sin aplicar todo el buffer por sorpresa)
- [x] #2 Opcion retirada: panel, tipos gateway y referencias eliminados sin dejar superficies muertas, con el repo en verde
- [x] #3 La opcion elegida queda documentada en la tarea con la evidencia que la justifica
<!-- AC:END -->


## Notas de implementacion

- **Decision y evidencia (TASK-86, via B retirada)**: el panel no estaba montado en ningun sitio y sin CSS; engine-bridge nunca asigno get_runtime_deltas_wasm/create_apply_back_change_set_wasm/scene_submit_change_set (el Workbench real usa nombres planos submit_pending_change_set/get_pending_change_sets/get_pending_change_set_ops); el contrato Rust estaba roto en tres puntos (firma rationale:&str que consume todo el buffer sin filtrar elegibles; ops legacy UpdateComponent imposibles de parsear por la aprobacion que deserializa Command con tag type; el panel resometia el id por un puente inexistente). Cablear no produce un recorrido de usuario demostrable: baselines y deltas solo se capturan para instancias colocadas, todos los schemas builtin llevan apply_back=Never y la elegibilidad exige politica distinta, la superficie TS de schemas no tiene campo de politica ni control en el panel de autoria, y RuntimePreviewInspector no tiene inputs para tocar valores en Play. El backend (buffer, deltas, exports wasm y tests) queda como capacidad dormida validada por editor-wasm; resucitar el flujo exige antes UI de politica por schema y edicion en Play.
- **Cambios**: borrado ApplyBackPanel.tsx (289 lineas); tipos get_runtime_deltas_wasm/create_apply_back_change_set_wasm/get_tunable_baselines_wasm eliminados de EditorGateway (cero usos fuera del panel); los tipos scene_* se conservan para el Workbench generico. Spec task86 de ausencia (panel y puentes inexistentes, Workbench vecino intacto) y gate dedicado.
- **Evidencia**: spec task86 (1 passed); regresion workbench de TASK-84 focalizada (1 passed, etiquetas reales intactas); tsc/eslint/prettier limpios; archcheck all assertions pass.
- **Merge**: PR #286 squash (`f56656a`) en `origin/main`, CI 13/13.
