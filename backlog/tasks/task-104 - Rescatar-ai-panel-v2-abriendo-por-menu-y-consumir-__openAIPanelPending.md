---
id: TASK-104
title: Rescatar ai-panel-v2 abriendo por menu y consumir __openAIPanelPending
status: Done
assignee: []
created_date: '2026-12-14T22:19:59Z'
updated_date: '2026-12-25T09:19:14Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: medium
type: task
ordinal: 104000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 2.4: 1/4 (1 vacio por DOM inyectado). El spec llama window.__openAIPanel tras ver el topbar; el stub solo escribe __openAIPanelPending=true y nadie lo lee (App.tsx:261 registra el setter real sin consumirlo). Abrir por Tools > AI Assistant como task89. Residuo de producto menor incluido.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 ai-panel-v2 en verde en dos ejecuciones consecutivas abriendo el panel por UI real
- [x] #2 Eliminado el test de DOM inyectado vacio; el panel real muestra prompt y propuestas
- [x] #3 __openAIPanelPending consumido al registrar el hook real o eliminado sin flag muerto
- [ ] #4 Corre en CI en un paso nombrado integrado en origin/main
<!-- AC:END -->

## Evidence

Integrado en origin/main via PR #298 (squash 1187019): el spec abre el panel AI por el menu Tools real en los 6 casos; App.tsx consume __openAIPanelPending una vez al montar sin cambiar los contadores del ratchet window-surface-fitness. Verificado por el worker 6 passed dos veces y en CI 13/13 (intento 1 fallo solo en prettier de useEditorWorkspaceController.ts, corregido en 838b4a6).
