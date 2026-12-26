---
id: TASK-537
title: >-
  Hacer multi-escena real: ambas escenas visibles, navegables y persistidas por
  separado
status: Done
assignee: []
created_date: '2026-12-26T20:38:02Z'
updated_date: '2026-12-26T21:07:36Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 537000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX en vivo (/tmp/ux-audit-1, shots 45/88/93): crear una segunda escena deja la primera inalcanzable (pestannas y Assets solo muestran la nueva; Ctrl+1 no vuelve) y guardar/recargar deja una sola escena o mezcla contenidos. placehold: save/load usa un unico project.json (useSceneHandlers). Capacidad multi-escena persistida no existe hoy: es trabajo de backend+frontend acotado a persistencia por escena y navegacion entre ellas.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear B guarda contenido independiente y ambas aparecen en pestannas y en Assets conmutables sin perder ninguna
- [x] #2 Recargar tras guardar conserva ambas escenas con su contenido separado (testigo E2E dos escenas)
- [x] #3 Cambiar de pestana con dirty sigue pidiendo resolucion (sin regresion de la guardia existente)
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre e508f63 (worker: testigo E2E dos escenas 1 passed, regresiones 493/504/444 verdes). El backend ya persistia N escenas; el defecto era la transicion provisional->registrada: crear la primera escena robaba 'current' y la de arranque desaparecia. Ahora crear no roba el foco provisional y Assets/puente conmutan reutilizando la guardia de TASK-504. Ctrl+numero no existia: no implementado, declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
