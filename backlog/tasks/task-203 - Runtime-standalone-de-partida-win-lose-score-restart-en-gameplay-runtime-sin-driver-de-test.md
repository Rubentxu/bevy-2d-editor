---
id: TASK-203
title: >-
  Runtime standalone de partida: win/lose/score/restart en gameplay-runtime sin
  driver de test
status: Done
assignee: []
created_date: '2026-12-23T20:40:26Z'
updated_date: '2026-12-24T19:34:40Z'
labels: []
dependencies: []
ordinal: 203000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-201 (B15) tras el FAIL del criterio 5 en TASK-202: la exportación BSN no ejecuta ningún juego standalone (sin main/App/sistemas) y win/lose/score/restart viven en el ForestDriver del test. Llevar al runtime de producto (gameplay-runtime y/o loader de escena) los sistemas de partida: puntuación por pickups, derrota por hazard y por enemigo, victoria en meta y restart por relaunch, de modo que Forest Adventure ejecutado desde su exportación por un comando de producto complete una partida sin código de test. Actualizar DEFECTS.md (D2/D3/D6) con la evidencia resultante. La gravedad (D1), cámara/HUD (D5) y grafos headless (D7) permanecen como defectos salvo que esta tarea los cierre con evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un comando de producto (sin código de test) carga la exportación de Forest Adventure y ejecuta una partida completa hasta WIN con inputs guionizados
- [ ] #2 Derrota por hazard y por enemigo ejecutadas por sistemas del runtime de producto
- [ ] #3 Restart restaura el estado inicial desde el runtime de producto
- [ ] #4 La puntuación de pickups la mantiene gameplay-runtime y queda asertada en test
- [ ] #5 forest_adventure pasa contra el runtime de producto; el driver de TASK-201 queda eliminado o reducido a mera inyección de inputs
- [ ] #6 DEFECTS.md actualizado con evidencia por defecto
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Auditoría 2026-12-24 (código): PARCIAL. Las reglas win/lose/score/restart viven en gameplay-runtime, pero ningún comando de producto carga la exportación .bsn (play-scene solo acepta scene.json; la exportación solo corre dentro de un test mediante include!). Los 6 criterios siguen sin marcar pese a Done. Continúa en TASK-342.
<!-- SECTION:NOTES:END -->
