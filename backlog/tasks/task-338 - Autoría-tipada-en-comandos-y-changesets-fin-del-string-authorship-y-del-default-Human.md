---
id: TASK-338
title: >-
  Autoría tipada en comandos y changesets: fin del string authorship y del
  default Human
status: Done
assignee: []
created_date: '2026-12-24T19:30:05Z'
updated_date: '2026-12-25T09:19:47Z'
labels:
  - audit-2026-12-r2
  - architecture
  - area:architecture
  - clase:enhancement
  - oleada:audit-r2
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
- [x] #1 #1 CommandMetadata guarda Principal (o equivalente tipado) con serialización compatible con los proyectos existentes
- [x] #2 #2 El origen se deriva del tipo, sin default: un actor no reconocido se rechaza o se marca como desconocido de forma explícita
- [x] #3 #3 Los changesets recientes y las sumas de history usan el mismo tipo de autoría
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Verificado por supervision: editor-model lib 655 passed. Principal::Unknown nunca deriva Human; serde byte-identico a las formas viejas (sumas estables probadas a nivel de bytes). Sin migrar clasificados: DTO ai-proxy (sin dependencia de model), payload ProposalError::InvalidActor, pasos playground serializados (convertidos en borde)
<!-- SECTION:FINAL_SUMMARY:END -->
