---
id: TASK-134
title: >-
  Dock y banner: colapso que aplasta el lienzo, banner de onboarding sobre
  contenido y entrada al Code Editor
status: Done
assignee: []
created_date: '2026-12-16T12:41:54Z'
updated_date: '2026-12-25T09:19:17Z'
labels:
  - ux
  - gui
  - dock
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 134000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos TASK-129: D6 (defecto alta, dependiente de secuencia) View>Toggle Assets tras abrir Project Asset Browser y Tileset en dock derecho deja lienzo en tira ~320px con franja vacia ~60% y panel desbordado (26-left-collapsed-1920.png) — verificar primero en limpio, si no reproduce, cerrar con esa evidencia; F1 (friccion media) banner de onboarding flota tapando barra de estado, Console/Search/Problems y filas truncadas, ~40% del ancho a 800px (01-initial-1920.png, 40-initial-800.png); F3 (friccion media) Tools>Code Editor abre solo lista en panel derecho estrecho con estado vacio mal envuelto y sin editor central claro (72-code-editor-1920.png). Alcance: layout de docks (colapso/restauracion), posicion/comportamiento del banner (no tapar contenido interactivo; dismiss visible), entrada al editor de codigo (superficie central real o accion clara). Verificar: capturas de las tres secuencias; specs de dock/onboarding/code-editor en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 D6 reproducido y corregido, o cerrado con evidencia de no reproduccion en limpio
- [x] #2 El banner ya no tapa contenido interactivo ni se lee truncado bajo el
- [x] #3 Code Editor se abre en superficie util con estado vacio claro
- [x] #4 Specs de dock, onboarding y code-editor en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado: ef2df6f (conflictos AppShell/DockLayout resueltos conservando TASK-134+135, tsc limpio).
- D6 reproducido en limpio y corregido (grid 3 tracks siempre; 32px/1568px/320px); banner en flujo sin tapar; Code Editor portado al centro. Capturas after-* verificadas por el supervisor; 37+57 specs verdes (worker).
