---
id: TASK-134
title: >-
  Dock y banner: colapso que aplasta el lienzo, banner de onboarding sobre
  contenido y entrada al Code Editor
status: In Progress
assignee: []
created_date: '2026-12-16T12:41:54Z'
updated_date: '2026-12-16T13:01:03Z'
labels:
  - ux
  - gui
  - dock
dependencies: []
priority: high
ordinal: 134000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos TASK-129: D6 (defecto alta, dependiente de secuencia) View>Toggle Assets tras abrir Project Asset Browser y Tileset en dock derecho deja lienzo en tira ~320px con franja vacia ~60% y panel desbordado (26-left-collapsed-1920.png) — verificar primero en limpio, si no reproduce, cerrar con esa evidencia; F1 (friccion media) banner de onboarding flota tapando barra de estado, Console/Search/Problems y filas truncadas, ~40% del ancho a 800px (01-initial-1920.png, 40-initial-800.png); F3 (friccion media) Tools>Code Editor abre solo lista en panel derecho estrecho con estado vacio mal envuelto y sin editor central claro (72-code-editor-1920.png). Alcance: layout de docks (colapso/restauracion), posicion/comportamiento del banner (no tapar contenido interactivo; dismiss visible), entrada al editor de codigo (superficie central real o accion clara). Verificar: capturas de las tres secuencias; specs de dock/onboarding/code-editor en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 D6 reproducido y corregido, o cerrado con evidencia de no reproduccion en limpio
- [ ] #2 El banner ya no tapa contenido interactivo ni se lee truncado bajo el
- [ ] #3 Code Editor se abre en superficie util con estado vacio claro
- [ ] #4 Specs de dock, onboarding y code-editor en verde
<!-- AC:END -->
