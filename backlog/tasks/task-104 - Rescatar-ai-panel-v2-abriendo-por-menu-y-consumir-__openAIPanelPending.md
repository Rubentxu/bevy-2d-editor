---
id: TASK-104
title: Rescatar ai-panel-v2 abriendo por menu y consumir __openAIPanelPending
status: In Progress
assignee: []
created_date: '2026-12-14T22:19:59Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: medium
ordinal: 104000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 2.4: 1/4 (1 vacio por DOM inyectado). El spec llama window.__openAIPanel tras ver el topbar; el stub solo escribe __openAIPanelPending=true y nadie lo lee (App.tsx:261 registra el setter real sin consumirlo). Abrir por Tools > AI Assistant como task89. Residuo de producto menor incluido.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 ai-panel-v2 en verde en dos ejecuciones consecutivas abriendo el panel por UI real
- [ ] #2 Eliminado el test de DOM inyectado vacio; el panel real muestra prompt y propuestas
- [ ] #3 __openAIPanelPending consumido al registrar el hook real o eliminado sin flag muerto
- [ ] #4 Corre en CI en un paso nombrado integrado en origin/main
<!-- AC:END -->
