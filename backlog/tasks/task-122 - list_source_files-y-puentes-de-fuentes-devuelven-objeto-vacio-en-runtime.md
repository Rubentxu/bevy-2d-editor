---
id: TASK-122
title: list_source_files y puentes de fuentes devuelven objeto vacio en runtime
status: In Progress
assignee: []
created_date: '2026-12-15T16:22:24Z'
labels:
  - ux
  - gui
  - tests
dependencies: []
priority: high
ordinal: 122000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Bug de producto detectado durante TASK-110: los puentes WASM de archivos fuente (list_source_files en crates/editor-bevy/src/lib.rs:1313 y hermanos) devuelven {} vacio en runtime en vez de {ok:true, value:[...]}. El spec perf-project-source-listing no puede verificar el conteo de fuentes (queda ? sin medir, comentario marcado para fortalecer la asercion cuando el envelope round-trip). Sospecha inicial sin confirmar: serde_wasm_bindgen::to_value sobre serde_json::Value, o js_list_files devolviendo lista vacia siempre. Investigar causa raiz con reproduccion en navegador real antes de tocar codigo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Existe reproduccion determinista (spec o sonda) que muestra el retorno {} con fuentes .rs presentes en OPFS sources/
- [ ] #2 Tras el fix, list_source_files devuelve {ok:true, value:[...]} con las entradas reales y el conteo es verificable
- [ ] #3 perf-project-source-listing.spec.ts aserta el conteo real de fuentes (sin el comentario de limitacion)
- [ ] #4 Tests del crate editor-bevy y e2e afectados en verde; sin regresion en el resto de puentes OpfsResult
<!-- AC:END -->


## Estado (2026-12-15)

Fix integrado en main local (`71bccab` envelopes JSON-string en los cinco puentes de fuentes + ids relativos a `sources/`; `a9e3c35` sonda de contrato y conteo real 200 en el spec de listing; `661a4ec` step bloqueante del contrato). Causa raiz confirmada: `serde_wasm_bindgen::to_value` sobre `serde_json::Value` devolvia un Map vacio en JS. Pendiente: verde de la corrida consolidada en curso y push; el cierre se marca entonces.
