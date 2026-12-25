---
id: TASK-76
title: export_code devuelve un Map y el modal de exportacion nunca muestra el codigo
status: Done
assignee: []
created_date: '2026-12-13T12:02:04Z'
updated_date: '2026-12-25T09:19:12Z'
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
ordinal: 76000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo de TASK-70 con evidencia E2E: export_code devuelve un Map JS ([object Map], sin .source), asi que el textarea del modal de exportacion esta siempre vacio en el commit base. Afecta a la carga de datos del modal (servicio code-export / forma del retorno del bridge), no al handler de copiar. Relacionado con TASK-71 (modal de exportacion accesible y avisos navegables): sin este arreglo el modal no puede mostrar codigo ni avisos reales.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Al exportar una escena, el modal muestra el codigo generado en el textarea (no vacio)
- [x] #2 La forma del retorno de export_code esta tipada y cubierta por un test o spec que lee .source
- [x] #3 Los avisos de exportacion con entity_stable_id llegan al modal (reutilizable por TASK-71)
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-76)**: causa raiz en el unico punto donde se perdia la forma: export_code en crates/editor-bevy/src/lib.rs serializaba {source, warnings} con serde_wasm_bindgen::to_value, que materializa un Map JS sin propiedades legibles (mismo fallo ya documentado en ese fichero para get_texture_profile). Ahora devuelve string JSON (patron dominante del fichero) y el servicio code-export.ts es el unico punto de conversion: JSON.parse, validacion de forma con error explicito y avisos normalizados tipados. Sin tocar code_export.rs ni el formato generado; el modal ya leia .source bien.
- **Evidencia**: spec task76 verde por UI real (escena sembrada Hero76/Sidekick76/mystery.Bar: puente devuelve string con .source derivado de la escena y aviso entity_stable_id t76-hero; modal por File -> Export Rust muestra codigo y avisos); cargo test -p editor-bevy export 63 passed; wasm-pack build verde; tsc/eslint/prettier limpios. CI 13/13 en PR #270 (flake F7 de TASK-42 en el primer intento, ajena; verde al relanzar solo ese job).
- **Residuales**: la navegacion de avisos a la entidad es TASK-71; incidencia de entorno documentada en el PR (glue WASM cacheado sin rebuild), no del cambio.
- **Merge**: PR #270 squash (`c2acce8`) en `origin/main`.
