---
id: TASK-306
title: Publicar el WASM en release con wasm-opt -Oz y presupuesto de tamaño en gate
status: Done
assignee: []
created_date: '2026-12-24T15:47:31Z'
updated_date: '2026-12-25T09:19:39Z'
labels:
  - audit-2026-12
  - performance
  - area:rust
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-security-perf.md
priority: high
type: task
ordinal: 306000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo ALTA de rendimiento: el WASM servido es build --dev (284 MB en frontend/src/wasm/editor_application_bg.wasm), no release optimizado, y `wasm-opt = false` (frontend/package.json:7; crates/editor-bevy/Cargo.toml:13). Cada usuario web descarga ese artefacto. Cambiar la construcción servida a release + wasm-opt -Oz y añadir presupuesto de tamaño al gate de inventario/pipelines para que no vuelva a crecer en silencio. Coordinar con la tubería de distribución existente (tools/wasm-build) en vez de crear otra.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El artefacto WASM servido es release optimizado con wasm-opt y su tamaño baja de forma medida y registrada
- [x] #2 Un presupuesto de tamaño en el gate falla si el WASM supera el umbral declarado
<!-- AC:END -->
