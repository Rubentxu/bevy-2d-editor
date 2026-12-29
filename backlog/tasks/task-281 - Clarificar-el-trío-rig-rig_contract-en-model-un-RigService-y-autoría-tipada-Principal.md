---
id: TASK-281
title: >-
  Clarificar el trío rig: rig_contract en model, un RigService y autoría tipada
  Principal
status: Done
assignee: []
created_date: '2026-12-24T15:43:32Z'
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
ordinal: 281000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos Media 7 y Baja 17: rig_service existe en model (contrato+revisión, editor-model/src/rig_service.rs:1) y en application (orquestación, editor-application/src/rig_service.rs:166), rig_authoring persiste y rig_studio es estado+edits puros: «Service» denota dos cosas (connascence de nombre/significado). Además el servicio guarda authorship: String libre ("user", "agent:…", rig_service.rs:167,173; rig_authoring.rs:68) duplicando el tipo Principal existente (editor-model/src/principal.rs). Renombrar el de model a rig_contract, un solo RigService dueño también de la persistencia, y RigService::new(Principal) eliminando el string libre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 No existen dos módulos llamados rig_service: el contrato del modelo se llama rig_contract y hay un único RigService
- [x] #2 La autoría usa el tipo Principal en toda la ruta rig (sin strings "user"/"agent:…" ad hoc) y los tests focales rig pasan
<!-- AC:END -->
