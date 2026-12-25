---
id: TASK-346
title: 'Capa de guía sincronizada con el código: docs rancias, tablero y manifiesto'
status: In Progress
assignee: []
created_date: '2026-12-24T19:31:34Z'
updated_date: '2026-12-25T09:13:18Z'
labels:
  - audit-2026-12-r2
  - docs
milestone: m-12
dependencies: []
references:
  - USER_GUIDE.md
priority: low
type: docs
ordinal: 346000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Un recién llegado tropieza con guías que mienten: 69 referencias al crate inexistente editor-core en código de producción (editor-application/src/lib.rs:104, session.rs:126 y 519, ai-proxy/src/openai/function_calling.rs:9 y 29); USER_GUIDE.md:266 manda a cd crates/editor-core; los comentarios de full.pipeline.kts:1 y contracts.pipeline.kts:12 prometen una CI remota que no existe (no hay .github/workflows); AGENTS.md (raíz, sin trackear) afirma al menos 5 cosas falsas (CERTIFICATIONS.md, UAT-MATRIX.md, recetas e2e-run y gradlew inexistentes); permissions.yaml no lo lee ningún código; crates/editor-bevy/Cargo.toml:13 conserva wasm-opt = false. En el tablero: 276 de 323 tareas no tienen hito (los 11 hitos solo cubren TASK-1 a 47), type solo está puesto en 1 tarea y las etiquetas mezclan oleada (agent-first, r2), dimensión (ux, tests) y clase (delivery:core). En Cargo.toml, version dentro de [workspace] es una clave ignorada: cargo avisa «unused manifest key: workspace.version» en cada invocación.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 #1 Cero referencias a editor-core y a la CI remota inexistente en código, justfile y guías; permissions.yaml y wasm-opt = false eliminados o con consumidor
- [ ] #2 #2 AGENTS.md trackeado y con cada afirmación comprobada, o retirado
- [ ] #3 #3 Toda tarea del tablero tiene hito (o «sin hito» deliberado), type y etiquetas de tres ejes: área, clase de trabajo y oleada
- [ ] #4 #4 Los crates heredan la versión de [workspace.package] y cargo no emite «unused manifest key»
<!-- AC:END -->
