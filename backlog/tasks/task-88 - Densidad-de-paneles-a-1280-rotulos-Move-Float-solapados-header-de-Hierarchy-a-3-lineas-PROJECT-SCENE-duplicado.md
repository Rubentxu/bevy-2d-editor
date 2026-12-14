---
id: TASK-88
title: >-
  Densidad de paneles a 1280: rotulos Move/Float solapados, header de Hierarchy
  a 3 lineas, PROJECT/SCENE duplicado
status: In Progress
assignee: []
created_date: '2026-12-13T17:18:30Z'
labels:
  - ux
  - gui
dependencies: []
priority: low
ordinal: 88000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido usuario 2026-12-13: F3 los rotulos Move/Float de los docks se solapan sobre headers inferiores. F4 a 1280x800 el header de Hierarchy envuelve botones a 3 lineas y trunca pestanas de dock (Log.../Stat...). F8 la status bar llama PROJECT y SCENE a la misma escena. Capturas en /tmp/walk2-shots (w1-early, w2-sprite-added, w4-narrow800).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 A 1280x800 los rotulos de dock no se solapan sobre headers ni pestanas; los controles de dock siguen accesibles
- [ ] #2 El header de Hierarchy se lee sin envolver a 3 lineas ni truncar pestanas a 1280x800 (botones completos, pestanas con nombre visible)
- [ ] #3 La status bar nombra proyecto y escena sin duplicar el mismo nombre como si fueran dos cosas
<!-- AC:END -->
