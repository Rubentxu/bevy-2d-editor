---
id: TASK-128
title: Fix Transform2D inspector inputs overflowing component card
status: In Progress
assignee: []
created_date: '2026-12-16T08:23:49Z'
updated_date: '2026-12-16T08:24:06Z'
labels:
  - gui
  - ux
dependencies: []
priority: high
ordinal: 128000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo del re-walk de TASK-99, confirmado en vivo regenerando frontend/tests/task32-evidence/dark-full.png (2026-12-16): los inputs de los campos translation/rotation/scale de editor.Transform2D desbordan la tarjeta del componente hacia la derecha y quedan cortados contra el panel siguiente. La tarjeta Sprite2D (dark-component-card.png) se ve correcta. Causa probable: ancho/min-width fijo de los inputs de campo vectorial en la fila etiqueta+valor (ComponentEditor/Inspector), sin min-width:0 ni ancho relativo al contenedor. Alcance: solo el layout del campo afectado (frontend/src), sin rediseño. Verificar: regenerar capturas task32 (dark/light full + component-card) y confirmar que los inputs quedan dentro de la tarjeta; inspector-logic-actions e inspector-override verdes; sin regresion en task32-semantic-tokens.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Capturas task32 regeneradas (dark y light) muestran los inputs de Transform2D dentro de su tarjeta, sin desborde
- [ ] #2 task32-semantic-tokens verde tras el fix
<!-- AC:END -->
