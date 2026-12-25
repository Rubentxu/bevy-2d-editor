---
id: TASK-94
title: 'Renombrar un clip existente es imposible: sin capacidad en GUI ni en backend'
status: Done
assignee: []
created_date: '2026-12-14T11:26:04Z'
updated_date: '2026-12-25T09:19:14Z'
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
ordinal: 94000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX ciclo 3 (A1/F3): no existe renombrado de clip de animacion en la GUI ni capacidad dedicada en backend/modelo. El campo New clip name solo crea (duplica y deja huerfano el viejo); en cambio los marcadores de la misma seccion si se renombran. El usuario que creo un clip con un nombre provisional no puede corregirlo sin recrearlo y perder/reconfigurar marcadores.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Desde la GUI se puede renombrar un clip existente y el nuevo nombre se ve en la lista tras guardar/recargar
- [x] #2 Renombrar no pierde marcadores ni ajustes del clip y los bindings por nombre quedan actualizados o avisados honestamente
- [x] #3 Si el nombre ya existe, la UI muestra un error visible y no crea duplicados silenciosos
<!-- AC:END -->


## Notas de implementacion

- **Diseno**: los clips se identifican solo por nombre y viven en `extension_data["animation_clips"]` a nivel de escena. Crear/borrar/vincular nunca fueron comandos del OperationLog (mutaciones directas con mark_dirty, sin undo; verificado en DeleteClip de TASK-82), asi que el renombrado espeja ese patron: metodo de modelo `rename_animation_clip` (analogo a `remove_animation_clip`, Result para vacio/duplicado/ausente, Ok(false) si el nombre no cambia) + export WASM espejo de `delete_animation_clip`. En consecuencia el renombrado no es deshacible con Undo, igual que crear/borrar hoy; asset_operation_log.rs intacto.
- **Referencias por nombre**: los Sprite2D.clip de entidades y overrides de instancias de la misma escena se actualizan en la misma mutacion y se reportan (linked_entities/linked_instances). Los nodos actuator.set_animation de logica son assets separados: no se reescriben; el export cuenta los del grafo cargado y la UI avisa si quedan referencias al nombre viejo (limitacion: grafos no cargados no detectados, coherente con delete).
- **GUI**: fila Rename bound clip en AnimationClipSection (clip-rename-input/clip-rename-btn, patron draft de marcadores), validacion cliente (vacio/mismo nombre/tomado -> error visible en clip-status sin tocar el puente) y puente window.rename_animation_clip en engine-bridge.ts.
- **Evidencia**: cargo test -p editor-model animation_clip 21 passed (3 nuevos); cargo check editor-bevy OK; spec task94 1 passed (crear walk -> renombrar run -> guardar -> recargar -> run con 4 frames y marcadores intactos; duplicado rechazado con error visible); regresiones task82 y task66 1 passed c/u sin tocar specs; tsc/eslint/prettier limpios. CI: primer intento fallo Check formatting (rustfmt en preview_runtime.rs; corregido y re-subido) y el segundo el flake F7/TASK-42, con re-run (--failed) en verde completo.
- **Merge**: PR #290 squash (`f342d3a`) en `origin/main`.
