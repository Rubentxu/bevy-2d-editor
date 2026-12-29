---
id: TASK-280
title: >-
  Núcleo único de playtest_propose_correction en playtest.rs (MCP y SDK como
  envoltorios)
status: Done
assignee: []
created_date: '2026-12-24T15:43:24Z'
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
ordinal: 280000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Media 6: playtest_propose_correction está duplicado casi literal en MCP (bin/editor-mcp-server.rs:695, ~114 líneas) y SDK (bin/editor-sdk-server.rs:828, ~101 líneas): decoding de args, límite de bytes, replay y diagnóstico divergirán en silencio (connascence de algoritmo/nombre). Extraer el núcleo a crates/editor-application/src/playtest.rs devolviendo un outcome tipado; cada binario queda como envoltorio fino (decodificar → núcleo → codificar).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La lógica de propose_correction vive una sola vez en playtest.rs y ambos binarios delegan en ella
- [x] #2 Los tests focales de playtest y de ambos servidores (stdio/SDK) pasan sin cambios de comportamiento observable
<!-- AC:END -->
