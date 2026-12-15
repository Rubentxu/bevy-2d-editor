---
id: TASK-118
title: 'Contrato de foco modal: dialogos sin guardar y robo de foco del hover de menu'
status: In Progress
assignee: []
created_date: '2026-12-15T08:25:36Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: medium
ordinal: 118000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos del worker TASK-107 (evidencia en task28/multi-scene/task72): (1) UnsavedChangesDialog.tsx, AssetUnsavedChangesDialog.tsx y CodeUnsavedChangesDialog.tsx no exponen role=dialog/aria-modal ni nombre accesible, no mueven el foco al abrir, y carecen de trampa de Tab y cierre con Escape; el lector de pantalla y el teclado quedan fuera del dialogo. (2) El temporizador de hover del menu (200 ms) programa un foco diferido al primer item que puede dispararse despues de abrir un dialogo modal (p. ej. exportacion) y robarle el foco; misma clase que el fix de useDialogKeyboard (PR #303), que no cubre este camino. Los specs afectados mitigan hoy con reenfoques; el defecto es de producto.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Los tres dialogos sin guardar exponen role=dialog con aria-modal y nombre accesible, mueven el foco a un control interno al abrir, atrapan Tab/Shift+Tab y cierran con Escape, verificado por spec en CI
- [ ] #2 El foco diferido del hover de menu no se aplica cuando hay un dialogo modal montado: abrir exportacion tras usar el menu conserva el foco dentro del dialogo, verificado por spec en CI
- [ ] #3 Gates afectados (task28, multi-scene, task72, task42) en verde en dos ejecuciones consecutivas sin debilitar aserciones existentes
<!-- AC:END -->
