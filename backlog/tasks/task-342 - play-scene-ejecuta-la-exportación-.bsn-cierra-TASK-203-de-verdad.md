---
id: TASK-342
title: play-scene ejecuta la exportación .bsn (cierra TASK-203 de verdad)
status: In Progress
assignee: []
created_date: '2026-12-24T19:30:49Z'
updated_date: '2026-12-25T03:18:12Z'
labels:
  - audit-2026-12-r2
  - architecture
milestone: m-12
dependencies: []
references:
  - crates/examples-bevy-harness/src/bin/play-scene.rs
priority: medium
type: feature
ordinal: 342000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
TASK-203 está en Done con sus 6 criterios sin marcar. Las reglas de partida (win, lose, score, restart) sí viven en crates/gameplay-runtime/src/match_state.rs, pero ningún comando de producto carga la exportación .bsn de Forest Adventure: play-scene solo acepta --scene <scene.json> (crates/examples-bevy-harness/src/bin/play-scene.rs:150) y la exportación solo se ejecuta dentro de un test mediante include! (crates/editor-application/tests/forest_adventure.rs:78, 188). parse_bsn_text y scene_asset_from_bsn_ir no tienen llamador en ningún binario.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 #1 play-scene --bsn <archivo.bsn> --inputs … completa una partida hasta WIN con exit code 0, sin código de test
- [ ] #2 #2 Derrota y restart se ejecutan desde la exportación con los códigos documentados
- [ ] #3 #3 Un test de producto (sin include!) lo cubre y DEFECTS.md se actualiza con la evidencia
<!-- AC:END -->
