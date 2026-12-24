---
id: TASK-307
title: 'Preview de rig sin clon profundo por frame: comparar por token de revisión'
status: In Progress
assignee: []
created_date: '2026-12-24T15:47:39Z'
updated_date: '2026-12-24T17:41:52Z'
labels:
  - audit-2026-12
  - performance
dependencies: []
references:
  - docs/audit-2026-12-security-perf.md
priority: medium
ordinal: 307000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Media: en la preview de rig, snapshot_active_doc() clona el documento antes de llamar a sync_rig_studio (crates/editor-bevy/src/rig_runtime.rs:1050 y :75; scene_session.rs:258), anulando en la práctica el guard de coste de TASK-270 — el propio módulo lo reconoce. Comparar por token de revisión y acceder por referencia sin clonar el documento por frame.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El camino por frame no clona el documento completo (revisión por token + referencia)
- [ ] #2 rig focales en verde y coste por frame medido antes/después registrado en la tarea
<!-- AC:END -->
