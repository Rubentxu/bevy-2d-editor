---
id: TASK-154
title: Enter confirma en campos del inspector (y nombre de entidad visible al crear)
status: Done
assignee: []
created_date: '2026-12-16T16:02:43Z'
updated_date: '2026-12-25T09:19:18Z'
labels:
  - ux
  - gui
  - inspector
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: low
type: task
ordinal: 154000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: informe SS5.7/SS5.8 (goldfish CORREGIR bajo): Enter en campos numericos/texto del Inspector no confirma el valor; y una entidad recien creada sin componentes es invisible en el lienzo sin marca que lo explique. Alcance minimo: Enter commitea el campo como lo hace blur; al crear entidad se senala su posicion o se marca 'sin componentes' en jerarquia/inspector hasta que tenga algo visible.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Enter en un campo del Inspector aplica el valor igual que salir del campo
- [ ] #2 La entidad recien creada es localizable (marca visual o texto 'sin componentes')
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado f30e856 (commit directo en main, checkout compartido) + cableado PipelineK: Enter confirma en editores Vec2/Color/Number/String/JSON, MaterialNumberField y SpriteAssetField (helper commitOnEnterBlur reutilizando commitIfChanged); stopPropagation donde Enter ya confirmaba. Spec task154-inspector-enter verde SOLO (1 passed; pre-fix reproducido: Enter no confirmaba). Captura /tmp/ux-fix-154/02 verificada (x=42 tras Enter, Play inactivo). AC2: mensaje 'No components yet...' con data-testid entity-no-components (via Inspector; marca en lienzo/jerarquia fuera de whitelist, declarada). Quirk preexistente de decimales en input controlado documentado en la spec.
<!-- SECTION:NOTES:END -->
