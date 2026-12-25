---
id: TASK-356
title: RuntimeCausalityPanel huérfano y causalidad duplicada en el inspector
status: Done
assignee: []
created_date: '2026-12-24T19:33:57Z'
updated_date: '2026-12-25T09:19:50Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: low
type: task
ordinal: 356000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
RuntimeCausalityPanel.tsx:87 esta definido y exportado pero nunca importado; la causalidad visible vive duplicada dentro de RuntimePreviewInspector (InspectorPanel.tsx:1890). Dos hogares para lo mismo invitan a divergencia. Hay que montar el panel en su sitio natural reutilizándolo como única superficie de causalidad, o eliminarlo junto con el duplicado si el inspector ya lo cubre bien, dejando un solo hogar con su data-testid estable.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Existe una unica superficie de causalidad runtime montada y localizable por data-testid
- [x] #2 No queda codigo muerto de causalidad sin importar en el arbol frontend
<!-- AC:END -->
