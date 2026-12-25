---
id: TASK-128
title: Fix Transform2D inspector inputs overflowing component card
status: Done
assignee: []
created_date: '2026-12-16T08:23:49Z'
updated_date: '2026-12-25T09:19:16Z'
labels:
  - gui
  - ux
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 128000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo del re-walk de TASK-99, confirmado en vivo regenerando frontend/tests/task32-evidence/dark-full.png (2026-12-16): los inputs de los campos translation/rotation/scale de editor.Transform2D desbordan la tarjeta del componente hacia la derecha y quedan cortados contra el panel siguiente. La tarjeta Sprite2D (dark-component-card.png) se ve correcta. Causa probable: ancho/min-width fijo de los inputs de campo vectorial en la fila etiqueta+valor (ComponentEditor/Inspector), sin min-width:0 ni ancho relativo al contenedor. Alcance: solo el layout del campo afectado (frontend/src), sin rediseño. Verificar: regenerar capturas task32 (dark/light full + component-card) y confirmar que los inputs quedan dentro de la tarjeta; inspector-logic-actions e inspector-override verdes; sin regresion en task32-semantic-tokens.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Capturas task32 regeneradas (dark y light) muestran los inputs de Transform2D dentro de su tarjeta, sin desborde
- [x] #2 task32-semantic-tokens verde tras el fix
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Fix integrado: commit 1c1e8b3 (frontend/src/styles.css, min-width:0 en .field inputs y .vec2-fields/.color-fields).
- Evidencia: task32-semantic-tokens 3 passed (worker y regeneracion del supervisor); capturas dark-full.png/light-full.png regeneradas muestran translation/rotation/scale dentro de la tarjeta editor.Transform2D (inspeccion visual del supervisor sobre /tmp/task128-evidence/dark-full.png). Las capturas commiteadas en repo no se actualizaron (deriva ajena mezclada; criterio del worker).
