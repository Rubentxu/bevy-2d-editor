---
id: TASK-282
title: Partir EditorSession (God aggregate) en puertos por sub-estado
status: Done
assignee: []
created_date: '2026-12-24T15:43:40Z'
updated_date: '2026-12-25T09:19:34Z'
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
priority: medium
type: task
ordinal: 282000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Media 10: EditorSession es un God aggregate de ~18 campos (editor-application/src/session.rs:505-548: 4 mapas por path + active_* duplicando el foco + 3 registros) y EditorSessionPort es un pass-through poco profundo que devuelve &mut a sus internos (editor-model/src/session_port.rs:39-140). Partir en puertos por sub-estado (scene/asset/logic/runtime) y derivar active_* del mapa en vez de almacenarlo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 EditorSession ya no almacena foco duplicado: active_* se deriva del mapa de documentos
- [x] #2 Los consumidores usan puertos por sub-estado y los tests focales de sesión/editor-application pasan
<!-- AC:END -->
