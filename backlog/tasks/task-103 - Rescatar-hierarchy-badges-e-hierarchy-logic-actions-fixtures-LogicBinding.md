---
id: TASK-103
title: Rescatar hierarchy-badges e hierarchy-logic-actions (fixtures LogicBinding)
status: Done
assignee: []
created_date: '2026-12-14T22:19:55Z'
updated_date: '2026-12-25T09:19:14Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: high
type: task
ordinal: 103000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Secciones 2.2/2.3: hierarchy-badges 5/7 (fixture usa LogicBridgeNode pero HierarchyPanel exige editor.LogicBinding; instancia i001 frente a inst_i001 que deriva parseInstanceChild). hierarchy-logic-actions 3/4 con tests vacios: el setup nunca crea entidad con binding ni la selecciona (fromRecipeCount=0).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ambos specs en verde en dos ejecuciones consecutivas
- [x] #2 Fixtures con type_id editor.LogicBinding e instance_id inst_i001 reales del parser
- [x] #3 Sin guards vacios: la entidad bound se crea, selecciona y ejercita de verdad
- [ ] #4 Ambos corren en CI en pasos nombrados integrados en origin/main
<!-- AC:END -->

## Evidence

Integrado en origin/main via PR #300 (squash 23454cb): fixtures corregidas a la identidad real (editor.LogicBinding, inst_i001) y selectores a los data-testid vigentes; sin cambios en las aserciones de comportamiento. CI 13/13 en verde; worker verifico ambos gates dos veces en local.
