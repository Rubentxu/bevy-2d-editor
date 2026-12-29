---
id: TASK-285
title: Un único revision_of(payload) en model con canonicalización testeada
status: Done
assignee: []
created_date: '2026-12-24T15:44:05Z'
updated_date: '2026-12-25T09:19:35Z'
labels:
  - audit-2026-12
  - architecture
  - area:architecture
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-architecture.md
priority: low
type: task
ordinal: 285000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Baja 15: la regla de revisión SHA-256 se reimplementa por sitio con canonicalizaciones distintas — bytes almacenados (filesystem.rs:68), JSON del agregado (model rig_service rig_revision), y ad hoc en sandbox.rs:139, asset_factory.rs:481, generator.rs:1463, bin/editor-sdk-server.rs:760. Mismo nombre «revision», tres algoritmos (connascence de algoritmo/valor). Un único revision_of por tipo en editor-model con canonicalización documentada y tests de equivalencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Existe una sola implementación de revisión por tipo de payload en editor-model y los sitios ad hoc delegan en ella
- [x] #2 Tests de equivalencia: misma entrada → misma revisión en todos los llamantes; focales en verde
<!-- AC:END -->
