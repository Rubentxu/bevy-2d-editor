---
id: TASK-350
title: Botones deshabilitados sin decir por qué
status: Done
assignee: []
created_date: '2026-12-24T19:32:43Z'
updated_date: '2026-12-25T09:19:50Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 350000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Logic/Code en menu con disabled sin motivo visible (menus.ts:398, el title es solo la etiqueta) y Apply de rig sin hueso deshabilitado sin title (RigStudioPanel.tsx:659,700,814). Ya existe el patrón correcto en el repo: title explicativo en SchemaAuthoringPanel.tsx:733 y nota visible en AnimationClipSection.tsx:984. Hay que aplicar ese patrón a todo control deshabilitado por estado del documento: title o texto visible con la causa y, cuando aplique, cómo desbloquearlo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Todo control deshabilitado por estado muestra su motivo (title accesible o texto visible)
- [x] #2 Barrido focal con Playwright: los casos Logic/Code fuera de Scene y Apply de rig sin hueso nombran su causa
<!-- AC:END -->
