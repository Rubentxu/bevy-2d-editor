---
id: TASK-283
title: 'Cerrar la fuga application→editor-bevy: build_document_app al adaptador Bevy'
status: Done
assignee: []
created_date: '2026-12-24T15:43:48Z'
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
priority: medium
type: task
ordinal: 283000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Media 12: editor-application, descrito «sin Bevy», depende de editor-bevy+bevy en nativo (crates/editor-application/Cargo.toml) y construye un bevy::App desde playtest (playtest.rs:56,317). Fuga de capa (connascence de ejecución). Mover build_document_app al adaptador Bevy; editor-application define el puerto, no el App. La dirección model→protocol→application→wasm/bevy debe quedar limpia en manifests.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 editor-application ya no depende de bevy ni de editor-bevy (Cargo.toml limpio) y el App se construye en el adaptador
- [x] #2 playtest y rig focales pasan tras el movimiento, sin cambio de comportamiento observable
<!-- AC:END -->
