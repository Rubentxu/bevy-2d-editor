---
id: TASK-156
title: Open Logic abre el grafo enlazado (no el selector de recetas)
status: In Progress
assignee: []
created_date: '2026-12-16T16:02:55Z'
updated_date: '2026-12-16T17:16:45Z'
labels:
  - ux
  - gui
  - logic
dependencies: []
priority: medium
ordinal: 156000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: F-11/P-08 (TASK-145): el boton 'Open Logic' de una fila abre 'Choose a Recipe' en vez del grafo ya enlazado a la entidad. Alcance solo destino (goldfish): si la entidad tiene grafo enlazado, Open Logic lo abre; el selector queda para cuando no hay ninguno. La zona de clic de la insignia queda fuera (sin evidencia de mis-click como defecto separado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Open Logic en entidad con binding abre SU grafo directamente
- [ ] #2 Sin binding, sigue ofreciendo elegir receta
- [ ] #3 Specs de hierarchy-logic en verde
<!-- AC:END -->
