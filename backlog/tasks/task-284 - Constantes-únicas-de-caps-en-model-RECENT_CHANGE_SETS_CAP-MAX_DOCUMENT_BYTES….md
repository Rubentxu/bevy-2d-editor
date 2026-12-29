---
id: TASK-284
title: >-
  Constantes únicas de caps en model (RECENT_CHANGE_SETS_CAP,
  MAX_DOCUMENT_BYTES…)
status: Done
assignee: []
created_date: '2026-12-24T15:43:57Z'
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
ordinal: 284000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Baja 13: caps repetidas sin constante única — el 50 de recent-change-sets vive solo en prosa (editor-model/src/session_port.rs:71,90; editor-application/src/session.rs:150), el 64 en dos constantes (logic_activation.rs:24 vs application/runtime_delta.rs:25) y el 1 MiB en cinco constantes con distinto nombre (bin/editor-mcp-server.rs:116, asset_factory.rs:97, sandbox.rs:74, generator.rs:113, bin/editor-code-mode.rs:136,145). Connascence de valor. Definir constantes únicas en editor-model y reutilizarlas en todos los sitios.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cada cap tiene una única constante en editor-model y los sitios anteriores la reutilizan (grep sin literales duplicados)
- [x] #2 Los tests focales afectados pasan; ningún valor cambia de comportamiento
<!-- AC:END -->
