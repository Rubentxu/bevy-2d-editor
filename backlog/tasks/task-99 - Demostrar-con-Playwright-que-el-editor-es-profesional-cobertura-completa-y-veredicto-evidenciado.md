---
id: TASK-99
title: >-
  Demostrar con Playwright que el editor es profesional: cobertura completa y
  veredicto evidenciado
status: In Progress
assignee: []
created_date: '2026-12-14T21:40:23Z'
labels:
  - ux
  - gui
  - tests
dependencies: []
priority: high
ordinal: 99000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Mision del goal activo: producir la evidencia completa que permita afirmar con honestidad que el editor es profesional, digno de admiracion y con un UX logrado, o declarar los huecos exactos. Regla del operador (2026-12-14): TODO el trabajo queda definido en Backlog como tareas con AC antes de ejecutarse; nada se implementa sin su tarea. Primera entrega: inventario de cobertura (161 specs mapeados a CI/configs, rotos conocidos clasificados ejecutandolos, auditoria de patrones flake por clase, superficies sin cubrir). De ese inventario nacen las tareas hijas (rescates/borrados, endurecimiento, recorridos ausentes, residuos) antes de cualquier implementacion. Estado de partida: 161 specs en frontend/tests, 45 pasos Playwright en CI, backlog sin abiertas, re-walk UX3 en verde. Huecos conocidos: auto-layer, hierarchy-badges, hierarchy-logic-actions, ai-panel-v2, onboarding-no-duplicate, menu-visibility, keyboard-shortcuts, delete-key fuera/roto en CI; sesion humana TASK-42 NOT_RUN; residuos Escape-Inspector, undo/dirty de pintado, clic en TileCanvas, Auto/IntGrid sin ruta GUI.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El 100% de los specs existentes corre en CI o fue borrado con justificacion registrada en su tarea
- [ ] #2 Cada recorrido principal tiene gate Playwright verde determinista en ejecuciones repetidas sobre la misma revision
- [ ] #3 El inventario de recorridos no tiene superficies sin cubrir
- [ ] #4 Accesibilidad verificada por teclado completo y axe sin violaciones criticas fuera de deuda confesada
- [ ] #5 Revision visual de capturas por recorrido sin defectos abiertos
- [ ] #6 Backlog sin tareas abiertas y residuos corregidos o fuera del alcance declarado
- [ ] #7 Re-walk independiente final con cero fricciones demostradas; veredicto afirmativo solo con las 7 evidencias
<!-- AC:END -->
