---
id: TASK-338
title: >-
  Autoría tipada en comandos y changesets: fin del string authorship y del
  default Human
status: In Progress
assignee: []
created_date: '2026-12-24T19:30:05Z'
updated_date: '2026-12-25T03:47:58Z'
labels:
  - audit-2026-12-r2
  - architecture
milestone: m-12
dependencies: []
references:
  - crates/editor-model/src/principal.rs
priority: medium
type: enhancement
ordinal: 338000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
CommandMetadata.authorship: String (crates/editor-model/src/command.rs:245) guarda «user», «agent:<id>» o «system», y operation_log.rs:185-190 reinterpreta el string por prefijo para deducir el origen (Human, Agent, Migration); un actor desconocido se atribuye a Human en silencio, borrando la procedencia del agente en la traza de auditoría. El mismo par origen/actor como strings está en session.rs:33, transaction.rs:228 y pending_change_set.rs:88. Principal existe y TASK-281 lo aplicó solo al servicio de rig.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 #1 CommandMetadata guarda Principal (o equivalente tipado) con serialización compatible con los proyectos existentes
- [ ] #2 #2 El origen se deriva del tipo, sin default: un actor no reconocido se rechaza o se marca como desconocido de forma explícita
- [ ] #3 #3 Los changesets recientes y las sumas de history usan el mismo tipo de autoría
<!-- AC:END -->
