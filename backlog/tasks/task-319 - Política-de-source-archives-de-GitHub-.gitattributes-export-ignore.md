---
id: TASK-319
title: Política de source archives de GitHub (.gitattributes export-ignore)
status: Done
assignee: []
created_date: '2026-12-24T15:49:56Z'
updated_date: '2026-12-25T09:19:32Z'
labels:
  - distribution
  - git-hygiene
  - area:tooling
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
references:
  - docs/distribution-plan.md
priority: low
type: task
ordinal: 319000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
§10.9 del plan (opcional): GitHub genera automáticamente source archives (zip/tar.gz) por tag desde todo el árbol versionado. Valorar .gitattributes con export-ignore por ruta contrastada para podar su contenido en tags futuros sin ocultar código público ni historial (no reduce historial; no existe ajuste para esconder los enlaces). Nunca excluir runtime, licencias, wrappers o scripts requeridos por los paquetes.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La decisión queda registrada con la lista de rutas export-ignore justificadas una a una, o se rechaza con motivo
- [x] #2 Si se aplica, un git archive de prueba del tag contiene exactamente lo decidido y los paquetes de release no pierden ningún requerido
<!-- AC:END -->
