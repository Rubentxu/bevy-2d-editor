---
id: TASK-451
title: >-
  Warning de React duplicate key editor.Sprite2D al enlazar un Logic Binding en
  el inspector
status: In Progress
assignee: []
created_date: '2026-12-26T00:56:09Z'
updated_date: '2026-12-26T01:16:02Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: high
type: bug
ordinal: 451000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-26): al anadir un Logic Binding desde el inspector, la consola registra dos errores rojos: Encountered two children with the same key, 'editor.Sprite2D'. Keys should be unique. La lista de componentes renderiza el editor.Sprite2D dos veces sin key unica cuando monta LogicBindingSection. Puede provocar duplicados/omisiones de render. Registro E-017.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Anadir un Logic Binding no produce warnings en consola
- [ ] #2 La lista de componentes mantiene keys unicas con y sin seccion de logica
<!-- AC:END -->
