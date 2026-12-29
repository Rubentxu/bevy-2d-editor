---
id: TASK-324
title: Añadir la sección v0.110.12 al CHANGELOG y dejar docs-check en verde
status: Done
assignee: []
created_date: '2026-12-24T17:10:22Z'
updated_date: '2026-12-25T09:19:42Z'
labels:
  - audit-2026-12
  - docs
  - area:docs
  - clase:docs
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/distribution-plan.md
priority: high
type: docs
ordinal: 324000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Detectado al verificar TASK-323: npm run check de tools/docs-check sale 1 porque CHANGELOG.md no tiene sección para el tag más alto v0.110.12 (la última es v0.110.11). Es preexistente a TASK-323 (reproducido contra HEAD sin sus cambios) pero ahora el stage docs-check del gate full ejecuta npm run check + npm test y quedaría rojo por este hueco. Añadir la sección ## v0.110.12 siguiendo el formato existente del fichero, con contenido factual de esta release: primera release con assets precompilados descargables (tarball nativo con 8 herramientas, bundle web WASM release y SHA256SUMS, verificados por descarga remota), consolidación Creative Composition CC01-CC12 (TASK-263..274) y pipeline de release PipelineK sin GitHub Actions. Sin inventar fechas ni garantías no verificadas.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 CHANGELOG.md contiene una sección ## v0.110.12 con el formato del fichero y contenido factual de la release
- [x] #2 npm run check y npm test de tools/docs-check salen 0 en este entorno
<!-- AC:END -->
