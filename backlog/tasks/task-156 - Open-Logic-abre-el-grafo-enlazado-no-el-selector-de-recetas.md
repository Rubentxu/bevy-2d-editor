---
id: TASK-156
title: Open Logic abre el grafo enlazado (no el selector de recetas)
status: Done
assignee: []
created_date: '2026-12-16T16:02:55Z'
updated_date: '2026-12-25T09:19:19Z'
labels:
  - ux
  - gui
  - logic
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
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

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado 5127dd9 + cableado PipelineK: causa raiz confirmada (handleOpenBoundLogic descartaba el id y LogicGraphEditor montaba siempre pickerDone=false -> destino siempre 'Choose a Recipe'). Mecanismo: el handler resuelve el asset_id del editor.LogicBinding, lo carga en el slot activo y marca apertura enlazada pendiente en services/logic-graphs.ts; el editor salta el selector solo si el grafo cargado coincide con la marca. Sin binding/fallo -> selector (AC2). Verificacion SOLO: 6 passed (2 nuevos task156 + 4 hierarchy-logic-actions AC3) bajo bld e2e, tsc+ESLint limpios. Capturas /tmp/ux-fix-156/ verificadas (Player->jump sin picker; Goal->proximity; control AC2 con '+ From Recipe'... nota: el control se nombro desde la base previa a TASK-158). Desviacion de whitelist documentada en el commit: el destino se decide en useSceneHandlers.ts/logic-graphs.ts, no en DockLayout/AppShell que solo alojan regiones. Observacion preexistente fuera de ficha: la barra de modo dice 'No graph open' en Goal por instancia separada de useLogicGraph en App, con el canvas correcto.
<!-- SECTION:NOTES:END -->
