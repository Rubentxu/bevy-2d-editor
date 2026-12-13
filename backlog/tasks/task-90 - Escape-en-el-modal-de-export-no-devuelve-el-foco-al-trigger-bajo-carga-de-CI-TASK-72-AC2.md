---
id: TASK-90
title: >-
  Escape en el modal de export no devuelve el foco al trigger bajo carga de CI
  (TASK-72 AC2)
status: In Progress
assignee: []
created_date: '2026-12-13T18:58:30Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 90000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia 2026-12-13: la asercion de foco de task72-export-render.spec.ts:225 (Escape cierra el modal y el foco vuelve al .menu-trigger del menu File, poll 10s) ha fallado en CI en 4 ejecuciones de 3 ramas distintas (#276 x2, #279, #280) mientras pasa 5/5 en local en las mismas ramas. Hipotesis: la restauracion de foco en la ruta de cierre (useDialogKeyboard/ExportRustModal) depende de un elemento que se desmonta (item de menu) o captura el opener antes de que el menu se cierre; bajo CPU saturada la ventana de carrera se ensancha y el foco nunca llega al trigger persistente. NO es un fallo atribuible a TASK-80/83/85 (ramas sin cambios en modales). Reproducir primero (en local bajo carga o condiciones headless equivalentes), arreglar en la ruta de producto si es una carrera real; tocar el predicado del spec solo si se demuestra que formula mal el AC2.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El gate task72 pasa en local en 3 ejecuciones consecutivas bajo carga y en CI de forma repetida
- [ ] #2 La causa raiz queda documentada en la tarea (que elemento recibia el foco y por que se perdia)
- [ ] #3 Sin regresion en task71 (dialog a11y) ni en los flujos de foco de ImportDialog (mismo spec task72)
<!-- AC:END -->
