---
id: TASK-122
title: list_source_files y puentes de fuentes devuelven objeto vacio en runtime
status: Done
assignee: []
created_date: '2026-12-15T16:22:24Z'
updated_date: '2026-12-25T09:19:16Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 122000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Bug de producto detectado durante TASK-110: los puentes WASM de archivos fuente (list_source_files en crates/editor-bevy/src/lib.rs:1313 y hermanos) devuelven {} vacio en runtime en vez de {ok:true, value:[...]}. El spec perf-project-source-listing no puede verificar el conteo de fuentes (queda ? sin medir, comentario marcado para fortalecer la asercion cuando el envelope round-trip). Sospecha inicial sin confirmar: serde_wasm_bindgen::to_value sobre serde_json::Value, o js_list_files devolviendo lista vacia siempre. Investigar causa raiz con reproduccion en navegador real antes de tocar codigo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Existe reproduccion determinista (spec o sonda) que muestra el retorno {} con fuentes .rs presentes en OPFS sources/
- [x] #2 Tras el fix, list_source_files devuelve {ok:true, value:[...]} con las entradas reales y el conteo es verificable
- [x] #3 perf-project-source-listing.spec.ts aserta el conteo real de fuentes (sin el comentario de limitacion)
- [x] #4 Tests del crate editor-bevy y e2e afectados en verde; sin regresion en el resto de puentes OpfsResult
<!-- AC:END -->

## Cierre (2026-12-15)

Causa raiz confirmada con sonda: serde_wasm_bindgen::to_value sobre serde_json::Value devolvia un Map JS vacio en los cinco puentes de fuentes. Fix: envelopes JSON-string como los puentes de assets + ids relativos a sources/. Sonda de contrato nueva (perf-source-bridge-envelope) cableada como step bloqueante; listing de 200 aserta conteo real exacto.

Evidencia: corrida PipelineK completa local SUCCESS sobre `5549200` (run `51c306b1-3d07-43c5-8fef-91c1a03291c7`, FULL_EXIT=0) tras dos intentos fallidos solo por contencion de otra sesion en esta maquina compartida (runs sellados ajenos; cada config afectada verde en aislamiento). Integracion por cherry-pick desde las ramas de worker; el codigo llego a origin/main con los pushes de backlog en la misma cadena y el gate verde lo valida sobre la revision exacta pusheada.
