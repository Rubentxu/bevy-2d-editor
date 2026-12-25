---
id: TASK-90
title: >-
  Escape en el modal de export no devuelve el foco al trigger bajo carga de CI
  (TASK-72 AC2)
status: Done
assignee: []
created_date: '2026-12-13T18:58:30Z'
updated_date: '2026-12-25T09:19:13Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 90000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia 2026-12-13: la asercion de foco de task72-export-render.spec.ts:225 (Escape cierra el modal y el foco vuelve al .menu-trigger del menu File, poll 10s) ha fallado en CI en 4 ejecuciones de 3 ramas distintas (#276 x2, #279, #280) mientras pasa 5/5 en local en las mismas ramas. Hipotesis: la restauracion de foco en la ruta de cierre (useDialogKeyboard/ExportRustModal) depende de un elemento que se desmonta (item de menu) o captura el opener antes de que el menu se cierre; bajo CPU saturada la ventana de carrera se ensancha y el foco nunca llega al trigger persistente. NO es un fallo atribuible a TASK-80/83/85 (ramas sin cambios en modales). Reproducir primero (en local bajo carga o condiciones headless equivalentes), arreglar en la ruta de producto si es una carrera real; tocar el predicado del spec solo si se demuestra que formula mal el AC2.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El gate task72 pasa en local en 3 ejecuciones consecutivas bajo carga y en CI de forma repetida
- [x] #2 La causa raiz queda documentada en la tarea (que elemento recibia el foco y por que se perdia)
- [x] #3 Sin regresion en task71 (dialog a11y) ni en los flujos de foco de ImportDialog (mismo spec task72)
<!-- AC:END -->


## Notas de implementacion

- **Causa raiz (2026-12-13, TASK-90)**: el guard de restauracion en useDialogKeyboard solo restauraba si el foco estaba en body o dentro del dialogo. Con el foco fuera al cerrar con Escape (un commit diferido bajo carga), la restauracion se omitia para siempre. En local los commits se vacian al instante; en CI no. Evidencia: 7 caidas en CI de la misma asercion en 5 ramas, verde siempre en local; sonda determinista de la clase guard-fail reproducida (foco fuera + Escape -> nunca vuelve).
- **Arreglo**: solo useDialogKeyboard.ts. Los cierres por Escape marcan escapeCloseRef y restauran siempre; backstop rAF que reaserta el foco al opener si se perdio durante el commit de borrado. Los cierres sin Escape conservan el guard anterior. ImportDialog no se toca (mecanismo pasivo propio sin guard).
- **Evidencia**: sonda determinista OK x2 tras el arreglo; gate task72 verde en 3 ejecuciones consecutivas bajo carga de 8 nucleos/12 hogs; task71 verde; tsc/eslint/prettier limpios. CI 13/13 en PR #283.
- **Merge**: PR #283 squash (`50794f9`) en `origin/main`.
